use crate::{i18n::tr, service::strata_env, theme::Palette};
use eframe::egui::{self, RichText};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const TERMINAL: &str = "runtime/terminal/current";
const BRIDGE: &str = include_str!("strata_catalog.py");
const INSTALL: &str = r#"
$ErrorActionPreference='Stop'
$p=Join-Path (Get-Location).Path 'install-strata.ps1'
if ((Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash -ne '231B6323ECD99B42AC645056A9C5D162B2E1610AD6D4A8956B24DE996C86DDE9') { throw 'Unexpected installer checksum' }
& $p
"#;

fn installed(root: &Path) -> bool {
    let t = root.join(TERMINAL);
    t.join("python/python.exe").is_file() && t.join("strata.py").is_file()
}
fn install(root: &Path) -> Result<Value, String> {
    let mut cmd = if !installed(root) {
        let mut c = Command::new(
            std::env::var_os("SystemRoot")
                .map(std::path::PathBuf::from)
                .ok_or("SystemRoot")?
                .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        );
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            INSTALL,
        ])
        .env("STRATA_NO_PATH", "1")
        .env_remove("STRATA_FEED")
        .env_remove("STRATA_INSTALL_TEST_TRUST");
        c
    } else {
        let t = root.join(TERMINAL);
        let mut c = Command::new(t.join("python/python.exe"));
        c.arg(t.join("strata.py"))
            .args(["update", "--no-control", "--want-engine", "--yes"])
            .env_remove("STRATA_UPDATE_FEED");
        c
    };
    strata_env(&mut cmd, root);
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() || !installed(root) {
        return Err(format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        ));
    }
    Ok(Value::Null)
}
enum Event {
    Progress(f32),
    Pipe(ChildStdin),
    End(Result<Value, String>),
}
fn run(
    root: &Path,
    action: &str,
    args: Vec<String>,
    send: impl Fn(Event) + Send + 'static,
) -> Result<Value, String> {
    if action == "install" {
        return install(root);
    }
    let t = root.join(TERMINAL);
    let mut c = Command::new(t.join("python/python.exe"));
    strata_env(&mut c, root);
    c.args(["-I", "-B", "-c", BRIDGE])
        .arg(t)
        .arg(action)
        .args(args);
    if action == "fetch" {
        c.stdin(Stdio::piped());
    }
    let mut child = c
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(pipe) = child.stdin.take() {
        send(Event::Pipe(pipe))
    }
    let stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut last = None;
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if let Some(p) = v["progress"].as_f64() {
                    send(Event::Progress(p as f32))
                } else {
                    last = Some(v)
                }
            }
        }
        last
    });
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let data = reader.join().ok().flatten();
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .lines()
            .last()
            .unwrap_or("Strata error")
            .to_owned());
    }
    data.ok_or_else(|| "Invalid Strata response".into())
}
fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn n(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or_default()
}
fn gb(x: f64) -> String {
    format!("{:.2} GB", x / 1e9)
}
fn items<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn rank(v: &Value) -> u8 {
    match s(v, "fit") {
        "fits" => 0,
        "tight" => 1,
        "slower" => 2,
        _ => 3,
    }
}
fn filtered<'a>(
    data: &'a Value,
    query: &str,
    fit: bool,
    direct: bool,
    sort: usize,
) -> Vec<&'a Value> {
    let q = query.trim().to_lowercase();
    let mut rows: Vec<_> = items(data, "rows")
        .iter()
        .filter(|r| {
            (!fit || rank(r) == 0)
                && (!direct || r["direct"] == true)
                && s(r, "title").to_lowercase().contains(&q)
        })
        .collect();
    rows.sort_by(|a, b| match sort {
        1 => n(a, "size").total_cmp(&n(b, "size")),
        2 => s(a, "title").cmp(s(b, "title")),
        _ => rank(a)
            .cmp(&rank(b))
            .then_with(|| n(a, "size").total_cmp(&n(b, "size"))),
    });
    rows
}

#[derive(Default)]
pub struct Manager {
    open: bool,
    refresh: bool,
    tab: usize,
    sort: usize,
    fit: bool,
    direct: bool,
    filter: String,
    browser: Browser,
    catalog: Value,
    hits: Value,
    files: Value,
    queue: Value,
    selected: Option<Value>,
    extras: bool,
    rx: Option<Receiver<Event>>,
    action: String,
    error: String,
    message: String,
    progress: f32,
    pipe: Option<ChildStdin>,
    next: Option<Instant>,
    confirm_install: bool,
    version: String,
}
impl Manager {
    pub fn open(&mut self) {
        self.open = true;
        self.refresh = true;
    }
    fn start(&mut self, ctx: &egui::Context, root: &Path, action: &'static str, args: Vec<String>) {
        if self.rx.is_some() {
            return;
        }
        self.error.clear();
        if action != "list" {
            self.message.clear()
        }
        self.progress = 0.;
        self.action = action.into();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let root = root.to_owned();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let progress = tx.clone();
            let repaint = ctx.clone();
            let result = run(&root, action, args, move |e| {
                let _ = progress.send(e);
                repaint.request_repaint()
            });
            let _ = tx.send(Event::End(result));
            ctx.request_repaint();
        });
    }
    fn poll(&mut self) {
        while let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Event::Progress(p)) => self.progress = p,
                Ok(Event::Pipe(p)) => self.pipe = Some(p),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.rx = None;
                    self.pipe = None;
                    self.error = tr("Ошибка загрузки").into();
                }
                Ok(Event::End(result)) => {
                    self.rx = None;
                    self.pipe = None;
                    self.next = None;
                    match result {
                        Err(e) => self.error = e,
                        Ok(v) => match self.action.as_str() {
                            "install" => {
                                self.message = tr("Установка завершена").into();
                                self.refresh = true;
                            }
                            "catalog" => self.catalog = v,
                            "search" => {
                                self.hits = v;
                                self.files = Value::Null;
                            }
                            "files" => {
                                self.browser.file_filter = self.browser.quant.clone();
                                self.browser.verified = false;
                                self.files = v;
                            }
                            "fetch" => {
                                self.message = format!("{} · {}", tr("Сохранено"), s(&v, "saved"));
                                self.refresh = true;
                            }
                            _ => {
                                self.queue = v;
                                self.next = Some(Instant::now() + Duration::from_secs(2));
                            }
                        },
                    }
                }
            }
        }
    }
    pub fn show(&mut self, ctx: &egui::Context, root: &Path, p: Palette, in_use: bool) {
        self.poll();
        if !self.open {
            return;
        }
        if self.refresh && self.rx.is_none() {
            self.refresh = false;
            self.version = if installed(root) {
                std::fs::read_to_string(root.join(TERMINAL).join("VERSION"))
                    .unwrap_or_else(|_| "✓".into())
            } else {
                String::new()
            };
            if self.version.is_empty() {
                self.tab = 3
            } else if self.tab == 0 {
                self.start(ctx, root, "catalog", vec![])
            } else if self.tab == 2 {
                self.start(ctx, root, "list", vec![])
            }
        }
        let mut open = true;
        let mut request = None;
        let busy = self.rx.is_some();
        let mut tab = self.tab;
        let mut window_contents = |ui: &mut egui::Ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, name) in [
                    tr("Каталог Strata"),
                    "Hugging Face",
                    tr("Загрузки"),
                    tr("Установка"),
                ]
                .iter()
                .enumerate()
                {
                    ui.add_enabled_ui(!self.version.is_empty() || i == 3, |ui| {
                        ui.selectable_value(&mut tab, i, *name);
                    });
                }
            });
            ui.separator();
            if busy && self.action == "fetch" {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::ProgressBar::new(self.progress)
                            .desired_width(ui.available_width() * 0.7)
                            .show_percentage(),
                    );
                    if ui
                        .add_enabled(self.pipe.is_some(), egui::Button::new(tr("Остановить")))
                        .clicked()
                    {
                        self.pipe = None;
                    }
                });
            } else if busy && self.action != "list" {
                ui.colored_label(
                    p.accent,
                    if self.action == "install" {
                        tr("Идёт установка…")
                    } else {
                        tr("Загрузка…")
                    },
                );
            }
            if !self.error.is_empty() {
                ui.colored_label(p.danger, self.error.chars().take(420).collect::<String>());
            }
            if !self.message.is_empty() {
                ui.colored_label(p.green, &self.message);
            }
            let height = (ctx.content_rect().height() * 0.52).min(540.);
            if let Some(r) = &self.selected {
                let hf = r["name"].is_string();
                ui.heading(if hf { s(r, "name") } else { s(r, "title") });
                let source = if hf { &self.files } else { &self.catalog };
                ui.label(s(source, "folder"));
                if n(r, "extra") > 0. {
                    ui.checkbox(
                        &mut self.extras,
                        format!(
                            "{} · {}",
                            tr("Дополнительные файлы Vision / MTP"),
                            gb(n(r, "extra"))
                        ),
                    );
                }
                let bytes = n(r, "size") + if self.extras { n(r, "extra") } else { 0. };
                ui.label(format!(
                    "{} {}    ·    {} {}",
                    tr("Размер"),
                    gb(bytes),
                    tr("Свободно"),
                    gb(n(source, "free"))
                ));
                ui.weak(tr("Для запуска могут потребоваться дополнительные файлы и место для подготовки. Профиль чата не изменится."));
                let args = if hf {
                    vec![
                        s(source, "repo").into(),
                        s(source, "sha").into(),
                        s(r, "name").into(),
                    ]
                } else {
                    vec![
                        s(r, "family").into(),
                        s(r, "model").into(),
                        if self.extras { "yes" } else { "no" }.into(),
                    ]
                };
                ui.horizontal(|ui| {
                    if ui.button(tr("Назад")).clicked() {
                        self.selected = None
                    }
                    if ui
                        .add_enabled(
                            !busy && bytes <= n(source, "free"),
                            egui::Button::new(tr("Скачать")),
                        )
                        .clicked()
                    {
                        request = Some((if hf { "fetch" } else { "add" }, args));
                        self.selected = None;
                        if !hf {
                            tab = 2;
                        }
                    }
                });
                return;
            }

            match self.tab {
                0 => {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.filter)
                                .hint_text(tr("Поиск моделей"))
                                .desired_width(180.),
                        );
                        egui::ComboBox::from_id_salt("sort_models").show_index(
                            ui,
                            &mut self.sort,
                            3,
                            |i| [tr("Совместимость"), tr("Размер"), tr("Название")][i],
                        );
                        ui.checkbox(&mut self.fit, tr("Подходит моему ПК"));
                        ui.checkbox(&mut self.direct, tr("Можно скачать"));
                    });
                    let rows = filtered(
                        &self.catalog,
                        &self.filter,
                        self.fit,
                        self.direct,
                        self.sort,
                    );
                    ui.weak(format!(
                        "{}  ·  {}  {}    ·    {}",
                        rows.len(),
                        tr("Свободно"),
                        gb(n(&self.catalog, "free")),
                        tr("Оценка Strata для этого ПК")
                    ));
                    egui::ScrollArea::vertical().id_salt("strata_models").max_height(height).show(ui,|ui|{
                        for r in rows{
                            ui.horizontal(|ui|{
                                ui.allocate_ui_with_layout(egui::vec2((ui.available_width()-155.).max(135.),45.),egui::Layout::top_down(egui::Align::Min),|ui|{
                                    ui.label(RichText::new(s(r,"title")).strong());
                                    let status=match rank(r){0=>tr("Подходит"),1=>tr("Нужна проверка"),2=>tr("Может работать медленнее"),_=>tr("Мало места на диске")};
                                    ui.colored_label(if rank(r)==0{p.green}else{p.accent},format!("{}   ·   {}   ·   RAM {:.1} / VRAM {:.1} GB{}{}",status,gb(n(r,"size")),n(r,"ram"),n(r,"vram"),if r["images"]==true{"   ·   Vision"}else{""},if r["experimental"]==true{"   ·   Exp."}else{""}));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                    if r["installed"]==true{ui.colored_label(p.green,tr("Установлено"));}
                                    else if r["direct"]!=true{ui.weak(tr("Через Strata Launch"));}
                                    else if ui.add_enabled(!busy,egui::Button::new(tr("Скачать"))).clicked(){self.selected=Some(r.clone());self.extras=false;}
                                });
                            });
                            ui.separator();
                        }
                    });
                }
                1 => request = self.hugging_face(ui, &p, height, busy),
                2 => {
                    ui.weak(tr(
                        "Очередь Strata работает в фоне. При отмене загруженные части сохраняются.",
                    ));
                    if items(&self.queue, "items").is_empty() && !busy {
                        ui.label(tr("Нет загрузок Strata"));
                    }
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        .show(ui, |ui| {
                            for job in items(&self.queue, "items").iter().rev() {
                                let state = s(job, "state");
                                ui.strong(s(job, "title"));
                                ui.add(
                                    egui::ProgressBar::new(n(job, "percent") as f32 / 100.)
                                        .show_percentage(),
                                );
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(format!(
                                        "{}   {} / {}   {:.1} MB/s",
                                        state,
                                        gb(n(job, "done_bytes")),
                                        gb(n(job, "total_bytes")),
                                        n(job, "speed_bps") / 1e6
                                    ));
                                    let active =
                                        matches!(state, "queued" | "running" | "verifying");
                                    for (show, name, op) in [
                                        (active, tr("Пауза"), "pause"),
                                        (
                                            matches!(state, "paused" | "failed" | "cancelled"),
                                            tr("Продолжить"),
                                            "resume",
                                        ),
                                        (active || state == "paused", tr("Отменить"), "cancel"),
                                    ] {
                                        if show
                                            && ui
                                                .add_enabled(!busy, egui::Button::new(name))
                                                .clicked()
                                        {
                                            request = Some((op, vec![s(job, "id").into()]));
                                        }
                                    }
                                });
                                if !s(job, "error").is_empty() {
                                    ui.colored_label(p.danger, s(job, "error"));
                                }
                                ui.separator();
                            }
                        });
                    if !busy
                        && self.error.is_empty()
                        && items(&self.queue, "items")
                            .iter()
                            .any(|j| matches!(s(j, "state"), "queued" | "running" | "verifying"))
                    {
                        let next = self.next.unwrap_or_else(Instant::now);
                        if Instant::now() >= next {
                            request = Some(("list", vec![]))
                        } else {
                            ctx.request_repaint_after(
                                next.saturating_duration_since(Instant::now()),
                            );
                        }
                    }
                }
                _ => {
                    let missing = self.version.is_empty();
                    ui.heading(format!("Strata Terminal {}", self.version.trim()));
                    ui.label(if missing{tr("Установить Strata Terminal из GitHub в папку runtime без изменения PATH.")}else{tr("Терминал установлен. Установить или обновить движок для видеокарты через Strata Update.")});
                    ui.weak(root.join("runtime").display().to_string());
                    if in_use {
                        ui.label(tr(
                            "Перед установкой выгрузите модель и дождитесь завершения задач.",
                        ));
                    }
                    ui.checkbox(
                        &mut self.confirm_install,
                        tr("Скачать и установить компоненты Strata"),
                    );
                    if ui
                        .add_enabled(
                            !busy && !in_use && self.confirm_install,
                            egui::Button::new(if missing {
                                tr("Установить Strata")
                            } else {
                                tr("Установить движок")
                            }),
                        )
                        .clicked()
                    {
                        request = Some(("install", vec![]));
                        self.confirm_install = false;
                    }
                }
            }
        };
        egui::Window::new(tr("Загрузки моделей"))
            .id("model_downloads".into())
            .open(&mut open)
            .default_width(720.)
            .min_width(360.)
            .collapsible(false)
            .show(ctx, &mut window_contents);
        if tab != self.tab {
            self.tab = tab;
            self.selected = None;
            self.refresh = !matches!(request, Some(("add", _)));
            self.confirm_install = false;
            ctx.request_repaint();
        }
        if let Some((action, args)) = request {
            self.start(ctx, root, action, args);
        }
        self.open = open;
        if !open {
            self.confirm_install = false;
            self.selected = None;
        }
    }
}

const SORT_KEYS: [&str; 4] = ["downloads", "trendingScore", "lastModified", "likes"];
#[derive(Default)]
struct Browser {
    query: String,
    sort: usize,
    quant: String,
    vision: bool,
    mtp: bool,
    strata: bool,
    file_filter: String,
    fits: bool,
    verified: bool,
    file_order: usize,
}
fn compact(number: f64) -> String {
    for (min, suffix) in [(1e9, "B"), (1e6, "M"), (1e3, "K")] {
        if number >= min {
            return format!("{:.1}{}", number / min, suffix);
        }
    }
    format!("{number:.0}")
}
fn quant_matches(name: &str, filter: &str) -> bool {
    name.to_ascii_lowercase()
        .contains(&filter.trim().to_ascii_lowercase())
}
impl Browser {
    fn matches(&self, r: &Value) -> bool {
        (!self.vision || r["vision"] == true)
            && (!self.mtp || r["mtp"] == true)
            && (!self.strata || r["candidate"] == true)
            && (self.quant.trim().is_empty()
                || items(r, "quants")
                    .iter()
                    .any(|v| quant_matches(v.as_str().unwrap_or_default(), &self.quant)))
    }
    fn variants<'a>(&self, data: &'a Value) -> Vec<&'a Value> {
        let mut rows: Vec<_> = items(data, "files")
            .iter()
            .filter(|r| {
                (!self.fits || n(r, "size") <= n(data, "free"))
                    && (!self.verified || r["known"] == true)
                    && quant_matches(s(r, "name"), &self.file_filter)
            })
            .collect();
        rows.sort_by(|a, b| match self.file_order {
            1 => n(a, "size").total_cmp(&n(b, "size")),
            2 => s(a, "name").cmp(s(b, "name")),
            _ => a["name"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .contains("mmproj")
                .cmp(&s(b, "name").to_ascii_lowercase().contains("mmproj"))
                .then_with(|| (b["known"] == true).cmp(&(a["known"] == true)))
                .then_with(|| n(a, "size").total_cmp(&n(b, "size"))),
        });
        rows
    }
}
impl Manager {
    fn hugging_face(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        height: f32,
        busy: bool,
    ) -> Option<(&'static str, Vec<String>)> {
        let mut request = None;
        let hf = &mut self.browser;
        let sorts = [
            tr("По скачиваниям"),
            tr("В тренде"),
            tr("Недавно обновлены"),
            tr("По лайкам"),
        ];
        ui.horizontal_wrapped(|ui| {
            let input = ui.add(
                egui::TextEdit::singleline(&mut hf.query)
                    .desired_width((ui.available_width() - 275.).max(170.))
                    .hint_text(tr("Модель, автор/модель или ссылка")),
            );
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let previous = hf.sort;
            ui.add_enabled_ui(!busy, |ui| {
                egui::ComboBox::from_id_salt("hf_sort")
                    .width(160.)
                    .show_index(ui, &mut hf.sort, 4, |i| sorts[i]);
            });
            if (ui
                .add_enabled(!busy, egui::Button::new(tr("Найти")))
                .clicked()
                || enter
                || previous != hf.sort)
                && !busy
            {
                request = Some((
                    "search",
                    vec![hf.query.trim().to_owned(), SORT_KEYS[hf.sort].into()],
                ));
            }
        });
        if !self.files.is_null() {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Назад")).clicked() {
                    self.files = Value::Null;
                }
                ui.strong(s(&self.files, "repo"));
                ui.weak(format!("{} {}", tr("Свободно"), gb(n(&self.files, "free"))));
            });
            if self.files.is_null() {
                return request;
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut hf.file_filter)
                        .hint_text(tr("Файл или квантизация"))
                        .desired_width(185.),
                );
                egui::ComboBox::from_id_salt("hf_file_sort").show_index(
                    ui,
                    &mut hf.file_order,
                    3,
                    |i| [tr("Совместимость"), tr("Размер"), tr("Название")][i],
                );
                ui.checkbox(&mut hf.fits, tr("Хватит места"));
                ui.checkbox(&mut hf.verified, "Strata · SHA-256");
            });
            ui.weak(tr("Совпадение SHA-256 подтверждает файл из каталога Strata. Для запуска может понадобиться полный комплект."));
            let rows = hf.variants(&self.files);
            if items(&self.files, "files").is_empty() {
                ui.label(tr("Нет полных наборов GGUF с SHA-256"));
            } else if rows.is_empty() {
                ui.label(tr("Измените фильтры или очистите поле поиска."));
            }
            egui::ScrollArea::vertical()
                .id_salt((
                    "hf_files",
                    s(&self.files, "repo"),
                    &hf.file_filter,
                    hf.file_order,
                    hf.fits,
                    hf.verified,
                ))
                .max_height(height)
                .show(ui, |ui| {
                    for file in rows {
                        let size = n(file, "size");
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(gb(size)).strong().color(
                                if size <= n(&self.files, "free") {
                                    p.accent
                                } else {
                                    p.danger
                                },
                            ));
                            ui.add(egui::Label::new(s(file, "name")).wrap());
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    !busy && size <= n(&self.files, "free"),
                                    egui::Button::new(tr("Скачать")),
                                )
                                .clicked()
                            {
                                self.selected = Some(file.clone());
                                self.extras = false;
                            }
                            ui.weak(format!("{} {}", tr("Файлов"), file["count"]));
                            if size > n(&self.files, "free") {
                                ui.colored_label(p.danger, tr("Мало места на диске"));
                            }
                            if file["known"] == true {
                                ui.colored_label(p.green, tr("Есть в каталоге Strata"));
                            } else {
                                ui.weak(tr("Совместимость не проверена"));
                            }
                        });
                        ui.separator();
                    }
                });
            return request;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut hf.quant)
                    .hint_text(tr("Квант · Q4, IQ3, BF16"))
                    .desired_width(175.),
            );
            ui.checkbox(&mut hf.vision, "Vision");
            ui.checkbox(&mut hf.mtp, "MTP");
            ui.checkbox(&mut hf.strata, tr("Кандидаты Strata"))
                .on_hover_text(tr("Совпало имя файла. SHA-256 проверяется при открытии."));
            if ui.small_button(tr("Сбросить фильтры")).clicked() {
                hf.quant.clear();
                hf.vision = false;
                hf.mtp = false;
                hf.strata = false;
            }
        });
        if self.hits.is_null() {
            ui.add_space(10.);
            ui.weak(tr(
                "Ищите публичные GGUF. Оставьте запрос пустым для обзора популярных моделей.",
            ));
            ui.horizontal_wrapped(|ui| {
                for example in ["Qwen", "Gemma", "DeepSeek", "Llama", "Mistral", "Qwen 35B"] {
                    if ui.add_enabled(!busy, egui::Button::new(example)).clicked() {
                        hf.query = example.into();
                        request = Some(("search", vec![example.into(), SORT_KEYS[hf.sort].into()]));
                    }
                }
            });
            return request;
        }
        let repos = items(&self.hits, "repos");
        let rows: Vec<_> = repos.iter().filter(|r| hf.matches(r)).collect();
        ui.weak(format!(
            "{}  ·  {} / {}  ·  {}",
            s(&self.hits, "query"),
            rows.len(),
            repos.len(),
            tr("До 80 публичных GGUF за запрос")
        ));
        if repos.is_empty() {
            ui.label(tr("Ничего не найдено"));
        } else if rows.is_empty() {
            ui.label(tr("Измените фильтры или очистите поле поиска."));
        }
        let id = (
            "hf_repos",
            s(&self.hits, "query"),
            hf.sort,
            &hf.quant,
            hf.vision,
            hf.mtp,
            hf.strata,
        );
        egui::ScrollArea::vertical()
            .id_salt(id)
            .max_height(height)
            .show(ui, |ui| {
                for repo in rows {
                    egui::Frame::new()
                        .fill(p.panel)
                        .stroke(egui::Stroke::new(1., p.line))
                        .corner_radius(8)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(
                                        !busy,
                                        egui::Button::new(
                                            RichText::new(s(repo, "id")).strong().color(p.accent),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    request = Some(("files", vec![s(repo, "id").into()]));
                                }
                                ui.weak(format!(
                                    "↓ {}    ·    {} {}    ·    {}",
                                    compact(n(repo, "downloads")),
                                    tr("Лайки"),
                                    compact(n(repo, "likes")),
                                    s(repo, "updated")
                                ));
                            });
                            let mut details = Vec::new();
                            for key in ["original", "architecture", "task"] {
                                if !s(repo, key).is_empty() {
                                    details.push(s(repo, key).to_owned());
                                }
                            }
                            if n(repo, "params") > 0. {
                                details.push(format!("{} GGUF", compact(n(repo, "params"))));
                            }
                            if n(repo, "context") > 0. {
                                details.push(format!(
                                    "{} {}",
                                    tr("Контекст"),
                                    n(repo, "context") as u64
                                ));
                            }
                            if !s(repo, "license").is_empty() {
                                details.push(s(repo, "license").to_owned());
                            }
                            if !details.is_empty() {
                                ui.label(details.join("   ·   "));
                            }
                            ui.horizontal_wrapped(|ui| {
                                if repo["candidate"] == true {
                                    ui.colored_label(p.accent, tr("Кандидат Strata"))
                                        .on_hover_text(tr(
                                            "Совпало имя файла. SHA-256 проверяется при открытии.",
                                        ));
                                }
                                for (flag, name) in [("vision", "Vision"), ("mtp", "MTP")] {
                                    if repo[flag] == true {
                                        ui.colored_label(p.green, name);
                                    }
                                }
                                let variants: Vec<_> = items(repo, "quants")
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .filter(|q| quant_matches(q, &hf.quant))
                                    .collect();
                                let shown = variants.len().min(5);
                                let mut summary = variants[..shown].join("  ·  ");
                                if variants.len() > shown {
                                    summary.push_str(&format!("  +{}", variants.len() - shown));
                                }
                                if !summary.is_empty() {
                                    ui.weak(summary).on_hover_text(variants.join("  "));
                                }
                                if ui
                                    .add_enabled(
                                        !busy,
                                        egui::Button::new(format!(
                                            "{}  {}  ›",
                                            tr("Файлы"),
                                            repo["count"]
                                        )),
                                    )
                                    .clicked()
                                {
                                    request = Some(("files", vec![s(repo, "id").into()]));
                                }
                            });
                        });
                    ui.add_space(6.);
                }
            });
        request
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panels_render_without_starting_transfers() {
        let ctx = crate::theme::test_context();
        let mut manager = Manager {
            open: true,
            version: "test".into(),
            catalog: serde_json::json!({"rows":[{"title":"Test","fit":"fits","size":1000,"direct":true}]}),
            files: serde_json::json!({"repo":"test/test","files":[{"name":"test.gguf","count":1}]}),
            queue: serde_json::json!({"items":[{"id":"test","state":"paused","title":"Test"}]}),
            ..Default::default()
        };
        for tab in [0, 1, 2, 3, 1] {
            if tab == 3 {
                manager.files = Value::Null;
                manager.hits = serde_json::json!({"repos":[{"id":"author/model","quants":["Q4_K_M"],"params":8000000000u64,"candidate":true,"vision":true,"count":4}]});
            }
            manager.tab = tab;
            for _ in 0..2 {
                let frame = ctx.run(Default::default(), |ctx| {
                    manager.show(
                        ctx,
                        Path::new("."),
                        crate::theme::Theme::Strata.palette(),
                        true,
                    )
                });
                assert!(!frame.shapes.is_empty());
                assert!(manager.rx.is_none());
            }
        }
    }

    #[test]
    fn hf_filters_keep_catalog_hints_separate_from_verified_files() {
        let mut hf = Browser {
            quant: "iq4".into(),
            vision: true,
            strata: true,
            ..Default::default()
        };
        let repo = serde_json::json!({"quants":["UD-IQ4_XS"],"vision":true,"candidate":true});
        assert!(hf.matches(&repo));
        hf.mtp = true;
        assert!(!hf.matches(&repo));
        let data = serde_json::json!({"free":20,"files":[{"name":"IQ4.gguf","size":10},{"name":"Q8.gguf","size":40,"known":true}]});
        hf.fits = true;
        assert_eq!(hf.variants(&data).len(), 1);
        hf.verified = true;
        assert!(hf.variants(&data).is_empty());
        hf.fits = false;
        assert_eq!(hf.variants(&data)[0]["name"], "Q8.gguf");
        hf.file_filter = "iq4".into();
        assert!(hf.variants(&data).is_empty());
    }

    #[test]
    fn compatibility_and_download_support_are_independent() {
        let data = serde_json::json!({"rows":[{"title":"B","fit":"disk","size":1,"direct":true},{"title":"A","fit":"fits","size":2,"direct":false}]});
        assert_eq!(filtered(&data, "", false, false, 0)[0]["title"], "A");
        assert_eq!(filtered(&data, "", false, false, 1)[0]["title"], "B");
        assert!(filtered(&data, "", true, true, 0).is_empty());
        assert_eq!(filtered(&data, "b", false, true, 2).len(), 1);
    }
}
