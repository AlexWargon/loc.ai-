//! The task's state, kept in Rust: the goal, the steps and their statuses.
//! The model never has to remember any of it; it gets a slice of it per
//! request.
use serde_json::Value;
use std::collections::BTreeSet;

/// Steps in one plan, at most.
pub const MAX_STEPS: usize = 7;
/// Runs of one step, the first included. Each retry knows what the
/// earlier attempts did and why they failed (`TaskStep::history`).
pub const MAX_ATTEMPTS: usize = 3;
/// A step that keeps making progress (it ran out of turns, its changes
/// kept) may get this many attempts.
pub const MAX_RESUMED_ATTEMPTS: usize = 4;
/// Longest record of one attempt a retry gets, in characters.
const HISTORY_CHARS: usize = 1800;
/// Notes from earlier steps every later worker gets, newest kept.
const MAX_LESSONS: usize = 16;
/// Rules of the task one step lists, at most.
const MAX_RULES: usize = 10;
/// Compiler errors a kept attempt may leave for the next one to fix.
pub const RESUMABLE_ERRORS: usize = 3;
/// How many times a step's parts may be split again.
pub const MAX_SPLIT_DEPTH: usize = 1;
/// How the goal of a step made from a review starts: such steps are never
/// merged as repeats, their goals share this text.
pub const FIX_GOAL: &str = "Fix what the review";
/// Share of the shorter goal's words the longer one must have for the two
/// to count as the same step.
const SAME_STEP: f64 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStatus {
    Pending,
    InProgress,
    Done,
    Failed,
    Blocked,
}
impl StepStatus {
    pub fn finished(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Blocked)
    }
    pub fn mark(self) -> &'static str {
        match self {
            Self::Pending => "·",
            Self::InProgress => "▶",
            Self::Done => "✓",
            Self::Failed => "✗",
            Self::Blocked => "⛔",
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in progress",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
        }
    }
}

/// What a worker leaves behind: all the orchestrator learns of its run.
#[derive(Clone, Debug, PartialEq)]
pub struct StepSummary {
    pub status: StepStatus,
    /// Files the worker really changed (from its tool results, not its words).
    pub files_changed: Vec<String>,
    /// What was done, in a sentence or two.
    pub result: String,
    /// Errors or blockers still open.
    pub remaining: Vec<String>,
    pub turns: usize,
    /// The user denied an action: retrying would only ask again.
    pub denied: bool,
    /// It ran out of turns or context, not into a wall: a next attempt can
    /// go on from its changes.
    pub exhausted: bool,
    /// Whether its edits compile, by the last cargo check (None: no edit or
    /// no check).
    pub compiles: Option<bool>,
    /// Compiler errors of the last check when it failed.
    pub errors: usize,
    /// What the worker did, turn by turn, as Rust saw it (reads, edits and
    /// their checks, commands): for the next attempt, not from its words.
    pub journal: Vec<String>,
    /// What the worker says later steps must know: names it made, where
    /// things are, pitfalls it hit.
    pub notes: Vec<String>,
}
impl StepSummary {
    pub fn new(status: StepStatus, result: impl Into<String>) -> Self {
        Self { status, files_changed: vec![], result: result.into(), remaining: vec![], turns: 0, denied: false, exhausted: false, compiles: None, errors: 0, journal: vec![], notes: vec![] }
    }
    /// A step that ran out of turns with its changes compiling, or nearly:
    /// worth going on from rather than starting again.
    pub fn resumable(&self) -> bool {
        self.exhausted && !self.files_changed.is_empty() && (self.compiles != Some(false) || (1..=RESUMABLE_ERRORS).contains(&self.errors))
    }
    /// The short failure text a retry gets.
    pub fn failure(&self) -> String {
        let mut text = crate::agent_tools::clipped(self.result.trim(), 400);
        for line in self.remaining.iter().take(6) {
            text.push_str("\n- ");
            text.push_str(&crate::agent_tools::clipped(line, 240));
        }
        text
    }
}

/// A step as the orchestrator proposes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub goal: String,
    /// The checkable criterion: when this holds, the step is done.
    pub done_when: String,
    /// Files the step is likely to touch or need.
    pub files: Vec<String>,
    /// The tests step: tests of the task's rules, written before the code;
    /// the later steps must make them pass and may not change them.
    pub tests: bool,
    /// The task's exact rules, names and values this step implements,
    /// copied from the task: the worker checks each before it finishes.
    pub rules: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskStep {
    pub id: usize,
    pub goal: String,
    pub done_when: String,
    pub files: Vec<String>,
    pub status: StepStatus,
    pub attempts: usize,
    pub last_failure: Option<String>,
    /// The orchestrator's advice for the next attempt.
    pub hint: Option<String>,
    pub summary: Option<StepSummary>,
    /// 0 for a planned step, 1 for a part of a split one.
    pub depth: usize,
    /// Files an earlier attempt changed and left in place for this one.
    pub kept: Vec<String>,
    pub tests: bool,
    pub rules: Vec<String>,
    /// One record per failed attempt: how it ended and what it did.
    pub history: Vec<String>,
}

impl TaskStep {
    /// Another attempt is allowed: within the normal limit, or a little
    /// past it while every attempt leaves work to go on from.
    pub fn can_retry(&self) -> bool {
        let resumable = self.summary.as_ref().is_some_and(StepSummary::resumable);
        self.attempts < MAX_ATTEMPTS || (resumable && self.attempts < MAX_RESUMED_ATTEMPTS)
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlanState {
    pub goal: String,
    pub steps: Vec<TaskStep>,
    /// Every file a worker changed in this task.
    pub touched_files: BTreeSet<String>,
    /// The snapshot before the whole task.
    pub checkpoint: Option<String>,
    /// The snapshot before the step in progress, for its rollback.
    pub step_checkpoint: Option<String>,
    /// The last failure in the task, short.
    pub last_failure: Option<String>,
    /// Notes the workers left for the later steps, oldest first.
    pub lessons: Vec<String>,
    next_id: usize,
}

impl PlanState {
    pub fn new(goal: impl Into<String>, drafts: Vec<Draft>) -> Self {
        let mut plan = Self { goal: goal.into(), ..Default::default() };
        let steps = drafts.into_iter().map(|d| plan.step(d, 0)).collect();
        plan.steps = steps;
        plan
    }
    fn step(&mut self, draft: Draft, depth: usize) -> TaskStep {
        self.next_id += 1;
        TaskStep {
            id: self.next_id,
            goal: draft.goal,
            done_when: draft.done_when,
            files: draft.files,
            status: StepStatus::Pending,
            attempts: 0,
            last_failure: None,
            hint: None,
            summary: None,
            depth,
            kept: vec![],
            tests: draft.tests,
            rules: draft.rules,
            history: vec![],
        }
    }
    fn index(&self, id: usize) -> Result<usize, String> {
        self.steps.iter().position(|s| s.id == id).ok_or_else(|| format!("no step {id}"))
    }
    pub fn get(&self, id: usize) -> Option<&TaskStep> {
        self.steps.iter().find(|s| s.id == id)
    }
    /// Position of the step in the plan, from 1, and the plan's length.
    pub fn position(&self, id: usize) -> (usize, usize) {
        (self.index(id).map_or(0, |i| i + 1), self.steps.len())
    }
    /// The first step still to do.
    pub fn next_pending(&self) -> Option<usize> {
        self.steps.iter().find(|s| s.status == StepStatus::Pending).map(|s| s.id)
    }
    pub fn in_progress(&self) -> Option<usize> {
        self.steps.iter().find(|s| s.status == StepStatus::InProgress).map(|s| s.id)
    }
    pub fn all_done(&self) -> bool {
        !self.steps.is_empty() && self.steps.iter().all(|s| s.status == StepStatus::Done)
    }
    pub fn done_count(&self) -> usize {
        self.steps.iter().filter(|s| s.status == StepStatus::Done).count()
    }

    /// Pending → InProgress. One step at a time.
    pub fn start(&mut self, id: usize, checkpoint: Option<String>) -> Result<(), String> {
        if let Some(other) = self.in_progress() {
            return Err(format!("step {other} is still in progress"));
        }
        let i = self.index(id)?;
        let step = &mut self.steps[i];
        if step.status != StepStatus::Pending {
            return Err(format!("step {id} is {}, not pending", step.status.word()));
        }
        step.status = StepStatus::InProgress;
        self.step_checkpoint = checkpoint;
        Ok(())
    }
    /// InProgress → Done, Failed or Blocked, by the worker's summary.
    pub fn finish(&mut self, id: usize, mut summary: StepSummary) -> Result<(), String> {
        let i = self.index(id)?;
        let step = &mut self.steps[i];
        // What an earlier attempt left in place is this step's change too.
        for (n, file) in step.kept.iter().enumerate() {
            if !summary.files_changed.contains(file) {
                summary.files_changed.insert(n.min(summary.files_changed.len()), file.clone());
            }
        }
        if step.status != StepStatus::InProgress {
            return Err(format!("step {id} is {}, not in progress", step.status.word()));
        }
        if !summary.status.finished() {
            return Err(format!("a step cannot end {}", summary.status.word()));
        }
        step.status = summary.status;
        step.attempts += 1;
        let at = i + 1;
        for note in summary.notes.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
            let line = format!("step {at}: {}", crate::agent_tools::clipped(note, 240));
            if !self.lessons.contains(&line) {
                self.lessons.push(line);
            }
        }
        if self.lessons.len() > MAX_LESSONS {
            self.lessons.drain(..self.lessons.len() - MAX_LESSONS);
        }
        let step = &mut self.steps[i];
        self.touched_files.extend(summary.files_changed.iter().cloned());
        if summary.status != StepStatus::Done {
            let failure = summary.failure();
            let mut record = format!("Attempt {} ended {} after {} turn(s): {failure}", step.attempts, summary.status.word(), summary.turns);
            if !summary.journal.is_empty() {
                record.push_str("\nWhat it did:\n");
                record.push_str(&summary.journal.join("\n"));
            }
            step.history.push(crate::agent_tools::clipped(&record, HISTORY_CHARS));
            step.last_failure = Some(failure.clone());
            self.last_failure = Some(failure);
        }
        step.summary = Some(summary);
        Ok(())
    }
    /// Test files written by a finished tests step: fixed for the later steps.
    pub fn protected_files(&self) -> Vec<String> {
        self.steps
            .iter()
            .filter(|s| s.tests && s.status == StepStatus::Done)
            .filter_map(|s| s.summary.as_ref())
            .flat_map(|s| s.files_changed.iter().filter(|f| super::verify::is_test_file(f)).cloned())
            .collect()
    }
    /// Failed or Blocked → Pending again, with the orchestrator's hint.
    pub fn retry(&mut self, id: usize, hint: Option<String>) -> Result<(), String> {
        let i = self.index(id)?;
        let step = &mut self.steps[i];
        if !matches!(step.status, StepStatus::Failed | StepStatus::Blocked) {
            return Err(format!("step {id} is {}: only a failed step is retried", step.status.word()));
        }
        if !step.can_retry() {
            return Err(format!("step {id} already ran {} times", step.attempts));
        }
        step.status = StepStatus::Pending;
        step.hint = hint.filter(|h| !h.trim().is_empty());
        Ok(())
    }
    /// Before a retry that goes on from the failed attempt: its changes
    /// stay, and the next attempt is told so.
    pub fn keep(&mut self, id: usize) {
        if let Ok(i) = self.index(id) {
            let step = &mut self.steps[i];
            step.kept = step.summary.as_ref().map(|s| s.files_changed.clone()).unwrap_or_default();
        }
    }
    /// The files a kept attempt changed, handed to the step that goes on.
    pub fn keep_files(&mut self, id: usize, files: Vec<String>) {
        if let Ok(i) = self.index(id) {
            self.steps[i].kept = files;
        }
    }
    /// Replaces a failed step with 2–4 smaller ones in its place. They keep
    /// its failure so the first of them knows what went wrong.
    pub fn split(&mut self, id: usize, parts: Vec<Draft>) -> Result<Vec<usize>, String> {
        let i = self.index(id)?;
        let step = self.steps[i].clone();
        if !matches!(step.status, StepStatus::Failed | StepStatus::Blocked) {
            return Err(format!("step {id} is {}: only a failed step is split", step.status.word()));
        }
        if step.depth >= MAX_SPLIT_DEPTH {
            return Err(format!("step {id} is already a part of a split step"));
        }
        if !(2..=4).contains(&parts.len()) {
            return Err("split a step into 2 to 4 parts".into());
        }
        if self.steps.len() - 1 + parts.len() > MAX_STEPS + 3 {
            return Err("the plan would grow too long".into());
        }
        let mut new: Vec<TaskStep> = parts.into_iter().map(|d| self.step(d, step.depth + 1)).collect();
        new[0].last_failure = step.last_failure.clone();
        new[0].history = step.history.clone();
        let ids = new.iter().map(|s| s.id).collect();
        self.steps.splice(i..=i, new);
        Ok(ids)
    }

    /// Steps added at the end, past the plan's limit: the fixes a review
    /// of the finished task asks for.
    pub fn append(&mut self, drafts: Vec<Draft>) -> Vec<usize> {
        let at = self.steps.len();
        self.insert_at(at, drafts)
    }
    /// Steps put right after another one, past the plan's limit: the fixes
    /// for a failed step come before the steps that build on it.
    pub fn insert_after(&mut self, id: usize, drafts: Vec<Draft>) -> Vec<usize> {
        let at = self.index(id).map_or(self.steps.len(), |i| i + 1);
        self.insert_at(at, drafts)
    }
    fn insert_at(&mut self, at: usize, drafts: Vec<Draft>) -> Vec<usize> {
        let new: Vec<TaskStep> = drafts.into_iter().map(|d| self.step(d, 0)).collect();
        let ids = new.iter().map(|s| s.id).collect();
        self.steps.splice(at..at, new);
        ids
    }

    /// A pending step that repeats an earlier pending one (the planner
    /// wrote it twice, or a split made a part of a later step) is dropped;
    /// its rules and files go to the earlier one. The goals dropped.
    pub fn dedupe(&mut self) -> Vec<String> {
        let mut dropped = vec![];
        let mut j = 1;
        while j < self.steps.len() {
            let same = (0..j).find(|&i| {
                let (a, b) = (&self.steps[i], &self.steps[j]);
                a.status == StepStatus::Pending && b.status == StepStatus::Pending && a.tests == b.tests && same_step(&a.goal, &b.goal)
            });
            let Some(i) = same else {
                j += 1;
                continue;
            };
            let gone = self.steps.remove(j);
            let keeper = &mut self.steps[i];
            for rule in gone.rules {
                if keeper.rules.len() < MAX_RULES && !keeper.rules.contains(&rule) {
                    keeper.rules.push(rule);
                }
            }
            for file in gone.files {
                if keeper.files.len() < 6 && !keeper.files.contains(&file) {
                    keeper.files.push(file);
                }
            }
            dropped.push(gone.goal);
        }
        dropped
    }

    /// The step's changes were undone: its files no longer count as touched.
    pub fn rolled_back(&mut self, id: usize) {
        if let Ok(i) = self.index(id) {
            self.steps[i].kept.clear();
            if let Some(summary) = &mut self.steps[i].summary {
                if !summary.files_changed.is_empty() {
                    summary.files_changed.clear();
                    summary.result.push_str(" [rolled back]");
                }
            }
        }
        self.touched_files = self
            .steps
            .iter()
            .filter_map(|s| s.summary.as_ref())
            .flat_map(|s| s.files_changed.iter().cloned())
            .collect();
    }

    /// The plan as the orchestrator sees it: one line per step, no history.
    pub fn render(&self) -> String {
        let mut out = format!("Goal: {}\n", crate::agent_tools::clipped(&self.goal, 600));
        for (n, s) in self.steps.iter().enumerate() {
            out.push_str(&format!("{}. [{}] {} (done when: {})", n + 1, s.status.word(), s.goal, s.done_when));
            if let Some(summary) = &s.summary {
                out.push_str(&format!(" — {}", crate::agent_tools::clipped(summary.result.trim(), 240)));
                if !summary.files_changed.is_empty() {
                    out.push_str(&format!(" [files: {}]", summary.files_changed.join(", ")));
                }
            }
            out.push('\n');
        }
        out
    }
    /// One line per finished step, for the next worker.
    pub fn completed(&self) -> String {
        self.steps
            .iter()
            .filter(|s| s.status == StepStatus::Done)
            .map(|s| {
                let result = s.summary.as_ref().map(|x| crate::agent_tools::clipped(x.result.trim(), 200)).unwrap_or_default();
                format!("- {}: {result}", s.goal)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The words a goal is compared by: lower case, plurals made singular,
/// short and filler words left out (numbers stay: part 1 is not part 2).
fn goal_words(goal: &str) -> BTreeSet<String> {
    const FILLER: [&str; 21] = ["src", "and", "the", "with", "for", "into", "from", "that", "this", "its", "are", "all", "each", "per", "via", "using", "use", "then", "also", "not", "any"];
    goal.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| (w.chars().count() >= 3 || (!w.is_empty() && w.chars().all(|c| c.is_ascii_digit()))) && !FILLER.contains(w))
        .map(|w| {
            if let Some(stem) = w.strip_suffix("ies") {
                format!("{stem}y")
            } else if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") {
                w[..w.len() - 1].to_string()
            } else {
                w.to_string()
            }
        })
        .collect()
}

/// Two goals for the same work: nearly every word of the shorter one is in
/// the longer one. Tests of a thing are not the thing; review fixes and
/// goals of a few words are never the same.
fn same_step(a: &str, b: &str) -> bool {
    if a.starts_with(FIX_GOAL) || b.starts_with(FIX_GOAL) {
        return false;
    }
    let (x, y) = (goal_words(a), goal_words(b));
    if x.contains("test") != y.contains("test") {
        return false;
    }
    if x == y && !x.is_empty() {
        return true;
    }
    let shorter = x.len().min(y.len());
    shorter >= 4 && x.intersection(&y).count() as f64 >= SAME_STEP * shorter as f64
}

/// The JSON object in a reply: inside a ```json fence, or the outermost
/// braces. Models often wrap it in prose.
pub fn json_in(text: &str) -> Result<Value, String> {
    let text = text.trim();
    let body = match text.find("```") {
        Some(start) => {
            let rest = &text[start + 3..];
            let rest = rest.strip_prefix("json").unwrap_or(rest);
            &rest[..rest.find("```").unwrap_or(rest.len())]
        }
        None => text,
    };
    // An object first: a "[1]" in the prose must not win over the plan.
    let mut error = "no JSON object in the answer".to_string();
    for (open, close) in [('{', '}'), ('[', ']')] {
        let (Some(start), Some(end)) = (body.find(open), body.rfind(close)) else { continue };
        if end < start {
            continue;
        }
        let candidate = &body[start..=end];
        match serde_json::from_str(candidate).or_else(|_| serde_json::from_str(&super::output::without_trailing_commas(candidate))) {
            Ok(value) => return Ok(value),
            Err(e) => error = format!("the JSON does not parse: {e}"),
        }
    }
    Err(error)
}

fn text_field(item: &Value, keys: &[&str]) -> String {
    keys.iter().find_map(|k| item[*k].as_str()).unwrap_or("").trim().to_string()
}

/// `fallback`: for a split, the criteria of parts that name none (the
/// last part gets the split step's own).
fn drafts(items: &[Value], fallback: Option<(&str, &str)>) -> Result<Vec<Draft>, String> {
    let mut out = vec![];
    for (n, item) in items.iter().enumerate() {
        let goal = if let Some(text) = item.as_str() { text.trim().to_string() } else { text_field(item, &["goal", "step", "title", "description"]) };
        if goal.is_empty() {
            return Err(format!("step {} has no goal", n + 1));
        }
        let mut done_when = text_field(item, &["done_when", "done", "check", "criterion", "done_when_check", "verify"]);
        if done_when.is_empty() {
            if let Some((part, whole)) = fallback {
                done_when = if n + 1 == items.len() { whole } else { part }.to_string();
            }
        }
        if done_when.is_empty() {
            return Err(format!("step {} has no done_when: say how to check it is finished (for example: cargo check passes)", n + 1));
        }
        let files = item["files"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).map(|s| s.trim().replace('\\', "/")).filter(|s| !s.is_empty()).take(6).collect())
            .unwrap_or_default();
        out.push(Draft {
            goal: crate::agent_tools::clipped(&goal, 500),
            done_when: crate::agent_tools::clipped(&done_when, 300),
            files,
            tests: item["tests"].as_bool().unwrap_or(false),
            rules: item["rules"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).take(MAX_RULES).map(|s| crate::agent_tools::clipped(s, 240)).collect())
                .unwrap_or_default(),
        });
    }
    Ok(out)
}

/// The plan in the orchestrator's answer: `{"steps":[{"goal","done_when","files"}]}`.
pub fn parse_plan(text: &str) -> Result<Vec<Draft>, String> {
    let value = json_in(text)?;
    let items = value["steps"].as_array().or_else(|| value.as_array()).ok_or("expected {\"steps\": [...]}")?;
    if items.is_empty() {
        return Err("the plan has no steps".into());
    }
    if items.len() > MAX_STEPS {
        return Err(format!("the plan has {} steps; use at most {MAX_STEPS}", items.len()));
    }
    drafts(items, None)
}

/// The planner's `{"direct": "why"}`: no plan, the ordinary agent takes it.
pub fn direct_in(text: &str) -> Option<String> {
    let value = json_in(text).ok()?;
    if value.get("steps").is_some() {
        return None;
    }
    match &value["direct"] {
        Value::String(why) => Some(why.trim().to_string()),
        Value::Bool(true) => Some(text_field(&value, &["reason", "why"])),
        _ => None,
    }
}

/// What the orchestrator does after a step that did not get done.
#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    /// Run the step again from its checkpoint, with advice.
    Retry { hint: String },
    /// Replace it with smaller steps.
    Split(Vec<Draft>),
    /// Keep what it did and go on with the next step.
    Next { reason: String },
    /// Stop the task.
    Fail { reason: String },
}

/// `criteria`: what a split's parts are checked by when they name nothing:
/// (an inner part, the last part).
pub fn parse_decision(text: &str, criteria: (&str, &str)) -> Result<Decision, String> {
    let value = json_in(text)?;
    let reason = text_field(&value, &["hint", "reason", "why"]);
    match value["action"].as_str().unwrap_or("").trim().to_lowercase().as_str() {
        "retry" => Ok(Decision::Retry { hint: reason }),
        "split" => {
            let items = value["steps"].as_array().ok_or("split needs \"steps\": [...]")?;
            if !(2..=4).contains(&items.len()) {
                return Err("split needs 2 to 4 steps".into());
            }
            Ok(Decision::Split(drafts(items, Some(criteria))?))
        }
        "next" | "skip" | "continue" => Ok(Decision::Next { reason }),
        "fail" | "stop" | "abort" => Ok(Decision::Fail { reason }),
        other => Err(format!("unknown action \"{other}\": use retry, split, next or fail")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draft(goal: &str) -> Draft {
        Draft { goal: goal.into(), done_when: "cargo check passes".into(), ..Default::default() }
    }
    fn plan(n: usize) -> PlanState {
        PlanState::new("goal", (1..=n).map(|i| draft(&format!("step {i}"))).collect())
    }

    #[test]
    fn steps_go_pending_in_progress_done_one_at_a_time() {
        let mut p = plan(2);
        assert_eq!(p.next_pending(), Some(1));
        p.start(1, Some("c1".into())).unwrap();
        assert_eq!(p.step_checkpoint.as_deref(), Some("c1"));
        assert!(p.start(2, None).unwrap_err().contains("still in progress"));
        assert!(p.retry(1, None).is_err(), "a running step is not retried");
        let mut summary = StepSummary::new(StepStatus::Done, "added X");
        summary.files_changed = vec!["src/x.rs".into()];
        p.finish(1, summary).unwrap();
        assert!(p.finish(1, StepSummary::new(StepStatus::Done, "")).is_err(), "finished twice");
        assert!(p.start(1, None).is_err(), "a done step does not start again");
        assert_eq!(p.next_pending(), Some(2));
        p.start(2, None).unwrap();
        assert!(p.finish(2, StepSummary::new(StepStatus::Pending, "")).is_err());
        p.finish(2, StepSummary::new(StepStatus::Done, "ok")).unwrap();
        assert!(p.all_done());
        assert_eq!(p.touched_files.iter().collect::<Vec<_>>(), ["src/x.rs"]);
        assert!(p.render().contains("1. [done] step 1"));
        assert!(p.completed().contains("added X"));
    }

    #[test]
    fn a_failed_step_is_retried_with_its_failure_until_the_attempt_limit() {
        let mut p = plan(1);
        p.start(1, None).unwrap();
        let mut failed = StepSummary::new(StepStatus::Failed, "cargo check fails");
        failed.remaining = vec!["src/a.rs: error[E0308]: mismatched types".into()];
        p.finish(1, failed).unwrap();
        let step = p.get(1).unwrap();
        assert!(step.last_failure.as_deref().unwrap().contains("E0308"));
        assert_eq!(p.last_failure, step.last_failure);
        p.retry(1, Some("read the signature first".into())).unwrap();
        assert_eq!(p.get(1).unwrap().status, StepStatus::Pending);
        assert_eq!(p.get(1).unwrap().hint.as_deref(), Some("read the signature first"));
        assert!(p.get(1).unwrap().last_failure.is_some(), "the retry still knows what failed");
        p.start(1, None).unwrap();
        let mut second = StepSummary::new(StepStatus::Blocked, "still");
        second.journal = vec!["turn 1: edited src/a.rs (X is needed) → does not compile: E0599".into()];
        p.finish(1, second).unwrap();
        let history = &p.get(1).unwrap().history;
        assert_eq!(history.len(), 2, "every attempt is kept, not only the last");
        assert!(history[0].starts_with("Attempt 1 ended failed") && history[0].contains("E0308"));
        assert!(history[1].contains("Attempt 2 ended blocked") && history[1].contains("What it did:\nturn 1: edited src/a.rs"));
        p.retry(1, None).unwrap();
        p.start(1, None).unwrap();
        p.finish(1, StepSummary::new(StepStatus::Failed, "and again")).unwrap();
        assert!(p.retry(1, None).unwrap_err().contains("already ran 3 times"));
    }

    #[test]
    fn rules_come_with_the_plan_and_notes_reach_the_later_steps() {
        let steps = parse_plan(r#"{"steps":[{"goal":"a","done_when":"x","rules":["zombie: 6 HP"," ",""]},{"goal":"b","done_when":"y"}]}"#).unwrap();
        assert_eq!(steps[0].rules, ["zombie: 6 HP"]);
        assert!(steps[1].rules.is_empty());
        let mut p = PlanState::new("task", steps);
        p.start(1, None).unwrap();
        let mut summary = StepSummary::new(StepStatus::Done, "ok");
        summary.notes = vec!["Game::render is a method".into(), "  ".into()];
        p.finish(1, summary).unwrap();
        assert_eq!(p.lessons, ["step 1: Game::render is a method"]);
        let ids = p.append(vec![draft("fix")]);
        assert_eq!(p.position(ids[0]), (3, 3), "a fix goes after the plan");
    }

    #[test]
    fn a_failed_step_splits_in_place_once() {
        let mut p = plan(3);
        p.start(1, None).unwrap();
        p.finish(1, StepSummary::new(StepStatus::Done, "")).unwrap();
        p.start(2, None).unwrap();
        p.finish(2, StepSummary::new(StepStatus::Failed, "too big")).unwrap();
        assert!(p.split(2, vec![draft("only one")]).is_err());
        let ids = p.split(2, vec![draft("2a"), draft("2b")]).unwrap();
        let goals: Vec<_> = p.steps.iter().map(|s| s.goal.as_str()).collect();
        assert_eq!(goals, ["step 1", "2a", "2b", "step 3"]);
        assert_eq!(p.next_pending(), Some(ids[0]));
        assert_eq!(p.get(ids[0]).unwrap().last_failure.as_deref(), Some("too big"));
        p.start(ids[0], None).unwrap();
        p.finish(ids[0], StepSummary::new(StepStatus::Failed, "again")).unwrap();
        assert!(p.split(ids[0], vec![draft("x"), draft("y")]).unwrap_err().contains("already a part"));
        assert!(p.split(1, vec![draft("x"), draft("y")]).is_err(), "a done step is not split");
    }

    #[test]
    fn plans_and_decisions_parse_from_prose_and_fences_and_reject_bad_ones() {
        let text = "Here is the plan:\n```json\n{\"steps\":[{\"goal\":\"Add X to Y\",\"done_when\":\"cargo check passes\",\"files\":[\"src\\\\y.rs\"]},]}\n```";
        let steps = parse_plan(text).unwrap();
        assert_eq!(steps, vec![Draft { goal: "Add X to Y".into(), done_when: "cargo check passes".into(), files: vec!["src/y.rs".into()], ..Default::default() }]);
        assert!(parse_plan("{\"steps\":[{\"goal\":\"a\"}]}").unwrap_err().contains("done_when"));
        assert!(parse_plan("no json").is_err());
        let many: Vec<Value> = (0..8).map(|i| serde_json::json!({"goal":i.to_string(),"done_when":"x"})).collect();
        assert!(parse_plan(&serde_json::json!({ "steps": many }).to_string()).unwrap_err().contains("at most 7"));
        assert_eq!(parse_decision("{\"action\":\"retry\",\"hint\":\"h\"}", ("p", "w")).unwrap(), Decision::Retry { hint: "h".into() });
        assert_eq!(parse_decision("ok {\"action\":\"FAIL\",\"reason\":\"r\"}", ("p", "w")).unwrap(), Decision::Fail { reason: "r".into() });
        assert!(matches!(parse_decision("{\"action\":\"split\",\"steps\":[{\"goal\":\"a\",\"done_when\":\"b\"},{\"goal\":\"c\",\"done_when\":\"d\"}]}", ("p", "w")).unwrap(), Decision::Split(s) if s.len() == 2));
        assert!(parse_decision("{\"action\":\"dance\"}", ("p", "w")).is_err());
        assert_eq!(direct_in("```json\n{\"direct\":\"a question about running it\"}\n```").as_deref(), Some("a question about running it"));
        assert_eq!(direct_in("{\"direct\":true,\"reason\":\"a build\"}").as_deref(), Some("a build"));
        assert!(direct_in("{\"steps\":[{\"goal\":\"a\",\"done_when\":\"b\"}],\"direct\":false}").is_none());
        // A split whose parts name no criterion: the planner forgot them, the
        // task should not end over it.
        let parts = parse_decision("{\"action\":\"split\",\"steps\":[{\"goal\":\"a\"},{\"goal\":\"b\"},{\"goal\":\"c\",\"verify\":\"test c\"}]}", ("cargo check passes", "the step's own")).unwrap();
        let Decision::Split(parts) = parts else { panic!() };
        assert_eq!(parts.iter().map(|d| d.done_when.as_str()).collect::<Vec<_>>(), ["cargo check passes", "cargo check passes", "test c"]);
        let parts = parse_decision("{\"action\":\"split\",\"steps\":[{\"goal\":\"a\"},{\"goal\":\"b\"}]}", ("p", "w")).unwrap();
        assert!(matches!(parts, Decision::Split(p) if p[1].done_when == "w"), "the last part keeps the step's criterion");
    }

    #[test]
    fn a_step_written_twice_is_done_once_with_the_rules_of_both() {
        let draft = |goal: &str, rules: &[&str]| Draft { goal: goal.into(), done_when: "cargo check passes".into(), rules: rules.iter().map(|r| r.to_string()).collect(), ..Default::default() };
        // The goals of the «Склеп» run that did the same work twice.
        let mut plan = PlanState::new("game", vec![
            draft("Implement Game::act Shoot logic (pistol and shotgun raycasting)", &["pistol: 1 ammo"]),
            draft("Implement enemy movement and attack logic (rat, zombie, shooter) after player turn", &[]),
            draft("Add tests for enemy movement and attack logic (rat, zombie, shooter)", &[]),
            draft("Implement player Shoot logic in act (pistol and shotgun raycasting with walls and enemies blocking)", &["walls stop shots", "pistol: 1 ammo"]),
            draft("Implement enemy movement and attack logic (rat, zombie, shooter) after player turn", &["zombies act on even turns"]),
            draft("Create src/render.rs with render function", &[]),
            draft("Create src/main.rs with main function", &[]),
            draft(&format!("{FIX_GOAL}: a"), &[]),
            draft(&format!("{FIX_GOAL}: a"), &[]),
        ]);
        let dropped = plan.dedupe();
        assert_eq!(dropped.len(), 2, "{dropped:?}");
        let goals: Vec<&str> = plan.steps.iter().map(|s| s.goal.as_str()).collect();
        assert!(goals[0].starts_with("Implement Game::act Shoot") && goals[1].starts_with("Implement enemy movement"), "{goals:?}");
        assert!(goals[2].starts_with("Add tests"), "tests of a thing are not the thing");
        assert!(goals[3].contains("render.rs") && goals[4].contains("main.rs"), "different files are different steps");
        assert_eq!(goals.len(), 7, "review fixes are never merged");
        assert_eq!(plan.steps[0].rules, ["pistol: 1 ammo", "walls stop shots"]);
        assert_eq!(plan.steps[1].rules, ["zombies act on even turns"]);
        // Only steps still to do: one already done is not repeated by a later one.
        let mut plan = PlanState::new("game", vec![draft("Implement enemy movement for rats", &[]), draft("Implement enemy movement for rats", &[])]);
        plan.steps[0].status = StepStatus::Done;
        assert!(plan.dedupe().is_empty());
        // The fixes for a failed step go right after it.
        let ids = plan.insert_after(plan.steps[0].id, vec![draft("fix", &[])]);
        assert_eq!(plan.steps[1].id, ids[0]);
    }
}
