//! The orchestrator: plans the task, runs one worker per step, strictly one
//! after another, and decides what follows a step that did not get done.
//!
//! It is mostly Rust. The model is asked only for the plan and, after a
//! failed step, for a decision; a done step simply leads to the next one.
use super::{
    Host, assistant_message,
    plan::{self, Decision, Draft, PlanState, StepStatus},
    repo_map::{self, RepoMapProvider},
    worker,
};
use crate::agent_tools::clipped;
use serde_json::{Value, json};
use std::path::Path;

/// The orchestrator's fixed instructions (after the shared static block).
pub const INSTRUCTIONS: &str = "ROLE: you are the planner (orchestrator) of loc.ai's coding agent. You never edit files: workers with a fresh, small context each carry out one step, one after another, and report back in a sentence or two. You see the project map, the plan and those reports. Answer with JSON only, no prose.";

const PLAN_REQUEST: &str = "Make a plan for the task above. 1 to 7 steps: 3 to 7 for a larger task, 1 or 2 for a small one. Each step must be atomic: one worker can do it in at most 10 turns, touching 1 to 3 files, and it has a checkable criterion (for example \"cargo check passes\" or \"test foo passes\"). Order the steps so each builds only on earlier ones. Name the files each step needs, with paths from the project map. Answer with JSON only:\n{\"steps\":[{\"goal\":\"what to change, and where\",\"done_when\":\"checkable criterion\",\"files\":[\"relative/path.rs\"]}]}";

pub struct Settings {
    pub max_turns: usize,
    /// Worker runs in one task, retries included.
    pub max_workers: usize,
    /// Context of one request, in tokens (at most `super::MAX_CONTEXT`).
    pub context: u64,
    pub max_output: u64,
    pub cargo: bool,
    /// Put the project back to the step's checkpoint before a retry, a
    /// split or giving up, so failed attempts leave nothing behind.
    pub rollback: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self { max_turns: worker::MAX_TURNS, max_workers: 12, context: super::MAX_CONTEXT, max_output: 4096, cargo: false, rollback: true }
    }
}

pub struct Outcome {
    /// The final state, for callers that show or test it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub plan: PlanState,
    /// The answer for the user (Markdown).
    pub report: String,
    pub stopped: bool,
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

struct Run<'a, H: Host> {
    host: &'a mut H,
    root: &'a Path,
    settings: &'a Settings,
    planner: String,
    worker: String,
    tools: Value,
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
        "Оркестратор: карта проекта {} симв., контекст воркера до {} токенов, до {} ходов на шаг",
        "Orchestrator: repo map {} chars, worker context up to {} tokens, up to {} turns a step",
        map.chars().count(),
        settings.context,
        settings.max_turns
    ));
    let mut run = Run {
        host,
        root,
        settings,
        planner: format!("{shared}\n\n{INSTRUCTIONS}"),
        worker: format!("{shared}\n\n{}", worker::INSTRUCTIONS),
        tools: worker::tools(settings.cargo),
    };
    run.task(task, checkpoint)
}

impl<H: Host> Run<'_, H> {
    fn task(&mut self, task: &str, checkpoint: Option<String>) -> Outcome {
        let Some(drafts) = self.plan(task) else {
            return Outcome { report: String::new(), plan: PlanState::new(task, vec![]), stopped: true };
        };
        let mut plan = PlanState::new(task, drafts);
        plan.checkpoint = checkpoint;
        self.host.log(&crate::lformat!("План ({} шагов):", "Plan ({} steps):", plan.steps.len()));
        for (n, step) in plan.steps.iter().enumerate() {
            self.host.log(&format!("  {}. {} — {}", n + 1, step.goal, step.done_when));
        }
        let mut workers = 0;
        let mut stopped = false;
        let mut halted: Option<String> = None;
        while let Some(id) = plan.next_pending() {
            if self.host.stopped() {
                stopped = true;
                break;
            }
            if workers >= self.settings.max_workers {
                halted = Some(crate::lformat!("достигнут лимит в {} запусков воркеров", "the limit of {} worker runs was reached", workers));
                break;
            }
            workers += 1;
            let snapshot = self.host.snapshot();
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
            let brief = worker::Brief {
                prefix: self.worker.clone(),
                task: self.brief(&plan, id),
                max_turns: self.settings.max_turns,
                context: self.settings.context,
                max_output: self.settings.max_output,
                cargo: self.settings.cargo,
            };
            self.host.worker_started(&super::WorkerInfo {
                step: k,
                steps: n,
                attempt: step.attempts + 1,
                goal: step.goal.clone(),
                brief: brief.task.clone(),
                max_turns: brief.max_turns,
            });
            let summary = worker::run(self.host, &self.tools, &brief);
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
                    self.host.log(&crate::lformat!("→ Дальше, изменения шага сохранены: {reason}", "→ Going on, the step's changes kept: {reason}"));
                }
                Some(Decision::Retry { hint }) => {
                    self.rollback(&mut plan, id);
                    match plan.retry(id, Some(hint.clone())) {
                        Ok(()) => self.host.log(&crate::lformat!("↻ Повтор шага {k}: {hint}", "↻ Retrying step {k}: {hint}")),
                        Err(e) => {
                            halted = Some(e);
                            break;
                        }
                    }
                }
                Some(Decision::Split(parts)) => {
                    self.rollback(&mut plan, id);
                    let count = parts.len();
                    match plan.split(id, parts) {
                        Ok(_) => self.host.log(&crate::lformat!("✂ Шаг {k} разбит на {count}", "✂ Step {k} split into {count}")),
                        Err(e) => {
                            halted = Some(e);
                            break;
                        }
                    }
                }
                Some(Decision::Fail { reason }) => {
                    if self.settings.rollback {
                        self.rollback(&mut plan, id);
                    }
                    halted = Some(reason);
                    break;
                }
            }
        }
        if let Some(reason) = &halted {
            self.host.log(&crate::lformat!("■ Остановка: {reason}", "■ Stopped: {reason}"));
        }
        let check = (!stopped && self.settings.cargo && !plan.touched_files.is_empty()).then(|| {
            self.host.log(&crate::lformat!("Итоговая проверка: cargo check", "Final check: cargo check"));
            self.host.run_tool(&crate::agent_tools::Call { id: String::new(), name: "check".into(), arguments: "{}".into() })
        });
        let report = report(&plan, halted.as_deref(), check.as_deref(), stopped);
        Outcome { plan, report, stopped }
    }

    /// The plan from the model, asked twice at most; one step for the
    /// whole task when it cannot make one. None: stopped.
    fn plan(&mut self, task: &str) -> Option<Vec<Draft>> {
        let mut turns = vec![
            json!({"role":"system","content":self.planner}),
            json!({"role":"user","content":format!("TASK:\n{}\n\n{PLAN_REQUEST}", clipped(task, 6000))}),
        ];
        for attempt in 0..2 {
            let reply = match self.host.ask(&turns, None, self.settings.max_output) {
                Ok(Some(reply)) => reply,
                Ok(None) => return None,
                Err(e) => {
                    self.host.log(&crate::lformat!("План не получен: {e}", "No plan: {e}"));
                    break;
                }
            };
            match plan::parse_plan(&reply.text) {
                Ok(drafts) => return Some(drafts),
                Err(e) if attempt == 0 => {
                    self.host.log(&crate::lformat!("План не разобран ({e}), повторный запрос", "The plan does not parse ({e}); asking again"));
                    turns.push(assistant_message(&reply));
                    turns.push(json!({"role":"user","content":format!("Validation error: {e}. Answer again with the JSON object only.")}));
                }
                Err(e) => self.host.log(&crate::lformat!("План не разобран ({e})", "The plan does not parse ({e})")),
            }
        }
        if self.host.stopped() {
            return None;
        }
        self.host.log(&crate::lformat!("Вся задача пойдёт одним шагом", "The whole task goes as one step"));
        let goal = clipped(task, 500);
        let done_when = if self.settings.cargo { "the task is done and cargo check passes" } else { "the task is done" };
        Some(vec![Draft { goal, done_when: done_when.into(), files: vec![] }])
    }

    /// The step's own part of the worker request: it goes last, after the
    /// static block, and is the only thing that differs between workers.
    fn brief(&self, plan: &PlanState, id: usize) -> String {
        let step = plan.get(id).unwrap();
        let (k, n) = plan.position(id);
        let mut out = format!("YOUR STEP ({k} of {n}): {}\nDone when: {}\n", step.goal, step.done_when);
        out.push_str(&format!("The whole task, for context only (other workers do the other steps):\n{}\n", clipped(&plan.goal, 800)));
        let completed = plan.completed();
        out.push_str(&format!("Done so far:\n{}\n", if completed.is_empty() { "nothing yet".into() } else { completed }));
        if let Some(hint) = &step.hint {
            out.push_str(&format!("Planner's advice for this attempt: {hint}\n"));
        }
        if let Some(failure) = &step.last_failure {
            out.push_str(&format!("An earlier attempt failed{}:\n{failure}\nDo not repeat what failed.\n", if self.settings.rollback { " and was rolled back" } else { "" }));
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
        let can_retry = step.attempts < plan::MAX_ATTEMPTS;
        let can_split = step.depth < plan::MAX_SPLIT_DEPTH;
        let yes = |b: bool| if b { "allowed" } else { "NOT allowed" };
        let request = format!(
            "PLAN:\n{}\nStep {k} ended {} after {} attempt(s).\nWorker report: {}\nFiles it changed: {}\nOpen errors:\n{}\n\nChoose what happens next:\n- {{\"action\":\"retry\",\"hint\":\"what to do differently\"}}: run the step again from its checkpoint ({}).\n- {{\"action\":\"split\",\"steps\":[2 to 4 smaller steps like in the plan]}}: replace it with smaller steps ({}).\n- {{\"action\":\"next\",\"reason\":\"why\"}}: keep its changes and go on, only if the later steps do not depend on it.\n- {{\"action\":\"fail\",\"reason\":\"why\"}}: stop the task.\nAnswer with JSON only.",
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
            let decision = plan::parse_decision(&reply.text).and_then(|d| match &d {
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
        assert!(decision.contains("E0277") && decision.contains("run the step again from its checkpoint (allowed)"));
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
        // Retry is no longer allowed: the first answer is refused, then fail.
        s.reply("{\"action\":\"retry\",\"hint\":\"once more\"}");
        s.reply("{\"action\":\"fail\",\"reason\":\"cannot be done\"}");
        let out = run(&mut s, root(), "Do the impossible", None, None, &settings(), &NoMap);
        assert_eq!(out.plan.steps.len(), 1);
        assert_eq!(out.plan.steps[0].goal, "Do the impossible");
        assert_eq!(out.plan.steps[0].status, StepStatus::Failed);
        assert_eq!(s.rollbacks.len(), 2, "rolled back before the retry and when giving up");
        assert!(s.requests[6][3]["content"].as_str().unwrap().contains("retry is not allowed"));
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
