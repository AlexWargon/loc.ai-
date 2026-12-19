#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod agent;
mod update;
mod agent_changes;
mod code;
mod agent_tools;
mod agent_ui;
mod attachments;
mod backends;
mod downloads;
mod strata_models;
mod clipboard;
mod clock;
mod color_emoji;
mod context;
mod emoji;
mod find;
mod history_layout;
mod icons;
mod i18n;
mod image_viewer;
mod layout;
mod checkpoint;
#[cfg(test)]
mod evals;
mod memory;
mod model;
mod motion;
mod reply_state;
mod resources;
mod service;
mod storage;
mod subagent;
mod theme;
mod tui;
mod ui;
mod window_state;
use backends::ModelChoice;
use eframe::egui::{self, Color32, RichText};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use model::{Chat, GenerationStats, Message, Mode, Store};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use service::Event;
use std::os::windows::fs::OpenOptionsExt;
use std::{
    fs::{self, File, OpenOptions},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn message_box(text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = "loc.ai".encode_utf16().chain([0]).collect();
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            title.as_ptr(),
            0,
        );
    }
}
/// The Strata2 folder is the nearest one above the program that holds
/// strata-local.cmd, so the installed desktop\loc.ai.exe, a copy in the root
/// and a fresh build in desktop-src\target\release all find it.
fn strata_root(exe: &std::path::Path) -> Option<PathBuf> {
    exe.ancestors()
        .skip(1)
        .find(|dir| dir.join("strata-local.cmd").is_file())
        .map(std::path::Path::to_path_buf)
}
/// Set once at startup: this run is not the installed desktop\loc.ai.exe.
static TEST_BUILD: AtomicBool = AtomicBool::new(false);
fn is_test_build(root: &std::path::Path, exe: &std::path::Path) -> bool {
    exe.parent() != Some(root.join("desktop").as_path())
}
fn window_title(model: Option<&str>) -> String {
    let base = if TEST_BUILD.load(Ordering::Relaxed) {
        format!("loc.ai · {}", i18n::tr("тестовая сборка"))
    } else {
        "loc.ai".to_string()
    };
    match model {
        Some(label) => format!("{base} — {label}"),
        None => base,
    }
}
fn main() {
    if let Err(e) = run() {
        message_box(&e);
    }
}
/// The window and taskbar icon, built into the exe (assets/app-icon.svg
/// rendered at 256 px).
fn window_icon() -> egui::IconData {
    let image = image::load_from_memory(include_bytes!("../assets/app-icon-256.png"))
        .map(|image| image.to_rgba8())
        .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    let (width, height) = image.dimensions();
    egui::IconData { rgba: image.into_raw(), width, height }
}
/// Which interface to start in: an explicit `--tui` or `--gui` argument wins,
/// otherwise the mode the app last closed in (stored in chats.json).
fn startup_mode(args: &[String], stored: Mode) -> Mode {
    if args.iter().any(|a| a == "--tui") {
        Mode::Tui
    } else if args.iter().any(|a| a == "--gui") {
        Mode::Gui
    } else {
        stored
    }
}
fn run() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = strata_root(&exe).ok_or(
        "Не найдена папка Strata2 (с файлом strata-local.cmd) ни рядом с программой, ни выше. Запустите loc.ai.exe из папки Strata2 или её подпапки.",
    )?;
    let test_build = is_test_build(&root, &exe);
    TEST_BUILD.store(test_build, Ordering::Relaxed);
    // A build run from anywhere but desktop\ keeps its own chats and settings,
    // so it can run next to the installed loc.ai without touching its data.
    let data = root.join(if test_build { "runtime/native-gui-test" } else { "runtime/native-gui" });
    fs::create_dir_all(&data).map_err(|e| e.to_string())?;
    let open_lock = || {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(data.join("app.lock"))
    };
    // After an update the old window is still closing: wait for it.
    let restarted = std::env::args().any(|a| a == update::RESTARTED);
    let mut lock = open_lock();
    for _ in 0..if restarted { 100 } else { 0 } {
        if lock.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        lock = open_lock();
    }
    let lock = lock.map_err(|_| "loc.ai уже открыт. Переключитесь на существующее окно.".to_string())?;
    let store = Store::load(&data.join("chats.json"))?;
    // Text mode: `loc.ai --tui` (or LOCAI_TUI=1) runs the terminal
    // interface instead of the window, on the same chats; it holds the same
    // lock, so the two never write the history at once. Without an explicit
    // flag the mode the app last closed in decides.
    let args: Vec<String> = std::env::args().collect();
    let text = match startup_mode(&args, store.last_mode) {
        Mode::Tui => true,
        Mode::Gui => !args.iter().any(|a| a == "--gui") && tui::wanted(),
    };
    if text {
        return tui::run(root, data.join("chats.json"), store, lock);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(window_title(None))
            .with_decorations(false)
            .with_inner_size([1180.0, 820.0])
            .with_min_inner_size([800.0, 560.0])
            .with_icon(window_icon()),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "loc.ai",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, root, data.join("chats.json"), store, lock)))),
    )
    .map_err(|e| e.to_string())
}

/// Segoe UI first, then fallbacks tried in order for characters it lacks.
/// Models (Qwen especially) sometimes mix Chinese into other languages; without
/// a CJK font those characters render as empty boxes. A missing file is skipped.
/// Downward shift of code glyphs, as a fraction of their size.
const MONO_DROP: f32 = 0.134;
/// Inline code size relative to the text around it.
pub const INLINE_CODE: f32 = 0.86;
fn font_definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = fs::read("C:/Windows/Fonts/segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe".into(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".into());
    }
    // Code: Cascadia Mono (or Consolas), which have Cyrillic and sit on the
    // same baseline as Segoe; egui's own Hack looks off next to Russian text.
    for (name, path) in [("cascadia", "C:/Windows/Fonts/CascadiaMono.ttf"), ("consolas", "C:/Windows/Fonts/consola.ttf")] {
        if let Ok(bytes) = fs::read(path) {
            // Inline code is smaller than the text and centred on its line,
            // which leaves it sitting high: shift its glyphs onto the text's
            // baseline (measured by inline_code_sits_on_the_text_baseline).
            let tweak = egui::FontTweak { y_offset_factor: MONO_DROP, ..Default::default() };
            fonts.font_data.insert(name.into(), egui::FontData::from_owned(bytes).tweak(tweak).into());
            fonts.families.entry(egui::FontFamily::Monospace).or_default().insert(0, name.into());
            break;
        }
    }
    for (name, path) in [
        ("symbols", "C:/Windows/Fonts/seguisym.ttf"),
        ("emoji", "C:/Windows/Fonts/seguiemj.ttf"),
        // Microsoft YaHei: Chinese, plus Japanese kana.
        ("cjk", "C:/Windows/Fonts/msyh.ttc"),
        // Malgun Gothic: Korean Hangul.
        ("korean", "C:/Windows/Fonts/malgun.ttf"),
    ] {
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert(name.into(), egui::FontData::from_owned(bytes).into());
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push(name.into());
            }
        }
    }
    // Bahnschrift (DIN-like, ships with Windows) for numbers and gauge labels;
    // the proportional chain is the fallback for glyphs it lacks.
    let mut figures = Vec::new();
    if let Ok(bytes) = fs::read("C:/Windows/Fonts/bahnschrift.ttf") {
        fonts
            .font_data
            .insert("bahnschrift".into(), egui::FontData::from_owned(bytes).into());
        figures.push("bahnschrift".to_string());
    }
    figures.extend(fonts.families[&egui::FontFamily::Proportional].iter().cloned());
    fonts
        .families
        .insert(egui::FontFamily::Name(theme::FIGURES.into()), figures);
    fonts
}

struct App {
    native_window: isize,
    input_hook: Option<clipboard::InputHook>,
    root: PathBuf,
    data_file: PathBuf,
    store: Store,
    _lock: File,
    /// A fresh build newer than this exe, offered as an update.
    new_build: Option<std::time::SystemTime>,
    update_checked: f64,
    /// Closing for an update: the model stays loaded for the new version.
    /// Closing to hand over to another loc.ai process (an update, text
    /// mode): the model stays loaded.
    updating: bool,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
    close_cleanup: Arc<AtomicBool>,
    ready: bool,
    connecting: bool,
    unloading: bool,
    busy: bool,
    reply_state: reply_state::ReplyState,
    status: String,
    error: Option<String>,
    context: u64,
    used: u64,
    cache: CommonMarkCache,
    settings_open: bool,
    dirty: bool,
    last_save: Instant,
    downloads: downloads::Manager,
    strata_models: strata_models::Manager,
    autosave: Option<std::thread::JoinHandle<Result<(), String>>>,
    focus_input: bool,
    search: String,
    panel_drag: Option<layout::PanelKind>,
    layout_epoch: u64,
    models: Vec<ModelChoice>,
    active_model: Option<ModelChoice>,
    stats: GenerationStats,
    stats_final: bool,
    request_id: u64,
    /// Chat of the latest reply, for lessons that arrive after it ends.
    reply_chat: u64,
    request_started: Option<Instant>,
    scroll_follow_request: Option<u64>,
    find: find::Find,
    attachments_loading: usize,
    attachment_textures: std::collections::HashMap<u64, Option<egui::TextureHandle>>,
    image_viewer: image_viewer::ImageViewer,
    resources: resources::Resources,
    last_activity: Instant,
    editing: Option<(usize, String)>,
    /// The sub-agent chat shown in place of the conversation: chat id,
    /// answer index and sub-agent index.
    subagent_view: Option<(u64, usize, usize)>,
    rename_chat: Option<(u64, String)>,
    delete_chat: Option<u64>,
    agent_pending: Option<agent::Pending>,
    /// When the current model load began, for the elapsed-time readout.
    connect_started: Option<Instant>,
}
impl App {
    fn new(cc: &eframe::CreationContext<'_>, root: PathBuf, data_file: PathBuf, mut store: Store, lock: File) -> Self {
        store.settings.language.activate();
        let mut recovered = false;
        for chat in store.chats.iter_mut().chain(&mut store.trash) {
            for message in &mut chat.messages {
                recovered |= agent_tools::recover_interrupted(&mut message.agent_actions);
                for version in &mut message.versions {
                    recovered |= agent_tools::recover_interrupted(&mut version.agent_actions);
                }
            }
        }
        let native_window = cc
            .window_handle()
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
            .unwrap_or(0);
        store.window.restore(native_window);
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx
            .set_zoom_factor(store.settings.ui_scale.clamp(0.65, 1.5));
        store.settings.theme.apply(&cc.egui_ctx);
        cc.egui_ctx.set_fonts(font_definitions());
        cc.egui_ctx.style_mut(|s| {
            s.spacing.item_spacing = egui::vec2(8.0, 8.0);
            s.spacing.button_padding = egui::vec2(10.0, 7.0);
            s.spacing.interact_size = egui::vec2(34.0, 32.0);
            s.spacing.text_edit_width = 220.0;
            s.spacing.combo_height = 320.0;
            s.text_styles.insert(
                egui::TextStyle::Body,
                egui::FontId::proportional(store.settings.font_size),
            );
            s.text_styles
                .insert(egui::TextStyle::Button, egui::FontId::proportional(theme::size::EMPHASIS));
            s.text_styles
                .insert(egui::TextStyle::Small, egui::FontId::proportional(theme::size::SMALL));
        });
        if store.chats.is_empty() {
            let c = Chat::new();
            store.active = c.id;
            store.chats.push(c);
        }
        if !store.chats.iter().any(|c| c.id == store.active) {
            store.active = store.chats[0].id;
        }
        let (tx, rx) = mpsc::channel();
        let previous_stats = store
            .chats
            .iter()
            .find(|c| c.id == store.active)
            .and_then(|c| c.messages.last())
            .and_then(|m| m.stats.clone())
            .unwrap_or_default();
        let previous_used = store
            .chats
            .iter()
            .find(|c| c.id == store.active)
            .map(|c| c.last_tokens)
            .unwrap_or(0);
        let models = backends::startup_catalog(&root);
        resources::start(tx.clone(), cc.egui_ctx.clone());
        // A model left loaded by an earlier session (or another build) is
        // picked up as it is; nothing is loaded or restarted here.
        if let Some(mut choice) = models
            .iter()
            .find(|m| m.key == store.settings.selected_model)
            .cloned()
        {
            if let Some(&n) = store.settings.context_sizes.get(&choice.key) {
                if choice.backend == backends::Backend::LmStudio {
                    choice.context = n;
                }
            }
            backends::adopt_running(choice, tx.clone(), cc.egui_ctx.clone());
        }
        Self {
            native_window,
            input_hook: Some(clipboard::InputHook::install(
                native_window,
                cc.egui_ctx.clone(),
            )),
            data_file,
            root,
            store,
            _lock: lock,
            new_build: None,
            update_checked: f64::NEG_INFINITY,
            updating: false,
            tx,
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            close_cleanup: Arc::new(AtomicBool::new(false)),
            ready: false,
            connecting: false,
            unloading: false,
            busy: false,
            reply_state: reply_state::ReplyState::Idle,
            status: "Модель не загружена".into(),
            error: None,
            context: 32768,
            used: previous_used,
            cache: CommonMarkCache::default(),
            settings_open: false,
            dirty: recovered,
            last_save: Instant::now(),
            downloads: Default::default(),
            strata_models: Default::default(),
            autosave: None,
            focus_input: true,
            search: String::new(),
            panel_drag: None,
            layout_epoch: 0,
            models,
            active_model: None,
            stats: previous_stats,
            stats_final: false,
            request_id: 0,
            reply_chat: 0,
            request_started: None,
            scroll_follow_request: None,
            find: find::Find::default(),
            attachments_loading: 0,
            attachment_textures: std::collections::HashMap::new(),
            image_viewer: image_viewer::ImageViewer::default(),
            resources: resources::Resources::default(),
            last_activity: Instant::now(),
            editing: None,
            subagent_view: None,
            rename_chat: None,
            delete_chat: None,
            agent_pending: None,
            connect_started: None,
        }
    }
    fn index(&self) -> usize {
        self.store
            .chats
            .iter()
            .position(|c| c.id == self.store.active)
            .unwrap_or(0)
    }
    fn finish_autosave(&mut self) {
        if let Some(worker) = self.autosave.take() {
            if !matches!(worker.join(), Ok(Ok(()))) {
                // Retry from current state; full save also handles legacy files.
                self.persist();
            }
        }
    }
    fn autosave(&mut self, ctx: &egui::Context) {
        if self.autosave.is_some() { return; }
        if !self.data_file.is_file() {
            self.persist();
            return;
        }
        let data = storage::Autosave::snapshot(&self.store, self.reply_chat);
        let path = self.data_file.clone();
        let ctx = ctx.clone();
        self.autosave = Some(std::thread::spawn(move || {
            let result = data.write(&path);
            if result.is_err() { ctx.request_repaint(); }
            result
        }));
        self.dirty = false;
        self.last_save = Instant::now();
    }
    fn persist(&mut self) {
        // A stale periodic write must never overwrite a newer save or deletion.
        if let Some(worker) = self.autosave.take() { let _ = worker.join(); }
        if let Err(e) = self.store.save(&self.data_file) {
            self.error = Some(format!("Не удалось сохранить историю: {e}"));
        } else {
            self.dirty = false;
            self.last_save = Instant::now();
        }
    }
    fn new_chat(&mut self) {
        if self.busy {
            return;
        }
        let mut c = Chat::new();
        // Inherit the agent project from the currently active chat so the
        // user does not have to pick the same project again for every chat.
        if let Some(active) = self.store.chats.iter().find(|ch| ch.id == self.store.active) {
            c.agent.project = active.agent.project.clone();
        }
        self.store.insert_chat(c);
        self.used = 0;
        self.stats = GenerationStats::default();
        self.reply_state = reply_state::ReplyState::Idle;
        self.status = if self.selected_model_ready() {
            "Готов к разговору"
        } else {
            "Модель не загружена"
        }
        .into();
        self.editing = None;
        self.focus_input = true;
        self.persist();
    }
    fn connect(&mut self, ctx: &egui::Context) {
        if self.strata_models.preparing() { return; }
        let Some(mut choice) = self
            .models
            .iter()
            .find(|m| m.key == self.store.settings.selected_model)
            .cloned()
        else {
            self.error =
                Some("Сначала обновите модели LM Studio, чтобы загрузить выбранную модель.".into());
            return;
        };
        if choice.backend == backends::Backend::LmStudio {
            if let Some(&n) = self.store.settings.context_sizes.get(&choice.key) {
                choice.context = n;
            }
        }
        self.reply_state = reply_state::ReplyState::Idle;
        self.error = None;
        self.connecting = true;
        self.ready = false;
        self.connect_started = Some(Instant::now());
        backends::connect(
            self.root.clone(),
            choice,
            self.active_model.take(),
            self.tx.clone(),
            ctx.clone(),
            self.close_cleanup.clone(),
        );
    }
    fn model_label(&self) -> String {
        self.models
            .iter()
            .find(|m| m.key == self.store.settings.selected_model)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| {
                self.store
                    .settings
                    .selected_model
                    .strip_prefix("lms:")
                    .map(|key| format!("LM Studio · {key}"))
                    .unwrap_or_else(|| "Qwen4 Heretic v2".into())
            })
    }
    fn selected_model_ready(&self) -> bool {
        self.ready
            && self
                .active_model
                .as_ref()
                .is_some_and(|model| model.key == self.store.settings.selected_model)
    }
    fn unload(&mut self, ctx: &egui::Context) {
        if self.busy || self.connecting || !self.ready {
            return;
        }
        let Some(choice) = self.active_model.clone() else {
            return;
        };
        self.reply_state = reply_state::ReplyState::Idle;
        self.error = None;
        self.connecting = true;
        self.unloading = true;
        self.status = "Выгрузка модели…".into();
        service::stop(self.root.clone(), choice, self.tx.clone(), ctx.clone());
    }
    fn select_model(&mut self, key: String) {
        if self.busy
            || self.connecting
            || key == self.store.settings.selected_model
            || !self.models.iter().any(|m| m.key == key)
        {
            return;
        }
        self.store.switch_settings(key);
        self.used = 0;
        self.stats = GenerationStats::default();
        self.reply_state = reply_state::ReplyState::Idle;
        self.error = None;
        self.status = if self.selected_model_ready() {
            "Готов к разговору"
        } else {
            "Модель выбрана. Нажмите «Загрузить модель»."
        }
        .into();
        self.persist();
    }
    /// Sends the draft, or queues it while a reply is still running.
    fn send(&mut self, ctx: &egui::Context) {
        let i = self.index();
        if self.connecting
            || !self.selected_model_ready()
            || (self.store.chats[i].draft.trim().is_empty()
                && self.store.chats[i].draft_attachments.is_empty())
            || self.attachments_loading > 0
        {
            return;
        }
        if !self.busy {
            let attachments = self.store.chats[i].draft_attachments.clone();
            if let Err(error) = self.check_reply(i, &attachments) {
                self.error = Some(error);
                return;
            }
        }
        let chat = &mut self.store.chats[i];
        let text = std::mem::take(&mut chat.draft).trim().to_string();
        let mut message = Message::new("user", text);
        message.attachments = std::mem::take(&mut chat.draft_attachments);
        chat.queued.push(message);
        if self.busy {
            self.persist();
            return;
        }
        // Anything still queued goes out first, together with the draft.
        let message = merge_queued(&std::mem::take(&mut chat.queued));
        self.submit(message, ctx);
    }
    /// Approves the plan in the last answer: the agent starts working.
    fn execute_plan(&mut self, ctx: &egui::Context) {
        let i = self.index();
        if self.busy || self.connecting || !self.selected_model_ready() {
            return;
        }
        if let Err(error) = self.check_reply(i, &[]) {
            self.error = Some(error);
            return;
        }
        let text = i18n::tr(agent_tools::PLAN_APPROVAL).to_string();
        self.submit(Message::new("user", text), ctx);
    }
    /// Problems that would make a reply in chat `i` fail before it starts.
    fn check_reply(&self, i: usize, attachments: &[crate::attachments::Attachment]) -> Result<(), String> {
        let chat = &self.store.chats[i];
        if chat.agent.enabled {
            agent_tools::project(&chat.agent.project)?;
        }
        let vision = self.active_model.as_ref().is_some_and(|m| m.vision);
        if !vision
            && (attachments.iter().any(|a| a.image_data.is_some())
                || chat.messages.iter().any(|m| m.attachments.iter().any(|a| a.image_data.is_some())))
        {
            return Err("Для отправки картинки нужна модель с поддержкой изображений. Выберите vision-модель в LM Studio. У текущего профиля Strata изображения выключены.".into());
        }
        Ok(())
    }
    /// Once the reply is over, the queued messages go out as one message.
    /// An error keeps them waiting until the user sends again.
    fn flush_queue(&mut self, ctx: &egui::Context) {
        let i = self.index();
        if self.busy
            || self.connecting
            || self.error.is_some()
            || !self.selected_model_ready()
            || self.store.chats[i].queued.is_empty()
        {
            return;
        }
        let message = merge_queued(&self.store.chats[i].queued);
        if let Err(error) = self.check_reply(i, &message.attachments) {
            self.error = Some(error);
            return;
        }
        self.store.chats[i].queued.clear();
        self.submit(message, ctx);
    }
    fn submit(&mut self, message: Message, ctx: &egui::Context) {
        let i = self.index();
        let choice = self
            .active_model
            .clone()
            .unwrap_or_else(ModelChoice::strata);
        let chat = &mut self.store.chats[i];
        if chat.messages.is_empty() {
            chat.title = if message.content.is_empty() {
                message
                    .attachments
                    .first()
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| "Файл".into())
            } else {
                message.content.chars().take(42).collect()
            };
        }
        chat.messages.push(message);
        chat.updated = model::now();
        let messages = chat.messages.clone();
        chat.messages.push(Message::new("assistant", String::new()));
        chat.messages.last_mut().unwrap().model_name = choice.label.clone();
        self.begin_reply(choice, messages, ctx);
    }
    fn begin_reply(&mut self, choice: ModelChoice, messages: Vec<Message>, ctx: &egui::Context) {
        self.start_reply_tracking();
        self.persist();
        let i = self.index();
        self.reply_chat = self.store.chats[i].id;
        let mut config = self.store.chats[i].agent.clone();
        config.phase = reply_phase(&config, &messages);
        if self.store.settings.learning != memory::Mode::Off {
            config.memory = self.data_file.parent().map(std::path::Path::to_path_buf);
            config.learn_auto = self.store.settings.learning == memory::Mode::Auto;
        }
        if let Some(m) = self.store.chats[i].messages.last_mut() {
            if m.role == "assistant" {
                m.plan = config.enabled && config.phase == agent_tools::Phase::Plan;
            }
        }
        if config.enabled {
            agent::generate(
                choice,
                self.request_id,
                messages,
                self.store.settings.clone(),
                config,
                self.cancel.clone(),
                self.tx.clone(),
                ctx.clone(),
            );
            return;
        }
        let chat = &self.store.chats[self.index()];
        let window = (chat.window_start, chat.token_scale);
        service::generate(
            choice,
            self.request_id,
            messages,
            self.store.settings.clone(),
            window,
            self.cancel.clone(),
            self.tx.clone(),
            ctx.clone(),
        );
    }
    fn start_reply_tracking(&mut self) {
        self.agent_pending = None;
        self.last_activity = Instant::now();
        self.cancel = Arc::new(AtomicBool::new(false));
        self.busy = true;
        self.reply_state = reply_state::ReplyState::Processing;
        self.error = None;
        self.status = self.reply_state.label().into();
        self.stats = GenerationStats::default();
        self.stats_final = false;
        self.request_id += 1;
        self.request_started = Some(Instant::now());
    }
    fn regenerate(&mut self, n: usize, ctx: &egui::Context) {
        if self.busy || self.connecting || !self.selected_model_ready() {
            return;
        }
        let i = self.index();
        if self.store.chats[i]
            .messages
            .get(n)
            .is_none_or(|m| m.role != "assistant")
        {
            return;
        }
        if n + 1 < self.store.chats[i].messages.len() {
            let fork = self.store.chats[i].fork_before(n + 1);
            self.store.insert_chat(fork);
        }
        let i = self.index();
        let choice = self
            .active_model
            .clone()
            .unwrap_or_else(ModelChoice::strata);
        self.store.chats[i].messages[n].regenerate(choice.label.clone());
        let messages = self.store.chats[i].messages[..n].to_vec();
        self.used = 0;
        self.begin_reply(choice, messages, ctx);
    }
    fn edit_and_send(&mut self, n: usize, text: String, ctx: &egui::Context) {
        if self.busy || self.connecting || !self.selected_model_ready() {
            return;
        }
        let i = self.index();
        if self.store.chats[i]
            .messages
            .get(n)
            .is_none_or(|m| m.role != "user")
        {
            return;
        }
        if text.trim().is_empty() && self.store.chats[i].messages[n].attachments.is_empty() {
            return;
        }
        let mut fork = self.store.chats[i].fork_before(n);
        fork.draft = text;
        fork.draft_attachments = self.store.chats[i].messages[n].attachments.clone();
        self.store.insert_chat(fork);
        self.editing = None;
        self.used = 0;
        self.send(ctx);
    }
    fn choose_version(&mut self, n: usize, version: usize) {
        if self.busy {
            return;
        }
        let i = self.index();
        if self.store.chats[i]
            .messages
            .get(n)
            .is_none_or(|m| version >= m.versions.len())
        {
            return;
        }
        if n + 1 < self.store.chats[i].messages.len() {
            let fork = self.store.chats[i].fork_before(n + 1);
            self.store.insert_chat(fork);
        }
        let i = self.index();
        let m = &mut self.store.chats[i].messages[n];
        m.select_version(version);
        self.stats = m.stats.clone().unwrap_or_default();
        self.used = 0;
        self.store.chats[i].last_tokens = 0;
        self.persist();
    }
    fn sync_chat(&mut self) {
        self.reply_state = reply_state::ReplyState::Idle;
        self.status = if self.selected_model_ready() {
            "Готов к разговору"
        } else {
            "Модель не загружена"
        }
        .into();
        self.editing = None;
        self.used = self.store.chats[self.index()].last_tokens;
        self.stats = self.store.chats[self.index()]
            .messages
            .last()
            .and_then(|m| m.stats.clone())
            .unwrap_or_default();
        self.focus_input = true;
    }
    fn idle_unload_due(&self) -> bool {
        let minutes = self.store.settings.idle_unload_minutes;
        minutes > 0
            && self.ready
            && !self.busy
            && !self.connecting
            && !self.resources.engine_busy
            && self.last_activity.elapsed() >= Duration::from_secs(minutes as u64 * 60)
    }
    fn request_stop(&mut self) {
        if self.busy {
            self.cancel.store(true, Ordering::Relaxed);
            self.reply_state = reply_state::ReplyState::Stopping;
            self.status = self.reply_state.label().into();
            if let Some(pending) = self.agent_pending.take() {
                let _ = pending.decision.send(false);
            }
        }
    }
    fn attach_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        if paths.is_empty() {
            return;
        }
        if paths.len() > attachments::MAX_FILES {
            self.error = Some("За один раз можно добавить до 8 файлов".into());
        }
        self.attachments_loading += 1;
        self.focus_input = true;
        attachments::start(
            self.root.clone(),
            self.store.active,
            paths,
            self.tx.clone(),
            ctx.clone(),
        );
    }
    fn attach_dialog(&mut self, ctx: &egui::Context) {
        if let Some(paths) = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Прикрепить к сообщению"))
            .add_filter(
                crate::i18n::tr("Документы и изображения"),
                &[
                    "txt", "md", "csv", "json", "pdf", "docx", "png", "jpg", "jpeg", "webp",
                ],
            )
            .add_filter(crate::i18n::tr("Все файлы"), &["*"])
            .add_filter(
                crate::i18n::tr("Изображения"),
                &["png", "jpg", "jpeg", "webp"],
            )
            .add_filter(
                crate::i18n::tr("Документы"),
                &["txt", "md", "csv", "json", "pdf", "docx"],
            )
            .pick_files()
        {
            self.attach_paths(paths, ctx);
        }
    }
    fn paste_image(&mut self, ctx: &egui::Context, explicit: bool) {
        match clipboard::image() {
            Ok(Some(image)) => {
                self.accept_clipboard_image(image, ctx);
            }
            Ok(None) => {
                if explicit {
                    self.error = Some(
                        "В буфере нет картинки. Скопируйте изображение или снимок экрана.".into(),
                    );
                }
            }
            Err(error) => self.error = Some(error),
        }
    }
    fn accept_clipboard_image(&mut self, image: arboard::ImageData<'static>, ctx: &egui::Context) {
        // An image may share the clipboard with a URL/text representation.
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Paste(_))));
        self.attachments_loading += 1;
        self.focus_input = true;
        attachments::start_clipboard(self.store.active, image, self.tx.clone(), ctx.clone());
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if self.autosave.as_ref().is_some_and(|worker| worker.is_finished()) {
            self.finish_autosave();
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::AgentPhase(id, state) => {
                    if self.busy && id == self.request_id && !self.cancel.load(Ordering::Relaxed) {
                        if state == reply_state::ReplyState::Processing {
                            self.stats.tokens_per_s = None;
                            self.stats.mean_tokens_per_s = None;
                        }
                        self.reply_state = state;
                        self.status = state.label().into();
                    }
                }
                Event::RetractDraft(id, suffix) => {
                    if self.busy && self.request_id == id {
                        let i = self.index();
                        if let Some(m) = self.store.chats[i].messages.last_mut().filter(|m| m.role == "assistant") {
                            m.retract_draft(&suffix);
                            self.dirty = true;
                        }
                    }
                }
                Event::AgentAction(id, action) => {
                    if self.busy && id == self.request_id {
                        let i = self.index();
                        if let Some(message) = self.store.chats[i].messages.last_mut() {
                            message.update_action(action);
                            self.dirty = true;
                        }
                    }
                }
                Event::Learned(id, learned) => {
                    if id == self.request_id {
                        let chat = self.store.chats.iter_mut().find(|c| c.id == self.reply_chat);
                        if let Some(m) = chat.and_then(|c| c.messages.last_mut()).filter(|m| m.role == "assistant") {
                            m.learned = learned;
                            self.dirty = true;
                        }
                    }
                }
                Event::SubAgent(id, event) => {
                    if self.busy && id == self.request_id {
                        let i = self.index();
                        if let Some(message) = self.store.chats[i].messages.last_mut() {
                            message.subagent_event(event);
                            self.dirty = true;
                        }
                    }
                }
                Event::Checkpoint(id, commit) => {
                    if self.busy && id == self.request_id {
                        let i = self.index();
                        if let Some(message) = self.store.chats[i].messages.last_mut() {
                            message.checkpoint = Some(commit);
                            self.dirty = true;
                        }
                    }
                }
                Event::AgentWireAppend(id, wire) => {
                    if self.busy && id == self.request_id {
                        let i = self.index();
                        if let Some(message) = self.store.chats[i].messages.last_mut() {
                            message.agent_wire.extend(wire);
                            self.dirty = true;
                        }
                    }
                }
                Event::AgentApproval(pending) => {
                    if self.busy
                        && pending.request == self.request_id
                        && !self.cancel.load(Ordering::Relaxed)
                    {
                        self.agent_pending = Some(pending);
                    } else {
                        let _ = pending.decision.send(false);
                    }
                }
                Event::Status(s) => self.status = s,
                Event::Ready(choice, n) => {
                    if let Some(entry) = self.models.iter_mut().find(|m| m.key == choice.key && m.backend != backends::Backend::Strata) {
                        entry.vision = choice.vision;
                    }
                    self.reply_state = reply_state::ReplyState::Idle;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Title(window_title(Some(&choice.label))));
                    self.active_model = Some(choice);
                    self.context = n;
                    self.ready = true;
                    self.last_activity = Instant::now();
                    self.connecting = false;
                    self.status = "Готов к разговору".into();
                    self.error = None;
                }
                Event::Chunk(t) => {
                    if !self.busy || t.is_empty() {
                        continue;
                    }
                    self.reply_state.received_text();
                    self.status = self.reply_state.label().into();
                    let i = self.index();
                    if let Some(m) = self.store.chats[i].messages.last_mut() {
                        m.append_text(&t);
                        self.dirty = true;
                    }
                }
                Event::Reasoning(t) => {
                    if !self.busy || t.is_empty() {
                        continue;
                    }
                    let i = self.index();
                    if let Some(m) = self.store.chats[i].messages.last_mut() {
                        m.append_thinking(&t);
                        self.dirty = true;
                    }
                }
                Event::Usage(n) => {
                    self.used = n;
                    let i = self.index();
                    self.store.chats[i].last_tokens = n;
                    self.dirty = true;
                }
                Event::Stats(id, stats, final_stats) => {
                    if id == self.request_id && (!self.stats_final || final_stats) {
                        let was_final = self.stats_final;
                        self.stats.merge(&stats);
                        self.stats_final = final_stats;
                        let i = self.index();
                        if final_stats && !was_final {
                            let chat = &mut self.store.chats[i];
                            if let Some(start) = self.stats.window_start {
                                chat.window_start = start as usize;
                            }
                            if let (Some(estimate), Some(actual)) = (self.stats.estimate, self.stats.prompt_tokens) {
                                chat.token_scale = crate::context::calibrate(chat.token_scale, estimate, actual);
                            }
                        }
                        if let Some(m) = self.store.chats[i].messages.last_mut() {
                            if m.role == "assistant" {
                                m.stats = Some(self.stats.clone());
                            }
                        }
                        self.dirty = true;
                    }
                }
                Event::Catalog(mut models) => {
                    if let Some(active) = &self.active_model {
                        if let Some(model) = models.iter_mut().find(|m| m.key == active.key) {
                            if model.backend != backends::Backend::Strata {
                                model.vision = active.vision;
                            }
                        }
                    }
                    self.models = models;
                    if !self
                        .models
                        .iter()
                        .any(|m| m.key == self.store.settings.selected_model)
                    {
                        self.store.settings.selected_model = "strata-heretic".into();
                    }
                    // Catalog refresh must not launch a second worker while
                    // a user-initiated model connection is already running.
                }
                Event::Notice(text) => self.error = Some(text),
                Event::Done(stopped) => {
                    self.agent_pending = None;
                    self.reply_state = if stopped {
                        reply_state::ReplyState::Stopped
                    } else {
                        reply_state::ReplyState::Completed
                    };
                    let i = self.index();
                    if let Some(m) = self.store.chats[i].messages.last_mut() {
                        m.interrupted = stopped;
                        agent_tools::recover_interrupted(&mut m.agent_actions);
                        m.close_subagents(model::SubStatus::Stopped);
                    }
                    self.busy = false;
                    self.last_activity = Instant::now();
                    if let Some(m) = self.store.chats[i].messages.last_mut() {
                        if !m.versions.is_empty() {
                            m.save_version();
                        }
                    }
                    self.status = self.reply_state.label().into();
                    self.persist();
                }
                Event::Error(e) => {
                    self.agent_pending = None;
                    if self.busy {
                        self.reply_state = reply_state::ReplyState::Failed;
                    }
                    if self.busy {
                        let i = self.index();
                        if let Some(m) = self.store.chats[i].messages.last_mut() {
                            m.interrupted = true;
                            agent_tools::recover_interrupted(&mut m.agent_actions);
                            m.close_subagents(model::SubStatus::Stopped);
                        }
                    }
                    if self.busy {
                        let i = self.index();
                        if let Some(m) = self.store.chats[i].messages.last_mut() {
                            if !m.versions.is_empty() {
                                m.save_version();
                            }
                        }
                    }
                    self.busy = false;
                    self.last_activity = Instant::now();
                    self.connecting = false;
                    self.unloading = false;
                    self.error = Some(e);
                    self.status = if self.ready {
                        "Ошибка ответа"
                    } else {
                        "Модель не подключена"
                    }
                    .into();
                    self.persist();
                }
                Event::Attachments(chat, files, mut errors) => {
                    self.attachments_loading = self.attachments_loading.saturating_sub(1);
                    if let Some(target) = self.store.chats.iter_mut().find(|c| c.id == chat) {
                        for mut file in files {
                            if target.draft_attachments.iter().any(|a| {
                                a.name == file.name
                                    && a.size == file.size
                                    && a.text == file.text
                                    && a.image_data == file.image_data
                            }) {
                                continue;
                            }
                            if target.draft_attachments.len() >= attachments::MAX_FILES {
                                errors.push("В одном сообщении доступно до 8 вложений".into());
                                break;
                            }
                            let used: usize = target
                                .draft_attachments
                                .iter()
                                .map(|a| a.text.chars().count())
                                .sum();
                            let remaining = attachments::MAX_TOTAL_CHARS.saturating_sub(used);
                            if !file.text.is_empty() && remaining == 0 {
                                errors.push(format!(
                                    "{}: достигнут лимит 40 000 символов во вложениях сообщения",
                                    file.name
                                ));
                                continue;
                            }
                            if file.text.chars().count() > remaining {
                                file.text = file.text.chars().take(remaining).collect();
                                file.truncated = true;
                            }
                            target.draft_attachments.push(file);
                        }
                        self.dirty = true;
                    }
                    if !errors.is_empty() {
                        self.error = Some(errors.join("\n"));
                    }
                    self.persist();
                }
                Event::Resources(r) => self.resources = r,
                Event::ModelStopped => {
                    self.reply_state = reply_state::ReplyState::Idle;
                    self.ready = false;
                    self.connecting = false;
                    self.unloading = false;
                    self.active_model = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Title(window_title(None)));
                    self.status = "Модель выгружена из памяти".into();
                }
            }
        }
        if self.dirty
            && self.last_save.elapsed() > Duration::from_secs(1)
            && !ctx.input(|i| i.pointer.any_down())
        {
            self.autosave(ctx);
        }
    }
    fn import(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Импорт чата из Strata"))
            .add_filter("Markdown", &["md", "markdown"])
            .pick_file()
        {
            match fs::read_to_string(p)
                .map_err(|e| e.to_string())
                .and_then(|s| model::import_markdown(&s))
            {
                Ok(c) => {
                    self.store.insert_chat(c);
                    self.persist();
                }
                Err(e) => self.error = Some(e),
            }
        }
    }
    fn export(&mut self) {
        let chat = &self.store.chats[self.index()];
        if let Some(p) = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Сохранить разговор"))
            .set_file_name(format!("loc.ai-{}.md", chat.id))
            .add_filter("Markdown", &["md"])
            .save_file()
        {
            if let Err(e) = fs::write(p, model::export_markdown(chat)) {
                self.error = Some(e.to_string());
            }
        }
    }
}

#[cfg(test)]
mod app_tests {
    use super::*;
    pub(super) fn app() -> App {
        static NEXT_TEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        let data = std::env::temp_dir().join(format!(
            "strata-chat-test-{}-{}-{}",
            std::process::id(),
            model::now(),
            NEXT_TEST.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&data).unwrap();
        let (tx, rx) = mpsc::channel();
        App {
            native_window: 0,
            input_hook: None,
            root,
            data_file: data.join("chats.json"),
            store: Store::new(),
            _lock: File::create(data.join("lock")).unwrap(),
            new_build: None,
            update_checked: f64::NEG_INFINITY,
            updating: false,
            tx,
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            close_cleanup: Arc::new(AtomicBool::new(false)),
            ready: true,
            connecting: false,
            unloading: false,
            busy: false,
            reply_state: reply_state::ReplyState::Idle,
            status: String::new(),
            error: None,
            context: 32768,
            used: 0,
            cache: CommonMarkCache::default(),
            settings_open: false,
            dirty: false,
            last_save: Instant::now(),
            downloads: Default::default(),
            strata_models: Default::default(),
            autosave: None,
            focus_input: false,
            search: String::new(),
            panel_drag: None,
            layout_epoch: 0,
            models: vec![ModelChoice::strata()],
            active_model: Some(ModelChoice::strata()),
            stats: GenerationStats::default(),
            stats_final: false,
            request_id: 0,
            reply_chat: 0,
            request_started: None,
            scroll_follow_request: None,
            find: find::Find::default(),
            attachments_loading: 0,
            attachment_textures: std::collections::HashMap::new(),
            image_viewer: image_viewer::ImageViewer::default(),
            resources: resources::Resources::default(),
            last_activity: Instant::now(),
            editing: None,
            subagent_view: None,
            rename_chat: None,
            delete_chat: None,
            agent_pending: None,
            connect_started: None,
        }
    }
    #[test]
    fn window_icon_is_the_256_px_app_icon() {
        let icon = super::window_icon();
        assert_eq!((icon.width, icon.height, icon.rgba.len()), (256, 256, 256 * 256 * 4));
        assert_eq!(icon.rgba[3], 0, "transparent corner");
    }
    #[test]
    fn startup_mode_lets_explicit_flags_win_over_the_stored_mode() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        // No flag: the stored mode decides.
        assert_eq!(startup_mode(&args(&["loc.ai"]), Mode::Gui), Mode::Gui);
        assert_eq!(startup_mode(&args(&["loc.ai"]), Mode::Tui), Mode::Tui);
        // --tui wins over a stored Gui, --gui wins over a stored Tui.
        assert_eq!(startup_mode(&args(&["loc.ai", "--tui"]), Mode::Gui), Mode::Tui);
        assert_eq!(startup_mode(&args(&["loc.ai", "--gui"]), Mode::Tui), Mode::Gui);
        // With both flags --tui is checked first.
        assert_eq!(startup_mode(&args(&["--tui", "--gui"]), Mode::Gui), Mode::Tui);
    }
    #[test]
    fn clipboard_image_keeps_question_and_suppresses_alternate_text_format() {
        let mut a = app();
        a.store.chats[0].draft = "Вопрос к снимку".into();
        let ctx = crate::theme::test_context();
        let _ = ctx.run(
            egui::RawInput {
                events: vec![egui::Event::Paste("https://image.example/test.png".into())],
                ..Default::default()
            },
            |ctx| {
                a.accept_clipboard_image(
                    arboard::ImageData {
                        width: 2,
                        height: 2,
                        bytes: std::borrow::Cow::Owned(vec![255; 16]),
                    },
                    ctx,
                );
                assert!(
                    !ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))))
                );
            },
        );
        let until = Instant::now() + Duration::from_secs(3);
        while a.attachments_loading > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
            a.poll(&ctx);
        }
        assert_eq!(a.attachments_loading, 0);
        assert_eq!(a.store.chats[0].draft, "Вопрос к снимку");
        assert_eq!(a.store.chats[0].draft_attachments.len(), 1);
        assert!(a.store.chats[0].draft_attachments[0].preview_png.is_some());
        assert_eq!(
            Store::load(&a.data_file).unwrap().chats[0]
                .draft_attachments
                .len(),
            1
        );
    }
    #[test]
    fn figures_family_uses_bahnschrift_with_text_fallback() {
        let fonts = font_definitions();
        let family = &fonts.families[&egui::FontFamily::Name(theme::FIGURES.into())];
        if std::path::Path::new("C:/Windows/Fonts/bahnschrift.ttf").is_file() {
            assert_eq!(family[0], "bahnschrift");
        }
        assert!(family.iter().any(|f| f == "segoe" || f == "Ubuntu-Light"));
        let ctx = crate::theme::test_context();
        ctx.set_fonts(fonts);
        let _ = ctx.run(Default::default(), |_| {});
        ctx.fonts_mut(|f| {
            for c in "0123456789 / K ток. т/с".chars() {
                assert!(f.has_glyph(&theme::figures(14.0), c), "{c}");
            }
        });
    }
    #[test]
    fn chinese_korean_and_japanese_text_has_glyphs_instead_of_boxes() {
        let ctx = crate::theme::test_context();
        ctx.set_fonts(font_definitions());
        let _ = ctx.run(Default::default(), |_| {});
        ctx.fonts_mut(|f| {
            let font = egui::FontId::proportional(16.0);
            // The exact characters a reply contained: «не奇怪ительно».
            for ch in ['奇', '怪', '한', 'か', 'ж', 'A'] {
                assert!(f.has_glyph(&font, ch), "no glyph for {ch}");
            }
        });
    }
    #[test]
    fn unsupported_image_does_not_consume_draft_or_attachments() {
        let mut a = app();
        a.store.chats[0].draft = "Что на картинке?".into();
        a.store.chats[0]
            .draft_attachments
            .push(attachments::Attachment {
                name: "image.png".into(),
                size: 12,
                text: String::new(),
                image_data: Some("data:image/png;base64,AA==".into()),
                truncated: false,
                preview_png: None,
            });
        a.send(&crate::theme::test_context());
        assert!(!a.busy);
        assert_eq!(a.store.chats[0].draft, "Что на картинке?");
        assert_eq!(a.store.chats[0].draft_attachments.len(), 1);
        assert!(a.store.chats[0].messages.is_empty());
        assert!(a.error.is_some());
    }
    #[test]
    fn asynchronously_loaded_files_stay_with_their_original_chat() {
        let mut a = app();
        let original = a.store.active;
        a.store.insert_chat(Chat::new());
        let current = a.store.active;
        a.attachments_loading = 1;
        let file = attachments::Attachment {
            name: "file.txt".into(),
            size: 12,
            text: "Текст файла".into(),
            image_data: None,
            truncated: false,
            preview_png: None,
        };
        a.tx.send(Event::Attachments(original, vec![file], vec![]))
            .unwrap();
        a.poll(&crate::theme::test_context());
        assert_eq!(a.store.active, current);
        assert!(a.store.chats[a.index()].draft_attachments.is_empty());
        assert_eq!(
            a.store
                .chats
                .iter()
                .find(|c| c.id == original)
                .unwrap()
                .draft_attachments
                .len(),
            1
        );
        let saved = Store::load(&a.data_file).unwrap();
        assert_eq!(
            saved
                .chats
                .iter()
                .find(|c| c.id == original)
                .unwrap()
                .draft_attachments[0]
                .text,
            "Текст файла"
        );
    }
    #[test]
    fn discovering_models_does_not_connect_or_load_on_startup() {
        let mut a = app();
        a.ready = false;
        a.connecting = false;
        a.active_model = None;
        a.tx.send(Event::Catalog(vec![ModelChoice::strata()]))
            .unwrap();
        a.poll(&crate::theme::test_context());
        assert!(!a.connecting);
        assert!(!a.ready);
        assert!(a.active_model.is_none());
    }
    #[test]
    fn strata_folder_is_found_from_any_build_location() {
        let root = std::env::temp_dir().join(format!("loc-ai-root-{}", std::process::id()));
        let release = root.join("desktop-src/target/release");
        fs::create_dir_all(&release).unwrap();
        fs::create_dir_all(root.join("desktop")).unwrap();
        fs::write(root.join("strata-local.cmd"), "").unwrap();
        for exe in [
            root.join("desktop/loc.ai.exe"),
            root.join("loc.ai.exe"),
            release.join("loc-ai.exe"),
        ] {
            assert_eq!(strata_root(&exe).as_deref(), Some(root.as_path()), "{exe:?}");
        }
        // Only the installed copy uses the real chats; others are test builds.
        assert!(!is_test_build(&root, &root.join("desktop/loc.ai.exe")));
        assert!(is_test_build(&root, &release.join("loc-ai.exe")));
        assert!(is_test_build(&root, &root.join("loc.ai.exe")));
        assert_eq!(strata_root(&std::env::temp_dir().join("x/loc.ai.exe")), None);
        let _ = fs::remove_dir_all(&root);
    }
    #[test]
    fn model_left_running_is_picked_up_without_pressing_load() {
        let mut a = app();
        a.ready = false;
        a.connecting = false;
        a.active_model = None;
        a.tx.send(Event::Ready(ModelChoice::strata(), 65536)).unwrap();
        a.poll(&crate::theme::test_context());
        assert!(a.ready && !a.connecting);
        assert_eq!(a.context, 65536);
        assert!(a.active_model.is_some());
    }
    #[test]
    fn catalog_refresh_does_not_restart_in_flight_connection() {
        let mut a = app();
        a.connecting = true;
        a.active_model = None;
        a.error = Some("keep current state".into());
        a.tx.send(Event::Catalog(vec![ModelChoice::strata()]))
            .unwrap();
        a.poll(&crate::theme::test_context());
        assert_eq!(a.error.as_deref(), Some("keep current state"));
        assert!(a.connecting);
        assert!(a.active_model.is_none());
    }
    #[test]
    fn unknown_uncached_lm_choice_does_not_launch_strata_or_lm_studio() {
        let mut a = app();
        a.ready = false;
        a.active_model = None;
        a.store.settings.selected_model = "lms:not-cached".into();
        a.connect(&crate::theme::test_context());
        assert!(!a.connecting);
        assert!(!a.ready);
        assert!(a.active_model.is_none());
        assert!(a.error.as_deref().unwrap().contains("LM Studio"));
        assert_eq!(a.model_label(), "LM Studio · not-cached");
    }
    #[test]
    fn selecting_model_only_saves_choice_and_keeps_loaded_model_and_draft() {
        let mut a = app();
        let mut other = ModelChoice::strata();
        other.key = "lms:deferred".into();
        other.backend = backends::Backend::LmStudio;
        other.label = "Deferred model".into();
        other.load_key = "deferred".into();
        a.models.push(other.clone());
        a.store.chats[0].draft = "Do not send yet".into();
        a.store.chats[0].messages = vec![
            Message::new("user", "Question".into()),
            Message::new("assistant", "Existing answer".into()),
        ];
        let chat_id = a.store.active;
        let old = a.active_model.as_ref().unwrap().key.clone();
        a.select_model(other.key.clone());
        assert_eq!(a.store.settings.selected_model, other.key);
        assert!(a.ready);
        assert!(!a.connecting);
        assert!(!a.busy);
        assert_eq!(a.active_model.as_ref().unwrap().key, old);
        assert!(!a.selected_model_ready());
        let ctx = crate::theme::test_context();
        a.send(&ctx);
        a.regenerate(1, &ctx);
        a.edit_and_send(0, "Edited".into(), &ctx);
        assert_eq!(a.store.active, chat_id);
        assert_eq!(a.store.chats.len(), 1);
        assert_eq!(a.store.chats[0].draft, "Do not send yet");
        assert_eq!(a.store.chats[0].messages[1].content, "Existing answer");
        assert_eq!(
            Store::load(&a.data_file).unwrap().settings.selected_model,
            other.key
        );
        assert!(a.rx.try_recv().is_err());
        a.select_model(old);
        assert!(a.selected_model_ready());
        assert!(!a.connecting);
        a.ready = false;
        a.active_model = None;
        a.select_model(other.key.clone());
        assert!(!a.connecting);
        assert!(a.active_model.is_none());
        assert!(!a.selected_model_ready());
    }
    #[test]
    fn wire_updates_append_in_order_and_ignore_stale_requests() {
        let mut a = app();
        let ctx = crate::theme::test_context();
        a.store.chats[0].messages.push(Message::new("assistant", String::new()));
        a.start_reply_tracking();
        for (id, n) in [(a.request_id, 1), (a.request_id + 1, 99), (a.request_id, 2)] {
            a.tx.send(Event::AgentWireAppend(id, vec![serde_json::json!(n)])).unwrap();
            a.poll(&ctx);
        }
        let message = a.store.chats[0].messages.last().unwrap();
        assert_eq!(message.agent_wire, vec![serde_json::json!(1), serde_json::json!(2)]);
    }

    #[test]
    fn reply_states_follow_text_stop_completion_and_failure() {
        use reply_state::ReplyState::*;
        let mut a = app();
        let ctx = crate::theme::test_context();
        a.store.chats[0]
            .messages
            .push(Message::new("assistant", String::new()));
        a.start_reply_tracking();
        assert_eq!(a.reply_state, Processing);
        a.request_stop();
        assert_eq!(a.reply_state, Stopping);
        a.tx.send(Event::Done(true)).unwrap();
        a.poll(&ctx);
        assert_eq!(a.reply_state, Stopped);
        a.start_reply_tracking();
        a.tx.send(Event::Stats(
            a.request_id,
            GenerationStats {
                tokens_per_s: Some(10.0),
                ..Default::default()
            },
            false,
        ))
        .unwrap();
        a.tx.send(Event::Chunk(String::new())).unwrap();
        a.poll(&ctx);
        assert_eq!(a.reply_state, Processing);
        a.tx.send(Event::Chunk("Первый текст".into())).unwrap();
        a.poll(&ctx);
        assert_eq!(a.reply_state, Generating);
        a.request_stop();
        assert!(a.cancel.load(Ordering::Relaxed));
        assert_eq!(a.reply_state, Stopping);
        a.tx.send(Event::Chunk(" — уже полученный фрагмент".into()))
            .unwrap();
        a.poll(&ctx);
        assert_eq!(a.reply_state, Stopping);
        a.tx.send(Event::Done(true)).unwrap();
        a.poll(&ctx);
        assert_eq!(a.reply_state, Stopped);
        assert!(!a.busy);
        let saved = Store::load(&a.data_file).unwrap();
        assert!(saved.chats[0].messages.last().unwrap().interrupted);
        assert!(
            saved.chats[0]
                .messages
                .last()
                .unwrap()
                .content
                .contains("Первый текст")
        );
        a.start_reply_tracking();
        assert_eq!(a.reply_state, Processing);
        assert!(!a.cancel.load(Ordering::Relaxed));
        assert!(a.stats.tokens_per_s.is_none());
        a.tx.send(Event::Chunk("Новый ответ".into())).unwrap();
        a.tx.send(Event::Done(false)).unwrap();
        a.poll(&ctx);
        assert_eq!(a.reply_state, Completed);
        a.start_reply_tracking();
        a.tx.send(Event::Error("Disconnected".into())).unwrap();
        a.poll(&ctx);
        assert_eq!(a.reply_state, Failed);
        assert!(!a.busy);
        a.sync_chat();
        assert_eq!(a.reply_state, Idle);
    }
    #[test]
    fn auto_unload_waits_for_inactivity_and_all_generations() {
        let mut a = app();
        a.store.settings.idle_unload_minutes = 5;
        a.last_activity = Instant::now() - Duration::from_secs(299);
        assert!(!a.idle_unload_due());
        a.last_activity = Instant::now() - Duration::from_secs(301);
        assert!(a.idle_unload_due());
        a.busy = true;
        assert!(!a.idle_unload_due());
        a.busy = false;
        a.resources.engine_busy = true;
        assert!(!a.idle_unload_due());
        a.resources.engine_busy = false;
        a.connecting = true;
        assert!(!a.idle_unload_due());
        a.connecting = false;
        a.store.settings.idle_unload_minutes = 0;
        assert!(!a.idle_unload_due());
    }
    #[test]
    #[ignore = "uses the currently loaded Strata model, isolated history"]
    fn real_edit_regenerate_and_persist() {
        let mut a = app();
        let ctx = crate::theme::test_context();
        fn complete(a: &mut App, ctx: &egui::Context) {
            let until = Instant::now() + Duration::from_secs(90);
            while a.busy && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(30));
                a.poll(ctx);
            }
            assert!(!a.busy, "generation timed out");
            assert!(a.error.is_none(), "{:?}", a.error);
            assert!(
                !a.store.chats[a.index()]
                    .messages
                    .last()
                    .unwrap()
                    .content
                    .is_empty()
            );
        }
        a.store.settings.max_tokens = 24;
        a.store.chats[0].draft = "Ответь одним словом: привет".into();
        a.send(&ctx);
        complete(&mut a, &ctx);
        let original = a.store.active;
        let first = a.store.chats[0].messages[1].content.clone();
        a.regenerate(1, &ctx);
        complete(&mut a, &ctx);
        assert_eq!(a.store.chats[0].messages[1].versions.len(), 2);
        a.choose_version(1, 0);
        assert_eq!(a.store.chats[0].messages[1].content, first);
        a.store.chats[0].draft = "Сохранить черновик".into();
        a.edit_and_send(0, "Ответь одним словом: пока".into(), &ctx);
        complete(&mut a, &ctx);
        assert_eq!(a.store.chats.len(), 2);
        assert_ne!(a.store.active, original);
        let old = a.store.chats.iter().find(|c| c.id == original).unwrap();
        assert_eq!(old.messages[1].content, first);
        assert_eq!(old.draft, "Сохранить черновик");
        let loaded = Store::load(&a.data_file).unwrap();
        assert_eq!(loaded.chats.len(), 2);
        assert_eq!(
            loaded
                .chats
                .iter()
                .find(|c| c.id == original)
                .unwrap()
                .messages[1]
                .versions
                .len(),
            2
        );
        println!(
            "Real streaming send -> regenerate -> select old version -> edit fork -> reload: passed"
        );
    }
}
/// With "plan first" on, a request is a planning step unless the user just
/// approved the plan (also when that answer is retried). Once a plan was
/// carried out, follow-ups ("run the tests", "fix that") are ordinary work
/// with all tools; only a reply to a plan still being discussed plans again.
fn reply_phase(config: &agent_tools::Config, messages: &[Message]) -> agent_tools::Phase {
    if !config.enabled || !config.plan_first || config.read_only {
        return agent_tools::Phase::Normal;
    }
    let mut users = messages.iter().rev().filter(|m| m.role == "user");
    if users.next().is_some_and(|m| agent_tools::approves_plan(&m.content)) {
        return agent_tools::Phase::Execute;
    }
    let carried_out = users.any(|m| agent_tools::approves_plan(&m.content));
    let last_reply_is_plan = messages.iter().rev().find(|m| m.role == "assistant").is_some_and(|m| m.plan);
    if carried_out && !last_reply_is_plan { agent_tools::Phase::Normal } else { agent_tools::Phase::Plan }
}
/// Several messages queued during one reply are sent as one, in order.
fn merge_queued(queued: &[Message]) -> Message {
    let text = queued
        .iter()
        .map(|m| m.content.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut message = Message::new("user", text);
    message.attachments = queued.iter().flat_map(|m| m.attachments.clone()).collect();
    message
}
#[cfg(test)]
mod queue_tests {
    use super::*;
    #[test]
    fn plan_first_plans_until_the_user_approves() {
        let mut config = agent_tools::Config { enabled: true, plan_first: true, ..Default::default() };
        let ask = vec![Message::new("user", "добавь анимации".into())];
        assert_eq!(reply_phase(&config, &ask), agent_tools::Phase::Plan);
        let mut approve = ask.clone();
        approve.push(Message::new("assistant", "1. ...".into()));
        approve.push(Message::new("user", agent_tools::PLAN_APPROVAL.into()));
        assert_eq!(reply_phase(&config, &approve), agent_tools::Phase::Execute);
        // Feedback on a plan plans again.
        let mut revise = ask.clone();
        let mut plan = Message::new("assistant", "1. ...".into());
        plan.plan = true;
        revise.push(plan);
        revise.push(Message::new("user", "поменяй шаг 2".into()));
        assert_eq!(reply_phase(&config, &revise), agent_tools::Phase::Plan);
        // After the plan was carried out, a follow-up is ordinary work.
        approve.push(Message::new("assistant", "done".into()));
        approve.push(Message::new("user", "запусти тесты".into()));
        assert_eq!(reply_phase(&config, &approve), agent_tools::Phase::Normal);
        config.plan_first = false;
        assert_eq!(reply_phase(&config, &ask), agent_tools::Phase::Normal);
        config.plan_first = true;
        config.read_only = true;
        assert_eq!(reply_phase(&config, &ask), agent_tools::Phase::Normal);
    }
    #[test]
    fn messages_sent_during_a_reply_wait_and_go_out_together() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        app.busy = true;
        app.ready = true;
        app.active_model = Some(ModelChoice::strata());
        app.store.settings.selected_model = ModelChoice::strata().key;
        for text in ["первое", "второе"] {
            app.store.chats[0].draft = text.into();
            app.send(&ctx);
        }
        let chat = &app.store.chats[0];
        assert_eq!(chat.queued.len(), 2);
        assert!(chat.messages.is_empty() && chat.draft.is_empty());
        // Still busy: nothing leaves the queue.
        app.flush_queue(&ctx);
        assert_eq!(app.store.chats[0].queued.len(), 2);
        let merged = merge_queued(&app.store.chats[0].queued);
        assert_eq!(merged.content, "первое\n\nвторое");
        // An error keeps the queue for the user.
        app.busy = false;
        app.error = Some("boom".into());
        app.flush_queue(&ctx);
        assert_eq!(app.store.chats[0].queued.len(), 2);
    }

    #[test]
    fn new_chat_inherits_project_from_active_chat() {
        let mut app = app_tests::app();
        // Set a project on the first (active) chat.
        app.store.chats[0].agent.project = "/home/user/project".to_string();
        let active_id = app.store.active;
        // Create a new chat.
        app.new_chat();
        // The new chat should have inherited the project.
        let new_chat = app.store.chats.iter().find(|c| c.id != active_id).unwrap();
        assert_eq!(new_chat.agent.project, "/home/user/project");
    }

    #[test]
    fn new_chat_without_active_chat_has_empty_project() {
        let mut app = app_tests::app();
        // Remove all chats so there's no active one.
        app.store.chats.clear();
        app.store.active = 0;
        // Create a new chat.
        app.new_chat();
        // The new chat should have an empty project.
        assert_eq!(app.store.chats[0].agent.project, "");
    }
}
