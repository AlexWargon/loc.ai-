//! The text-mode interface's state and behaviour: the chats, the input,
//! the model, the replies streaming in and the agent's requests. Keys and
//! events change it; `super::view` only draws it, so all of this is tested
//! without a terminal.

use super::look::{Mode, Prefs, Tab, Theme};
use super::text::edit;
use crate::agent_tools::{self, Phase};
use crate::backends::{self, ModelChoice};
use crate::i18n::tr;
use crate::model::{self, Chat, GenerationStats, Message, Store, SubStatus, ThinkingLevel};
use crate::service::{self, Event};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Screen {
    Chat,
    Settings,
    Help,
}

/// Where the keys go on the chat screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Focus {
    Input,
    Chats,
}

/// The rows of the settings screen, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Field {
    Model,
    Load,
    Temperature,
    MaxTokens,
    Thinking,
    SystemPrompt,
    Mode,
    Project,
    ReadOnly,
    AutoApprove,
    PlanFirst,
    SubAgents,
    SubContext,
    SubChecks,
    Language,
    Layout,
    Theme,
    Font,
    Mouse,
    ResetView,
}
pub(crate) const FIELDS: [Field; 20] = [
    Field::Model,
    Field::Load,
    Field::Temperature,
    Field::MaxTokens,
    Field::Thinking,
    Field::SystemPrompt,
    Field::Mode,
    Field::Project,
    Field::ReadOnly,
    Field::AutoApprove,
    Field::PlanFirst,
    Field::SubAgents,
    Field::SubContext,
    Field::SubChecks,
    Field::Language,
    Field::Layout,
    Field::Theme,
    Field::Font,
    Field::Mouse,
    Field::ResetView,
];

/// What a click on a part of the screen does; `view` records where each
/// clickable part was drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Hit {
    Tab(Tab),
    Mode(Mode),
    Theme,
    Update,
    Model,
    Chats,
    Chat(usize),
    NewChat,
    Setting(usize),
    Settings,
    Help,
    Input,
    Send,
    Stop,
    RunPlan,
    Allow,
    Deny,
    DeleteYes,
    DeleteNo,
    AgentMode,
    Window,
    /// The header of a console window loc.ai drew itself: drag it to move
    /// the window, double-click to maximize.
    Title,
    Minimize,
    Maximize,
    Close,
    /// An edge of that window: drag it to resize the window.
    Edge(Edge),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Edge {
    Left,
    Right,
    Bottom,
    BottomLeft,
    BottomRight,
}

/// What `mod.rs` does to the console window (`app` only asks).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum WindowAction {
    Minimize,
    Maximize,
    /// The window follows the mouse while its button is down.
    Drag,
    Resize(Edge),
}

/// A settings text being edited: which one, its text and cursor.
pub(crate) struct Editing {
    pub field: Field,
    pub text: String,
    pub cursor: usize,
}

pub(crate) struct TuiApp {
    pub root: PathBuf,
    pub data_file: PathBuf,
    pub store: Store,
    pub models: Vec<ModelChoice>,
    pub active_model: Option<ModelChoice>,
    pub ready: bool,
    pub connecting: bool,
    pub busy: bool,
    pub request_id: u64,
    /// The chat the reply in progress belongs to.
    pub reply_chat: u64,
    pub cancel: Arc<AtomicBool>,
    pub pending: Option<crate::agent::Pending>,
    pub status: String,
    pub error: Option<String>,
    pub screen: Screen,
    pub focus: Focus,
    /// Byte index into the active chat's draft.
    pub cursor: usize,
    /// Lines the transcript is scrolled up from its end.
    pub scroll: usize,
    /// The highlighted row of the chat list.
    pub selected: usize,
    /// The highlighted row of the settings.
    pub setting: usize,
    pub editing: Option<Editing>,
    pub confirm_delete: Option<u64>,
    pub stats: GenerationStats,
    pub quit: bool,
    /// Quitting to open the window (F4): the model stays loaded.
    pub to_window: bool,
    /// A newer build is ready (F6 or the header button): restart on it.
    pub to_update: bool,
    /// When the newer build was made, if there is one; checked every 5 s.
    pub new_build: Option<std::time::SystemTime>,
    update_checked: Option<Instant>,
    /// Layout, theme, mouse: the text mode's own settings (`tui.json`).
    pub prefs: Prefs,
    pub tab: Tab,
    pub resources: crate::resources::Resources,
    /// The loaded model's context window, in tokens.
    pub context: u64,
    /// What happened, newest last: the developer view's log.
    pub log: Vec<String>,
    /// The clickable parts of the last frame, drawn last on top.
    pub hits: Vec<(Rect, Hit)>,
    /// The project folder and its git branch, read when the folder changes.
    pub branch: (String, String),
    /// When the reply in progress began.
    pub started: Option<Instant>,
    /// The console shows 24-bit colour (escape codes are on).
    pub truecolor: bool,
    /// The console window is loc.ai's own, without its title bar: the
    /// header has the window's buttons.
    pub own_window: bool,
    /// The console's font has the braille spinner.
    pub braille: bool,
    /// When the text mode opened: what moves without an answer goes by it.
    pub opened: Instant,
    /// Its edges have grips of their own (with the resize cursor), so
    /// the edge cells need not resize it.
    pub window_grips: bool,
    pub window_action: Option<WindowAction>,
    title_clicked: Option<Instant>,
    logged: HashMap<u64, agent_tools::State>,
    /// When each action of the answer first showed: what moves goes by it.
    pub seen: HashMap<u64, Instant>,
    pub tx: Sender<Event>,
    rx: Receiver<Event>,
    ctx: eframe::egui::Context,
    close_cleanup: Arc<AtomicBool>,
    dirty: bool,
    last_save: Instant,
}

fn prefs_path(data_file: &std::path::Path) -> PathBuf {
    data_file.with_file_name("tui.json")
}

/// The branch a git folder is on: `.git/HEAD` names it.
pub(crate) fn git_branch(project: &str) -> String {
    let head = std::fs::read_to_string(std::path::Path::new(project).join(".git").join("HEAD")).unwrap_or_default();
    match head.trim().strip_prefix("ref: refs/heads/") {
        Some(branch) => branch.to_string(),
        None => head.trim().chars().take(7).collect(),
    }
}

fn ctrl(key: &KeyEvent, c: char) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char(k) if k.eq_ignore_ascii_case(&c))
}

impl TuiApp {
    /// The state over a loaded store; nothing runs until `start`.
    pub(crate) fn new(root: PathBuf, data_file: PathBuf, mut store: Store) -> Self {
        if store.chats.is_empty() {
            store.insert_chat(Chat::new());
        }
        if !store.chats.iter().any(|c| c.id == store.active) {
            store.active = store.chats[0].id;
        }
        let (tx, rx) = mpsc::channel();
        let data_file_for_prefs = data_file.clone();
        let mut app = Self {
            root,
            data_file,
            store,
            models: vec![],
            active_model: None,
            ready: false,
            connecting: false,
            busy: false,
            request_id: 0,
            reply_chat: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            pending: None,
            status: tr("Model not loaded: F5 — load").into(),
            error: None,
            screen: Screen::Chat,
            focus: Focus::Input,
            cursor: 0,
            scroll: 0,
            selected: 0,
            setting: 0,
            editing: None,
            confirm_delete: None,
            stats: GenerationStats::default(),
            quit: false,
            to_window: false,
            to_update: false,
            new_build: None,
            update_checked: None,
            prefs: Prefs::load(&prefs_path(&data_file_for_prefs)),
            tab: Tab::Session,
            resources: Default::default(),
            context: 0,
            log: vec![],
            hits: vec![],
            branch: (String::new(), String::new()),
            started: None,
            truecolor: true,
            own_window: false,
            braille: false,
            opened: Instant::now(),
            window_grips: false,
            window_action: None,
            title_clicked: None,
            logged: HashMap::new(),
            seen: HashMap::new(),
            tx,
            rx,
            ctx: eframe::egui::Context::default(),
            close_cleanup: Arc::new(AtomicBool::new(false)),
            dirty: false,
            last_save: Instant::now(),
        };
        app.opened();
        app
    }

    /// The model list, and a model left loaded by the window or an earlier
    /// run picked up as it is (nothing is loaded here).
    pub(crate) fn start(&mut self) {
        self.models = backends::startup_catalog(&self.root);
        // It answers only when the model is loaded; the status says
        // "not loaded" until then.
        if let Some(choice) = self.selected_choice() {
            backends::adopt_running(choice, self.tx.clone(), self.ctx.clone());
        }
        crate::resources::start(self.tx.clone(), self.ctx.clone());
        self.note(tr("Text mode started"));
    }

    /// A line of the log, with the time.
    pub(crate) fn note(&mut self, text: impl Into<String>) {
        let now = model::now();
        let time = crate::clock::local(now).map(|t| format!("{:02}:{:02}:{:02}", t.hour, t.minute, now / 1000 % 60)).unwrap_or_default();
        let text = text.into();
        if self.log.last().is_some_and(|l| l.ends_with(&text)) {
            return;
        }
        self.log.push(format!("[{time}] {text}"));
        if self.log.len() > 500 {
            self.log.drain(..100);
        }
    }

    pub(crate) fn save_prefs(&self) {
        self.prefs.save(&prefs_path(&self.data_file));
    }

    pub(crate) fn palette(&self) -> super::look::Palette {
        match self.prefs.theme {
            _ if !self.truecolor => Theme::Terminal.palette(),
            Theme::Window => super::look::Palette::from_window(self.store.settings.theme),
            theme => theme.palette(),
        }
    }

    /// The theme's name; "as in the window" says which that is.
    pub(crate) fn theme_label(&self) -> String {
        match self.prefs.theme {
            Theme::Window => format!("{} · {}", tr("As in the window"), self.store.settings.theme.label()),
            theme => theme.label().to_string(),
        }
    }

    /// The latest answer of the open chat that has agent steps, sub-agents
    /// or edits: what the side panel and the tabs show.
    pub(crate) fn last_answer(&self) -> Option<&Message> {
        self.chat().messages.iter().rev().find(|m| m.role == "assistant")
    }

    /// On quit: a reply in progress stops, the history is saved, and the
    /// model unloads if the settings say so.
    pub(crate) fn shutdown(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(pending) = self.pending.take() {
            let _ = pending.decision.send(false);
        }
        if self.busy {
            if let Some(m) = self.reply_message() {
                m.interrupted = true;
                agent_tools::recover_interrupted(&mut m.agent_actions);
                m.close_subagents(SubStatus::Stopped);
            }
        }
        let unload = self.store.settings.unload_on_exit && !self.to_window;
        self.close_cleanup.store(unload, Ordering::Relaxed);
        self.persist();
        if unload {
            if let Some(choice) = &self.active_model {
                backends::stop_on_exit(&self.root, choice);
            }
        }
    }

    pub(crate) fn index(&self) -> usize {
        self.store.chats.iter().position(|c| c.id == self.store.active).unwrap_or(0)
    }
    pub(crate) fn chat(&self) -> &Chat {
        &self.store.chats[self.index()]
    }
    pub(crate) fn chat_mut(&mut self) -> &mut Chat {
        let i = self.index();
        &mut self.store.chats[i]
    }
    fn reply_message(&mut self) -> Option<&mut Message> {
        let id = self.reply_chat;
        self.store.chats.iter_mut().find(|c| c.id == id)?.messages.last_mut().filter(|m| m.role == "assistant")
    }
    fn selected_choice(&self) -> Option<ModelChoice> {
        let mut choice = self.models.iter().find(|m| m.key == self.store.settings.selected_model).cloned()?;
        if choice.backend == backends::Backend::LmStudio {
            if let Some(&n) = self.store.settings.context_sizes.get(&choice.key) {
                choice.context = n;
            }
        }
        Some(choice)
    }
    pub(crate) fn model_ready(&self) -> bool {
        self.ready && self.active_model.as_ref().is_some_and(|m| m.key == self.store.settings.selected_model)
    }
    pub(crate) fn model_label(&self) -> String {
        self.models
            .iter()
            .find(|m| m.key == self.store.settings.selected_model)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| self.store.settings.selected_model.clone())
    }

    /// After switching chats: the cursor at the end of its draft, the view
    /// at its end, the list on it.
    fn opened(&mut self) {
        self.cursor = self.chat().draft.len();
        self.scroll = 0;
        self.selected = self.index();
    }

    pub(crate) fn persist(&mut self) {
        match self.store.save(&self.data_file) {
            Ok(()) => {
                self.dirty = false;
                self.last_save = Instant::now();
            }
            Err(e) => self.error = Some(crate::lformat!("Could not save the history: {}", e)),
        }
    }

    /// Everything that came from the model and the agent since the last
    /// frame; saves now and then while it streams.
    pub(crate) fn poll(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            self.apply(event);
        }
        if self.dirty && self.last_save.elapsed() > Duration::from_secs(2) {
            self.persist();
        }
    }

    /// One event of the model, the agent or the loader.
    pub(crate) fn apply(&mut self, event: Event) {
        let current = |app: &Self, id: u64| app.busy && id == app.request_id;
        match event {
            Event::AgentPhase(id, state) => {
                if current(self, id) && !self.cancel.load(Ordering::Relaxed) {
                    self.status = tr(state.label()).into();
                }
            }
            Event::RetractDraft(id, suffix) => {
                if current(self, id) {
                    if let Some(m) = self.reply_message() {
                        m.retract_draft(&suffix);
                    }
                    self.dirty = true;
                }
            }
            Event::AgentAction(id, action) => {
                if current(self, id) {
                    self.seen.entry(action.id).or_insert_with(Instant::now);
                    if action.state != agent_tools::State::Running && self.logged.get(&action.id) != Some(&action.state) {
                        self.logged.insert(action.id, action.state);
                        let (subject, _) = crate::agent_ui::subject(&action);
                        self.note(format!("{}: {} {subject} · {:?}", action.tool, tr(action.label()), action.state));
                    }
                    if let Some(m) = self.reply_message() {
                        m.update_action(action);
                    }
                    self.dirty = true;
                }
            }
            Event::Learned(id, learned) => {
                if id == self.request_id {
                    if let Some(m) = self.reply_message() {
                        m.learned = learned;
                    }
                    self.dirty = true;
                }
            }
            Event::SubAgent(id, event) => {
                if current(self, id) {
                    if let Some(m) = self.reply_message() {
                        m.subagent_event(event);
                    }
                    self.dirty = true;
                }
            }
            Event::Checkpoint(id, commit) => {
                if current(self, id) {
                    if let Some(m) = self.reply_message() {
                        m.checkpoint = Some(commit);
                    }
                    self.dirty = true;
                }
            }
            Event::AgentWireAppend(id, wire) => {
                if current(self, id) {
                    if let Some(m) = self.reply_message() {
                        m.agent_wire.extend(wire);
                    }
                    self.dirty = true;
                }
            }
            Event::AgentApproval(pending) => {
                if current(self, pending.request) && !self.cancel.load(Ordering::Relaxed) {
                    self.status = tr("The agent is waiting for permission: Y — yes, N — no").into();
                    self.pending = Some(pending);
                } else {
                    let _ = pending.decision.send(false);
                }
            }
            Event::Status(s) => {
                self.status = crate::i18n::diagnostic(&s);
                let status = self.status.clone();
                self.note(status);
            }
            Event::Ready(choice, context) => {
                self.context = context;
                self.note(crate::lformat!("Model ready: {} · context {}", choice.label, context));
                self.status = crate::lformat!("Ready to talk · {}", choice.label);
                self.active_model = Some(choice);
                self.ready = true;
                self.connecting = false;
                self.error = None;
            }
            Event::Chunk(text) => {
                if self.busy && !text.is_empty() {
                    if let Some(m) = self.reply_message() {
                        m.append_text(&text);
                    }
                    self.status = tr("Writing the answer…").into();
                    self.dirty = true;
                }
            }
            Event::Reasoning(text) => {
                if self.busy && !text.is_empty() {
                    if let Some(m) = self.reply_message() {
                        m.append_thinking(&text);
                    }
                    self.dirty = true;
                }
            }
            Event::Usage(n) => {
                if let Some(chat) = self.store.chats.iter_mut().find(|c| c.id == self.reply_chat) {
                    chat.last_tokens = n;
                }
            }
            Event::Stats(id, stats, last) => {
                if id == self.request_id {
                    self.stats.merge(&stats);
                    let stats = self.stats.clone();
                    if let Some(m) = self.reply_message() {
                        m.stats = Some(stats.clone());
                    }
                    if last {
                        if let Some(chat) = self.store.chats.iter_mut().find(|c| c.id == self.reply_chat) {
                            if let Some(start) = stats.window_start {
                                chat.window_start = start as usize;
                            }
                            if let (Some(estimate), Some(actual)) = (stats.estimate, stats.prompt_tokens) {
                                chat.token_scale = crate::context::calibrate(chat.token_scale, estimate, actual);
                            }
                        }
                    }
                }
            }
            Event::Catalog(models) => {
                self.models = models;
                if !self.models.iter().any(|m| m.key == self.store.settings.selected_model) {
                    self.store.settings.selected_model = "strata-heretic".into();
                }
            }
            Event::Notice(text) => {
                let text = crate::i18n::diagnostic(&text);
                self.note(format!("! {text}"));
                self.error = Some(text);
            }
            Event::Done(stopped) => {
                let speed = self.stats.tokens_per_s.map(|v| format!(" · {v:.1} t/s")).unwrap_or_default();
                self.note(format!("{}{speed}", if stopped { tr("Response stopped") } else { tr("Answer ready") }));
                self.finish_reply(stopped);
                self.status = if stopped { tr("Response stopped") } else { tr("Answer ready") }.into();
                self.persist();
            }
            Event::Error(e) => {
                self.note(format!("! {}", crate::i18n::diagnostic(&e)));
                if self.busy {
                    self.finish_reply(true);
                }
                self.connecting = false;
                self.error = Some(crate::i18n::diagnostic(&e));
                self.status = if self.ready { tr("Response error") } else { tr("Model not connected") }.into();
                self.persist();
            }
            Event::ModelStopped => {
                self.note(tr("Model unloaded from memory"));
                self.context = 0;
                self.ready = false;
                self.connecting = false;
                self.active_model = None;
                self.status = tr("Model unloaded from memory").into();
            }
            Event::Resources(r) => self.resources = r,
            Event::Attachments(..) => {}
        }
    }

    fn finish_reply(&mut self, interrupted: bool) {
        if let Some(pending) = self.pending.take() {
            let _ = pending.decision.send(false);
        }
        if let Some(m) = self.reply_message() {
            m.interrupted = interrupted;
            agent_tools::recover_interrupted(&mut m.agent_actions);
            m.close_subagents(SubStatus::Stopped);
            if !m.versions.is_empty() {
                m.save_version();
            }
        }
        self.busy = false;
        self.started = None;
    }

    /// Loads the chosen model (or reloads it with new settings).
    pub(crate) fn connect(&mut self) {
        if self.busy || self.connecting {
            return;
        }
        let Some(choice) = self.selected_choice() else {
            self.error = Some(tr("The chosen model is not in the list: pick another in the settings (F3).").into());
            return;
        };
        self.error = None;
        self.connecting = true;
        self.ready = false;
        self.status = crate::lformat!("Loading {}…", choice.label);
        backends::connect(self.root.clone(), choice, self.active_model.take(), self.tx.clone(), self.ctx.clone(), self.close_cleanup.clone());
    }

    fn unload(&mut self) {
        if self.busy || self.connecting || !self.ready {
            return;
        }
        if let Some(choice) = self.active_model.clone() {
            self.connecting = true;
            self.status = tr("Unloading model…").into();
            service::stop(self.root.clone(), choice, self.tx.clone(), self.ctx.clone());
        }
    }

    /// Sends the draft of the active chat.
    pub(crate) fn send(&mut self) {
        if self.busy {
            self.status = tr("An answer is still coming: Esc — stop").into();
            return;
        }
        if self.chat().draft.trim().is_empty() {
            return;
        }
        if !self.model_ready() {
            self.error = Some(if self.connecting { tr("The model is still loading.") } else { tr("Model not loaded: F5 — load.") }.into());
            return;
        }
        if self.chat().agent.enabled {
            if let Err(e) = agent_tools::project(&self.chat().agent.project) {
                self.error = Some(crate::lformat!("Agent project folder: {} Set it in the settings (F3).", e));
                return;
            }
        }
        let text = std::mem::take(&mut self.chat_mut().draft).trim().to_string();
        self.cursor = 0;
        self.submit(Message::new("user", text));
    }

    /// Approves the plan of the last answer: the agent starts on it.
    pub(crate) fn execute_plan(&mut self) {
        if self.busy || !self.model_ready() || !self.plan_waiting() {
            return;
        }
        self.submit(Message::new("user", tr(agent_tools::PLAN_APPROVAL).to_string()));
    }

    /// The last answer is a plan the user can start (plan-first mode).
    pub(crate) fn plan_waiting(&self) -> bool {
        let chat = self.chat();
        chat.agent.enabled && chat.agent.plan_first && chat.messages.last().is_some_and(|m| m.role == "assistant" && m.plan && !m.content.is_empty())
    }

    fn submit(&mut self, message: Message) {
        let choice = self.active_model.clone().unwrap_or_else(ModelChoice::strata);
        let chat = self.chat_mut();
        if chat.messages.is_empty() {
            chat.title = message.content.chars().take(42).collect();
        }
        chat.messages.push(message);
        chat.updated = model::now();
        let messages = chat.messages.clone();
        let mut reply = Message::new("assistant", String::new());
        reply.model_name = choice.label.clone();
        chat.messages.push(reply);
        // Like the window: a fresh cancel flag and request id per reply.
        self.cancel = Arc::new(AtomicBool::new(false));
        self.pending = None;
        self.busy = true;
        self.error = None;
        self.request_id += 1;
        self.stats = GenerationStats::default();
        self.started = Some(Instant::now());
        self.seen.clear();
        self.logged.clear();
        self.reply_chat = self.store.active;
        self.scroll = 0;
        self.status = tr("Processing the request…").into();
        self.note(crate::lformat!("Request: {}", self.chat().messages.iter().rev().nth(1).map(|m| super::text::clip(m.content.lines().next().unwrap_or(""), 60)).unwrap_or_default()));
        self.persist();
        let i = self.index();
        let mut config = self.store.chats[i].agent.clone();
        config.phase = crate::reply_phase(&config, &messages);
        if self.store.settings.learning != crate::memory::Mode::Off {
            config.memory = self.data_file.parent().map(std::path::Path::to_path_buf);
            config.learn_auto = self.store.settings.learning == crate::memory::Mode::Auto;
        }
        if let Some(m) = self.store.chats[i].messages.last_mut() {
            m.plan = config.enabled && config.phase == Phase::Plan;
        }
        if config.enabled {
            crate::agent::generate(choice, self.request_id, messages, self.store.settings.clone(), config, self.cancel.clone(), self.tx.clone(), self.ctx.clone());
        } else {
            let chat = &self.store.chats[i];
            let window = (chat.window_start, chat.token_scale);
            service::generate(choice, self.request_id, messages, self.store.settings.clone(), window, self.cancel.clone(), self.tx.clone(), self.ctx.clone());
        }
    }

    pub(crate) fn stop(&mut self) {
        if !self.busy {
            return;
        }
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(pending) = self.pending.take() {
            let _ = pending.decision.send(false);
        }
        self.status = tr("Stopping…").into();
    }

    /// The user's answer to the agent's request.
    pub(crate) fn decide(&mut self, allow: bool) {
        if let Some(pending) = self.pending.take() {
            let _ = pending.decision.send(allow);
            self.status = if allow { tr("Allowed") } else { tr("Not allowed") }.into();
        }
    }

    pub(crate) fn new_chat(&mut self) {
        let mut chat = Chat::new();
        // The agent project carries over, as in the window.
        chat.agent = self.chat().agent.clone();
        chat.agent.phase = Phase::Normal;
        self.store.insert_chat(chat);
        self.opened();
        self.focus = Focus::Input;
        self.screen = Screen::Chat;
        self.persist();
    }

    fn open_selected(&mut self) {
        if let Some(chat) = self.store.chats.get(self.selected) {
            self.store.active = chat.id;
            self.opened();
            self.focus = Focus::Input;
            self.persist();
        }
    }

    fn delete(&mut self, id: u64) {
        if self.busy && id == self.reply_chat {
            self.error = Some(tr("This chat is answering: stop the answer first (Esc).").into());
            return;
        }
        self.store.delete_chat(id);
        if self.store.chats.is_empty() {
            self.store.insert_chat(Chat::new());
        }
        self.opened();
        self.status = tr("Chat deleted (it is in the loc.ai window's trash)").into();
        self.persist();
    }

    /// A key press: what it means depends on what is open.
    pub(crate) fn key(&mut self, key: KeyEvent) {
        if ctrl(&key, 'c') || ctrl(&key, 'q') {
            self.quit = true;
            return;
        }
        if self.pending.is_some() {
            match key.code {
                // The same keys in the Russian layout: Y is «н», N is «т».
                KeyCode::Char('y' | 'Y' | 'н' | 'Н') => self.decide(true),
                KeyCode::Char('n' | 'N' | 'т' | 'Т') | KeyCode::Esc => self.decide(false),
                KeyCode::PageUp | KeyCode::PageDown => self.scroll_key(key.code),
                _ => {}
            }
            return;
        }
        if let Some(id) = self.confirm_delete.take() {
            if matches!(key.code, KeyCode::Char('y' | 'Y' | 'н' | 'Н') | KeyCode::Enter) {
                self.delete(id);
            }
            return;
        }
        if self.editing.is_some() {
            self.edit_key(key);
            return;
        }
        match key.code {
            KeyCode::F(1) => {
                self.screen = if self.screen == Screen::Help { Screen::Chat } else { Screen::Help };
                return;
            }
            KeyCode::F(2) => {
                self.toggle_mode();
                return;
            }
            KeyCode::F(3) => {
                self.screen = if self.screen == Screen::Settings { Screen::Chat } else { Screen::Settings };
                return;
            }
            KeyCode::F(4) => {
                self.open_window();
                return;
            }
            KeyCode::F(5) => {
                self.connect();
                return;
            }
            KeyCode::F(6) => {
                self.set_mode(self.prefs.mode.next());
                return;
            }
            KeyCode::F(7) => {
                self.set_tab(self.tab.next());
                return;
            }
            KeyCode::Char(c @ '1'..='4') if key.modifiers.contains(KeyModifiers::ALT) => {
                self.set_tab(Tab::ALL[c as usize - '1' as usize]);
                return;
            }
            KeyCode::Esc => {
                if self.busy {
                    self.stop();
                } else if self.screen != Screen::Chat {
                    self.screen = Screen::Chat;
                } else {
                    self.error = None;
                }
                return;
            }
            KeyCode::PageUp | KeyCode::PageDown => {
                self.scroll_key(key.code);
                return;
            }
            _ => {}
        }
        if ctrl(&key, 'n') {
            self.new_chat();
            return;
        }
        if ctrl(&key, 'e') {
            self.execute_plan();
            return;
        }
        match self.screen {
            Screen::Help => {}
            Screen::Settings => self.settings_key(key),
            Screen::Chat if key.code == KeyCode::Tab || key.code == KeyCode::BackTab => {
                self.focus = if self.focus == Focus::Input { Focus::Chats } else { Focus::Input };
                self.selected = self.index();
            }
            Screen::Chat if self.focus == Focus::Chats => self.list_key(key),
            Screen::Chat => self.input_key(key),
        }
    }

    /// Ctrl + wheel: the text scale, kept in tui.json like the rest.
    pub(crate) fn scale(&mut self, step: i32) {
        self.prefs.scale = (self.prefs.scale + step as f32 * 0.1).clamp(1.0, 3.0);
        self.save_prefs();
    }

    pub(crate) fn set_mode(&mut self, mode: Mode) {
        self.prefs.mode = mode;
        self.screen = Screen::Chat;
        self.scroll = 0;
        self.save_prefs();
    }

    pub(crate) fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.screen = Screen::Chat;
        self.scroll = 0;
    }

    /// A click, or the wheel. The topmost part under the pointer gets it.
    pub(crate) fn mouse(&mut self, event: MouseEvent) {
        let at = |r: &Rect| event.column >= r.x && event.column < r.x + r.width && event.row >= r.y && event.row < r.y + r.height;
        let hit = self.hits.iter().rev().find(|(r, _)| at(r)).map(|(_, h)| *h);
        match event.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = event.kind == MouseEventKind::ScrollUp;
                if event.modifiers.contains(KeyModifiers::CONTROL) {
                    self.scale(if up { 1 } else { -1 });
                    return;
                }
                match (self.screen, hit) {
                    (Screen::Settings, _) => self.setting = if up { self.setting.saturating_sub(1) } else { (self.setting + 1).min(FIELDS.len() - 1) },
                    (_, Some(Hit::Chat(_))) => {
                        let count = self.store.chats.len();
                        self.selected = if up { self.selected.saturating_sub(1) } else { (self.selected + 1).min(count.saturating_sub(1)) };
                    }
                    _ => self.scroll = if up { self.scroll + 3 } else { self.scroll.saturating_sub(3) },
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(hit) = hit {
                    self.click(hit);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn click(&mut self, hit: Hit) {
        // The window's own controls work whatever is on the screen.
        match hit {
            Hit::Title => {
                let double = self.title_clicked.is_some_and(|t| t.elapsed() < Duration::from_millis(450));
                self.window_action = Some(if double { WindowAction::Maximize } else { WindowAction::Drag });
                self.title_clicked = if double { None } else { Some(Instant::now()) };
                return;
            }
            Hit::Minimize => return self.window_action = Some(WindowAction::Minimize),
            Hit::Maximize => return self.window_action = Some(WindowAction::Maximize),
            Hit::Edge(edge) => return self.window_action = Some(WindowAction::Resize(edge)),
            Hit::Close => return self.quit = true,
            _ => {}
        }
        // While the agent asks or a chat is to be deleted, only the answer.
        if self.pending.is_some() {
            match hit {
                Hit::Allow => self.decide(true),
                Hit::Deny => self.decide(false),
                _ => {}
            }
            return;
        }
        if let Some(id) = self.confirm_delete.take() {
            if hit == Hit::DeleteYes {
                self.delete(id);
            }
            return;
        }
        if self.editing.is_some() {
            return;
        }
        match hit {
            Hit::Tab(tab) => self.set_tab(tab),
            Hit::Mode(mode) => self.set_mode(mode),
            Hit::Theme => self.adjust(Field::Theme, 1),
            Hit::Model => {
                if self.model_ready() { self.screen = Screen::Settings } else { self.connect() }
            }
            Hit::Chats => {
                self.screen = Screen::Chat;
                self.focus = if self.focus == Focus::Chats { Focus::Input } else { Focus::Chats };
                self.selected = self.index();
            }
            Hit::Chat(n) => {
                self.selected = n;
                self.open_selected();
            }
            Hit::NewChat => self.new_chat(),
            Hit::Setting(n) => {
                if self.setting == n {
                    self.activate(FIELDS[n]);
                } else {
                    self.setting = n;
                }
            }
            Hit::Settings => self.screen = if self.screen == Screen::Settings { Screen::Chat } else { Screen::Settings },
            Hit::Help => self.screen = if self.screen == Screen::Help { Screen::Chat } else { Screen::Help },
            Hit::Input => {
                self.screen = Screen::Chat;
                self.focus = Focus::Input;
            }
            Hit::Send => self.send(),
            Hit::Stop => self.stop(),
            Hit::RunPlan => self.execute_plan(),
            Hit::AgentMode => self.toggle_mode(),
            Hit::Window => self.open_window(),
            Hit::Update => self.update(),
            Hit::Title | Hit::Minimize | Hit::Maximize | Hit::Edge(_) | Hit::Close => {}
            Hit::Allow | Hit::Deny | Hit::DeleteYes | Hit::DeleteNo => {}
        }
    }

    /// F4: back to the window. The run loop quits and `mod.rs` starts it.
    /// Looks for a newer build of loc.ai every few seconds.
    pub(crate) fn check_update(&mut self) {
        if crate::TEST_BUILD.load(Ordering::Relaxed) || self.update_checked.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return;
        }
        self.update_checked = Some(Instant::now());
        let exe = std::env::current_exe().unwrap_or_default();
        self.new_build = crate::update::newer_build(&crate::update::build_path(&self.root), &exe);
    }

    /// Installs the newer build and restarts the text mode on it.
    pub(crate) fn update(&mut self) {
        if self.new_build.is_none() {
            return;
        }
        if self.busy {
            self.status = tr("Wait for the reply to finish, then update.").into();
            return;
        }
        self.store.last_mode = crate::model::Mode::Tui;
        self.to_update = true;
        self.quit = true;
    }

    pub(crate) fn open_window(&mut self) {
        if self.busy {
            self.status = tr("Wait for the answer to finish, then switch to the window (or Esc — stop)").into();
            return;
        }
        self.store.last_mode = crate::model::Mode::Gui;
        self.to_window = true;
        self.quit = true;
    }

    fn scroll_key(&mut self, code: KeyCode) {
        let page = 10;
        self.scroll = if code == KeyCode::PageUp { self.scroll + page } else { self.scroll.saturating_sub(page) };
    }

    fn input_key(&mut self, key: KeyEvent) {
        // Shift+Enter; Alt+Enter and Ctrl-J for terminals that do not report
        // Shift with Enter.
        let alt = key.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT);
        let mut cursor = self.cursor;
        let draft = &mut self.store.chats.iter_mut().find(|c| c.id == self.store.active).expect("active chat").draft;
        cursor = cursor.min(draft.len());
        match key.code {
            KeyCode::Enter if alt => edit::insert(draft, &mut cursor, "\n"),
            KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => edit::insert(draft, &mut cursor, "\n"),
            KeyCode::Enter => {
                self.cursor = cursor;
                self.send();
                return;
            }
            KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => edit::delete_word(draft, &mut cursor),
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                draft.clear();
                cursor = 0;
            }
            KeyCode::Backspace if key.modifiers.contains(KeyModifiers::CONTROL) => edit::delete_word(draft, &mut cursor),
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => edit::insert(draft, &mut cursor, c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => edit::backspace(draft, &mut cursor),
            KeyCode::Delete => edit::delete(draft, &mut cursor),
            KeyCode::Left => edit::left(draft, &mut cursor),
            KeyCode::Right => edit::right(draft, &mut cursor),
            KeyCode::Home => cursor = draft[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0),
            KeyCode::End => cursor = draft[cursor..].find('\n').map(|i| cursor + i).unwrap_or(draft.len()),
            KeyCode::Up => {
                self.scroll += 1;
                return;
            }
            KeyCode::Down => {
                self.scroll = self.scroll.saturating_sub(1);
                return;
            }
            _ => return,
        }
        self.cursor = cursor;
        self.dirty = true;
    }

    /// Pasted text goes into the draft as it is.
    pub(crate) fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n");
        if let Some(editing) = &mut self.editing {
            edit::insert(&mut editing.text, &mut editing.cursor, &text);
            return;
        }
        if self.screen == Screen::Chat {
            let mut cursor = self.cursor;
            let draft = &mut self.chat_mut().draft;
            cursor = cursor.min(draft.len());
            edit::insert(draft, &mut cursor, &text);
            self.cursor = cursor;
            self.focus = Focus::Input;
            self.dirty = true;
        }
    }

    fn list_key(&mut self, key: KeyEvent) {
        let count = self.store.chats.len();
        match key.code {
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(count.saturating_sub(1)),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = count.saturating_sub(1),
            KeyCode::Enter => self.open_selected(),
            KeyCode::Char('n' | 'N' | 'т' | 'Т') => self.new_chat(),
            KeyCode::Delete | KeyCode::Char('d' | 'D' | 'в' | 'В') => {
                if let Some(chat) = self.store.chats.get(self.selected) {
                    self.confirm_delete = Some(chat.id);
                }
            }
            _ => {}
        }
    }

    fn toggle_mode(&mut self) {
        if self.busy {
            return;
        }
        let chat = self.chat_mut();
        chat.agent.enabled = !chat.agent.enabled;
        let agent = chat.agent.enabled;
        self.status = if agent { tr("Mode: agent") } else { tr("Mode: chat") }.into();
        self.persist();
    }

    /// What a settings row shows on the right.
    pub(crate) fn value(&self, field: Field) -> String {
        let s = &self.store.settings;
        let agent = &self.chat().agent;
        let on = |b: bool| if b { tr("on") } else { tr("off") }.to_string();
        match field {
            Field::Model => self.model_label(),
            Field::Load => {
                if self.connecting {
                    tr("loading…").into()
                } else if self.model_ready() {
                    tr("loaded — Enter: unload").into()
                } else {
                    tr("not loaded — Enter: load").into()
                }
            }
            Field::Temperature => format!("{:.2}", s.temperature),
            Field::MaxTokens => s.max_tokens.to_string(),
            Field::Thinking => tr(s.thinking.label()).into(),
            Field::SystemPrompt => {
                let first = s.system_prompt.lines().next().unwrap_or("");
                if first.is_empty() { tr("(none)").into() } else { first.chars().take(60).collect() }
            }
            Field::Mode => if agent.enabled { tr("agent") } else { tr("chat") }.into(),
            Field::Project => if agent.project.is_empty() { tr("(not chosen)").into() } else { agent.project.clone() },
            Field::ReadOnly => on(agent.read_only),
            Field::AutoApprove => on(agent.auto_approve),
            Field::PlanFirst => on(agent.plan_first),
            Field::SubAgents => on(agent.subagents),
            Field::SubContext => match agent.subagent_context {
                crate::subagent::ContextStrategy::Shared => format!("Shared — {}", tr("up to 16k tokens a step")),
                crate::subagent::ContextStrategy::Isolated => format!("Isolated — {}", tr("the model's whole context a step")),
            },
            Field::SubChecks => if agent.subagent_checks { tr("on: tests around steps, a reviewer, rules, notes") } else { tr("off: only the whole task and the step") }.into(),
            Field::Language => if crate::i18n::english() { "English".into() } else { "Русский".into() },
            Field::Layout => self.prefs.mode.label().into(),
            Field::Theme => self.theme_label(),
            Field::Font if !self.own_window => tr("set by the terminal").into(),
            Field::Font if self.prefs.font == super::look::Font::Cascadia && !self.braille => crate::lformat!("{} — not installed", self.prefs.font.label()),
            Field::Font => self.prefs.font.label().into(),
            Field::ResetView => tr("Enter — scale, layout, theme, mouse and window size back to defaults").into(),
            Field::Mouse => if self.prefs.mouse { tr("on (turn off to select text with the mouse)") } else { tr("off") }.into(),
        }
    }

    pub(crate) fn label(field: Field) -> &'static str {
        tr(match field {
            Field::Model => "Model",
            Field::Load => "Model state",
            Field::Temperature => "Temperature",
            Field::MaxTokens => "Max answer tokens",
            Field::Thinking => "Thinking",
            Field::SystemPrompt => "System prompt",
            Field::Mode => "This chat's mode",
            Field::Project => "Agent project folder",
            Field::ReadOnly => "Agent: read only",
            Field::AutoApprove => "Agent: don't ask",
            Field::PlanFirst => "Agent: plan first",
            Field::SubAgents => "Agent: sub-agents",
            Field::SubContext => "Agent: sub-agent context",
            Field::SubChecks => "Agent: sub-agent checks",
            Field::Language => "Interface language",
            Field::Layout => "Terminal layout",
            Field::Theme => "Terminal theme",
            Field::Font => "Terminal font",
            Field::Mouse => "Mouse control",
            Field::ResetView => "Reset terminal view",
        })
    }

    fn settings_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up => self.setting = self.setting.saturating_sub(1),
            KeyCode::Down => self.setting = (self.setting + 1).min(FIELDS.len() - 1),
            KeyCode::Left => self.adjust(FIELDS[self.setting], -1),
            KeyCode::Right => self.adjust(FIELDS[self.setting], 1),
            KeyCode::Enter | KeyCode::Char(' ') => self.activate(FIELDS[self.setting]),
            _ => {}
        }
    }

    /// ←/→ on a settings row.
    pub(crate) fn adjust(&mut self, field: Field, step: i32) {
        let s = &mut self.store.settings;
        match field {
            Field::Model => {
                if self.busy || self.connecting || self.models.is_empty() {
                    return;
                }
                let at = self.models.iter().position(|m| m.key == s.selected_model).unwrap_or(0) as i32;
                let next = (at + step).rem_euclid(self.models.len() as i32) as usize;
                let key = self.models[next].key.clone();
                self.store.switch_settings(key);
                self.status = if self.model_ready() { tr("Ready to chat") } else { tr("Model chosen: Enter on «Model state» or F5 to load it") }.into();
            }
            Field::Temperature => s.temperature = ((s.temperature + 0.05 * step as f32) * 100.0).round().clamp(0.0, 200.0) / 100.0,
            Field::MaxTokens => s.max_tokens = (s.max_tokens as i64 + 256 * step as i64).clamp(256, 32768) as u32,
            Field::Thinking => {
                let all = ThinkingLevel::ALL;
                let at = all.iter().position(|l| *l == s.thinking).unwrap_or(0) as i32;
                s.thinking = all[(at + step).rem_euclid(all.len() as i32) as usize];
            }
            Field::Language => {
                use crate::i18n::Language;
                s.language = if s.language == Language::English { Language::Russian } else { Language::English };
                s.language.activate();
            }
            Field::Layout => {
                let all = Mode::ALL;
                let at = all.iter().position(|m| *m == self.prefs.mode).unwrap_or(0) as i32;
                self.prefs.mode = all[(at + step).rem_euclid(all.len() as i32) as usize];
                return self.save_prefs();
            }
            Field::Theme => {
                let all = Theme::ALL;
                let at = all.iter().position(|t| *t == self.prefs.theme).unwrap_or(0) as i32;
                self.prefs.theme = all[(at + step).rem_euclid(all.len() as i32) as usize];
                return self.save_prefs();
            }
            Field::Font => {
                self.prefs.font = self.prefs.font.other();
                return self.save_prefs();
            }
            Field::Mouse => {
                self.prefs.mouse = !self.prefs.mouse;
                return self.save_prefs();
            }
            _ => return self.activate(field),
        }
        self.persist();
    }

    /// The text mode's own settings back to their defaults: scale, layout,
    /// theme, mouse and the window's size. The console font follows the
    /// scale in the event loop; the measured base font is kept.
    pub(crate) fn reset_view(&mut self) {
        let font_base = self.prefs.font_base;
        self.prefs = Prefs { font_base, ..Prefs::default() };
        self.save_prefs();
        self.status = tr("Terminal view reset").into();
    }

    /// Enter on a settings row.
    pub(crate) fn activate(&mut self, field: Field) {
        if self.busy && matches!(field, Field::Mode | Field::Project | Field::ReadOnly | Field::AutoApprove | Field::PlanFirst | Field::SubAgents | Field::SubContext | Field::SubChecks) {
            self.status = tr("The agent mode does not change while an answer is coming").into();
            return;
        }
        let agent = &mut self.chat_mut().agent;
        match field {
            Field::Load => {
                if self.model_ready() { self.unload() } else { self.connect() }
                return;
            }
            Field::Mode => return self.toggle_mode(),
            Field::ReadOnly => agent.read_only = !agent.read_only,
            Field::AutoApprove => agent.auto_approve = !agent.auto_approve,
            Field::PlanFirst => agent.plan_first = !agent.plan_first,
            Field::SubAgents => agent.subagents = !agent.subagents,
            Field::SubContext => {
                use crate::subagent::ContextStrategy::{Isolated, Shared};
                agent.subagent_context = if agent.subagent_context == Shared { Isolated } else { Shared };
            }
            Field::SubChecks => agent.subagent_checks = !agent.subagent_checks,
            Field::SystemPrompt | Field::Project => {
                let text = if field == Field::Project { self.chat().agent.project.clone() } else { self.store.settings.system_prompt.clone() };
                self.editing = Some(Editing { field, cursor: text.len(), text });
                return;
            }
            Field::Model | Field::Temperature | Field::MaxTokens | Field::Thinking | Field::Language | Field::Layout | Field::Theme | Field::Font | Field::Mouse => {
                return self.adjust(field, 1);
            }
            Field::ResetView => return self.reset_view(),
        }
        self.persist();
    }

    fn edit_key(&mut self, key: KeyEvent) {
        let Some(editing) = &mut self.editing else { return };
        let (text, cursor) = (&mut editing.text, &mut editing.cursor);
        match key.code {
            KeyCode::Esc => self.editing = None,
            KeyCode::Enter if editing.field == Field::SystemPrompt && key.modifiers.intersects(KeyModifiers::ALT | KeyModifiers::SHIFT) => edit::insert(text, cursor, "\n"),
            KeyCode::Enter => {
                let Editing { field, text, .. } = self.editing.take().unwrap();
                self.save_field(field, text.trim().to_string());
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => edit::insert(text, cursor, c.encode_utf8(&mut [0; 4])),
            KeyCode::Char('u') => {
                text.clear();
                *cursor = 0;
            }
            KeyCode::Backspace => edit::backspace(text, cursor),
            KeyCode::Delete => edit::delete(text, cursor),
            KeyCode::Left => edit::left(text, cursor),
            KeyCode::Right => edit::right(text, cursor),
            KeyCode::Home => *cursor = 0,
            KeyCode::End => *cursor = text.len(),
            _ => {}
        }
    }

    fn save_field(&mut self, field: Field, text: String) {
        match field {
            Field::Project => {
                if !text.is_empty() {
                    if let Err(e) = agent_tools::project(&text) {
                        self.error = Some(e);
                        return;
                    }
                }
                self.chat_mut().agent.project = text;
                self.status = tr("Project folder saved").into();
            }
            Field::SystemPrompt => self.store.settings.system_prompt = text,
            _ => {}
        }
        self.persist();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crossterm::event::KeyEventKind;

    pub(crate) fn app() -> TuiApp {
        let dir = std::env::temp_dir().join(format!("locai-tui-{}-{}", std::process::id(), model::now() + rand_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = TuiApp::new(dir.clone(), dir.join("chats.json"), Store::new());
        app.models = vec![ModelChoice::strata()];
        app
    }
    fn rand_id() -> u64 {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        N.fetch_add(1, Ordering::Relaxed)
    }
    pub(crate) fn key(code: KeyCode) -> KeyEvent {
        KeyEvent { code, modifiers: KeyModifiers::NONE, kind: KeyEventKind::Press, state: crossterm::event::KeyEventState::NONE }
    }
    fn with(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent { modifiers, ..key(code) }
    }
    fn typed(app: &mut TuiApp, text: &str) {
        for c in text.chars() {
            app.key(key(KeyCode::Char(c)));
        }
    }
    /// A reply in flight without a model: the state `submit` leaves.
    fn replying(app: &mut TuiApp) {
        app.chat_mut().messages.push(Message::new("user", "hi".into()));
        app.chat_mut().messages.push(Message::new("assistant", String::new()));
        app.busy = true;
        app.request_id = 7;
        app.reply_chat = app.store.active;
    }

    #[test]
    fn resetting_the_view_restores_the_defaults_and_keeps_the_base_font() {
        let mut app = app();
        app.prefs.scale = 1.7;
        app.prefs.mouse = false;
        app.prefs.rect = Some([1, 2, 3, 4]);
        app.prefs.font_base = 16;
        app.activate(Field::ResetView);
        assert_eq!(app.prefs, Prefs { font_base: 16, ..Prefs::default() });
        assert_eq!(Prefs::load(&prefs_path(&app.data_file)).scale, 1.0, "tui.json holds the defaults");
    }

    #[test]
    fn the_font_switches_and_says_when_it_is_missing() {
        use crate::tui::look::Font;
        let mut app = app();
        assert_eq!(app.value(Field::Font), "set by the terminal", "someone else's window");
        app.own_window = true;
        assert!(app.value(Field::Font).contains("not installed"));
        app.braille = true;
        assert_eq!(app.value(Field::Font), "Cascadia Mono");
        app.activate(Field::Font);
        assert_eq!(Prefs::load(&prefs_path(&app.data_file)).font, Font::Console);
        app.adjust(Field::Font, -1);
        assert_eq!(app.prefs.font, Font::Cascadia);
    }

    #[test]
    fn ctrl_wheel_changes_the_scale_and_it_is_saved() {
        let mut app = app();
        let wheel = |kind| MouseEvent { kind, column: 1, row: 1, modifiers: KeyModifiers::CONTROL };
        app.mouse(wheel(MouseEventKind::ScrollUp));
        assert!(app.prefs.scale > 1.0, "Ctrl + wheel up enlarges the text");
        assert_eq!(Prefs::load(&prefs_path(&app.data_file)).scale, app.prefs.scale, "the new scale is in tui.json");
        let before = app.prefs.scale;
        app.mouse(wheel(MouseEventKind::ScrollDown));
        assert!(app.prefs.scale < before, "Ctrl + wheel down shrinks it");
    }

    /// Regression: the wheel used to only enlarge the text whatever its
    /// direction. A series of wheel-downs must shrink the scale step by
    /// step back to 1.0, and tui.json must hold exactly the applied scale.
    #[test]
    fn a_series_of_wheel_downs_returns_the_scale_to_one() {
        let mut app = app();
        let wheel = |kind| MouseEvent { kind, column: 1, row: 1, modifiers: KeyModifiers::CONTROL };
        for _ in 0..5 {
            app.mouse(wheel(MouseEventKind::ScrollUp));
        }
        assert!(app.prefs.scale > 1.0, "the text is enlarged first");
        let mut previous = app.prefs.scale;
        for _ in 0..10 {
            app.mouse(wheel(MouseEventKind::ScrollDown));
            let now = app.prefs.scale;
            assert!(now <= previous, "wheel down never enlarges the text");
            if previous > 1.0 + 1e-3 {
                assert!(now < previous, "and shrinks it step by step");
            }
            assert_eq!(Prefs::load(&prefs_path(&app.data_file)).scale, now, "tui.json holds the applied scale");
            previous = now;
        }
        assert!((app.prefs.scale - 1.0).abs() < 1e-3, "the scale is back at 1.0");
        assert_eq!(Prefs::load(&prefs_path(&app.data_file)).scale, app.prefs.scale);
    }

    #[test]
    fn the_app_starts_at_the_scale_saved_in_tui_json() {
        let dir = std::env::temp_dir().join(format!("locai-tui-{}-{}", std::process::id(), model::now() + rand_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data_file = dir.join("chats.json");
        let mut prefs = Prefs::default();
        prefs.scale = 1.5;
        prefs.save(&prefs_path(&data_file));
        let app = TuiApp::new(dir, data_file, Store::new());
        assert_eq!(app.prefs.scale, 1.5, "the app starts at the scale tui.json holds");
    }

    #[test]
    fn typing_edits_the_draft_and_enter_needs_a_loaded_model() {
        let mut app = app();
        typed(&mut app, "привет");
        app.key(key(KeyCode::Left));
        app.key(key(KeyCode::Backspace));
        assert_eq!(app.chat().draft, "привт");
        app.key(with(KeyCode::Enter, KeyModifiers::SHIFT));
        typed(&mut app, "x");
        app.key(with(KeyCode::Enter, KeyModifiers::ALT));
        assert_eq!(app.chat().draft, "прив\nx\nт");
        app.key(key(KeyCode::Enter));
        assert!(app.error.as_deref().unwrap().contains("F5"), "nothing is sent without a model");
        assert_eq!(app.chat().draft, "прив\nx\nт", "and the draft stays");
        assert!(app.chat().messages.is_empty());
    }

    #[test]
    fn a_streamed_reply_lands_in_its_own_chat_even_after_switching() {
        let mut app = app();
        replying(&mut app);
        let replying_chat = app.store.active;
        app.key(with(KeyCode::Char('n'), KeyModifiers::CONTROL));
        assert_ne!(app.store.active, replying_chat);
        for event in [
            Event::Reasoning("thinking".into()),
            Event::Chunk("Answer".into()),
            Event::Chunk(" ready".into()),
        ] {
            app.apply(event);
        }
        app.apply(Event::Done(false));
        let chat = app.store.chats.iter().find(|c| c.id == replying_chat).unwrap();
        let reply = chat.messages.last().unwrap();
        assert_eq!(reply.content, "Answer ready");
        assert_eq!(reply.reasoning, "thinking");
        assert!(!app.busy && !reply.interrupted);
        assert!(app.chat().messages.is_empty(), "the new chat got nothing");
        // Saved: the reply is on disk.
        let saved = Store::load(&app.data_file).unwrap();
        assert!(saved.chats.iter().any(|c| c.messages.last().is_some_and(|m| m.content.starts_with("Answer ready"))));
    }

    #[test]
    fn the_agent_asks_and_y_or_n_answers() {
        let mut app = app();
        replying(&mut app);
        let (decision, answer) = mpsc::channel();
        let action = agent_tools::Action {
            id: 1, tool: "run_command".into(), arguments: serde_json::json!({"command":"cargo test"}), project: String::new(),
            state: agent_tools::State::Waiting, result: String::new(), before: None, after: None, image: None,
        };
        app.apply(Event::AgentApproval(crate::agent::Pending { request: 7, action: action.clone(), decision }));
        assert!(app.pending.is_some());
        typed(&mut app, "q");
        assert!(app.pending.is_some() && app.chat().draft.is_empty(), "other keys do nothing while it asks");
        app.key(key(KeyCode::Char('y')));
        assert_eq!(answer.recv().unwrap(), true);
        let (decision, answer) = mpsc::channel();
        app.apply(Event::AgentApproval(crate::agent::Pending { request: 7, action: action.clone(), decision }));
        app.key(key(KeyCode::Char('n')));
        assert_eq!(answer.recv().unwrap(), false, "N refuses");
        // A request of an older reply is refused at once.
        let (decision, answer) = mpsc::channel();
        app.apply(Event::AgentApproval(crate::agent::Pending { request: 3, action, decision }));
        assert!(app.pending.is_none());
        assert_eq!(answer.recv().unwrap(), false);
    }

    #[test]
    fn esc_stops_a_reply_and_the_stop_is_recorded() {
        let mut app = app();
        replying(&mut app);
        let cancel = app.cancel.clone();
        app.key(key(KeyCode::Esc));
        assert!(cancel.load(Ordering::Relaxed));
        app.apply(Event::Done(true));
        assert!(!app.busy && app.chat().messages.last().unwrap().interrupted);
    }

    #[test]
    fn chats_are_listed_opened_created_and_deleted_with_confirmation() {
        let mut app = app();
        let first = app.store.active;
        app.chat_mut().draft = "draft".into();
        app.key(with(KeyCode::Char('n'), KeyModifiers::CONTROL));
        assert_eq!(app.store.chats.len(), 2);
        app.key(key(KeyCode::Tab));
        assert_eq!(app.focus, Focus::Chats);
        let at = app.store.chats.iter().position(|c| c.id == first).unwrap();
        app.selected = 0;
        for _ in 0..at {
            app.key(key(KeyCode::Down));
        }
        app.key(key(KeyCode::Enter));
        assert_eq!(app.store.active, first);
        assert_eq!((app.focus, app.cursor), (Focus::Input, "draft".len()), "back in the input, at the end of its draft");
        app.key(key(KeyCode::Tab));
        app.key(key(KeyCode::Delete));
        assert!(app.confirm_delete.is_some());
        app.key(key(KeyCode::Char('n')));
        assert_eq!(app.store.chats.len(), 2, "anything but yes keeps it");
        app.key(key(KeyCode::Delete));
        app.key(key(KeyCode::Char('y')));
        assert_eq!(app.store.chats.len(), 1);
        assert!(!app.store.chats.iter().any(|c| c.id == first));
    }

    #[test]
    fn settings_change_with_arrows_and_text_fields_are_edited_in_place() {
        let mut app = app();
        app.key(key(KeyCode::F(3)));
        assert_eq!(app.screen, Screen::Settings);
        let row = |f: Field| FIELDS.iter().position(|x| *x == f).unwrap();
        app.setting = row(Field::Temperature);
        let before = app.store.settings.temperature;
        app.key(key(KeyCode::Right));
        assert!((app.store.settings.temperature - before - 0.05).abs() < 1e-4);
        app.setting = row(Field::Thinking);
        let thinking = app.store.settings.thinking;
        app.key(key(KeyCode::Right));
        assert_ne!(app.store.settings.thinking, thinking);
        app.setting = row(Field::SubAgents);
        app.key(key(KeyCode::Enter));
        assert!(app.chat().agent.subagents);
        app.setting = row(Field::SubContext);
        assert!(app.value(Field::SubContext).starts_with("Isolated"), "Isolated by default");
        app.key(key(KeyCode::Right));
        assert_eq!(app.chat().agent.subagent_context, crate::subagent::ContextStrategy::Shared);
        assert!(app.value(Field::SubContext).starts_with("Shared"));
        app.key(key(KeyCode::Enter));
        assert_eq!(app.chat().agent.subagent_context, crate::subagent::ContextStrategy::Isolated, "Enter switches back");
        app.setting = row(Field::SubChecks);
        assert!(!app.chat().agent.subagent_checks && app.value(Field::SubChecks).starts_with("off"), "off by default");
        app.key(key(KeyCode::Enter));
        assert!(app.chat().agent.subagent_checks);
        app.setting = row(Field::SubContext);
        app.key(key(KeyCode::Right));
        app.setting = row(Field::SystemPrompt);
        app.key(key(KeyCode::Enter));
        assert!(app.editing.is_some());
        typed(&mut app, "Answer briefly");
        app.key(key(KeyCode::Enter));
        assert_eq!(app.store.settings.system_prompt, "Answer briefly");
        app.setting = row(Field::Project);
        app.key(key(KeyCode::Enter));
        typed(&mut app, "Z:/no/such/folder");
        app.key(key(KeyCode::Enter));
        assert!(app.error.is_some() && app.chat().agent.project.is_empty(), "a folder that is not there is refused");
        app.key(key(KeyCode::F(2)));
        assert!(app.chat().agent.enabled, "F2 switches chat and agent");
        let saved = Store::load(&app.data_file).unwrap();
        assert_eq!(saved.settings.system_prompt, "Answer briefly");
        app.key(key(KeyCode::Esc));
        assert_eq!(app.screen, Screen::Chat);
    }

    #[test]
    fn ctrl_c_quits_and_a_plan_waits_for_ctrl_e() {
        let mut app = app();
        app.chat_mut().agent.enabled = true;
        app.chat_mut().agent.plan_first = true;
        let mut plan = Message::new("assistant", "1. do it".into());
        plan.plan = true;
        app.chat_mut().messages.push(plan);
        assert!(app.plan_waiting());
        app.key(with(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(app.quit);
    }

    fn click_at(app: &mut TuiApp, column: u16, row: u16) {
        app.mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column, row, modifiers: KeyModifiers::NONE });
    }

    #[test]
    fn layouts_tabs_and_themes_switch_by_keys_and_are_kept() {
        let mut app = app();
        assert_eq!(app.prefs.mode, Mode::Workspace);
        app.key(key(KeyCode::F(6)));
        assert_eq!(app.prefs.mode, Mode::Developer);
        app.key(key(KeyCode::F(7)));
        assert_eq!(app.tab, Tab::Changes);
        app.key(with(KeyCode::Char('4'), KeyModifiers::ALT));
        assert_eq!(app.tab, Tab::System);
        assert!(app.chat().draft.is_empty(), "Alt+digit is not typed");
        app.setting = FIELDS.iter().position(|f| *f == Field::Theme).unwrap();
        app.screen = Screen::Settings;
        app.key(key(KeyCode::Right));
        assert_eq!(app.prefs.theme, Theme::ALL[1]);
        let again = TuiApp::new(app.root.clone(), app.data_file.clone(), Store::new());
        assert_eq!((again.prefs.mode, again.prefs.theme), (Mode::Developer, Theme::ALL[1]), "kept in tui.json");
        // "As in the window" follows the window's theme.
        app.prefs.theme = Theme::Window;
        app.store.settings.theme = crate::theme::Theme::Abyss;
        assert_eq!(app.palette(), super::super::look::Palette::from_window(crate::theme::Theme::Abyss));
        assert!(app.theme_label().contains("Abyss"));
    }

    #[test]
    fn clicks_go_to_the_topmost_part_and_the_wheel_scrolls() {
        let mut app = app();
        app.hits = vec![
            (Rect::new(0, 0, 10, 1), Hit::Tab(Tab::Agents)),
            (Rect::new(0, 5, 40, 10), Hit::Input),
            (Rect::new(10, 6, 5, 1), Hit::Mode(Mode::Focus)),
        ];
        click_at(&mut app, 3, 0);
        assert_eq!(app.tab, Tab::Agents);
        click_at(&mut app, 12, 6);
        assert_eq!(app.prefs.mode, Mode::Focus, "the button over the input wins");
        click_at(&mut app, 60, 20);
        app.mouse(MouseEvent { kind: MouseEventKind::ScrollUp, column: 1, row: 1, modifiers: KeyModifiers::NONE });
        assert_eq!(app.scroll, 3);
        // While the agent asks, only its answer buttons work.
        replying(&mut app);
        let (decision, answer) = mpsc::channel();
        let action = agent_tools::Action {
            id: 1, tool: "run_command".into(), arguments: serde_json::json!({"command":"dir"}), project: String::new(),
            state: agent_tools::State::Waiting, result: String::new(), before: None, after: None, image: None,
        };
        app.apply(Event::AgentApproval(crate::agent::Pending { request: 7, action, decision }));
        app.hits.push((Rect::new(0, 20, 8, 1), Hit::Allow));
        click_at(&mut app, 3, 0);
        assert_eq!(app.tab, Tab::Agents, "the tabs wait");
        click_at(&mut app, 2, 20);
        assert_eq!(answer.recv().unwrap(), true);
    }

    #[test]
    fn the_window_buttons_ask_for_window_actions() {
        let mut app = app();
        app.click(Hit::Title);
        assert_eq!(app.window_action.take(), Some(WindowAction::Drag));
        app.click(Hit::Title);
        assert_eq!(app.window_action.take(), Some(WindowAction::Maximize), "a double click maximizes");
        app.click(Hit::Minimize);
        assert_eq!(app.window_action.take(), Some(WindowAction::Minimize));
        app.click(Hit::Edge(Edge::BottomRight));
        assert_eq!(app.window_action.take(), Some(WindowAction::Resize(Edge::BottomRight)));
        app.click(Hit::Close);
        assert!(app.quit && !app.to_window);
    }

    #[test]
    fn the_log_keeps_what_happened_with_the_time() {
        let mut app = app();
        app.apply(Event::Ready(ModelChoice::strata(), 32768));
        app.apply(Event::Status("x".into()));
        app.apply(Event::Status("x".into()));
        assert_eq!(app.context, 32768);
        assert!(app.log.iter().any(|l| l.contains("32768")), "{:?}", app.log);
        assert_eq!(app.log.iter().filter(|l| l.ends_with(" x")).count(), 1, "a repeat is not logged twice");
        assert!(app.log[0].starts_with('['));
    }

    #[test]
    fn f4_goes_to_the_window_but_not_in_the_middle_of_a_reply() {
        let mut app = app();
        replying(&mut app);
        app.key(key(KeyCode::F(4)));
        assert!(!app.quit && !app.to_window, "a reply in progress keeps it here");
        app.apply(Event::Done(false));
        app.key(key(KeyCode::F(4)));
        assert!(app.quit && app.to_window);
    }

    #[test]
    fn ctrl_wheel_up_raises_and_wheel_down_lowers_the_scale() {
        let mut app = app();
        let wheel = |kind| MouseEvent { kind, column: 1, row: 1, modifiers: KeyModifiers::CONTROL };
        let start = app.prefs.scale;
        app.mouse(wheel(MouseEventKind::ScrollUp));
        assert!(app.prefs.scale > start, "wheel up enlarges the text");
        let grown = app.prefs.scale;
        app.mouse(wheel(MouseEventKind::ScrollDown));
        assert!(app.prefs.scale < grown, "wheel down shrinks it back");
    }

    #[test]
    fn the_scale_stays_at_one_at_the_lower_bound() {
        let mut app = app();
        let wheel = |kind| MouseEvent { kind, column: 1, row: 1, modifiers: KeyModifiers::CONTROL };
        for _ in 0..40 {
            app.mouse(wheel(MouseEventKind::ScrollDown));
        }
        assert_eq!(app.prefs.scale, 1.0, "the scale never drops below 1.0");
        app.mouse(wheel(MouseEventKind::ScrollUp));
        assert!(app.prefs.scale > 1.0, "and wheel up lifts it again");
    }

    #[test]
    fn the_model_becomes_ready_and_unloads_by_events() {
        let mut app = app();
        assert!(!app.model_ready());
        app.apply(Event::Ready(ModelChoice::strata(), 32768));
        assert!(app.model_ready());
        assert!(app.value(Field::Load).contains("Enter"));
        app.apply(Event::ModelStopped);
        assert!(!app.model_ready());
    }
}
