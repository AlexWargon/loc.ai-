//! The orchestrator: plans the task, runs one worker per step, strictly one
//! after another, and decides what follows a step that did not get done.
//!
//! It is mostly Rust. The model is asked only for the plan and, after a
//! failed step, for a decision; a done step simply leads to the next one.
use super::{
    ContextStrategy, Host, assistant_message,
    plan::{self, Decision, Draft, PlanState, StepStatus},
    repo_map::{self, RepoMapProvider},
    verify::{self, TestRun},
    worker,
};
use crate::agent_tools::clipped;
use serde_json::{Value, json};
use std::path::Path;

/// The orchestrator's fixed instructions (after the shared static block).
pub const INSTRUCTIONS: &str = "ROLE: you are the planner (orchestrator) of loc.ai's coding agent. You never edit files: workers with a fresh, small context each carry out one step, one after another, and report back in a sentence or two. You see the project map, the plan and those reports. Answer with JSON only, no prose.";

const PLAN_REQUEST: &str = "Make a plan for the task above. 1 to 7 steps: 3 to 7 for a larger task, 1 or 2 for a small one. Each step must be small: a worker that sees only this step (not the chat) must finish it in about 6 tool calls (2 or 3 reads, then 1 to 3 edits), so one new function, type or wiring change in 1 or 2 files per step. Each step has a criterion a command checks without a person (for example \"cargo check passes\" or \"cargo test foo passes\"); never a step that only runs, watches or explores the app, since nobody can press keys for it. Order the steps so each builds only on earlier ones. Name the files each step needs, with paths from the project map. Answer with JSON only:\n{\"steps\":[{\"goal\":\"what to change, and where\",\"done_when\":\"checkable criterion\",\"files\":[\"relative/path.rs\"]}]}\nNo plan for a request that is a question, asks to explain, find or run something (a build, the tests), or is one small edit: answer {\"direct\":\"why\"} instead, and the ordinary agent, which sees the whole chat, handles it.";

/// With `Settings::rules`: the planner copies the task's rules into every step.
const PLAN_RULES: &str = "\nWhen the task gives exact rules, names or values, add to each step \"rules\": [\"an exact rule of the task\"], the ones that step implements or must keep, copied word for word from the task (up to 10 short lines: signatures, numbers, messages); the worker checks each before it finishes.";

pub struct Settings {
    pub max_turns: usize,
    /// Worker runs in one task, retries included.
    pub max_workers: usize,
    /// The model's context, in tokens; `strategy` says how much of it one
    /// worker request may use.
    pub context: u64,
    pub max_output: u64,
    pub cargo: bool,
    pub strategy: ContextStrategy,
    /// Put the project back to the step's checkpoint before a retry, a
    /// split or giving up, so failed attempts leave nothing behind.
    pub rollback: bool,
    /// The project's test command (`verify::test_command`): run before the
    /// task and after every step said done. None: only the step's own
    /// command and the compiler check it.
    pub tests: Option<String>,
    /// When every step is done, a reviewer checks the result against the
    /// whole task, and what it finds becomes fix steps.
    pub review: bool,
    /// The planner lists the task's rules in every step, and the workers
    /// leave notes for the later steps.
    pub rules: bool,
    /// What the main agent is asked with (its instructions with the
    /// project's guide, the user's system prompt) and the user's request,
    /// no earlier chat: every worker starts with these same turns and gets
    /// its step after them. Empty: a worker starts with a system turn of its
    /// own and the task in its step.
    pub lead: Vec<Value>,
}
impl Default for Settings {
    fn default() -> Self {
        Self { max_turns: worker::MAX_TURNS, max_workers: 12, context: super::MAX_CONTEXT, max_output: 4096, cargo: false, rollback: true, strategy: ContextStrategy::Shared, tests: None, review: false, rules: false, lead: vec![] }
    }
}

/// The planner retells the task in its own words, and retelling loses or
/// changes details: the task's text is what the code must match.
const TASK_WINS: &str = "Where your step's text and the task's text differ, the task's text wins: its exact names, signatures, kinds (a method of a type is not a free function) and values.";

/// Reviews of one task: the fixes a review asks for are not reviewed again.
const MAX_REVIEWS: usize = 1;
/// Fix steps one review may add, at most; gaps per fix step.
const MAX_FIX_STEPS: usize = 3;
const GAPS_PER_FIX: usize = 3;
/// What the reviewer is told. It goes from the task, not from the steps.
const REVIEW: &str = "YOU ARE THE REVIEWER of the task's result. Check the RESULT against the whole task, from the task's text, not from the steps. Change no file. Check that: every type, function and method the task names exists with exactly its name, signature and kind (a method of a type is not a free function, a tuple is not a struct); every rule is implemented with the task's exact values and order; nothing is a stub, TODO or placeholder; the program's commands, output and messages are exactly the task's. Read the code (the changed files, as they are now, are below); you may run the project's tests or the program. End with finish_step: \"done\" when nothing is missing or wrong; \"failed\" with `remaining` listing each gap on one line: the file, what the task says, what the code does. Only real gaps against the task's text, not style or extra features.";

pub struct Outcome {
    /// The final state, for callers that show or test it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub plan: PlanState,
    /// The answer for the user (Markdown).
    pub report: String,
    pub stopped: bool,
    /// The planner gave the request back: the ordinary agent takes it.
    pub direct: bool,
}

/// The static block every request starts with: the same for the planner
/// and for every worker, so it is computed once and reused by the cache.
pub fn shared_block(guide: Option<&str>, map: &str) -> String {
    let mut block = String::new();
    if let Some(guide) = guide.filter(|g| !g.trim().is_empty()) {
        block.push_str(guide.trim());
        block.push_str("\n\n");
    }
    block.push_str("Project map, made when the task started (files and declarations, no bodies, no line numbers):\n");
    block.push_str(map.trim_end());
    block
}

enum Planned {
    Steps(Vec<Draft>),
    /// No plan: the ordinary agent should take it, for this reason.
    Direct(String),
    Stopped,
}

struct Run<'a, H: Host> {
    host: &'a mut H,
    root: &'a Path,
    settings: &'a Settings,
    planner: String,
    worker: String,
    tools: Value,
    /// The tests as they are before the next step; None: not known yet.
    baseline: Option<TestRun>,
}

/// Runs the whole task. `guide`: the project's AGENTS.md, already clipped.
/// `checkpoint`: the snapshot taken before the task, named in the report.
pub fn run<H: Host>(
    host: &mut H,
    root: &Path,
    task: &str,
    guide: Option<&str>,
    checkpoint: Option<String>,
    settings: &Settings,
    maps: &dyn RepoMapProvider,
) -> Outcome {
    let map = maps.map(root, 6000);
    let shared = shared_block(guide, &map);
    host.log(&crate::lformat!(
        "Оркестратор: карта проекта {} симв., контекст {}: до {} токенов на воркера, до {} ходов на шаг",
        "Orchestrator: repo map {} chars, context {}: up to {} tokens a worker, up to {} turns a step",
        map.chars().count(),
        settings.strategy.word(),
        settings.strategy.context(settings.context),
        settings.max_turns
    ));
    let mut run = Run {
        host,
        root,
        settings,
        planner: format!("{shared}\n\n{INSTRUCTIONS}"),
        // After the main agent's turns the guide is there already.
        worker: if settings.lead.is_empty() { format!("{shared}\n\n{}", worker::INSTRUCTIONS) } else { format!("{}\n\n{}", worker::INSTRUCTIONS, shared_block(None, &map)) },
        tools: worker::tools(settings.cargo, settings.rules),
        baseline: None,
    };
    run.task(task, checkpoint)
}

impl<H: Host> Run<'_, H> {
    fn task(&mut self, task: &str, checkpoint: Option<String>) -> Outcome {
        let drafts = match self.plan(task) {
            Planned::Steps(drafts) => drafts,
            Planned::Direct(why) => {
                self.host.log(&crate::lformat!("План не нужен ({why}): задачу берёт обычный агент", "No plan needed ({why}): the ordinary agent takes it"));
                return Outcome { report: String::new(), plan: PlanState::new(task, vec![]), stopped: false, direct: true };
            }
            Planned::Stopped => return Outcome { report: String::new(), plan: PlanState::new(task, vec![]), stopped: true, direct: false },
        };
        let mut plan = PlanState::new(task, drafts);
        plan.checkpoint = checkpoint;
        self.log_repeats(&mut plan);
        self.host.log(&crate::lformat!("План ({} шагов):", "Plan ({} steps):", plan.steps.len()));
        for (n, step) in plan.steps.iter().enumerate() {
            self.host.log(&format!("  {}. {} — {}", n + 1, step.goal, step.done_when));
        }
        let mut workers = 0;
        let mut stopped = false;
        let mut halted: Option<String> = None;
        // The step the task stopped at, when it was a step that failed (not
        // the user, not a limit): what is missing then may still be fixed.
        let mut failed: Option<usize> = None;
        let mut reviews = 0;
        let mut rescues = 0;
        loop {
            while let Some(id) = plan.next_pending() {
                if self.host.stopped() {
                    stopped = true;
                    break;
                }
                // Every step may need its second attempt.
                if workers >= self.settings.max_workers.max(plan.steps.len() * plan::MAX_ATTEMPTS + 2) {
                    halted = Some(crate::lformat!("достигнут лимит в {} запусков воркеров", "the limit of {} worker runs was reached", workers));
                    break;
                }
                workers += 1;
                // Going on from a kept attempt: its checkpoint stays the one
                // before that attempt, so a rollback undoes both.
                let snapshot = if plan.get(id).is_some_and(|s| !s.kept.is_empty()) { plan.step_checkpoint.clone() } else { self.host.snapshot() };
                if snapshot.is_none() && workers == 1 {
                    self.host.log(&crate::lformat!("  (проект не в git: откат шагов недоступен)", "  (the project is not in git: steps cannot be rolled back)"));
                }
                if let Err(e) = plan.start(id, snapshot) {
                    halted = Some(e);
                    break;
                }
                let (k, n) = plan.position(id);
                let step = plan.get(id).unwrap().clone();
                self.host.log(&crate::lformat!(
                    "▶ Шаг {k}/{n}, попытка {}: {}",
                    "▶ Step {k}/{n}, attempt {}: {}",
                    step.attempts + 1,
                    step.goal
                ));
                if self.baseline.is_none() {
                    if let Some(command) = self.settings.tests.clone() {
                        self.host.log(&crate::lformat!("  тесты до шага: {command}", "  tests before the step: {command}"));
                        self.baseline = self.run_tests(&command);
                    }
                }
                let brief = worker::Brief {
                    prefix: self.worker.clone(),
                    task: self.brief(&plan, id),
                    max_turns: self.settings.max_turns,
                    context: self.settings.context,
                    max_output: self.settings.max_output,
                    cargo: self.settings.cargo,
                    strategy: self.settings.strategy,
                    protected: plan.protected_files(),
                    read_only: false,
                    lead: self.settings.lead.clone(),
                };
                self.host.worker_started(&super::WorkerInfo {
                    step: k,
                    steps: n,
                    attempt: step.attempts + 1,
                    goal: step.goal.clone(),
                    brief: brief.task.clone(),
                    max_turns: brief.max_turns,
                });
                let mut summary = worker::run(self.host, &self.tools, &brief);
                if summary.status == StepStatus::Done && !self.host.stopped() {
                    self.verify(&step, &mut summary);
                }
                self.host.worker_finished(&summary);
                self.host.log(&crate::lformat!(
                    "{} Шаг {k}/{n}: {} за {} ход(ов) — {}",
                    "{} Step {k}/{n}: {} in {} turn(s) — {}",
                    summary.status.mark(),
                    summary.status.word(),
                    summary.turns,
                    clipped(&summary.result, 200)
                ));
                let (status, denied) = (summary.status, summary.denied);
                if let Err(e) = plan.finish(id, summary) {
                    halted = Some(e);
                    break;
                }
                if self.host.stopped() {
                    stopped = true;
                    break;
                }
                if status == StepStatus::Done {
                    continue;
                }
                if denied {
                    // The user said no; asking the model again would only ask them again.
                    halted = Some(crate::lformat!("пользователь отклонил действие шага {k}", "the user denied an action of step {k}"));
                    break;
                }
                match self.decide(&plan, id) {
                    None => {
                        stopped = true;
                        break;
                    }
                    Some(Decision::Next { reason }) => {
                        self.baseline = None;
                        self.host.log(&crate::lformat!("→ Дальше, изменения шага сохранены: {reason}", "→ Going on, the step's changes kept: {reason}"));
                    }
                    Some(Decision::Retry { hint }) => {
                        // Out of turns with nothing broken: go on from its work.
                        let resume = plan.get(id).and_then(|s| s.summary.as_ref()).is_some_and(|s| s.resumable());
                        if resume {
                            plan.keep(id);
                            self.baseline = None;
                        } else {
                            self.rollback(&mut plan, id);
                        }
                        match plan.retry(id, Some(hint.clone())) {
                            Ok(()) if resume => self.host.log(&crate::lformat!("↻ Повтор шага {k} с его правками: {hint}", "↻ Retrying step {k} from its changes: {hint}")),
                            Ok(()) => self.host.log(&crate::lformat!("↻ Повтор шага {k}: {hint}", "↻ Retrying step {k}: {hint}")),
                            Err(e) => {
                                halted = Some(e);
                                failed = Some(id);
                                break;
                            }
                        }
                    }
                    Some(Decision::Split(parts)) => {
                        // A nearly done step is split from where it got to.
                        let kept = plan.get(id).and_then(|s| s.summary.as_ref()).filter(|s| s.resumable()).map(|s| s.files_changed.clone());
                        if kept.is_none() {
                            self.rollback(&mut plan, id);
                        } else {
                            self.baseline = None;
                        }
                        let count = parts.len();
                        let order = parts.iter().enumerate().map(|(n, d)| format!("{}) {}", n + 1, clipped(&d.goal, 200))).collect::<Vec<_>>().join(" ");
                        match plan.split(id, parts) {
                            Ok(ids) => {
                                if let (Some(files), Some(first)) = (kept, ids.first()) {
                                    plan.keep_files(*first, files);
                                }
                                self.host.log(&crate::lformat!("✂ Шаг {k} разбит на {count}", "✂ Step {k} split into {count}"));
                                self.log_repeats(&mut plan);
                            }
                            Err(e) => {
                                // No room for the parts: the same step once more,
                                // told to do them one after another.
                                self.host.log(&crate::lformat!("  разбить нельзя ({e}): шаг повторяется по частям", "  cannot split ({e}): the step is retried part by part"));
                                if kept.is_some() {
                                    plan.keep(id);
                                }
                                let hint = format!("Do this step part by part, in this order, each compiling before the next one: {order}");
                                if let Err(e) = plan.retry(id, Some(hint)) {
                                    halted = Some(e);
                                    failed = Some(id);
                                    break;
                                }
                            }
                        }
                    }
                    Some(Decision::Fail { reason }) => {
                        if self.settings.rollback {
                            self.rollback(&mut plan, id);
                        }
                        halted = Some(reason);
                        failed = Some(id);
                        break;
                    }
                }
            }
            let can_review = !stopped && self.settings.review && !plan.touched_files.is_empty() && !self.host.stopped();
            // A step failed for good: before giving up, a review says what of
            // it is missing; that becomes fix steps right after it, and the
            // steps after them still run.
            if let (Some(id), Some(reason)) = (failed, halted.clone()) {
                if !can_review || rescues >= MAX_REVIEWS {
                    break;
                }
                rescues += 1;
                let (k, _) = plan.position(id);
                self.host.log(&crate::lformat!("Шаг {k} не удался ({reason}): проверка, чего не хватает", "Step {k} failed ({reason}): reviewing what is missing"));
                let gaps = self.review(&plan, Some((id, reason.as_str()))).unwrap_or_default();
                if gaps.is_empty() {
                    break;
                }
                let drafts = fix_steps(&plan, &gaps, self.settings.cargo, Some(k));
                self.log_fixes(&gaps, &drafts);
                plan.insert_after(id, drafts);
                halted = None;
                failed = None;
                continue;
            }
            // Every step said done and passed its checks: now the result as a
            // whole, against the task. What is missing becomes new steps.
            if halted.is_some() || !can_review || reviews >= MAX_REVIEWS {
                break;
            }
            reviews += 1;
            let Some(gaps) = self.review(&plan, None) else { break };
            if gaps.is_empty() {
                break;
            }
            let drafts = fix_steps(&plan, &gaps, self.settings.cargo, None);
            self.log_fixes(&gaps, &drafts);
            plan.append(drafts);
        }
        if let Some(reason) = &halted {
            self.host.log(&crate::lformat!("■ Остановка: {reason}", "■ Stopped: {reason}"));
        }
        let check = (!stopped && self.settings.cargo && !plan.touched_files.is_empty()).then(|| {
            self.host.log(&crate::lformat!("Итоговая проверка: cargo check", "Final check: cargo check"));
            self.host.run_tool(&crate::agent_tools::Call { id: String::new(), name: "check".into(), arguments: "{}".into() })
        });
        let report = report(&plan, halted.as_deref(), check.as_deref(), stopped);
        Outcome { plan, report, stopped, direct: false }
    }

    /// The plan from the model, asked twice at most; one step for the
    /// whole task when it cannot make one. None: stopped.
    fn plan(&mut self, task: &str) -> Planned {
        let mut turns = vec![
            json!({"role":"system","content":self.planner}),
            json!({"role":"user","content":format!("TASK:\n{}\n\n{PLAN_REQUEST}{}", clipped(task, 6000), if self.settings.rules { PLAN_RULES } else { "" })}),
        ];
        for attempt in 0..2 {
            let reply = match self.host.ask(&turns, None, self.settings.max_output) {
                Ok(Some(reply)) => reply,
                Ok(None) => return Planned::Stopped,
                Err(e) => {
                    self.host.log(&crate::lformat!("План не получен: {e}", "No plan: {e}"));
                    break;
                }
            };
            if let Some(why) = plan::direct_in(&reply.text) {
                return Planned::Direct(why);
            }
            match plan::parse_plan(&reply.text) {
                Ok(drafts) => return Planned::Steps(drafts),
                Err(e) if attempt == 0 => {
                    self.host.log(&crate::lformat!("План не разобран ({e}), повторный запрос", "The plan does not parse ({e}); asking again"));
                    turns.push(assistant_message(&reply));
                    turns.push(json!({"role":"user","content":format!("Validation error: {e}. Answer again with the JSON object only.")}));
                }
                Err(e) => self.host.log(&crate::lformat!("План не разобран ({e})", "The plan does not parse ({e})")),
            }
        }
        if self.host.stopped() {
            return Planned::Stopped;
        }
        self.host.log(&crate::lformat!("Вся задача пойдёт одним шагом", "The whole task goes as one step"));
        let goal = clipped(task, 500);
        let done_when = if self.settings.cargo { "the task is done and cargo check passes" } else { "the task is done" };
        Planned::Steps(vec![Draft { goal, done_when: done_when.into(), ..Default::default() }])
    }

    /// The step's own part of the worker request: it goes last, after the
    /// static block, and is the only thing that differs between workers.
    /// The worker starts with the main agent's turns, which end with the task.
    fn task_above(&self) -> bool {
        !self.settings.lead.is_empty()
    }

    fn brief(&self, plan: &PlanState, id: usize) -> String {
        let step = plan.get(id).unwrap();
        let (k, n) = plan.position(id);
        let mut out = format!("YOUR STEP ({k} of {n}): {}\nDone when: {}\n", step.goal, step.done_when);
        // All of it, in both strategies: the names, signatures and rules the
        // step must keep are rarely at its start.
        if self.task_above() {
            out.push_str("The task is the user's request above. Other workers do the other steps; keep to its names, signatures and rules in yours.\n");
        } else {
            out.push_str(&format!(
                "The whole task, exactly as the user gave it. Other workers do the other steps; keep to its names, signatures and rules in yours:\n{}\n",
                clipped(&plan.goal, 8000)
            ));
        }
        out.push_str(TASK_WINS);
        out.push('\n');
        let completed = plan.completed();
        out.push_str(&format!("Done so far:\n{}\n", if completed.is_empty() { "nothing yet".into() } else { completed }));
        if self.settings.rules && !plan.lessons.is_empty() {
            out.push_str("Notes the earlier workers left (facts to keep to, pitfalls to avoid):\n");
            out.push_str(&clipped(&plan.lessons.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"), 2500));
            out.push('\n');
        }
        if !step.rules.is_empty() {
            out.push_str("Rules of the task this step must meet exactly; check each one in the code before finish_step:\n");
            for rule in &step.rules {
                out.push_str(&format!("- [ ] {rule}\n"));
            }
        }
        if step.tests {
            out.push_str("THIS IS THE TESTS STEP: write tests of the task's rules from the task text only, with its exact names, signatures and values, one rule per test, in separate test files (Rust: tests/<name>.rs through the crate's public API). Do not write the code itself. The tests may fail now, but they must compile and run; end with finish_step done when they do.\n");
        } else {
            let fixed = plan.protected_files();
            if !fixed.is_empty() {
                out.push_str(&format!(
                    "Tests written from the task are in {}: they are fixed. Make the ones of this step pass and do not change them. After you finish, loc.ai runs the tests: a test that passed before and fails now means the step is not done.\n",
                    fixed.join(", ")
                ));
            }
        }
        if let Some(command) = &self.settings.tests {
            out.push_str(&format!("The project's test command: `{command}`.\n"));
        }
        if let Some(hint) = &step.hint {
            out.push_str(&format!("Planner's advice for this attempt: {hint}\n"));
        }
        if let Some(failure) = &step.last_failure {
            if !step.kept.is_empty() {
                out.push_str(&format!("An earlier attempt ran out of turns. Its changes are KEPT in {}: go on from them, do not redo them.\n", step.kept.join(", ")));
            } else if self.settings.rollback {
                out.push_str("Earlier attempts failed and were rolled back: the project is as it was before them.\n");
            }
            if step.history.is_empty() {
                out.push_str(&format!("The earlier attempt's report:\n{failure}\nDo not repeat what failed.\n"));
            } else {
                out.push_str("What the earlier attempts did and how they ended; do not repeat what failed:\n");
                out.push_str(&clipped(&step.history.join("\n\n"), 5000));
                out.push('\n');
            }
        }
        if !step.files.is_empty() {
            let each = 6000 / step.files.len().max(1);
            out.push_str("Files of this step, as they are now:\n");
            for file in &step.files {
                out.push_str(&repo_map::file_brief(self.root, file, each));
                out.push_str("\n\n");
            }
        }
        out
    }

    /// The model's decision after a failed step, checked against what the
    /// plan allows. None: stopped.
    fn decide(&mut self, plan: &PlanState, id: usize) -> Option<Decision> {
        let step = plan.get(id).unwrap();
        let (k, _) = plan.position(id);
        let summary = step.summary.clone().unwrap_or_else(|| plan::StepSummary::new(step.status, ""));
        let can_retry = step.can_retry();
        let can_split = step.depth < plan::MAX_SPLIT_DEPTH;
        let retry = match (summary.resumable(), summary.compiles) {
            (true, Some(false)) => "keeping its changes and going on from them: only the listed compiler errors are left",
            (true, _) => "keeping its changes, which compile, and going on from them",
            _ => "from its checkpoint",
        };
        let yes = |b: bool| if b { "allowed" } else { "NOT allowed" };
        let request = format!(
            "PLAN:\n{}\nStep {k} ended {} after {} attempt(s).\nWorker report: {}\nFiles it changed: {}\nOpen errors:\n{}\n\nChoose what happens next:\n- {{\"action\":\"retry\",\"hint\":\"what to do differently\"}}: run the step again, {retry} ({}).\n- {{\"action\":\"split\",\"steps\":[2 to 4 smaller steps like in the plan]}}: replace it with smaller steps ({}).\n- {{\"action\":\"next\",\"reason\":\"why\"}}: keep its changes and go on, only if the later steps do not depend on it.\n- {{\"action\":\"fail\",\"reason\":\"why\"}}: stop the task.\nAnswer with JSON only.",
            plan.render(),
            step.status.word(),
            step.attempts,
            clipped(&summary.result, 600),
            if summary.files_changed.is_empty() { "none".into() } else { summary.files_changed.join(", ") },
            if summary.remaining.is_empty() { "none".into() } else { summary.remaining.iter().map(|e| format!("- {e}")).collect::<Vec<_>>().join("\n") },
            yes(can_retry),
            yes(can_split),
        );
        let mut turns = vec![json!({"role":"system","content":self.planner}), json!({"role":"user","content":request})];
        for attempt in 0..2 {
            let reply = match self.host.ask(&turns, None, self.settings.max_output) {
                Ok(Some(reply)) => reply,
                Ok(None) => return None,
                Err(e) => {
                    self.host.log(&crate::lformat!("Решение не получено: {e}", "No decision: {e}"));
                    break;
                }
            };
            let part = if self.settings.cargo { "cargo check passes" } else { step.done_when.as_str() };
            let decision = plan::parse_decision(&reply.text, (part, &step.done_when)).and_then(|d| match &d {
                Decision::Retry { .. } if !can_retry => Err("retry is not allowed: the step already ran its attempts".to_string()),
                Decision::Split(_) if !can_split => Err("split is not allowed: the step is already a part of a split one".to_string()),
                _ => Ok(d),
            });
            match decision {
                Ok(decision) => return Some(decision),
                Err(e) if attempt == 0 => {
                    turns.push(assistant_message(&reply));
                    turns.push(json!({"role":"user","content":format!("Validation error: {e}. Answer again with the JSON object only.")}));
                }
                Err(e) => self.host.log(&crate::lformat!("Решение не разобрано ({e})", "The decision does not parse ({e})")),
            }
        }
        if self.host.stopped() {
            return None;
        }
        // No usable answer: a retry while one is left, else give up.
        Some(if can_retry {
            Decision::Retry { hint: step.last_failure.clone().map(|f| format!("Avoid what failed: {}", clipped(&f, 200))).unwrap_or_default() }
        } else {
            Decision::Fail { reason: crate::lformat!("шаг {k} не удался", "step {k} failed") }
        })
    }

    /// Drops the steps that repeat earlier ones, and says so.
    fn log_repeats(&mut self, plan: &mut PlanState) {
        for goal in plan.dedupe() {
            self.host.log(&crate::lformat!("  − повтор убран из плана: {}", "  − repeated step dropped from the plan: {}", clipped(&goal, 200)));
        }
    }

    fn log_fixes(&mut self, gaps: &[String], drafts: &[Draft]) {
        self.host.log(&crate::lformat!("Проверка нашла расхождений: {}, добавлено шагов исправления: {}", "The review found {} gap(s); fix steps added: {}", gaps.len(), drafts.len()));
        for draft in drafts {
            self.host.log(&format!("  + {}", clipped(&draft.goal, 300)));
        }
    }

    /// A fresh reviewer, which reads and runs but edits nothing, checks the
    /// task's result against its text. The gaps it lists; empty: none.
    /// None: it gave no answer to go by. `failed`: the task stopped at this
    /// step, for this reason; the steps after it have not run.
    fn review(&mut self, plan: &PlanState, failed: Option<(usize, &str)>) -> Option<Vec<String>> {
        let mut task = if self.task_above() {
            format!("{REVIEW}\nThe whole task is the user's request above.\n")
        } else {
            format!("{REVIEW}\nThe whole task, exactly as the user gave it:\n{}\n", clipped(&plan.goal, 8000))
        };
        match failed {
            None => task.push_str("Every step reports done.\n"),
            Some((id, reason)) => {
                let (k, _) = plan.position(id);
                let step = plan.get(id).map(|s| s.goal.as_str()).unwrap_or_default();
                task.push_str(&format!(
                    "The task stopped at step {k}, which failed after its attempts ({}): {step}\nIts last attempt: {}\n",
                    clipped(reason, 300),
                    step_failure(plan, id)
                ));
                let later: Vec<String> = plan.steps.iter().filter(|s| s.status == StepStatus::Pending).map(|s| format!("- {}", s.goal)).collect();
                if !later.is_empty() {
                    task.push_str(&format!(
                        "These steps run after the fixes; do not list what they will do:\n{}\nList what is missing or wrong in the code that exists now and what step {k} had to do.\n",
                        later.join("\n")
                    ));
                }
            }
        }
        task.push_str(&format!("What the steps report:\n{}\n", plan.completed()));
        if let Some(command) = &self.settings.tests {
            task.push_str(&format!("The project's test command: `{command}`.\n"));
        }
        // The code itself, as far as the strategy's context allows: whole
        // small files, the outline of larger ones.
        let budget = match self.settings.strategy {
            ContextStrategy::Shared => 12_000,
            ContextStrategy::Isolated => 40_000,
        };
        let files: Vec<&String> = plan.touched_files.iter().filter(|f| !verify::is_test_file(f)).collect();
        if !files.is_empty() {
            let each = budget / files.len();
            task.push_str("Changed files, as they are now:\n");
            for file in files {
                task.push_str(&repo_map::file_brief(self.root, file, each));
                task.push_str("\n\n");
            }
        }
        let brief = worker::Brief {
            prefix: self.worker.clone(),
            task,
            max_turns: self.settings.max_turns,
            context: self.settings.context,
            max_output: self.settings.max_output,
            cargo: self.settings.cargo,
            strategy: self.settings.strategy,
            protected: vec![],
            read_only: true,
            lead: self.settings.lead.clone(),
        };
        let n = plan.steps.len();
        self.host.log(&crate::lformat!("◎ Проверка результата по условию задачи", "◎ Reviewing the result against the task"));
        self.host.worker_started(&super::WorkerInfo {
            step: n,
            steps: n,
            attempt: 1,
            goal: crate::lformat!("Проверка по условию задачи", "Review against the task"),
            brief: brief.task.clone(),
            max_turns: brief.max_turns,
        });
        let summary = worker::run(self.host, &self.tools, &brief);
        self.host.worker_finished(&summary);
        match summary.status {
            StepStatus::Done => {
                self.host.log(&crate::lformat!("  расхождений с условием не найдено", "  no gaps against the task"));
                Some(vec![])
            }
            _ if summary.remaining.is_empty() => {
                self.host.log(&crate::lformat!("  проверка не назвала расхождений: {}", "  the review named no gaps: {}", clipped(&summary.result, 200)));
                None
            }
            _ => Some(summary.remaining),
        }
    }

    /// Runs a command the usual way (approval, step card). None: the user
    /// said no, so nothing is known.
    fn run_tests(&mut self, command: &str) -> Option<TestRun> {
        let call = crate::agent_tools::Call { id: String::new(), name: "run_command".into(), arguments: json!({"command":command,"timeout_seconds":600}).to_string() };
        let result = self.host.run_tool(&call);
        (!result.starts_with("User denied")).then(|| verify::parse(&result))
    }

    /// A step the worker says is done, checked by Rust: the command its
    /// criterion names must pass, and no test that passed before the step
    /// may fail after it. A tests step only has to leave tests that run.
    /// When it does not hold, the step failed, with what failed.
    fn verify(&mut self, step: &plan::TaskStep, summary: &mut plan::StepSummary) {
        let mut problems: Vec<String> = vec![];
        let mut failing: Vec<String> = vec![];
        let mut tail = String::new();
        // A step that wrote only tests is a tests step, flagged or not: its
        // new tests may fail until the code exists.
        let tests_step = step.tests || (!summary.files_changed.is_empty() && summary.files_changed.iter().all(|f| verify::is_test_file(f)));
        let own = verify::step_command(&step.done_when).filter(|_| !tests_step);
        let full = self.settings.tests.clone();
        let mut after: Option<TestRun> = None;
        if let Some(command) = &own {
            self.host.log(&crate::lformat!("  проверка шага: {command}", "  step check: {command}"));
            if let Some(run) = self.run_tests(command) {
                if !run.passed {
                    problems.push(format!("`{command}` fails"));
                    failing.extend(run.failing.iter().cloned());
                    tail = run.tail.clone();
                }
                if Some(command) == full.as_ref() {
                    after = Some(run);
                }
            }
        }
        if let Some(command) = &full {
            if after.is_none() {
                self.host.log(&crate::lformat!("  тесты после шага: {command}", "  tests after the step: {command}"));
                after = self.run_tests(command);
            }
            if let Some(run) = &after {
                if tests_step {
                    if run.broken() {
                        problems.push(format!("the tests do not compile or run (`{command}`)"));
                        tail = run.tail.clone();
                    } else if !summary.files_changed.iter().any(|f| verify::is_test_file(f)) {
                        problems.push("no test file was written".into());
                    }
                } else if let Some(before) = &self.baseline {
                    let broke = verify::regressions(before, run);
                    if !broke.is_empty() {
                        problems.push(format!("tests that passed before the step fail now: {}", broke.join(", ")));
                        failing.extend(broke);
                        tail = run.tail.clone();
                    }
                }
            }
        }
        if problems.is_empty() {
            if after.is_some() {
                self.baseline = after;
            }
            return;
        }
        let problem = problems.join("; ");
        self.host.log(&crate::lformat!("    шаг не принят: {problem}", "    step not accepted: {problem}"));
        summary.status = StepStatus::Failed;
        summary.result = format!("Reported done, but loc.ai's check failed: {problem}. Worker's summary: {}", summary.result);
        failing.sort();
        failing.dedup();
        summary.remaining = failing.into_iter().take(8).collect();
        if !tail.is_empty() {
            summary.journal.push(format!("check after the step: {problem}\n{}", clipped(&tail, 1200)));
        }
        // The work is there and builds: worth going on from.
        summary.exhausted = !summary.files_changed.is_empty();
        // What the failed check left: not the state a next step starts from.
        self.baseline = None;
    }

    fn rollback(&mut self, plan: &mut PlanState, id: usize) {
        if !self.settings.rollback {
            return;
        }
        let Some(commit) = plan.step_checkpoint.clone() else { return };
        match self.host.rollback(&commit) {
            Ok(count) => {
                plan.rolled_back(id);
                self.host.log(&crate::lformat!("↩ Откат к чекпоинту шага: {count} файл(ов)", "↩ Rolled back to the step's checkpoint: {count} file(s)"));
            }
            Err(e) => self.host.log(&crate::lformat!("Откат не удался: {e}", "Rollback failed: {e}")),
        }
    }
}

/// How a step's last attempt ended, short, for the reviewer.
fn step_failure(plan: &PlanState, id: usize) -> String {
    plan.get(id).and_then(|s| s.last_failure.clone()).map(|f| clipped(&f, 800)).unwrap_or_else(|| "no report".into())
}

/// The review's gaps as steps: a few gaps a step, each a rule to meet, and
/// the changed files they name.
fn fix_steps(plan: &PlanState, gaps: &[String], cargo: bool, failed: Option<usize>) -> Vec<Draft> {
    let lead = match failed {
        None => format!("{} of the finished task found against the task's text", plan::FIX_GOAL),
        Some(k) => format!("{} after step {k} failed found against the task's text", plan::FIX_GOAL),
    };
    let per = gaps.len().div_ceil(MAX_FIX_STEPS).max(GAPS_PER_FIX);
    gaps.chunks(per)
        .take(MAX_FIX_STEPS)
        .map(|group| {
            let text = group.join("\n");
            let files = plan.touched_files.iter().filter(|f| text.contains(f.as_str())).take(4).cloned().collect();
            Draft {
                goal: format!("{lead}:\n- {}", group.join("\n- ")),
                done_when: if cargo { "every gap listed is fixed and cargo check passes" } else { "every gap listed is fixed" }.into(),
                files,
                rules: group.to_vec(),
                ..Default::default()
            }
        })
        .collect()
}

/// The answer the user gets: built from the plan state, not written by the model.
fn report(plan: &PlanState, halted: Option<&str>, check: Option<&str>, stopped: bool) -> String {
    let (done, total) = (plan.done_count(), plan.steps.len());
    let mut out = if plan.all_done() {
        crate::lformat!("**Задача выполнена по плану: {done} из {total} шагов.**\n\n", "**Task done by the plan: {done} of {total} steps.**\n\n")
    } else {
        crate::lformat!("**Задача выполнена не полностью: {done} из {total} шагов.**\n\n", "**Task not finished: {done} of {total} steps done.**\n\n")
    };
    for (n, step) in plan.steps.iter().enumerate() {
        out.push_str(&format!("{}. {} {}", n + 1, step.status.mark(), step.goal));
        if let Some(summary) = &step.summary {
            out.push_str(&format!(" — {}", summary.result.trim()));
            if !summary.files_changed.is_empty() {
                out.push_str(&format!(" (`{}`)", summary.files_changed.join("`, `")));
            }
            if step.status != StepStatus::Done {
                for line in summary.remaining.iter().take(4) {
                    out.push_str(&format!("\n   - {line}"));
                }
            }
        }
        out.push('\n');
    }
    if let Some(reason) = halted {
        out.push_str(&crate::lformat!("\nОстановлено: {reason}.\n", "\nStopped: {reason}.\n"));
    }
    if stopped {
        out.push_str(&crate::lformat!("\nОстановлено пользователем.\n", "\nStopped by the user.\n"));
    }
    if let Some(check) = check {
        out.push_str(&crate::lformat!("\nИтоговая проверка: {}\n", "\nFinal check: {}\n", clipped(check.trim(), 1500)));
    }
    if !plan.touched_files.is_empty() {
        out.push_str(&crate::lformat!(
            "\nИзменённые файлы: `{}`\n",
            "\nChanged files: `{}`\n",
            plan.touched_files.iter().cloned().collect::<Vec<_>>().join("`, `")
        ));
        if let Some(commit) = &plan.checkpoint {
            out.push_str(&crate::lformat!(
                "Снимок проекта до задачи: `{}` — всю задачу можно откатить.\n",
                "Snapshot of the project before the task: `{}`; the whole task can be undone.\n",
                &commit[..commit.len().min(10)]
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subagent::{testing::Script, worker::AUTO_CHECK};

    struct NoMap;
    impl RepoMapProvider for NoMap {
        fn map(&self, _: &Path, _: usize) -> String {
            "src/lib.rs\n  pub fn x()".into()
        }
    }
    fn settings() -> Settings {
        Settings { cargo: true, ..Default::default() }
    }
    fn plan_json(goals: &[&str]) -> String {
        let steps: Vec<Value> = goals.iter().map(|g| json!({"goal":g,"done_when":"cargo check passes","files":[]})).collect();
        json!({ "steps": steps }).to_string()
    }
    fn done(s: &mut Script, summary: &str) {
        s.call("finish_step", json!({"status":"done","summary":summary}));
    }
    fn root() -> &'static Path {
        Path::new(".")
    }

    #[test]
    fn done_steps_run_in_order_with_clean_contexts_and_a_shared_prefix() {
        let mut s = Script::default();
        s.reply(&format!("Plan:\n```json\n{}\n```", plan_json(&["add A", "use A"])));
        s.result("edit_file", &format!("Applied edit: src/a.rs{AUTO_CHECK}OK: compiles, 0 warnings."));
        s.call("search_replace", json!({"path":"src/a.rs","reasoning":"A is needed","search":"x","replace":"y"}));
        done(&mut s, "A added");
        done(&mut s, "A used");
        s.result("check", "OK: compiles, 0 warnings.");
        let out = run(&mut s, root(), "Add A and use it", Some("GUIDE"), Some("0123456789abcdef".into()), &settings(), &NoMap);
        assert!(out.plan.all_done());
        assert_eq!(s.snapshots, 2, "a checkpoint before every worker");
        assert!(s.rollbacks.is_empty());
        // Planner, worker 1 (2 turns), worker 2: four requests, no decision.
        assert_eq!(s.requests.len(), 4);
        assert_eq!(s.tools_offered, [false, true, true, true]);
        let (planner, first, second) = (&s.requests[0], &s.requests[1], &s.requests[3]);
        assert_eq!(first[0], second[0], "every worker starts with the same static block");
        let shared = shared_block(Some("GUIDE"), "src/lib.rs\n  pub fn x()");
        assert!(planner[0]["content"].as_str().unwrap().starts_with(&shared), "the planner shares it too");
        // Without the checks: no rules asked for, no notes offered, no tests run.
        assert!(!planner[1]["content"].as_str().unwrap().contains("\"rules\""));
        assert!(!s.calls.iter().any(|c| c.name == "run_command"));
        assert_eq!(second.len(), 2, "the second worker starts clean");
        let task = second[1]["content"].as_str().unwrap();
        assert!(task.starts_with("YOUR STEP (2 of 2): use A") && task.contains("- add A: A added"));
        assert!(!task.contains("A is needed"), "nothing of the first worker's turns leaks into the second");
        assert!(out.report.contains("2 из 2") || out.report.contains("2 of 2"));
        assert!(out.report.contains("src/a.rs") && out.report.contains("`0123456789`"));
        assert_eq!(s.calls.last().unwrap().name, "check", "a final check after changes");
        assert!(s.log.iter().any(|l| l.contains("▶") && l.contains("1/2")));
        assert_eq!(s.workers, ["start 1/2 #1", "turn 1", "turn 2", "end done", "start 2/2 #1", "turn 1", "end done"],
            "each worker opens and closes its own sub-chat");
    }

    #[test]
    fn isolated_workers_are_chats_of_their_own_with_the_whole_task() {
        // Past the 800 characters a Shared worker gets of it.
        let task = format!("Add A and use it. {} THE LAST RULE", "Rule. ".repeat(200));
        let run_with = |strategy: ContextStrategy| {
            let mut s = Script::default();
            s.reply(&format!("```json\n{}\n```", plan_json(&["add A", "use A"])));
            s.result("read_file", "WHAT THE FIRST WORKER READ");
            s.call("read_file", json!({"path":"src/a.rs"}));
            done(&mut s, "A added");
            done(&mut s, "A used");
            let settings = Settings { context: 49_152, strategy, ..Default::default() };
            let out = run(&mut s, root(), &task, None, None, &settings, &NoMap);
            assert!(out.plan.all_done());
            s
        };
        let s = run_with(ContextStrategy::Isolated);
        // The planner, worker 1 (2 turns), worker 2.
        assert_eq!(s.requests.len(), 4);
        let (planner, first, second) = (&s.requests[0], &s.requests[2], &s.requests[3]);
        let has = |turns: &[Value], text: &str| turns.iter().any(|t| t.to_string().contains(text));
        assert!(has(first, "WHAT THE FIRST WORKER READ"));
        assert!(!has(first, "Make a plan"), "the planner's chat stays out of the worker's");
        assert_eq!(second.len(), 2, "the second worker is a new chat: the static block and its step");
        assert!(!has(second, "WHAT THE FIRST WORKER READ"), "nothing of the first worker's chat reaches the second");
        assert!(has(second, "- add A: A added"), "only the first one's short result does");
        assert!(!has(planner, "WHAT THE FIRST WORKER READ"));
        assert!(s.log[0].contains("Isolated") && s.log[0].contains("49152"), "{}", s.log[0]);
        assert!(has(first, "THE LAST RULE") && has(second, "THE LAST RULE"), "every worker gets the whole task");
        // Shared asks exactly the same: only how far a worker's chat may grow differs.
        let shared = run_with(ContextStrategy::Shared);
        assert_eq!(shared.requests, s.requests);
        assert!(shared.log[0].contains("Shared") && shared.log[0].contains("16384"), "{}", shared.log[0]);
    }

    #[test]
    fn done_steps_are_checked_by_the_tests_written_first_and_a_retry_knows_why() {
        let mut s = Script::default();
        let steps = json!({"steps":[
            {"goal":"skeleton","done_when":"`cargo check` passes","files":[]},
            {"goal":"tests of the rules","done_when":"the tests compile","files":[],"tests":true},
            {"goal":"zombies","done_when":"`cargo test zombie` passes","files":[]},
        ]});
        s.reply(&steps.to_string());
        done(&mut s, "skeleton");
        s.result("create_file", "Applied edit: tests/rules.rs");
        s.call("create_file", json!({"path":"tests/rules.rs","content":"#[test] fn zombie_waits() {}"}));
        done(&mut s, "tests written");
        s.call("search_replace", json!({"path":"src/lib.rs","reasoning":"zombies move","search":"a","replace":"b"}));
        s.call("search_replace", json!({"path":"tests/rules.rs","reasoning":"the test is wrong","search":"3","replace":"1"}));
        done(&mut s, "zombies done");
        s.reply("{\"action\":\"retry\",\"hint\":\"zombies act on even turns\"}");
        done(&mut s, "zombies fixed");
        let ok = "Exit code: 0\ntest result: ok. 1 passed";
        let red = "Tool error: Exit code: 101\ntest rules::zombie_waits ... FAILED\ntest rules::rat_bites ... FAILED\ntest result: FAILED. 0 passed; 2 failed";
        for result in [
            ok, ok, ok, // before the task; the skeleton's `cargo check`, then the tests
            red,        // after the tests step: red, but it runs
            "Tool error: Exit code: 101\ntest rules::zombie_waits ... FAILED",                                // `cargo test zombie`
            "Tool error: Exit code: 101\ntest rules::zombie_waits ... FAILED\ntest rules::rat_bites ... FAILED\ntest skeleton::parses ... FAILED", // it broke one
            red, ok, ok, // before the retry; its own command, then the tests
        ] {
            s.result("run_command", result);
        }
        let settings = Settings { cargo: false, tests: Some("cargo test".into()), ..Default::default() };
        let out = run(&mut s, root(), "Make the game", None, None, &settings, &NoMap);
        assert!(out.plan.all_done(), "{}", out.report);
        let commands: Vec<String> = s.calls.iter().filter(|c| c.name == "run_command").map(|c| serde_json::from_str::<Value>(&c.arguments).unwrap()["command"].as_str().unwrap().to_string()).collect();
        assert_eq!(commands, ["cargo test", "cargo check", "cargo test", "cargo test", "cargo test zombie", "cargo test", "cargo test", "cargo test zombie", "cargo test"]);
        assert!(!s.calls.iter().any(|c| c.arguments.contains("tests/rules.rs") && c.name == "edit_file"), "the fixed tests never reach the tools");
        let worker_tasks: Vec<&str> = s.requests.iter().filter(|r| r.len() >= 2 && r[1]["content"].as_str().is_some_and(|c| c.starts_with("YOUR STEP"))).map(|r| r[1]["content"].as_str().unwrap()).collect();
        assert!(worker_tasks.iter().any(|t| t.contains("THIS IS THE TESTS STEP")));
        let retry = worker_tasks.last().unwrap();
        assert!(retry.contains("Tests written from the task are in tests/rules.rs: they are fixed"), "{retry}");
        assert!(retry.contains("Attempt 1 ended failed") && retry.contains("`cargo test zombie` fails"), "{retry}");
        assert!(retry.contains("tests that passed before the step fail now: skeleton::parses"), "{retry}");
        assert!(retry.contains("tried to change the fixed tests in tests/rules.rs") && retry.contains("edited src/lib.rs (zombies move)"), "{retry}");
        assert!(retry.contains("zombies act on even turns"));
        assert!(s.log.iter().any(|l| l.contains("не принят") || l.contains("not accepted")));
    }

    #[test]
    fn a_review_of_the_finished_task_turns_its_gaps_into_fix_steps_once() {
        let mut s = Script::default();
        s.reply(&json!({"steps":[{"goal":"render the level","done_when":"cargo check passes","files":[],"rules":["Game::render(&self) -> String","rows joined by \\n"]}]}).to_string());
        s.result("edit_file", "Applied edit: src/render.rs");
        s.call("search_replace", json!({"path":"src/render.rs","reasoning":"render","search":"a","replace":"b"}));
        s.call("finish_step", json!({"status":"done","summary":"render added","notes":["render lives in src/render.rs"]}));
        // The reviewer tries to fix it itself, is refused, and lists the gap.
        s.call("search_replace", json!({"path":"src/render.rs","reasoning":"make it a method","search":"fn render","replace":"impl Game { fn render"}));
        s.call("finish_step", json!({"status":"failed","summary":"one gap","remaining":["src/render.rs: the task says Game::render(&self) is a method; the code has a free fn render(game: &Game)"]}));
        s.call("finish_step", json!({"status":"done","summary":"render is a method now"}));
        let settings = Settings { review: true, rules: true, ..Default::default() };
        let out = run(&mut s, root(), "Make the game. Game::render(&self) -> String.", None, None, &settings, &NoMap);
        assert!(out.plan.all_done(), "{}", out.report);
        assert_eq!(out.plan.steps.len(), 2, "one fix step, and its result is not reviewed again");
        // Planner, the step (2 turns), the reviewer (2 turns), the fix step.
        assert_eq!(s.requests.len(), 6);
        let text = |n: usize| s.requests[n][1]["content"].as_str().unwrap().to_string();
        assert!(text(1).contains("- [ ] Game::render(&self) -> String"), "{}", text(1));
        assert!(text(0).contains(PLAN_RULES), "with the checks on, the planner is asked for the rules");
        let review = text(3);
        assert!(review.starts_with("YOU ARE THE REVIEWER") && review.contains("Game::render(&self) -> String.") && review.contains("- render the level: render added"), "{review}");
        assert_eq!(s.calls.iter().filter(|c| c.name == "edit_file").count(), 1, "the reviewer changes no file");
        let fix = text(5);
        assert!(fix.starts_with("YOUR STEP (2 of 2): Fix what the review") && fix.contains("a free fn render(game: &Game)"), "{fix}");
        assert!(fix.contains("- [ ] src/render.rs: the task says"), "the gap is the fix step's rule");
        assert!(fix.contains("- step 1: render lives in src/render.rs"), "the first worker's note reaches the later one");
        assert!(s.log.iter().any(|l| l.contains("◎")));
        assert_eq!(s.workers.iter().filter(|w| w.starts_with("start")).count(), 3, "the reviewer has a sub-chat of its own");
    }

    #[test]
    fn a_step_that_failed_for_good_is_reviewed_and_fixed_before_the_rest_runs() {
        let mut s = Script::default();
        s.reply(&plan_json(&["types", "enemies", "render"]));
        s.result("edit_file", "Applied edit: src/types.rs");
        s.call("search_replace", json!({"path":"src/types.rs","reasoning":"types","search":"a","replace":"b"}));
        done(&mut s, "types added");
        s.call("finish_step", json!({"status":"failed","summary":"enemies half done","remaining":["zombie test fails"]}));
        s.reply("{\"action\":\"fail\",\"reason\":\"give up\"}");
        s.call("finish_step", json!({"status":"failed","summary":"one gap","remaining":["src/game.rs: the task says enemies move after the player; they do not"]}));
        done(&mut s, "enemies move");
        done(&mut s, "render added");
        done(&mut s, "all as the task says");
        let settings = Settings { review: true, ..Default::default() };
        let out = run(&mut s, root(), "Make the game", None, None, &settings, &NoMap);
        let goals: Vec<&str> = out.plan.steps.iter().map(|s| s.goal.as_str()).collect();
        assert_eq!(goals.len(), 4, "{goals:?}");
        assert!(goals[2].starts_with("Fix what the review after step 2 failed") && goals[3] == "render", "the fix comes before the steps after it: {goals:?}");
        let statuses: Vec<StepStatus> = out.plan.steps.iter().map(|s| s.status).collect();
        assert_eq!(statuses, [StepStatus::Done, StepStatus::Failed, StepStatus::Done, StepStatus::Done]);
        let tasks: Vec<String> = s.requests.iter().filter(|r| r.len() >= 2).filter_map(|r| r[1]["content"].as_str().map(str::to_string)).collect();
        let rescue = tasks.iter().find(|t| t.contains("The task stopped at step 2")).expect("a review after the failed step");
        assert!(rescue.starts_with("YOU ARE THE REVIEWER") && rescue.contains("enemies half done") && rescue.contains("do not list what they will do:\n- render"), "{rescue}");
        assert!(tasks.iter().any(|t| t.contains("Every step reports done.")), "the finished task is reviewed as well");
        assert!(!out.report.contains("Остановлено") && !out.report.contains("Stopped"), "{}", out.report);
        // Without review a failed step still stops the task.
        let mut s = Script::default();
        s.reply(&plan_json(&["types", "enemies"]));
        s.result("edit_file", "Applied edit: src/types.rs");
        s.call("search_replace", json!({"path":"src/types.rs","reasoning":"types","search":"a","replace":"b"}));
        done(&mut s, "types added");
        s.call("finish_step", json!({"status":"failed","summary":"no"}));
        s.reply("{\"action\":\"fail\",\"reason\":\"give up\"}");
        let out = run(&mut s, root(), "Make the game", None, None, &Settings::default(), &NoMap);
        assert_eq!(out.plan.steps.len(), 2);
        assert!(out.report.contains("give up"));
    }

    #[test]
    fn a_split_with_no_room_left_retries_the_step_part_by_part() {
        let mut s = Script::default();
        s.reply(&plan_json(&["s1", "s2", "s3", "s4", "s5", "s6", "s7"]));
        s.call("finish_step", json!({"status":"failed","summary":"too big"}));
        s.reply(&json!({"action":"split","steps":[{"goal":"p1"},{"goal":"p2"},{"goal":"p3"},{"goal":"p4"}]}).to_string());
        for _ in 0..4 {
            done(&mut s, "part done");
        }
        s.call("finish_step", json!({"status":"failed","summary":"too big too"}));
        s.reply(&json!({"action":"split","steps":[{"goal":"q1"},{"goal":"q2"},{"goal":"q3"}]}).to_string());
        for _ in 0..7 {
            done(&mut s, "done");
        }
        let out = run(&mut s, root(), "Big task", None, None, &settings(), &NoMap);
        assert!(out.plan.all_done(), "{}", out.report);
        assert_eq!(out.plan.steps.len(), 10, "the second split did not happen");
        assert!(s.log.iter().any(|l| l.contains("разбить нельзя") || l.contains("cannot split")));
        let retry = s.requests.iter().filter_map(|r| r.get(1)?["content"].as_str()).find(|t| t.contains("part by part")).expect("the retry is told the parts");
        assert!(retry.starts_with("YOUR STEP (5 of 10): s2") && retry.contains("1) q1 2) q2 3) q3"), "{retry}");
    }

    #[test]
    fn workers_start_with_what_the_main_agent_is_asked_with() {
        let mut s = Script::default();
        s.reply(&plan_json(&["add A", "use A"]));
        done(&mut s, "A added");
        done(&mut s, "A used");
        let lead = vec![json!({"role":"system","content":"MAIN AGENT INSTRUCTIONS AND GUIDE"}), json!({"role":"user","content":"THE USER'S REQUEST"})];
        let settings = Settings { lead: lead.clone(), ..Default::default() };
        run(&mut s, root(), "THE USER'S REQUEST", Some("GUIDE"), None, &settings, &NoMap);
        let workers: Vec<&Vec<Value>> = s.requests.iter().skip(1).collect();
        assert_eq!(workers.len(), 2);
        for turns in &workers {
            assert_eq!(turns[..2], lead[..], "the same turns as the main agent, the request included");
            let step = turns[2]["content"].as_str().unwrap();
            assert!(step.starts_with(worker::INSTRUCTIONS) && step.contains("YOUR STEP") && step.contains("Project map"), "{step}");
            assert!(step.contains("the user's request above") && !step.contains("exactly as the user gave it"), "the task is not repeated");
            assert!(step.contains(TASK_WINS));
            assert!(!step.contains("GUIDE"), "the guide is in the main agent's instructions already");
        }
    }

    #[test]
    fn a_review_that_finds_nothing_adds_nothing() {
        let mut s = Script::default();
        s.reply(&plan_json(&["add A"]));
        s.result("edit_file", "Applied edit: src/a.rs");
        s.call("search_replace", json!({"path":"src/a.rs","reasoning":"A","search":"a","replace":"b"}));
        done(&mut s, "A added");
        done(&mut s, "all as the task says");
        let settings = Settings { review: true, ..Default::default() };
        let out = run(&mut s, root(), "Add A", None, None, &settings, &NoMap);
        assert!(out.plan.all_done() && out.plan.steps.len() == 1);
        assert_eq!(s.requests.len(), 4);
        // Without review (the default here), the step's end is the task's end.
        let mut s = Script::default();
        s.reply(&plan_json(&["add A"]));
        done(&mut s, "A added");
        run(&mut s, root(), "Add A", None, None, &Settings::default(), &NoMap);
        assert_eq!(s.requests.len(), 2);
    }

    #[test]
    fn a_tests_step_must_leave_tests_that_run() {
        let mut s = Script::default();
        s.reply(&json!({"steps":[{"goal":"tests","done_when":"they compile","files":[],"tests":true}]}).to_string());
        s.result("create_file", "Applied edit: tests/rules.rs");
        s.call("create_file", json!({"path":"tests/rules.rs","content":"x"}));
        done(&mut s, "tests written");
        s.reply("{\"action\":\"fail\",\"reason\":\"no\"}");
        s.result("run_command", "Exit code: 0");
        s.result("run_command", "Tool error: Exit code: 101\nerror[E0425]: cannot find function `act`");
        let settings = Settings { cargo: false, tests: Some("cargo test".into()), ..Default::default() };
        let out = run(&mut s, root(), "Make the game", None, None, &settings, &NoMap);
        assert_eq!(out.plan.steps[0].status, StepStatus::Failed);
        assert!(out.plan.steps[0].summary.as_ref().unwrap().result.contains("the tests do not compile or run"));
    }

    #[test]
    fn a_step_out_of_turns_with_compiling_edits_goes_on_from_them() {
        let mut s = Script::default();
        s.reply(&plan_json(&["build B"]));
        s.result("edit_file", &format!("Applied edit: src/b.rs{AUTO_CHECK}OK: compiles, 0 warnings."));
        s.call("search_replace", json!({"path":"src/b.rs","reasoning":"B starts here","search":"x","replace":"y"}));
        for n in 0..9 {
            s.call("read_file", json!({"path":format!("{n}.rs")}));
        }
        s.reply("{\"action\":\"retry\",\"hint\":\"finish B\"}");
        done(&mut s, "B built");
        let out = run(&mut s, root(), "Build B", None, None, &settings(), &NoMap);
        assert!(out.plan.all_done());
        assert!(s.rollbacks.is_empty(), "its work is not thrown away");
        assert_eq!(s.snapshots, 1, "the second attempt keeps the first one's checkpoint");
        let decision = s.requests.iter().find(|r| r.len() == 2 && r[1]["content"].as_str().unwrap().contains("Choose what happens next")).unwrap();
        assert!(decision[1]["content"].as_str().unwrap().contains("keeping its changes, which compile"));
        let retry = &s.requests.last().unwrap()[1]["content"].as_str().unwrap().to_string();
        assert!(retry.contains("Its changes are KEPT in src/b.rs") && !retry.contains("rolled back"), "{retry}");
        assert_eq!(out.plan.steps[0].summary.as_ref().unwrap().files_changed, ["src/b.rs"], "the kept file still counts as the step's change");
        assert!(out.report.contains("src/b.rs"));
    }

    #[test]
    fn a_step_that_keeps_getting_closer_is_not_thrown_away() {
        // The run that gave up: attempt 1 said "failed" on its last turn with
        // compiling edits, attempt 2 left one compiler error, then the planner
        // split it without criteria.
        let mut s = Script::default();
        s.reply(&plan_json(&["add views"]));
        s.result("edit_file", &format!("Applied edit: src/v.rs{AUTO_CHECK}OK: compiles, 0 warnings."));
        s.result("edit_file", &format!("Applied edit: src/v.rs{AUTO_CHECK}src/v.rs:71:5: error[E0308]: `match` arms have incompatible types"));
        let attempt = |s: &mut Script, n: usize| {
            s.call("search_replace", json!({"path":"src/v.rs","reasoning":"views","search":format!("x{n}"),"replace":"y"}));
            for r in 0..8 {
                s.call("read_file", json!({"path":format!("{n}_{r}.rs")}));
            }
            s.call("finish_step", json!({"status":"failed","summary":"not finished"}));
        };
        attempt(&mut s, 1);
        s.reply("{\"action\":\"retry\",\"hint\":\"go on\"}");
        attempt(&mut s, 2);
        s.reply("{\"action\":\"split\",\"steps\":[{\"goal\":\"fix v.rs\"},{\"goal\":\"wire it\"}]}");
        done(&mut s, "fixed");
        done(&mut s, "wired");
        let out = run(&mut s, root(), "Add views", None, None, &settings(), &NoMap);
        assert!(s.rollbacks.is_empty(), "nothing that compiles, or nearly, is rolled back");
        let part = s.requests.iter().find(|r| r[1]["content"].as_str().unwrap().starts_with("YOUR STEP (1 of 2): fix v.rs")).unwrap();
        let brief = part[1]["content"].as_str().unwrap();
        assert!(brief.contains("Its changes are KEPT in src/v.rs") && brief.contains("E0308"), "the first part goes on from the error: {brief}");
        assert_eq!(out.plan.steps[0].summary.as_ref().unwrap().files_changed, ["src/v.rs"]);
        let second_decision = s.requests.iter().filter(|r| r.len() == 2 && r[1]["content"].as_str().unwrap().contains("Choose what happens next")).nth(1).unwrap();
        let text = second_decision[1]["content"].as_str().unwrap();
        assert!(text.contains("only the listed compiler errors are left (allowed)"), "a third attempt is allowed: {text}");
        assert!(out.plan.all_done(), "the split parts got criteria and ran: {}", out.report);
        assert_eq!(out.plan.steps.iter().map(|s| s.done_when.as_str()).collect::<Vec<_>>(), ["cargo check passes", "cargo check passes"]);
    }

    #[test]
    fn a_question_goes_back_to_the_ordinary_agent_without_workers() {
        let mut s = Script::default();
        s.reply("{\"direct\":\"the user asks how to start it\"}");
        let out = run(&mut s, root(), "how do I start the TUI?", None, None, &settings(), &NoMap);
        assert!(out.direct && !out.stopped && out.report.is_empty());
        assert_eq!(s.requests.len(), 1, "only the planner was asked");
        assert_eq!((s.snapshots, s.workers.len()), (0, 0));
        assert!(s.requests[0][1]["content"].as_str().unwrap().contains("{\"direct\":\"why\"}"), "the planner is told it may hand it back");
    }

    #[test]
    fn a_failed_step_is_rolled_back_and_retried_with_its_failure() {
        let mut s = Script::default();
        s.reply(&plan_json(&["fix B"]));
        s.call("finish_step", json!({"status":"failed","summary":"B's trait bound is wrong","remaining":["src/b.rs: error[E0277]"]}));
        s.reply("{\"action\":\"retry\",\"hint\":\"read the trait first\"}");
        done(&mut s, "B fixed");
        let out = run(&mut s, root(), "Fix B", None, None, &settings(), &NoMap);
        assert!(out.plan.all_done());
        assert_eq!(out.plan.steps[0].attempts, 2);
        assert_eq!(s.rollbacks, ["snap1"], "the failed attempt is undone first");
        let decision = s.requests[2][1]["content"].as_str().unwrap();
        assert!(decision.contains("E0277") && decision.contains("run the step again, from its checkpoint (allowed)"));
        let retry = s.requests[3][1]["content"].as_str().unwrap();
        assert!(retry.contains("read the trait first") && retry.contains("B's trait bound is wrong") && retry.contains("rolled back"));
        assert!(s.log.iter().any(|l| l.contains("↻")) && s.log.iter().any(|l| l.contains("↩")));
    }

    #[test]
    fn retries_end_at_the_limit_and_a_bad_plan_becomes_one_step() {
        let mut s = Script::default();
        s.reply("I think we should first look around.");
        s.reply("still no json");
        s.call("finish_step", json!({"status":"failed","summary":"no"}));
        s.reply("{\"action\":\"retry\",\"hint\":\"again\"}");
        s.call("finish_step", json!({"status":"failed","summary":"no again"}));
        s.reply("{\"action\":\"retry\",\"hint\":\"third time\"}");
        s.call("finish_step", json!({"status":"failed","summary":"no for the third time"}));
        // Retry is no longer allowed: the first answer is refused, then fail.
        s.reply("{\"action\":\"retry\",\"hint\":\"once more\"}");
        s.reply("{\"action\":\"fail\",\"reason\":\"cannot be done\"}");
        let out = run(&mut s, root(), "Do the impossible", None, None, &settings(), &NoMap);
        assert_eq!(out.plan.steps.len(), 1);
        assert_eq!(out.plan.steps[0].goal, "Do the impossible");
        assert_eq!(out.plan.steps[0].status, StepStatus::Failed);
        assert_eq!(s.rollbacks.len(), 3, "rolled back before each retry and when giving up");
        let third = s.requests[6][1]["content"].as_str().unwrap();
        assert!(third.contains("Attempt 1 ended failed") && third.contains("Attempt 2 ended failed"), "the third attempt knows both: {third}");
        assert!(s.requests[8][3]["content"].as_str().unwrap().contains("retry is not allowed"));
        assert!(out.report.contains("cannot be done"));
        assert!(!s.calls.iter().any(|c| c.name == "check"), "nothing changed: no final check");
    }

    #[test]
    fn a_split_replaces_the_step_and_a_denial_stops_without_asking_the_model() {
        let mut s = Script::default();
        s.reply(&plan_json(&["big step", "last"]));
        s.call("finish_step", json!({"status":"blocked","summary":"too big for 10 turns"}));
        s.reply(&json!({"action":"split","steps":[{"goal":"part 1","done_when":"x"},{"goal":"part 2","done_when":"y"}]}).to_string());
        done(&mut s, "p1");
        s.result("edit_file", "User denied this action.");
        s.call("search_replace", json!({"path":"a.rs","reasoning":"r","search":"a","replace":"b"}));
        let out = run(&mut s, root(), "Big", None, None, &settings(), &NoMap);
        let goals: Vec<_> = out.plan.steps.iter().map(|x| (x.goal.as_str(), x.status)).collect();
        assert_eq!(goals, [("part 1", StepStatus::Done), ("part 2", StepStatus::Blocked), ("last", StepStatus::Pending)]);
        assert!(s.replies.is_empty() && s.requests.len() == 5, "no decision request after the user's no");
        assert!(out.report.contains("part 2"));
    }
}
