use crate::{backends::{Backend, ModelChoice}, i18n::tr};
use eframe::egui;
use serde_json::Value;
use std::{path::Path, sync::mpsc::{self, Receiver}};

pub fn profile(choice: &ModelChoice) -> &str {
    if choice.load_key.is_empty() { "launch-heretic-chat-8k" } else { &choice.model_id }
}
pub fn ensure_runtime_profile(root: &Path, choice: &ModelChoice) -> Result<(), String> {
    if choice.load_key.is_empty() { return Ok(()); }
    let terminal = root.join("runtime/terminal/current");
    let mut command = std::process::Command::new(terminal.join("python/python.exe"));
    crate::service::strata_env(&mut command, root);
    let output = command.args(["-I", "-B", "-c", include_str!("strata_profile.py")])
        .arg(&terminal).arg(profile(choice)).arg(&choice.load_key)
        .output().map_err(|e| e.to_string())?;
    if output.status.success() { Ok(()) } else {
        Err(format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
    }
}
fn folder(root: &Path) -> std::path::PathBuf { root.join("runtime/native-gui/strata-models") }
fn read(path: &Path) -> Result<Value, String> {
    serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
// Strata resolves installed components at runtime, including their signature and
// hashes. Keep these references intact so engine updates do not break profiles.
fn engine_reference_or_file(value: &str) -> bool {
    if let Some(reference) = value.strip_prefix("component:") {
        let mut parts = reference.split('/');
        let name = parts.next().unwrap_or_default();
        let valid_part = |s: &str| !s.is_empty() && s.len() <= 63
            && s.as_bytes()[0].is_ascii_alphanumeric()
            && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c));
        return valid_part(name) && parts.next().is_none_or(valid_part) && parts.next().is_none();
    }
    Path::new(value).is_file()
}
fn choice(path: &Path, config: &Value) -> Result<ModelChoice, String> {
    let id = config["model_name"].as_str().filter(|s| !s.is_empty()).ok_or("Нет model_name")?;
    let args = config["args"].as_array().ok_or("Нет args")?;
    let context = args.iter().position(|a| a == "--max-context" || a == "--context")
        .and_then(|i| args.get(i+1)).and_then(Value::as_str).and_then(|s| s.parse().ok()).ok_or("Нет размера контекста")?;
    if config["port"].as_u64() != Some(8081) { return Err(tr("Профиль должен использовать порт 8081").into()); }
    if !config["tokenizer"].as_str().is_some_and(|p| Path::new(p).exists()) { return Err(tr("Не найден токенизатор профиля").into()); }
    if !config["exe"].as_str().is_some_and(engine_reference_or_file) { return Err(tr("Не найден движок профиля").into()); }
    Ok(ModelChoice { key: format!("strata:{}", path.display()), label: config["display_name"].as_str().unwrap_or(id).into(),
        backend: Backend::Strata, model_id: id.into(), load_key: path.to_string_lossy().into(), context,
        vision: feature_flags(config).1, mtp: feature_flags(config).0, max_context: 0 })
}
fn feature_flags(config: &Value) -> (bool, bool) {
    let mtp = config["mtp"] != false && config["qwen4_mtp_mode"] != "off"
        && (config["qwen4_mtp"].as_str().is_some_and(|p| Path::new(p).exists())
            || config["mtp"] == true || config["drafting"] == "mtp");
    let vision = config["ui_vision_enabled"] != false
        && config["vision"]["mmproj"].as_str().is_some_and(|p| Path::new(p).is_file());
    (mtp, vision)
}
pub fn catalog(root: &Path) -> Vec<ModelChoice> {
    profiles(root, false)
}
fn profiles(root: &Path, hidden: bool) -> Vec<ModelChoice> {
    let mut items = Vec::new();
    if let Ok(entries) = std::fs::read_dir(folder(root)) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|s| s == "json") {
                if let Ok(v) = read(&path) {
                    if (v["locai_hidden"] == true) == hidden {
                        if let Ok(c) = choice(&path, &v) { items.push(c); }
                    }
                }
            }
        }
    }
    items.sort_by(|a,b| a.label.cmp(&b.label));
    items
}
fn set_hidden(model: &ModelChoice, hidden: bool) -> Result<(), String> {
    let path=Path::new(&model.load_key);
    let mut config=read(path)?;
    config["locai_hidden"]=hidden.into();
    save(path,&config)
}
pub fn set_context(root: &Path, model: &ModelChoice, context: u64) -> Result<(), String> {
    if model.key == "strata-heretic" { return crate::backends::set_strata_context(root, context); }
    let path = Path::new(&model.load_key);
    let mut config = read(path)?;
    for key in ["args", "args_written", "args_derived"] {
        if let Some(args) = config[key].as_array_mut() {
            for i in 0..args.len().saturating_sub(1) {
                if args[i] == "--max-context" || args[i] == "--context" { args[i+1] = context.to_string().into(); }
            }
        }
    }
    save(path, &config)
}
pub fn set_features(root: &Path, model: &ModelChoice, mtp: bool, vision: bool) -> Result<ModelChoice, String> {
    if model.key == "strata-heretic" { return crate::backends::set_strata_features(root, mtp, vision); }
    let path = Path::new(&model.load_key);
    let mut config = read(path)?;
    if mtp && !config["qwen4_mtp"].as_str().is_some_and(|p| {
        ["dense.bin", "dense.txt", "experts.bin", "experts.txt"].iter()
            .all(|name| Path::new(p).join(name).metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
    }) { return Err(tr("Сначала подготовьте MTP через «Настроить MTP и Vision…».").into()); }
    if vision && !config["vision"]["mmproj"].as_str().is_some_and(|p| Path::new(p).is_file()) {
        return Err(tr("Сначала подготовьте проектор через «Настроить MTP и Vision…».").into());
    }
    config["mtp"] = mtp.into();
    config["qwen4_mtp_mode"] = (if mtp { "on" } else { "off" }).into();
    config["ui_vision_enabled"] = vision.into();
    // Keep the prepared paths and projector descriptor so switching back on
    // neither downloads nor prepares the same files again.
    if !vision {
        for key in ["args", "args_written", "args_derived"] {
            if let Some(args) = config[key].as_array_mut() { args.retain(|v| v != "--vision"); }
        }
    }
    let selected = choice(path, &config)?;
    save(path, &config)?;
    Ok(selected)
}
fn save(path: &Path, value: &Value) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(tmp, path).map_err(|e| e.to_string())
}
fn import(root: &Path, source: &Path) -> Result<String, String> {
    import_prepared(root, source, None)
}
fn import_prepared(root: &Path, source: &Path, target: Option<&Path>) -> Result<String, String> {
    let mut config = read(source)?;
    let original = choice(source, &config)?;
    let dir = folder(root);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Every import gets an independent config. Never overwrite a running profile.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    config["display_name"] = original.label.into();
    if let Some(target) = target {
        config["model_name"] = read(target)?["model_name"].clone();
        save(target, &config)?;
        Ok(format!("strata:{}", target.display()))
    } else {
        config["model_name"] = format!("locai-strata-{stamp}").into();
        let path = dir.join(format!("model-{stamp}.json"));
        save(&path, &config)?;
        Ok(format!("strata:{}", path.display()))
    }
}

enum Event { Detected(Result<Value,String>), Line(String), Done(Result<String, String>) }
pub struct Manager {
    pub open: bool,
    feature_open: bool,
    pub selected_key: Option<String>,
    source: String, label: String, family: String, build: String, data: String,
    mtp: bool, vision: bool, target: Option<std::path::PathBuf>,
    context: u64, log: String, rx: Option<Receiver<Event>>, error: Option<String>,
}
impl Default for Manager {
    fn default() -> Self { Self { open: false, feature_open: false, selected_key: None, source: String::new(), label: String::new(),
        family: String::new(), build: String::new(), data: String::new(), context: 32768,
        mtp: false, vision: false, target: None, log: String::new(), rx: None, error: None } }
}
impl Manager {
    fn detect(&mut self, root: &Path, ctx: &egui::Context, path: std::path::PathBuf) {
        self.target = None;
        self.source = path.display().to_string();
        self.label.clear();
        self.family.clear();
        self.build.clear();
        self.data.clear();
        self.error = None;
        self.log.clear();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let root = root.to_owned();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let terminal = root.join("runtime/terminal/current");
            let mut cmd = std::process::Command::new(terminal.join("python/python.exe"));
            crate::service::strata_env(&mut cmd, &root);
            let result = cmd.args(["-I","-B","-c",include_str!("strata_detect.py")])
                .arg(terminal).arg(path).output().map_err(|e| e.to_string()).and_then(|out| {
                    if out.status.success() {
                        serde_json::from_slice(&out.stdout).map_err(|e|e.to_string())
                    } else {
                        Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("GGUF").to_owned())
                    }
                });
            let _ = tx.send(Event::Detected(result));
            ctx.request_repaint();
        });
    }
    pub fn configure(&mut self, model: &ModelChoice) -> Result<(), String> {
        let path = Path::new(&model.load_key);
        let config = read(path)?;
        self.source = config["custom_source"].as_str().unwrap_or_default().into();
        self.label = model.label.clone();
        self.family = config["base_family"].as_str().unwrap_or_default().into();
        self.build = config["base_model"].as_str().unwrap_or_default().into();
        self.data = config["locai_prepare_data"].as_str().map(str::to_string).unwrap_or_else(|| {
            config["args"].as_array().and_then(|args| args.iter().position(|v| v == "--pack")
                .and_then(|i| args.get(i+1)).and_then(Value::as_str))
                .and_then(|p| Path::new(p).parent()?.parent()).map(|p| p.display().to_string()).unwrap_or_default()
        });
        self.context = model.context;
        (self.mtp, self.vision) = feature_flags(&config);
        self.target = Some(path.to_path_buf()); self.error = None; self.log.clear(); self.open = true; self.feature_open = true;
        Ok(())
    }
    pub fn preparing(&self) -> bool { self.rx.is_some() }
    pub fn show(&mut self, ctx: &egui::Context, root: &Path, blocked: bool) -> bool {
        let mut changed = false;
        let mut done = false;
        if let Some(rx) = &self.rx {
            while let Ok(event) = rx.try_recv() {
                match event {
                    Event::Detected(result) => {
                        done = true;
                        match result {
                            Ok(v) => {
                                self.source = v["source"].as_str().unwrap_or_default().into();
                                self.label = v["label"].as_str().unwrap_or_default().into();
                                self.family = v["family"].as_str().unwrap_or_default().into();
                                self.build = v["build"].as_str().unwrap_or_default().into();
                                self.data = root.join("Strata-data/prepared").join(&self.label).display().to_string();
                                if self.family.is_empty() {
                                    self.error = Some(tr("Strata не распознала сборку. Укажите семейство и сборку вручную.").into());
                                }
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                    Event::Line(line) => {
                        self.log.push_str(&line); self.log.push('\n');
                        use std::io::Write;
                        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(root.join("runtime/native-gui/strata-preparation.log")) { let _ = writeln!(file, "{line}"); }
                        if self.log.len() > 64000 { let at = self.log.char_indices().find(|(i,_)| *i >= 32000).unwrap().0; self.log.drain(..at); }
                    }
                    Event::Done(result) => { done = true; match result { Ok(key) => { self.selected_key = Some(key); changed = true; }, Err(e) => self.error = Some(e) } }
                }
            }
        }
        if done { self.rx = None; }
        if !self.feature_open && !self.preparing() && self.target.take().is_some() {
            self.source.clear(); self.label.clear(); self.data.clear(); self.family.clear(); self.build.clear();
            self.mtp=false; self.vision=false;
        }
        if self.feature_open {
            let mut open = true;
            egui::Window::new(tr("MTP и Vision")).id(egui::Id::new("strata-feature-settings"))
                .open(&mut open).default_width(520.0).vscroll(true).show(ctx, |ui| {
                    ui.heading(&self.label);
                    ui.label(tr("Настройки выбранного профиля Strata"));
                    ui.separator();
                    ui.add_enabled_ui(!self.preparing(), |ui| {
                        ui.checkbox(&mut self.mtp, tr("MTP · ускорение генерации"));
                        ui.checkbox(&mut self.vision, tr("Vision · анализ изображений"));
                    });
                    ui.label(tr("При включении Strata подготовит MTP и проектор Vision. Если функция недоступна, причина появится в журнале."));
                    if blocked { ui.label(tr("Для подготовки выгрузите модель и дождитесь завершения задачи.")); }
                    if ui.add_enabled(!blocked && !self.preparing(), egui::Button::new(tr("Подготовить и сохранить настройки"))).clicked() {
                        self.start(root, ctx);
                    }
                    if self.preparing() { ui.spinner(); ui.label(tr("Подготовка модели…")); }
                    if changed { ui.label(tr("Настройки сохранены. Загрузите модель, чтобы применить их.")); }
                    if let Some(e) = &self.error { ui.colored_label(ui.visuals().error_fg_color,e); }
                    egui::ScrollArea::vertical().id_salt("feature-preparation-log").max_height(220.0)
                        .stick_to_bottom(true).show(ui, |ui| { ui.monospace(&self.log); });
                });
            self.feature_open = open;
            return changed;
        }
        if !self.open { return changed; }
        let mut open = self.open;
        egui::Window::new(tr("Модели Strata")).open(&mut open).default_width(580.0).vscroll(true).show(ctx, |ui| {
            ui.label(tr("Выберите любую часть GGUF. Остальные части должны лежать рядом."));
            ui.add_enabled_ui(self.rx.is_none(), |ui| {
                ui.horizontal(|ui| {
                    ui.add_sized([ui.available_width()*0.55,24.0],egui::Label::new(if self.source.is_empty() { "GGUF" } else { &self.source }).truncate()).on_hover_text(&self.source);
                    if ui.button(tr("Выбрать GGUF…")).clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("GGUF", &["gguf"]).pick_file() { self.detect(root, ctx, p); }
                    }
                });
                ui.horizontal(|ui| { ui.label(tr("Название модели")); ui.text_edit_singleline(&mut self.label); });
                if !self.family.is_empty() { ui.weak(format!("{} · {}", self.family, self.build)); }
                ui.label(tr("Семейство и сборка должны поддерживаться установленным движком Strata."));
                ui.horizontal(|ui| { ui.label(tr("Контекст, токенов")); ui.add(egui::DragValue::new(&mut self.context).range(1024..=1048576)); });
                ui.checkbox(&mut self.mtp, tr("MTP · ускорение генерации"));
                ui.checkbox(&mut self.vision, tr("Vision · анализ изображений"));
                ui.label(tr("При включении Strata подготовит MTP и проектор Vision. Если функция недоступна, причина появится в журнале."));
                egui::CollapsingHeader::new(tr("Семейство, сборка и папка данных")).default_open(self.family.is_empty() && !self.source.is_empty()).show(ui, |ui| {
                for (label, value) in [("Семейство Strata", &mut self.family), ("Сборка Strata", &mut self.build)] {
                    ui.horizontal(|ui| { ui.label(tr(label)); ui.text_edit_singleline(value); });
                }
                ui.label(tr("Папка подготовленных данных"));
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.data);
                    if ui.button(tr("Выбрать папку…")).clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() { self.data = p.display().to_string(); }
                    }
                });
                });
                ui.label(tr("Подготовка может скачивать вспомогательные файлы и занимать дополнительное место. Исходные GGUF сохраняются."));
                if blocked { ui.label(tr("Для подготовки выгрузите модель и дождитесь завершения задачи.")); }
                if ui.add_enabled(!blocked && !self.preparing() && !self.build.is_empty() && !self.family.is_empty(), egui::Button::new(tr("Подготовить и добавить"))).clicked() { self.start(root, ctx); }
                if ui.add_enabled(!blocked, egui::Button::new(tr("Добавить готовый профиль JSON…"))).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                        match import(root, &p) { Ok(key) => { self.selected_key = Some(key); changed = true; self.error = None; }, Err(e) => self.error = Some(e) }
                    }
                }
            });
            if self.rx.is_some() { ui.spinner(); ui.label(tr("Подготовка модели…")); }
            if changed { ui.label(tr("Модель добавлена. Выберите её в списке и нажмите «Загрузить модель».")); }
            if let Some(e) = &self.error { ui.colored_label(ui.visuals().error_fg_color, e); }
            egui::ScrollArea::vertical().max_height(220.0).stick_to_bottom(true).show(ui, |ui| { ui.monospace(&self.log); });
            ui.separator();
            ui.strong(tr("Сохранённые профили"));
            for model in catalog(root) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(&model.label).on_hover_text(&model.load_key);
                    ui.weak(format!("{}K{}{}",model.context/1024,if model.mtp{" · MTP"}else{""},if model.vision{" · Vision"}else{""}));
                    if ui.add_enabled(!blocked && !self.preparing(),egui::Button::new(tr("Выбрать профиль"))).clicked() {
                        self.selected_key=Some(model.key.clone()); changed=true;
                    }
                    if ui.add_enabled(!blocked && !self.preparing(), egui::Button::new(tr("Скрыть профиль"))).on_hover_text(tr("Файлы модели останутся на диске")).clicked() {
                        match set_hidden(&model,true) {Ok(())=>changed=true, Err(e)=>self.error=Some(e)}
                    }
                    if ui.add_enabled(self.rx.is_none(), egui::Button::new(tr("Настроить MTP и Vision…"))).clicked() {
                        if let Err(e) = self.configure(&model) { self.error = Some(e); }
                    }
                });
            }
            ui.collapsing(tr("Скрытые профили"),|ui|{
                for model in profiles(root,true) {
                    ui.horizontal_wrapped(|ui|{
                        ui.label(format!("{} · {}K{}{}",model.label,model.context/1024,if model.mtp{" · MTP"}else{""},if model.vision{" · Vision"}else{""}));
                        if ui.add_enabled(!blocked && !self.preparing(),egui::Button::new(tr("Восстановить"))).clicked() {
                            match set_hidden(&model,false) {Ok(())=>changed=true, Err(e)=>self.error=Some(e)}
                        }
                    });
                }
            });
        });
        self.open = open;
        changed
    }
    fn start(&mut self, root: &Path, ctx: &egui::Context) {
        if !Path::new(&self.source).is_file() || self.label.trim().is_empty() || self.data.trim().is_empty() || self.family.trim().is_empty() || self.build.trim().is_empty() {
            self.error = Some(tr("Укажите файл GGUF, название, семейство, сборку и папку данных.").into()); return;
        }
        if self.target.is_none() {
            for model in catalog(root) {
                if model.context != self.context || model.mtp != self.mtp || model.vision != self.vision { continue; }
                if let Ok(v) = read(Path::new(&model.load_key)) {
                    if v["custom_source"] == self.source && v["base_family"] == self.family && v["base_model"] == self.build {
                        self.error = Some(format!("{} · {}",tr("Такой профиль уже существует"),model.label));
                        return;
                    }
                }
            }
        }
        let root = root.to_path_buf(); let ctx = ctx.clone();
        let args = vec![self.source.clone(), self.label.trim().into(), self.family.trim().into(), self.build.trim().into(), self.data.clone(), self.context.to_string(), if self.mtp { "on" } else { "off" }.into(), if self.vision { "yes" } else { "no" }.into()];
        let target = self.target.clone();
        let (tx, rx) = mpsc::channel(); self.rx = Some(rx); self.error = None; self.log.clear();
        let _ = std::fs::write(root.join("runtime/native-gui/strata-preparation.log"), "");
        std::thread::spawn(move || {
            use std::{io::{BufRead, BufReader}, process::{Command, Stdio}};
            let result = (|| -> Result<String, String> {
                let terminal = root.join("runtime/terminal/current");
                let mut c = Command::new(terminal.join("python/python.exe"));
                crate::service::strata_env(&mut c, &root);
                let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
                let install = root.join("runtime/native-gui/strata-setup").join(stamp.to_string());
                std::fs::create_dir_all(&install).map_err(|e| e.to_string())?;
                c.env("STRATA_CONTROL_INSTALL", "1").env("STRATA_INSTALL_DIR", &install);
                c.args(["-u", "-I", "-B", "-c", include_str!("strata_prepare.py")]).arg(&terminal).args(&args);
                let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
                let err = child.stderr.take().unwrap(); let etx = tx.clone(); let ectx = ctx.clone();
                let reader = std::thread::spawn(move || { for line in BufReader::new(err).lines().map_while(Result::ok) { let _ = etx.send(Event::Line(line)); ectx.request_repaint(); } });
                let mut config = None;
                for line in BufReader::new(child.stdout.take().unwrap()).lines() {
                    let line = line.map_err(|e| e.to_string())?;
                    if let Some(path) = line.strip_prefix("LOCAI_CONFIG:") { config = Some(path.to_string()); }
                    let _ = tx.send(Event::Line(line)); ctx.request_repaint();
                }
                let status = child.wait().map_err(|e| e.to_string())?; let _ = reader.join();
                if !status.success() { return Err(tr("Подготовка не завершена. Подробности в журнале.").into()); }
                import_prepared(&root, Path::new(&config.ok_or(tr("Strata не вернула профиль модели"))? ), target.as_deref())
            })();
            let _ = tx.send(Event::Done(result)); ctx.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconfigure_features_preserves_profile_identity_and_source() {
        let root = std::env::temp_dir().join(format!("locai-features-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let projector = root.join("mmproj.gguf"); std::fs::write(&projector, b"test").unwrap();
        let rt = root.join("mtp-rt"); std::fs::create_dir_all(&rt).unwrap();
        for name in ["dense.bin","dense.txt","experts.bin","experts.txt"] { std::fs::write(rt.join(name),b"test").unwrap(); }
        let source = root.join("prepared.json");
        let mut config = serde_json::json!({"model_name":"prepared", "port":8081, "exe":"component:strata-q4-lite",
            "tokenizer":root, "args":["--pack", root.join("packs/build"), "--max-context", "32768"],
            "custom_source":root.join("model.gguf"), "base_family":"qwen4-35b-a3b", "base_model":"UD-IQ4_XS",
            "qwen4_mtp":rt, "qwen4_mtp_mode":"on", "vision":{"mmproj":projector}});
        assert_eq!(feature_flags(&config), (true,true));
        save(&source,&config).unwrap(); import(&root,&source).unwrap();
        let model = catalog(&root).remove(0);
        assert!(model.mtp && model.vision);
        assert_eq!(profile(&model),model.model_id);
        assert!(!profile(&model).contains(".json"));
        let off = set_features(&root,&model,false,false).unwrap();
        assert!(!off.mtp && !off.vision);
        let on = set_features(&root,&off,true,true).unwrap();
        assert!(on.mtp && on.vision); assert_eq!(on.key,model.key);
        assert!(read(Path::new(&model.load_key)).unwrap()["vision"]["mmproj"].as_str().is_some());
        let mut manager = Manager::default(); manager.configure(&model).unwrap();
        assert!(manager.mtp && manager.vision); assert!(manager.feature_open);
        assert_eq!(manager.data,root.display().to_string());
        let ctx = crate::theme::test_context();
        let output = ctx.run(egui::RawInput::default(), |ctx| { assert!(!manager.show(ctx,&root,true)); });
        assert!(!output.shapes.is_empty());
        config["mtp"] = false.into(); config["qwen4_mtp_mode"] = "off".into(); config["ui_vision_enabled"] = false.into();
        save(&source,&config).unwrap(); import_prepared(&root,&source,Some(Path::new(&model.load_key))).unwrap();
        let updated = catalog(&root); assert_eq!(updated.len(),1); assert_eq!(updated[0].key,model.key);
        assert_eq!(updated[0].model_id,model.model_id); assert!(!updated[0].mtp && !updated[0].vision);
        set_hidden(&model,true).unwrap();
        assert!(catalog(&root).is_empty());
        assert_eq!(profiles(&root,true)[0].key,model.key);
        set_hidden(&model,false).unwrap();
        assert_eq!(catalog(&root)[0].model_id,model.model_id);
        assert_eq!(read(&source).unwrap(),config);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn unknown_models_never_inherit_the_previous_profile() {
        let mut manager=Manager::default();
        assert!(manager.family.is_empty() && manager.build.is_empty());
        manager.target=Some("old.json".into());
        manager.family="old".into();
        manager.source="old.gguf".into();
        manager.show(&crate::theme::test_context(),Path::new("."),false);
        assert!(manager.target.is_none() && manager.family.is_empty() && manager.source.is_empty());
    }
    #[test]
    fn component_engine_reference_is_valid_without_being_a_file() {
        assert!(engine_reference_or_file("component:strata-q4-lite"));
        assert!(engine_reference_or_file("component:strata-q4-lite/strata-q4-lite"));
        for invalid in ["component:", "component:/strata", "component:strata/", "component:strata/../bad", "component:strata/a/b", "missing-engine.exe"] {
            assert!(!engine_reference_or_file(invalid), "{invalid}");
        }
        let root = std::env::temp_dir();
        let config = serde_json::json!({"model_name":"test", "port":8081, "tokenizer":root,
            "exe":"component:strata-q4-lite", "args":["--max-context", "32768"]});
        let selected = choice(&root.join("profile.json"), &config).unwrap();
        assert_eq!(selected.context, 32768);
    }
    #[test]
    fn settings_window_renders_in_both_languages() {
        let root = std::env::temp_dir().join("locai-strata-window-test");
        let ctx = crate::theme::test_context();
        let mut manager = Manager::default(); manager.open = true;
        for language in [crate::i18n::Language::Russian, crate::i18n::Language::English] {
            language.activate();
            let output = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0,900.0))), ..Default::default() }, |ctx| { assert!(!manager.show(ctx, &root, true)); });
            assert!(!output.shapes.is_empty());
        }
        crate::i18n::Language::Russian.activate();
    }
    #[test]
    fn imported_profile_context_is_independent() {
        let root = std::env::temp_dir().join(format!("locai-strata-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("source.json");
        let config = serde_json::json!({"model_name":"other-moe", "display_name":"Other", "port":8081,
            "exe":std::env::current_exe().unwrap(), "tokenizer":root, "args":["--max-context","32768"]});
        save(&path, &config).unwrap(); import(&root, &path).unwrap();
        let models = catalog(&root); assert_eq!(models.len(), 1); assert!(models[0].model_id.starts_with("locai-strata-"));
        set_context(&root, &models[0], 8192).unwrap();
        assert_eq!(catalog(&root)[0].context,8192); assert_eq!(read(&path).unwrap(),config);
        let mut wrong = config.clone(); wrong["port"] = 1234.into(); assert!(choice(&path,&wrong).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
