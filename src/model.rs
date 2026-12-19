use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Byte ranges into the two UTF-8 strings, or indices into agent_actions.
/// The payload stays in the original fields for copying, export and inference.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplyBlock {
    Text(std::ops::Range<usize>),
    Thinking(std::ops::Range<usize>),
    Tools(std::ops::Range<usize>),
    /// A sub-agent's run, shown as one card: `index` into `subagents`, and
    /// the range of `agent_actions` its tools produced (shown in its sub-chat).
    SubAgent { index: usize, actions: std::ops::Range<usize> },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubStatus {
    #[default]
    Running,
    Done,
    Failed,
    Blocked,
    Stopped,
}

/// The tokens of an agent's model requests: what the user sees per
/// sub-agent and for the orchestrator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TokenUse {
    pub requests: u32,
    /// The prompt of the latest request: the context it uses now.
    pub context: u64,
    /// Prompt tokens of all its requests, and how many of them came from
    /// the engine's prefix cache.
    pub input: u64,
    pub cached: u64,
    pub output: u64,
}
impl TokenUse {
    pub fn add(&mut self, prompt: Option<u64>, cached: Option<u64>, output: Option<u64>) {
        self.requests += 1;
        if let Some(n) = prompt {
            self.context = n;
            self.input += n;
        }
        self.cached += cached.unwrap_or(0);
        self.output += output.unwrap_or(0);
    }
    pub fn is_empty(&self) -> bool {
        self.requests == 0
    }
    /// Share of the prompt tokens served from the cache.
    pub fn cache_hit(&self) -> Option<f64> {
        (self.input > 0).then(|| self.cached as f64 / self.input as f64)
    }
}

/// One worker of the orchestrator, kept with the answer as its own small
/// conversation: the step it was given, and what it thought, wrote and did.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubAgent {
    pub step: usize,
    pub steps: usize,
    pub attempt: usize,
    pub goal: String,
    /// The step as the worker got it (the request's dynamic part).
    pub brief: String,
    pub status: SubStatus,
    pub turn: usize,
    pub max_turns: usize,
    /// What it reported back to the orchestrator.
    pub summary: String,
    pub reasoning: String,
    pub content: String,
    /// Its own layout; `Tools` ranges index the answer's `agent_actions`.
    pub blocks: Vec<ReplyBlock>,
    pub tokens: TokenUse,
}

/// What the agent reports about the sub-agent in progress.
#[derive(Clone, Debug)]
pub enum SubAgentEvent {
    Start(SubAgent),
    Turn(usize),
    End { status: SubStatus, summary: String },
    /// One model request finished: a worker's (`worker`) or the
    /// orchestrator's own.
    Usage { worker: bool, prompt: Option<u64>, cached: Option<u64>, output: Option<u64> },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub interrupted: bool,
    #[serde(default)]
    pub model_name: String,
    #[serde(default)]
    pub stats: Option<GenerationStats>,
    #[serde(default)]
    pub versions: Vec<AnswerVersion>,
    #[serde(default)]
    pub version_index: usize,
    #[serde(default)]
    pub attachments: Vec<crate::attachments::Attachment>,
    #[serde(default)]
    pub agent_actions: Vec<crate::agent_tools::Action>,
    #[serde(default)]
    pub agent_wire: Vec<serde_json::Value>,
    /// When the message was written (Unix ms); 0 for messages saved before this field existed.
    #[serde(default)]
    pub time: u64,
    /// The model's thinking before the answer; shown folded, never sent back.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<ReplyBlock>,
    /// An agent answer written in the planning step, awaiting approval.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan: bool,    /// Git snapshot of the project before this agent task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<String>,
    /// After the project was put back to `checkpoint`: the snapshot of what
    /// it was just before, to undo that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_from: Option<String>,
    /// What the agent learned from this answer, proposed or saved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub learned: Vec<crate::memory::Learned>,
    /// Sub-agent conversations of this answer (sub-agent mode).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subagents: Vec<SubAgent>,
    /// The orchestrator's own requests in sub-agent mode.
    #[serde(default, skip_serializing_if = "TokenUse::is_empty")]
    pub orchestrator: TokenUse,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct AnswerVersion {
    #[serde(default)]
    pub agent_actions: Vec<crate::agent_tools::Action>,
    #[serde(default)]
    pub agent_wire: Vec<serde_json::Value>,
    pub content: String,
    pub model_name: String,
    pub stats: Option<GenerationStats>,
    pub interrupted: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<ReplyBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subagents: Vec<SubAgent>,
    #[serde(default, skip_serializing_if = "TokenUse::is_empty")]
    pub orchestrator: TokenUse,
}
impl Message {
    pub fn new(role: &str, content: String) -> Self {
        Self {
            role: role.into(),
            content,
            interrupted: false,
            model_name: String::new(),
            stats: None,
            versions: vec![],
            version_index: 0,
            attachments: vec![],
            agent_actions: vec![],
            agent_wire: vec![],
            time: now(),
            reasoning: String::new(),
            blocks: Vec::new(),
            plan: false,
            learned: vec![],
            checkpoint: None,
            restored_from: None,
            subagents: vec![],
            orchestrator: TokenUse::default(),
        }
    }
    /// The sub-agent whose run is the last block and still going: what the
    /// agent streams now belongs to it.
    fn open_subagent(&mut self) -> Option<&mut SubAgent> {
        let Some(ReplyBlock::SubAgent { index, .. }) = self.blocks.last() else { return None };
        self.subagents.get_mut(*index).filter(|s| s.status == SubStatus::Running)
    }
    pub fn append_text(&mut self, chunk: &str) {
        if chunk.is_empty() { return; }
        if let Some(sub) = self.open_subagent() {
            let start = sub.content.len();
            sub.content.push_str(chunk);
            let end = sub.content.len();
            match sub.blocks.last_mut() {
                Some(ReplyBlock::Text(r)) => r.end = end,
                _ => sub.blocks.push(ReplyBlock::Text(start..end)),
            }
            return;
        }
        let start = self.content.len();
        self.content.push_str(chunk);
        let end = self.content.len();
        match self.blocks.last_mut() {
            Some(ReplyBlock::Text(r)) => r.end = end,
            _ => self.blocks.push(ReplyBlock::Text(start..end)),
        }
    }
    /// A streamed draft rejected by the agent must not survive as a successful answer.
    pub fn retract_draft(&mut self, suffix: &str) {
        if suffix.is_empty() || !self.content.ends_with(suffix) { return; }
        let end = self.content.len() - suffix.len();
        self.content.truncate(end);
        self.blocks.retain_mut(|block| {
            if let ReplyBlock::Text(r) = block {
                r.end = r.end.min(end);
                r.start < r.end
            } else { true }
        });
    }
    pub fn append_thinking(&mut self, chunk: &str) {
        if chunk.is_empty() { return; }
        if let Some(sub) = self.open_subagent() {
            let start = sub.reasoning.len();
            sub.reasoning.push_str(chunk);
            let end = sub.reasoning.len();
            match sub.blocks.last_mut() {
                Some(ReplyBlock::Thinking(r)) => r.end = end,
                _ => sub.blocks.push(ReplyBlock::Thinking(start..end)),
            }
            return;
        }
        let start = self.reasoning.len();
        self.reasoning.push_str(chunk);
        let end = self.reasoning.len();
        match self.blocks.last_mut() {
            Some(ReplyBlock::Thinking(r)) => r.end = end,
            _ => self.blocks.push(ReplyBlock::Thinking(start..end)),
        }
    }
    pub fn update_action(&mut self, action: crate::agent_tools::Action) {
        // A tool transitions from waiting to running to done in the same row.
        if let Some(existing) = self.agent_actions.iter_mut().rev().find(|a| a.id == action.id) {
            *existing = action;
            return;
        }
        let start = self.agent_actions.len();
        self.agent_actions.push(action);
        // A sub-agent's actions stay in the answer (changes panel, undo,
        // history) but show in its sub-chat, not in the answer's own cards.
        if self.open_subagent().is_some() {
            if let Some(ReplyBlock::SubAgent { index, actions }) = self.blocks.last_mut() {
                actions.end = start + 1;
                let sub = &mut self.subagents[*index];
                match sub.blocks.last_mut() {
                    Some(ReplyBlock::Tools(r)) => r.end = start + 1,
                    _ => sub.blocks.push(ReplyBlock::Tools(start..start + 1)),
                }
            }
            return;
        }
        match self.blocks.last_mut() {
            Some(ReplyBlock::Tools(r)) => r.end = start + 1,
            _ => self.blocks.push(ReplyBlock::Tools(start..start + 1)),
        }
    }
    pub fn subagent_event(&mut self, event: SubAgentEvent) {
        match event {
            SubAgentEvent::Start(sub) => {
                self.close_subagents(SubStatus::Stopped);
                let index = self.subagents.len();
                self.subagents.push(SubAgent { status: SubStatus::Running, ..sub });
                let at = self.agent_actions.len();
                self.blocks.push(ReplyBlock::SubAgent { index, actions: at..at });
            }
            SubAgentEvent::Turn(turn) => {
                if let Some(sub) = self.open_subagent() {
                    sub.turn = turn;
                }
            }
            SubAgentEvent::End { status, summary } => {
                if let Some(sub) = self.open_subagent() {
                    sub.status = if status == SubStatus::Running { SubStatus::Stopped } else { status };
                    sub.summary = summary;
                }
            }
            SubAgentEvent::Usage { worker, prompt, cached, output } => {
                match self.open_subagent() {
                    Some(sub) if worker => sub.tokens.add(prompt, cached, output),
                    _ => self.orchestrator.add(prompt, cached, output),
                }
            }
        }
    }
    /// A reply that ended (stopped, failed) while a sub-agent ran.
    pub fn close_subagents(&mut self, status: SubStatus) {
        for sub in self.subagents.iter_mut().filter(|s| s.status == SubStatus::Running) {
            sub.status = status;
        }
    }
    /// Imported data can lack ordering or contain stale offsets. Never slice
    /// partial characters or hide content in either case.
    pub fn reply_blocks(&self) -> std::borrow::Cow<'_, [ReplyBlock]> {
        use ReplyBlock::*;
        let mut next = [0; 4];
        let valid = self.blocks.iter().all(|block| {
            let (i, r, exists) = match block {
                Text(r) => (0, r, self.content.get(r.clone()).is_some()),
                Thinking(r) => (1, r, self.reasoning.get(r.clone()).is_some()),
                Tools(r) => (2, r, self.agent_actions.get(r.clone()).is_some()),
                SubAgent { index, actions } => {
                    // May hold no actions; its range continues the tools.
                    let ok = *index == next[3] && *index < self.subagents.len()
                        && actions.start == next[2] && actions.end >= actions.start && actions.end <= self.agent_actions.len();
                    if !ok { return false; }
                    next[3] += 1;
                    next[2] = actions.end;
                    return true;
                }
            };
            if !exists || r.is_empty() || r.start != next[i] { return false; }
            next[i] = r.end;
            true
        });
        if valid && next == [self.content.len(), self.reasoning.len(), self.agent_actions.len(), self.subagents.len()] {
            return std::borrow::Cow::Borrowed(&self.blocks);
        }
        let mut legacy = Vec::with_capacity(3 + self.subagents.len());
        if !self.reasoning.is_empty() { legacy.push(Thinking(0..self.reasoning.len())); }
        legacy.extend((0..self.subagents.len()).map(|index| SubAgent { index, actions: 0..0 }));
        if !self.agent_actions.is_empty() { legacy.push(Tools(0..self.agent_actions.len())); }
        if !self.content.is_empty() { legacy.push(Text(0..self.content.len())); }
        std::borrow::Cow::Owned(legacy)
    }
    pub fn save_version(&mut self) {
        let v = AnswerVersion {
            agent_actions: self.agent_actions.clone(),
            agent_wire: self.agent_wire.clone(),
            content: self.content.clone(),
            model_name: self.model_name.clone(),
            stats: self.stats.clone(),
            interrupted: self.interrupted,
            reasoning: self.reasoning.clone(),
            blocks: self.blocks.clone(),
            subagents: self.subagents.clone(),
            orchestrator: self.orchestrator,
        };
        if let Some(old) = self.versions.get_mut(self.version_index) {
            *old = v;
        } else {
            self.versions.push(v);
            self.version_index = self.versions.len() - 1;
        }
    }
    pub fn select_version(&mut self, index: usize) {
        if index >= self.versions.len() {
            return;
        }
        self.save_version();
        let v = self.versions[index].clone();
        self.content = v.content;
        self.model_name = v.model_name;
        self.stats = v.stats;
        self.interrupted = v.interrupted;
        self.agent_actions = v.agent_actions;
        self.agent_wire = v.agent_wire;
        self.reasoning = v.reasoning;
        self.blocks = v.blocks;
        self.subagents = v.subagents;
        self.orchestrator = v.orchestrator;
        self.version_index = index;
    }
    pub fn regenerate(&mut self, model_name: String) {
        self.save_version();
        self.version_index = self.versions.len();
        self.content.clear();
        self.reasoning.clear();
        self.blocks.clear();
        self.subagents.clear();
        self.orchestrator = TokenUse::default();
        self.model_name = model_name;
        self.stats = None;
        self.interrupted = false;
        self.agent_actions.clear();
        self.agent_wire.clear();
        self.time = now();
        self.save_version();
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Chat {
    pub id: u64,
    pub title: String,
    pub messages: Vec<Message>,
    pub draft: String,
    pub updated: u64,
    #[serde(default)]
    pub last_tokens: u64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub draft_attachments: Vec<crate::attachments::Attachment>,
    #[serde(default)]
    pub agent: crate::agent_tools::Config,
    /// First message of the history window last sent (kept stable for the engine cache).
    #[serde(default)]
    pub window_start: usize,
    /// Real/estimated prompt token ratio measured from server replies.
    #[serde(default = "default_token_scale")]
    pub token_scale: f32,
    /// Messages written while a reply was running; sent together when it ends.
    #[serde(default)]
    pub queued: Vec<Message>,
}
fn default_token_scale() -> f32 {
    1.0
}
impl Chat {
    pub fn new() -> Self {
        Self {
            id: now(),
            title: crate::i18n::tr("Новый разговор").into(),
            messages: vec![],
            draft: String::new(),
            updated: now(),
            last_tokens: 0,
            pinned: false,
            draft_attachments: vec![],
            agent: Default::default(),
            window_start: 0,
            token_scale: 1.0,
            queued: vec![],
        }
    }
    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        q.is_empty()
            || self.title.to_lowercase().contains(&q)
            || self.messages.iter().any(|m| {
                m.content.to_lowercase().contains(&q)
                    || m.attachments.iter().any(|a| {
                        a.name.to_lowercase().contains(&q) || a.text.to_lowercase().contains(&q)
                    })
            })
    }
    pub fn fork_before(&self, end: usize) -> Self {
        let mut fork = Self::new();
        fork.id = fork.id.max(self.id.saturating_add(1));
        fork.title = crate::lformat!("{} · ветка", "{} · branch", self.title);
        fork.messages = self.messages[..end.min(self.messages.len())].to_vec();
        fork.agent = self.agent.clone();
        fork
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub temperature: f32,
    pub max_tokens: u32,
    pub system_prompt: String,
    pub font_size: f32,
    pub top_p: f32,
    pub ui_scale: f32,
    pub transcript_width: f32,
    pub selected_model: String,
    pub idle_unload_minutes: u32,
    pub unload_on_exit: bool,
    pub theme: crate::theme::Theme,
    pub density: crate::theme::Density,
    pub language: crate::i18n::Language,
    /// Interface motion: fades, typing dots, progress line.
    pub animations: bool,
    /// Penalises tokens already present; Qwen's recommended 1.5 can make it switch language.
    pub presence_penalty: f32,
    /// How hard the model thinks before answering.
    #[serde(deserialize_with = "thinking_level_or_bool")]
    pub thinking: crate::model::ThinkingLevel,
    #[serde(default)]
    pub fast_navigation: bool,
    /// Keeps only the k most likely tokens at each step; higher keeps more variety.
    pub top_k: u32,
    /// Penalises tokens in proportion to how often they already appeared.
    pub frequency_penalty: f32,
    /// Context window chosen per LM Studio model key (Strata keeps it in its launch config).
    pub context_sizes: std::collections::BTreeMap<String, u64>,
    /// Which icon is drawn beside the model name in the chat.
    #[serde(alias = "skull_style", deserialize_with = "model_icon_or_number")]
    pub model_icon: crate::icons::ModelIcon,
    /// Whether the coding agent learns from checked solutions, and asks first.
    pub learning: crate::memory::Mode,
    /// Size of the icon beside the model name, in pixels.
    #[serde(alias = "skull_size")]
    pub model_icon_size: f32,
}
/// Reads the icon by name, or as the number an earlier build stored (0–3).
fn model_icon_or_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<crate::icons::ModelIcon, D::Error> {
    use crate::icons::ModelIcon;
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Number(n) => *ModelIcon::ALL.get(n.as_u64().unwrap_or(0) as usize).unwrap_or(&ModelIcon::Skull),
        other => serde_json::from_value(other).unwrap_or_default(),
    })
}
/// How hard the model thinks before answering. Strata's Qwen4 levels:
/// off, low, high (the model's own default) and xhigh.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ThinkingLevel {
    #[default]
    Off,
    Low,
    #[serde(alias = "Medium")]
    High,
    Max,
}
impl ThinkingLevel {
    pub const ALL: [Self; 4] = [Self::Off, Self::Low, Self::High, Self::Max];
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Выкл",
            Self::Low => "Низкий",
            Self::High => "Обычный",
            Self::Max => "Максимум",
        }
    }
    pub fn enabled(self) -> bool {
        !matches!(self, Self::Off)
    }
}
/// Reads the thinking level as a name, or as the bool an earlier build stored.
fn thinking_level_or_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ThinkingLevel, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Bool(true) => ThinkingLevel::High,
        serde_json::Value::Bool(false) => ThinkingLevel::Off,
        other => serde_json::from_value(other).unwrap_or_default(),
    })
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            temperature: 0.7,
            max_tokens: 2048,
            system_prompt: String::new(),
            font_size: 18.0,
            top_p: 0.8,
            ui_scale: 0.85,
            transcript_width: 0.0,
            selected_model: "strata-heretic".into(),
            idle_unload_minutes: 0,
            unload_on_exit: false,
            theme: crate::theme::Theme::default(),
            density: crate::theme::Density::default(),
            language: crate::i18n::Language::default(),
            animations: true,
            presence_penalty: 1.5,
            top_k: 20,
            frequency_penalty: 0.0,
            context_sizes: Default::default(),
            thinking: ThinkingLevel::default(),
            fast_navigation: false,
            model_icon: Default::default(),
            learning: Default::default(),
            model_icon_size: 22.0,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct ModelSettings {
    pub temperature: f32,
    pub top_p: f32,
    pub max_tokens: u32,
    pub system_prompt: String,
    #[serde(default = "default_presence_penalty")]
    pub presence_penalty: f32,
    #[serde(default = "default_top_k")]
    pub top_k: u32,
    #[serde(default = "default_frequency_penalty")]
    pub frequency_penalty: f32,
}
fn default_presence_penalty() -> f32 {
    1.5
}
fn default_top_k() -> u32 {
    20
}
fn default_frequency_penalty() -> f32 {
    0.0
}
impl ModelSettings {
    pub fn capture(s: &Settings) -> Self {
        Self {
            temperature: s.temperature,
            top_p: s.top_p,
            max_tokens: s.max_tokens,
            system_prompt: s.system_prompt.clone(),
            presence_penalty: s.presence_penalty,
            top_k: s.top_k,
            frequency_penalty: s.frequency_penalty,
        }
    }
    pub fn apply(&self, s: &mut Settings) {
        s.temperature = self.temperature;
        s.top_p = self.top_p;
        s.max_tokens = self.max_tokens;
        s.system_prompt = self.system_prompt.clone();
        s.presence_penalty = self.presence_penalty;
        s.top_k = self.top_k;
        s.frequency_penalty = self.frequency_penalty;
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerationStats {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub agent_steps: Vec<AgentTiming>,
    pub elapsed_s: f64,
    pub ttft_s: Option<f64>,
    pub output_tokens: Option<u64>,
    pub prompt_tokens: Option<u64>,
    pub cached_tokens: Option<u64>,
    pub tokens_per_s: Option<f64>,
    pub mean_tokens_per_s: Option<f64>,
    pub speed_source: String,
    pub prompt_per_s: Option<f64>,
    /// Earliest history turns left out to fit the context window.
    pub omitted_messages: Option<u64>,
    /// Message index the sent history began at.
    pub window_start: Option<u64>,
    /// Unscaled token estimate of the request, for calibration.
    pub estimate: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentTiming {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<u64>,
    pub name: String,
    pub seconds: f64,
    pub request: Option<RequestTiming>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RequestTiming {
    pub effort: ThinkingLevel,
    pub first_s: Option<f64>,
    pub input: Option<u64>,
    pub cached: Option<u64>,
    pub output: Option<u64>,
    pub rate: Option<f64>,
}
impl GenerationStats {
    /// Count only requests that reported both numbers; a missing measurement
    /// is different from a measured cache miss.
    pub fn agent_cache(&self) -> Option<(u64, u64)> {
        let mut totals = (0u64, 0u64);
        for r in self.agent_steps.iter().filter_map(|s| s.request.as_ref()) {
            if let (Some(input), Some(reused)) = (r.input, r.cached) {
                if reused <= input {
                    totals.0 += reused;
                    totals.1 += input;
                }
            }
        }
        (totals.1 > 0).then_some(totals)
    }

    pub fn merge(&mut self, other: &Self) {
        if !other.agent_steps.is_empty() {
            self.agent_steps.clone_from(&other.agent_steps);
        }
        if other.omitted_messages.is_some() {
            self.omitted_messages = other.omitted_messages;
        }
        if other.window_start.is_some() {
            self.window_start = other.window_start;
        }
        if other.estimate.is_some() {
            self.estimate = other.estimate;
        }
        if other.elapsed_s > 0.0 {
            self.elapsed_s = other.elapsed_s;
        }
        if other.ttft_s.is_some() {
            self.ttft_s = other.ttft_s;
        }
        if other.output_tokens.is_some() {
            self.output_tokens = other.output_tokens;
        }
        if other.prompt_tokens.is_some() {
            self.prompt_tokens = other.prompt_tokens;
        }
        if other.cached_tokens.is_some() {
            self.cached_tokens = other.cached_tokens;
        }
        if other.tokens_per_s.is_some() {
            self.tokens_per_s = other.tokens_per_s;
            self.speed_source = other.speed_source.clone();
        }
        if other.mean_tokens_per_s.is_some() {
            self.mean_tokens_per_s = other.mean_tokens_per_s;
        }
        if other.prompt_per_s.is_some() {
            self.prompt_per_s = other.prompt_per_s;
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    #[default]
    Gui,
    Tui,
}
#[derive(Serialize, Deserialize)]
pub struct Store {
    pub version: u32,
    pub chats: Vec<Chat>,
    pub active: u64,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub model_settings: BTreeMap<String, ModelSettings>,
    #[serde(default)]
    pub trash: Vec<Chat>,
    #[serde(default)]
    pub layout: crate::layout::Layout,
    #[serde(default)]
    pub window: crate::window_state::WindowState,
    #[serde(default)]
    pub last_mode: Mode,
}
impl Store {
    pub fn new() -> Self {
        let chat = Chat::new();
        Self {
            version: 1,
            active: chat.id,
            chats: vec![chat],
            settings: Settings::default(),
            model_settings: BTreeMap::new(),
            trash: vec![],
            layout: crate::layout::Layout::default(),
            window: crate::window_state::WindowState::default(),
            last_mode: Mode::default(),
        }
    }
    pub fn switch_settings(&mut self, key: String) {
        self.model_settings.insert(
            self.settings.selected_model.clone(),
            ModelSettings::capture(&self.settings),
        );
        let next = self
            .model_settings
            .get(&key)
            .cloned()
            .unwrap_or_else(|| ModelSettings::capture(&Settings::default()));
        next.apply(&mut self.settings);
        self.settings.selected_model = key;
    }
    pub fn insert_chat(&mut self, mut chat: Chat) {
        let largest = self
            .chats
            .iter()
            .chain(self.trash.iter())
            .map(|c| c.id)
            .max()
            .unwrap_or(0);
        chat.id = chat.id.max(largest.saturating_add(1));
        self.active = chat.id;
        self.chats.insert(0, chat);
    }
    pub fn delete_chat(&mut self, id: u64) {
        if let Some(i) = self.chats.iter().position(|c| c.id == id) {
            self.trash.push(self.chats.remove(i));
            if self.chats.is_empty() {
                self.insert_chat(Chat::new());
            }
            if self.active == id {
                self.active = self.chats[0].id;
            }
        }
    }
    pub fn restore_chat(&mut self) {
        if let Some(c) = self.trash.pop() {
            self.active = c.id;
            self.chats.insert(0, c);
        }
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        crate::storage::load(path)
    }
    pub fn save(&self, path: &Path) -> Result<(), String> {
        crate::storage::save(self, path)
    }
}

pub fn export_markdown(chat: &Chat) -> String {
    chat.messages
        .iter()
        .filter(|m| !m.content.is_empty() || !m.attachments.is_empty())
        .map(|m| {
            format!(
                "## {}\n\n{}\n\n",
                if m.role == "user" { "You" } else { "Assistant" },
                crate::attachments::request_text(m)
            )
        })
        .collect()
}

pub fn import_markdown(text: &str) -> Result<Chat, String> {
    let mut chat = Chat::new();
    let mut current: Option<Message> = None;
    let mut assistant_heading: Option<String> = None;
    let mut fence: Option<char> = None;
    for line in text.lines() {
        let trim = line.trim_start();
        let is_fence = trim.starts_with("```") || trim.starts_with("~~~");
        let heading = if fence.is_none() {
            line.strip_prefix("## ")
        } else {
            None
        };
        let role = heading.and_then(|h| {
            if h == "You" {
                Some("user")
            } else if assistant_heading.as_deref() == Some(h) {
                Some("assistant")
            } else if assistant_heading.is_none()
                && current.as_ref().is_some_and(|m| m.role == "user")
            {
                assistant_heading = Some(h.into());
                Some("assistant")
            } else {
                None
            }
        });
        if let Some(role) = role {
            if let Some(mut m) = current.take() {
                m.content = m.content.trim().into();
                chat.messages.push(m);
            }
            current = Some(Message::new(role, String::new()));
        } else if let Some(m) = current.as_mut() {
            m.content.push_str(line);
            m.content.push('\n');
        }
        if is_fence {
            let c = trim.chars().next().unwrap();
            if fence == Some(c) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(c);
            }
        }
    }
    if let Some(mut m) = current {
        m.content = m.content.trim().into();
        chat.messages.push(m);
    }
    if chat.messages.is_empty() {
        return Err("Нет сообщений. Нужен Markdown, экспортированный из Strata.".into());
    }
    chat.title = chat
        .messages
        .iter()
        .find(|m| m.role == "user")
        .map(|m| m.content.chars().take(42).collect())
        .unwrap_or_else(|| "Импортированный чат".into());
    Ok(chat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn old_history_migrates_without_losing_text_or_settings() {
        let s: Store = serde_json::from_str(r#"{"version":1,"active":7,"chats":[{"id":7,"title":"Привет","messages":[{"role":"assistant","content":"Старый ответ"}],"draft":"Черновик","updated":8}],"settings":{"temperature":1.26}}"#).unwrap();
        assert_eq!(s.chats[0].messages[0].content, "Старый ответ");
        assert_eq!(s.chats[0].draft, "Черновик");
        assert!(!s.chats[0].pinned);
        assert!(s.trash.is_empty());
        assert!(s.model_settings.is_empty());
        assert_eq!(s.settings.idle_unload_minutes, 0);
        assert!(!s.settings.unload_on_exit);
    }
    #[test]
    fn rejected_draft_leaves_earlier_text_and_valid_ranges() {
        let mut m = Message::new("assistant", String::new());
        m.append_text("Проверяю");
        m.append_text("\n\nЛожный");
        m.append_thinking("a");
        m.append_text(" ответ");
        m.retract_draft("\n\nЛожный ответ");
        m.append_text(" результат");
        assert_eq!(m.content, "Проверяю результат");
        assert_eq!(m.reply_blocks().as_ref(), m.blocks.as_slice());
    }
    #[test]
    fn missing_or_invalid_reply_order_preserves_all_content() {
        use ReplyBlock::*;
        let mut m = Message::new("assistant", "Да".into());
        m.reasoning = "ok".into();
        let legacy = [Thinking(0..2), Text(0..4)];
        assert_eq!(m.reply_blocks().as_ref(), legacy);
        m.blocks = vec![Text(0..1), Thinking(0..2), Text(1..4)];
        assert_eq!(m.reply_blocks().as_ref(), legacy);
        m.blocks = vec![Tools(0..10)];
        assert_eq!(m.reply_blocks().as_ref(), legacy);
    }
    #[test]
    fn answer_versions_survive_reload_and_selection() {
        let mut m = Message::new("assistant", "Первый".into());
        m.regenerate("Qwen".into());
        m.content = "Второй".into();
        m.save_version();
        let mut copy: Message = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(copy.versions.len(), 2);
        copy.select_version(0);
        assert_eq!(copy.content, "Первый");
        copy.select_version(1);
        assert_eq!(copy.content, "Второй");
        copy.regenerate("Qwen".into());
        copy.content = "Третий".into();
        copy.save_version();
        assert_eq!(copy.versions.len(), 3);
        copy.select_version(1);
        assert_eq!(copy.content, "Второй");
    }
    #[test]
    fn fork_preserves_original_and_gets_unique_id() {
        let mut s = Store::new();
        s.chats[0].messages = vec![
            Message::new("user", "Вопрос".into()),
            Message::new("assistant", "Ответ".into()),
            Message::new("user", "Продолжение".into()),
        ];
        s.chats[0].draft = "Неотправленный текст".into();
        let original = s.active;
        for _ in 0..3 {
            s.insert_chat(
                s.chats
                    .iter()
                    .find(|c| c.id == original)
                    .unwrap()
                    .fork_before(1),
            );
        }
        let c = s.chats.iter().find(|c| c.id == original).unwrap();
        assert_eq!(c.messages.len(), 3);
        assert_eq!(c.draft, "Неотправленный текст");
        let ids: std::collections::BTreeSet<_> = s.chats.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 4);
    }
    #[test]
    fn model_profiles_restore_only_generation_settings() {
        let mut s = Store::new();
        s.settings.temperature = 1.26;
        s.settings.system_prompt = "Русский".into();
        s.settings.ui_scale = 0.7;
        s.switch_settings("other".into());
        assert_eq!(s.settings.temperature, 0.7);
        assert_eq!(s.settings.ui_scale, 0.7);
        s.settings.temperature = 0.3;
        s.switch_settings("strata-heretic".into());
        assert_eq!(s.settings.temperature, 1.26);
        assert_eq!(s.settings.system_prompt, "Русский");
        s.switch_settings("other".into());
        assert_eq!(s.settings.temperature, 0.3);
    }
    #[test]
    fn delete_last_chat_can_be_undone_with_messages_and_draft() {
        let mut s = Store::new();
        let id = s.active;
        s.chats[0].draft = "draft".into();
        s.chats[0]
            .messages
            .push(Message::new("user", "hello".into()));
        s.delete_chat(id);
        assert!(!s.chats.is_empty());
        assert_ne!(s.active, id);
        s.restore_chat();
        assert_eq!(s.active, id);
        assert_eq!(s.chats[0].draft, "draft");
        assert_eq!(s.chats[0].messages[0].content, "hello");
    }
    #[test]
    fn search_matches_russian_message_content() {
        let mut c = Chat::new();
        c.messages
            .push(Message::new("assistant", "Привет, мир".into()));
        assert!(c.matches(" ПРИВЕТ "));
        assert!(!c.matches("xyz"));
    }
    #[test]
    fn old_settings_keep_new_top_p_default() {
        let s: Settings = serde_json::from_str(
            r#"{"temperature":0.4,"max_tokens":4096,"system_prompt":"Привет","font_size":18.0}"#,
        )
        .unwrap();
        assert_eq!(s.top_p, 0.8);
        assert_eq!(s.max_tokens, 4096);
    }
    #[test]
    fn import_keeps_sections_and_fenced_headings() {
        let c=import_markdown("## You\n\nПривет\n\n## qwen4\n\n## План\nОдин\n```md\n## You\n```\n\n## You\n\nПродолжи\n\n## qwen4\n\nХорошо").unwrap();
        assert_eq!(c.messages.len(), 4);
        assert!(c.messages[1].content.contains("## План"));
        assert!(c.messages[1].content.contains("## You"));
    }
    #[test]
    fn markdown_round_trip_preserves_russian() {
        let mut c = Chat::new();
        c.messages.push(Message::new("user", "Привет!".into()));
        c.messages
            .push(Message::new("assistant", "Добрый вечер.".into()));
        let copy = import_markdown(&export_markdown(&c)).unwrap();
        assert_eq!(copy.messages[1].content, "Добрый вечер.");
    }
    #[test]
    fn corrupt_store_is_not_overwritten() {
        let p = std::env::temp_dir().join(format!("strata-corrupt-{}.json", now()));
        fs::write(&p, "broken").unwrap();
        assert!(Store::load(&p).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "broken");
        fs::remove_file(p).unwrap();
    }
    #[test]
    fn presence_penalty_defaults_for_old_settings_and_is_kept_per_model() {
        let old: ModelSettings = serde_json::from_str(
            r#"{"temperature":0.7,"top_p":0.8,"max_tokens":2048,"system_prompt":""}"#,
        )
        .unwrap();
        assert_eq!(old.presence_penalty, 1.5);
        assert_eq!(old.top_k, 20);
        assert_eq!(old.frequency_penalty, 0.0);
        let old: Settings = serde_json::from_str(r#"{"temperature":0.5}"#).unwrap();
        assert_eq!(old.presence_penalty, 1.5);
        assert_eq!(old.top_k, 20);
        assert_eq!(old.frequency_penalty, 0.0);
        assert_eq!(old.thinking, ThinkingLevel::Off);
        for (saved, level) in [("true", ThinkingLevel::High), ("false", ThinkingLevel::Off), ("\"Medium\"", ThinkingLevel::High), ("\"Max\"", ThinkingLevel::Max), ("\"Bogus\"", ThinkingLevel::Off)] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"thinking":{saved}}}"#)).unwrap();
            assert_eq!(s.thinking, level, "{saved}");
        }
        let mut store = Store::new();
        let first = store.settings.selected_model.clone();
        store.settings.presence_penalty = 0.6;
        store.switch_settings("lms:other".into());
        assert_eq!(store.settings.presence_penalty, 1.5);
        store.settings.presence_penalty = 1.0;
        store.switch_settings(first);
        assert_eq!(store.settings.presence_penalty, 0.6);
    }
}
