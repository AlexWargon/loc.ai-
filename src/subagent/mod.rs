//! Orchestrator + ephemeral workers for the coding agent.
//!
//! Instead of one long chat that the model has to compress into notes, the
//! state of a task lives in Rust ([`plan::PlanState`]). The orchestrator sees
//! only the repo map, the plan and short [`plan::StepSummary`] reports; each
//! step is done by a worker that starts with a clean context, has a hard
//! turn limit and leaves nothing behind but its summary.
//!
//! Made for a local model on 8 GB of VRAM: everything runs strictly one
//! request at a time, a worker's context stays within `MAX_CONTEXT` tokens
//! (KV cache past ~16k pushes MoE experts out to system RAM), and every
//! request starts with the same static block (instructions, tool
//! definitions, project guide, repo map) so the engine can reuse its prefix
//! cache; what changes per step goes at the end.
//!
//! The layer talks to the agent session only through [`Host`]: model
//! requests, tool calls (with the usual approval, step cards and automatic
//! `cargo check`), checkpoints and the log.

pub mod checkpoint;
pub mod guard;
pub mod orchestrator;
pub mod output;
pub mod plan;
pub mod repo_map;
pub mod verify;
pub mod worker;

use crate::agent_tools::Call;
use serde_json::Value;

/// Largest context of one worker or orchestrator request, in tokens.
pub const MAX_CONTEXT: u64 = 16_384;
/// Context a worker aims to stay within; older tool output is trimmed
/// past it.
pub const TARGET_CONTEXT: usize = 12_288;

/// How big a sub-agent's chat may grow. Either way every worker is a chat
/// of its own (its turns never reach the planner or the next worker) and
/// the workers run one after another on the one loaded model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ContextStrategy {
    /// Every request stays within `MAX_CONTEXT`, older tool output is
    /// trimmed past `TARGET_CONTEXT`: the KV cache stays small on 8 GB.
    Shared,
    /// Every worker gets the model's whole context. The default: it did as
    /// well as everything else on the evals, in half the time.
    #[default]
    Isolated,
}
impl ContextStrategy {
    /// Context of one request, in tokens, for a model with this context.
    pub fn context(self, model: u64) -> u64 {
        match self {
            Self::Shared => model.min(MAX_CONTEXT),
            Self::Isolated => model,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Self::Shared => "Shared",
            Self::Isolated => "Isolated",
        }
    }
}

/// One model reply, as this layer sees it.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<Call>,
    /// The output token limit cut the reply off.
    pub truncated: bool,
}

/// What the orchestrator and its workers need from the agent session.
pub trait Host {
    /// One model request. `tools`: the tool definitions to offer, None for
    /// a text-only answer. Ok(None) means the user stopped the task.
    fn ask(&mut self, turns: &[Value], tools: Option<&Value>, max_output: u64) -> Result<Option<Reply>, String>;
    /// Runs one tool call the usual way: validation, the user's approval,
    /// the step card and, after a Rust edit, the automatic `cargo check`.
    /// Returns the result text the model gets ("Tool error: …" on failure).
    fn run_tool(&mut self, call: &Call) -> String;
    /// Estimated prompt tokens of these turns, scaled by what the server
    /// reported for earlier requests.
    fn tokens(&self, turns: &[Value]) -> usize;
    /// One line of the task log (state transitions), shown to the user.
    fn log(&mut self, line: &str);
    fn stopped(&self) -> bool;
    /// A snapshot of the project before a step; None outside git.
    fn snapshot(&mut self) -> Option<String>;
    /// Puts the project back as it was in the snapshot; returns how many
    /// files changed.
    fn rollback(&mut self, commit: &str) -> Result<usize, String>;
    /// A worker begins: until `worker_finished`, what it thinks, writes and
    /// does belongs to its own sub-chat.
    fn worker_started(&mut self, _info: &WorkerInfo) {}
    fn worker_turn(&mut self, _turn: usize) {}
    fn worker_finished(&mut self, _summary: &plan::StepSummary) {}
}

/// A worker as the user sees it in its sub-chat.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkerInfo {
    pub step: usize,
    pub steps: usize,
    pub attempt: usize,
    pub goal: String,
    /// The step as the worker gets it.
    pub brief: String,
    pub max_turns: usize,
}

/// The assistant turn for a reply, in the OpenAI chat format.
pub fn assistant_message(reply: &Reply) -> Value {
    let mut message = serde_json::json!({"role":"assistant","content":reply.text});
    if !reply.calls.is_empty() {
        message["tool_calls"] = reply
            .calls
            .iter()
            .map(|c| serde_json::json!({"id":c.id,"type":"function","function":{"name":c.name,"arguments":c.arguments}}))
            .collect();
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_tools::Config;

    #[test]
    fn the_context_strategy_is_saved_with_the_chat_and_isolated_is_the_default() {
        let old: Config = serde_json::from_str(r#"{"enabled":true,"subagents":true}"#).unwrap();
        assert_eq!(old.subagent_context, ContextStrategy::Isolated);
        // Saved when Shared was the default: that was no choice, it is read as the new default.
        let old: Config = serde_json::from_str(r#"{"enabled":true,"subagents":true,"subagent_context":"Shared"}"#).unwrap();
        assert_eq!(old.subagent_context, ContextStrategy::Isolated);
        assert!(!old.subagent_checks, "no extra checks by default");
        let config = Config { subagents: true, subagent_context: ContextStrategy::Shared, ..Default::default() };
        let back: Config = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(back.subagent_context, ContextStrategy::Shared, "a choice made now is kept");
        assert_eq!(ContextStrategy::Shared.context(49_152), MAX_CONTEXT);
        assert_eq!(ContextStrategy::Isolated.context(49_152), 49_152);
        assert_eq!(ContextStrategy::Shared.context(8192), 8192);
    }
}

#[cfg(test)]
pub(crate) mod testing {
    //! A scripted host for the tests of this layer.
    use super::*;
    use std::collections::VecDeque;

    #[derive(Default)]
    pub struct Script {
        /// Replies in order; when they run out, `ask` fails.
        pub replies: VecDeque<Reply>,
        /// Tool results by tool name; the default is a plain success.
        pub results: std::collections::HashMap<String, VecDeque<String>>,
        pub requests: Vec<Vec<Value>>,
        pub tools_offered: Vec<bool>,
        pub calls: Vec<Call>,
        pub log: Vec<String>,
        pub snapshots: usize,
        pub rollbacks: Vec<String>,
        /// Worker starts, turns and ends, in order.
        pub workers: Vec<String>,
    }
    impl Script {
        pub fn reply(&mut self, text: &str) -> &mut Self {
            self.replies.push_back(Reply { text: text.into(), ..Default::default() });
            self
        }
        pub fn call(&mut self, name: &str, arguments: Value) -> &mut Self {
            let id = format!("c{}", self.replies.len());
            self.replies.push_back(Reply {
                calls: vec![Call { id, name: name.into(), arguments: arguments.to_string() }],
                ..Default::default()
            });
            self
        }
        pub fn raw_call(&mut self, name: &str, arguments: &str) -> &mut Self {
            self.replies.push_back(Reply {
                calls: vec![Call { id: "raw".into(), name: name.into(), arguments: arguments.into() }],
                ..Default::default()
            });
            self
        }
        pub fn result(&mut self, tool: &str, text: &str) -> &mut Self {
            self.results.entry(tool.into()).or_default().push_back(text.into());
            self
        }
        /// The tool results the model saw, in order.
        pub fn tool_results(&self) -> Vec<String> {
            self.requests
                .last()
                .map(|turns| {
                    turns.iter().filter(|t| t["role"] == "tool").map(|t| t["content"].as_str().unwrap_or("").to_string()).collect()
                })
                .unwrap_or_default()
        }
    }
    impl Host for Script {
        fn ask(&mut self, turns: &[Value], tools: Option<&Value>, _max_output: u64) -> Result<Option<Reply>, String> {
            self.requests.push(turns.to_vec());
            self.tools_offered.push(tools.is_some());
            self.replies.pop_front().map(Some).ok_or_else(|| "script ran out of replies".into())
        }
        fn run_tool(&mut self, call: &Call) -> String {
            self.calls.push(call.clone());
            self.results
                .get_mut(&call.name)
                .and_then(VecDeque::pop_front)
                .unwrap_or_else(|| if call.name == "edit_file" { format!("Applied edit: {}", call.name) } else { "ok".into() })
        }
        fn tokens(&self, turns: &[Value]) -> usize {
            turns.iter().map(|t| t.to_string().len() / 4).sum()
        }
        fn log(&mut self, line: &str) {
            self.log.push(line.into());
        }
        fn stopped(&self) -> bool {
            false
        }
        fn snapshot(&mut self) -> Option<String> {
            self.snapshots += 1;
            Some(format!("snap{}", self.snapshots))
        }
        fn rollback(&mut self, commit: &str) -> Result<usize, String> {
            self.rollbacks.push(commit.into());
            Ok(1)
        }
        fn worker_started(&mut self, info: &WorkerInfo) {
            self.workers.push(format!("start {}/{} #{}", info.step, info.steps, info.attempt));
        }
        fn worker_turn(&mut self, turn: usize) {
            self.workers.push(format!("turn {turn}"));
        }
        fn worker_finished(&mut self, summary: &plan::StepSummary) {
            self.workers.push(format!("end {}", summary.status.word()));
        }
    }
}
