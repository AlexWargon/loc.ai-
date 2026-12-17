use crate::backends::ModelChoice;
use crate::model::{GenerationStats, Message, Settings};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::os::windows::process::CommandExt;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::{Duration, Instant},
};

pub const URL: &str = "http://127.0.0.1:8081";
pub const MODEL: &str = "qwen4-35b-a3b-custom-heretic-v2-iq4-xs-chat";
pub enum Event {
    AgentPhase(u64, crate::reply_state::ReplyState),
    RetractDraft(u64, String),
    AgentAction(u64, crate::agent_tools::Action),
    AgentWireAppend(u64, Vec<Value>),
    AgentApproval(crate::agent::Pending),
    /// A git snapshot of the project taken before the task.
    Checkpoint(u64, String),
    /// A sub-agent of the reply starts, takes a turn or ends.
    SubAgent(u64, crate::model::SubAgentEvent),
    /// What a checked solution taught: proposals or already saved items.
    Learned(u64, Vec<crate::memory::Learned>),
    Status(String),
    Ready(ModelChoice, u64),
    Catalog(Vec<ModelChoice>),
    Notice(String),
    Stats(u64, GenerationStats, bool),
    Chunk(String),
    /// Thinking text of the reply in progress.
    Reasoning(String),
    Usage(u64),
    Done(bool),
    Error(String),
    ModelStopped,
    Resources(crate::resources::Resources),
    Attachments(u64, Vec<crate::attachments::Attachment>, Vec<String>),
}
pub(crate) fn client(timeout: u64) -> Result<Client, String> {
    Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(timeout))
        .build()
        .map_err(|e| e.to_string())
}
pub(crate) fn health() -> Result<Value, String> {
    client(5)?
        .get(format!("{URL}/health"))
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|e| e.to_string())
}
pub(crate) fn runtime_profile(root: &Path, action: &str, profile: &str) -> Command {
    let mut c = Command::new(root.join("runtime/terminal/current/python/python.exe"));
    c.arg(root.join("runtime/terminal/current/strata.py"))
        .args(["runtime", action, "--profile", profile]);
    if action == "start" {
        c.args(["--wait", "600"]);
    }
    c.args(["--output", "json"]);
    strata_env(&mut c, root);
    c
}
pub(crate) fn strata_env(c: &mut Command, root: &Path) {
    c.current_dir(root)
        .creation_flags(0x08000000)
        .stdin(Stdio::null());
    for (key, rel) in [
        ("LOCALAPPDATA", "runtime/localappdata"),
        ("STRATA_DATA_DIR", "runtime"),
        ("STRATA_COMPONENTS_DIR", "runtime/components"),
        ("STRATA_PROFILE_DIR", "runtime/profiles"),
        ("STRATA_RUNTIME_DIR", "runtime/sessions"),
        ("STRATA_INSTALL_DIR", "workspace"),
    ] {
        c.env(key, root.join(rel));
    }
    c.env("PYTHONUTF8", "1").env("PYTHONNOUSERSITE", "1");
}
pub(crate) fn notify(tx: &Sender<Event>, ctx: &eframe::egui::Context, e: Event) {
    // Coalesce streaming updates into one frame instead of repainting for
    // every token. Text and engine timings enter the queue immediately.
    let streaming = matches!(&e, Event::Chunk(_) | Event::Reasoning(_) | Event::Stats(_, _, false));
    let _ = tx.send(e);
    if streaming {
        crate::motion::next_frame(ctx);
    } else {
        ctx.request_repaint();
    }
}
#[cfg(test)]
pub(crate) fn ready_context(h: &Value) -> Result<Option<u64>, String> {
    ready_context_for(h, MODEL)
}
pub(crate) fn ready_context_for(h: &Value, model: &str) -> Result<Option<u64>, String> {
    if h["model"].as_str().is_some_and(|name| name != model) {
        return Err("Порт 8081 занят другой моделью".into());
    }
    Ok(if h["model"] == model && h["loaded"] == true {
        Some(h["max_context"].as_u64().unwrap_or(32768))
    } else {
        None
    })
}
fn runtime_status(root: &Path, profile: &str) -> Option<Value> {
    let output = runtime_profile(root, "status", profile).output().ok()?;
    serde_json::from_slice(&output.stdout).ok()
}
fn managed_active(status: &Value) -> bool {
    matches!(
        status["state"].as_str(),
        Some("starting" | "ready" | "stopping")
    )
}
fn live_runtime_conflict(log: &str) -> bool {
    log.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .any(|v| {
            v["error"]["code"] == 6
                && v["error"]["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("live managed runtime"))
        })
}
fn runtime_message(log: &str) -> String {
    log.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| log.trim().to_string())
}
#[cfg(test)]
fn await_strata_ready(
    probe: impl FnMut() -> Result<Value, String>,
    check_owner: impl FnMut() -> Result<(), String>,
    pause: impl FnMut(),
    timeout: Duration,
) -> Result<u64, String> {
    await_strata_ready_for(probe, check_owner, pause, timeout, MODEL)
}
fn await_strata_ready_for(
    mut probe: impl FnMut() -> Result<Value, String>,
    mut check_owner: impl FnMut() -> Result<(), String>,
    mut pause: impl FnMut(),
    timeout: Duration,
    model: &str,
) -> Result<u64, String> {
    let started = Instant::now();
    loop {
        if let Ok(h) = probe() {
            if let Some(context) = ready_context_for(&h, model)? {
                return Ok(context);
            }
        }
        check_owner()?;
        if started.elapsed() >= timeout {
            return Err(
                "Strata не стала готова за отведённое время; проверьте журнал запуска.".into(),
            );
        }
        pause();
    }
}
pub fn ensure_strata_choice(root: &Path, choice: &ModelChoice) -> Result<u64, String> {
    crate::strata_models::ensure_runtime_profile(root, choice)?;
    let profile = crate::strata_models::profile(choice);
    if let Ok(h) = health() {
        if let Some(context) = ready_context_for(&h, &choice.model_id)? {
            return Ok(context);
        }
    }
    // A managed server may still be importing/loading, and /health may refuse
    // connections during that time. Its lease is not permission to start twice.
    if !runtime_status(root, profile).as_ref().is_some_and(managed_active) {
        let out = runtime_profile(root, "start", profile).output().map_err(|e| e.to_string())?;
        let log = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let _ = std::fs::write(root.join("runtime/native-gui/startup.log"), &log);
        // Another client can win the start race after our status check.
        if !out.status.success() && !live_runtime_conflict(&log) {
            return Err(runtime_message(&log));
        }
    }
    let mut checked = Instant::now() - Duration::from_secs(3);
    await_strata_ready_for(
        health,
        || {
            if checked.elapsed() >= Duration::from_secs(3) {
                checked = Instant::now();
                if let Some(status) = runtime_status(root, profile) {
                    if matches!(
                        status["state"].as_str(),
                        Some("failed" | "stopped" | "stale")
                    ) {
                        let reason = status["error"]
                            .as_str()
                            .or_else(|| status["error"]["message"].as_str())
                            .unwrap_or("runtime stopped before the model was ready");
                        return Err(format!("Strata: {reason}"));
                    }
                }
            }
            Ok(())
        },
        || std::thread::sleep(Duration::from_millis(250)),
        Duration::from_secs(600),
        &choice.model_id,
    )
}
pub fn stop(root: PathBuf, choice: ModelChoice, tx: Sender<Event>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || match crate::backends::stop_choice(&root, &choice) {
        Ok(()) => notify(&tx, &ctx, Event::ModelStopped),
        Err(e) => notify(&tx, &ctx, Event::Error(e)),
    });
}

pub fn stats_from_value(v: &Value) -> GenerationStats {
    let t = &v["timings"];
    let u = &v["usage"];
    let s = &v["stats"];
    let mut result = GenerationStats {
        prompt_tokens: u["prompt_tokens"]
            .as_u64()
            .or_else(|| t["prompt_n"].as_u64()),
        output_tokens: u["completion_tokens"]
            .as_u64()
            .or_else(|| t["predicted_n"].as_u64()),
        cached_tokens: u["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .or_else(|| t["cache_n"].as_u64()),
        tokens_per_s: t["predicted_per_second"]
            .as_f64()
            .or_else(|| s["tokens_per_second"].as_f64()),
        prompt_per_s: t["prompt_per_second"].as_f64(),
        ttft_s: s["time_to_first_token"].as_f64(),
        ..Default::default()
    };
    if result.tokens_per_s.is_some() {
        result.speed_source = "engine".into();
    }
    result.mean_tokens_per_s = result.tokens_per_s;
    result
}
pub fn live_speeds(live: &Value) -> (Option<f64>, Option<f64>) {
    (
        live["tok_s"]
            .as_f64()
            .or_else(|| live["tok_s_mean"].as_f64()),
        live["tok_s_mean"].as_f64(),
    )
}
pub(crate) struct TelemetryGuard(Arc<AtomicBool>);
impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}
pub(crate) fn telemetry(
    choice: &ModelChoice,
    id: u64,
    tx: Sender<Event>,
    ctx: eframe::egui::Context,
    agent: Option<(Instant, u64)>,
) -> TelemetryGuard {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    if choice.backend == crate::backends::Backend::Strata {
        std::thread::spawn(move || {
            let Ok(c) = client(2) else {
                return;
            };
            while !flag.load(Ordering::Relaxed) {
                if let Ok(v) = c
                    .get(format!("{URL}/metrics"))
                    .send()
                    .and_then(|r| r.json::<Value>())
                {
                    let live = &v["live"];
                    if live["generated"].is_number() && !flag.load(Ordering::Relaxed) {
                        let (current, mean) = live_speeds(live);
                        let stats = GenerationStats {
                            elapsed_s: agent.map_or_else(|| live["elapsed_s"].as_f64().unwrap_or(0.0),
                                |(started, _)| started.elapsed().as_secs_f64()),
                            output_tokens: live["generated"].as_u64()
                                .map(|n| n.saturating_add(agent.map_or(0, |(_, previous)| previous))),
                            prompt_tokens: live["prompt_total"]
                                .as_u64()
                                .or_else(|| live["prompt_tokens"].as_u64()),
                            speed_source: "engine".into(),
                            tokens_per_s: current,
                            mean_tokens_per_s: mean,
                            prompt_per_s: live["prefill_tok_s_mean"].as_f64(),
                            ..Default::default()
                        };
                        notify(&tx, &ctx, Event::Stats(id, stats, false));
                    }
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
    TelemetryGuard(stop)
}

/// The request's thinking level. Strata takes off/low/high/xhigh (it reads
/// "medium" as high); LM Studio thinks at the model's own level when the
/// field is left out.
pub fn reasoning_effort(backend: &crate::backends::Backend, level: crate::model::ThinkingLevel) -> Option<&'static str> {
    use crate::model::ThinkingLevel;
    match backend {
        crate::backends::Backend::Strata => Some(match level {
            ThinkingLevel::Off => "off",
            ThinkingLevel::Low => "low",
            ThinkingLevel::High => "high",
            ThinkingLevel::Max => "xhigh",
        }),
        _ => match level {
            ThinkingLevel::Off => Some("none"),
            _ => None,
        },
    }
}
/// Thinking text in a stream event: `reasoning_content` (Strata, llama.cpp)
/// or `reasoning` (some LM Studio versions).
pub fn reasoning_delta(v: &Value) -> &str {
    let delta = &v["choices"][0]["delta"];
    delta["reasoning_content"]
        .as_str()
        .or_else(|| delta["reasoning"].as_str())
        .unwrap_or("")
}
#[cfg(test)]
mod thinking_tests {
    use super::*;
    use crate::backends::Backend;
    #[test]
    fn thinking_switch_maps_to_each_backends_request_field() {
        use crate::model::ThinkingLevel;
        assert_eq!(reasoning_effort(&Backend::Strata, ThinkingLevel::Max), Some("xhigh"));
        assert_eq!(reasoning_effort(&Backend::Strata, ThinkingLevel::High), Some("high"));
        assert_eq!(reasoning_effort(&Backend::Strata, ThinkingLevel::Low), Some("low"));
        assert_eq!(reasoning_effort(&Backend::Strata, ThinkingLevel::Off), Some("off"));
        assert_eq!(reasoning_effort(&Backend::LmStudio, ThinkingLevel::High), None);
        assert_eq!(reasoning_effort(&Backend::LmStudio, ThinkingLevel::Off), Some("none"));
        let strata = json!({"choices":[{"delta":{"reasoning_content":"hmm"}}]});
        let lms = json!({"choices":[{"delta":{"reasoning":"so"}}]});
        let plain = json!({"choices":[{"delta":{"content":"hi"}}]});
        assert_eq!(reasoning_delta(&strata), "hmm");
        assert_eq!(reasoning_delta(&lms), "so");
        assert_eq!(reasoning_delta(&plain), "");
    }
}
pub fn parse_sse(data: &str) -> Result<Option<(String, Option<u64>, bool)>, String> {
    if data == "[DONE]" {
        return Ok(None);
    }
    let v: Value =
        serde_json::from_str(data).map_err(|e| format!("Некорректный ответ сервера: {e}"))?;
    if let Some(e) = v.get("error") {
        return Err(e
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Ошибка генерации")
            .into());
    }
    Ok(Some((
        v["choices"][0]["delta"]["content"]
            .as_str()
            .unwrap_or("")
            .into(),
        v["usage"]["total_tokens"].as_u64(),
        v["choices"][0]["finish_reason"].is_string(),
    )))
}
pub fn generate(
    choice: ModelChoice,
    request_id: u64,
    messages: Vec<Message>,
    settings: Settings,
    (window_start, token_scale): (usize, f32),
    cancel: Arc<AtomicBool>,
    tx: Sender<Event>,
    ctx: eframe::egui::Context,
) {
    std::thread::spawn(move || {
        let started = Instant::now();
        let mut aggregate = GenerationStats::default();
        let mut first_text: Option<f64> = None;
        let mut last_text: Option<f64> = None;
        let run = (|| -> Result<bool, String> {
            let mut system = Vec::new();
            if !settings.system_prompt.trim().is_empty() {
                system.push(json!({"role":"system","content":settings.system_prompt}));
            }
            let (max_tokens, budget) =
                crate::context::reply_budget(choice.context, settings.max_tokens);
            let fitted = crate::context::fit(
                system,
                crate::attachments::indexed_turns(&messages, &choice)?,
                budget,
                window_start,
                token_scale,
            )?;
            if fitted.omitted > 0 {
                aggregate.omitted_messages = Some(fitted.omitted as u64);
            }
            aggregate.window_start = Some(fitted.start as u64);
            // Image token counts vary by model; calibrate on text only.
            let has_images = messages
                .iter()
                .any(|m| m.attachments.iter().any(|a| a.image_data.is_some()));
            if !has_images {
                aggregate.estimate = Some(fitted.estimate);
            }
            notify(&tx, &ctx, Event::Stats(request_id, aggregate.clone(), false));
            let turns = fitted.turns;
            let mut payload = json!({"model":choice.model_id,"messages":turns,"stream":true,"stream_options":{"include_usage":true},"max_tokens":max_tokens,"temperature":settings.temperature,"top_p":settings.top_p,"top_k":settings.top_k,"presence_penalty":settings.presence_penalty.clamp(0.0,2.0),"frequency_penalty":settings.frequency_penalty.clamp(0.0,2.0)});
            if let Some(effort) = reasoning_effort(&choice.backend, settings.thinking) {
                payload["reasoning_effort"] = json!(effort);
            }
            let url = format!(
                "{}{}",
                choice.url(),
                if choice.backend == crate::backends::Backend::Strata
                    || messages
                        .iter()
                        .any(|m| m.attachments.iter().any(|a| a.image_data.is_some()))
                {
                    "/v1/chat/completions"
                } else {
                    "/api/v0/chat/completions"
                }
            );
            let mut finished = false;
            let mut window_closed = false;
            let end = stream_events(
                &url,
                &payload,
                &cancel,
                choice.engine_name(),
                || telemetry(&choice, request_id, tx.clone(), ctx.clone(), None),
                |event| {
                    if event != "[DONE]" {
                        if let Ok(v) = serde_json::from_str::<Value>(event) {
                            aggregate.merge(&stats_from_value(&v));
                            let thought = reasoning_delta(&v);
                            if !thought.is_empty() {
                                aggregate.ttft_s.get_or_insert(started.elapsed().as_secs_f64());
                                let _ = tx.send(Event::Reasoning(thought.into()));
                            }
                        }
                    }
                    let Some((text, usage, done)) = parse_sse(event)? else {
                        finished = true;
                        return Ok(true);
                    };
                    if !text.is_empty() {
                        let t = started.elapsed().as_secs_f64();
                        first_text.get_or_insert(t);
                        last_text = Some(t);
                        aggregate.ttft_s.get_or_insert(t);
                        if tx.send(Event::Chunk(text)).is_err() {
                            window_closed = true;
                            return Ok(true);
                        }
                    }
                    if let Some(n) = usage {
                        let _ = tx.send(Event::Usage(n));
                    }
                    finished |= done;
                    aggregate.elapsed_s = started.elapsed().as_secs_f64();
                    notify(
                        &tx,
                        &ctx,
                        Event::Stats(request_id, aggregate.clone(), false),
                    );
                    Ok(false)
                },
            )?;
            match end {
                StreamEnd::Cancelled => Ok(true),
                _ if window_closed => Ok(true),
                _ if finished => Ok(false),
                _ => Err("Поток завершился раньше ответа. Полученный текст сохранён; можно продолжить разговор.".into()),
            }
        })();
        aggregate.elapsed_s = started.elapsed().as_secs_f64();
        if aggregate.tokens_per_s.is_none() {
            if let (Some(n), Some(first), Some(last)) =
                (aggregate.output_tokens, first_text, last_text)
            {
                if let Some(rate) = client_stream_rate(n, first, last) {
                    aggregate.tokens_per_s = Some(rate);
                    aggregate.speed_source = "client".into();
                }
            }
        }
        aggregate.mean_tokens_per_s = aggregate.tokens_per_s;
        notify(&tx, &ctx, Event::Stats(request_id, aggregate, true));
        match run {
            Ok(cancelled) => notify(&tx, &ctx, Event::Done(cancelled)),
            Err(e) => notify(&tx, &ctx, Event::Error(e)),
        }
    });
}

#[derive(Debug, PartialEq)]
pub(crate) enum StreamEnd {
    /// The user pressed Stop; the connection was dropped at once.
    Cancelled,
    /// `on_event` asked to stop reading (end marker or closed window).
    Stopped,
    /// The server closed the stream.
    Closed,
}
/// POSTs `payload` and feeds each server-sent event to `on_event`.
///
/// Every network wait — connecting, prompt processing before the first
/// token, each chunk — is interrupted within ~100 ms when `cancel` is set.
/// Dropping the connection also tells the server to stop generating.
/// `on_open` runs once the server has accepted the request; whatever it
/// returns (e.g. a telemetry guard) lives until streaming ends.
pub(crate) fn stream_events<G>(
    url: &str,
    payload: &Value,
    cancel: &AtomicBool,
    engine: &str,
    on_open: impl FnOnce() -> G,
    mut on_event: impl FnMut(&str) -> Result<bool, String>,
) -> Result<StreamEnd, String> {
    use crate::agent::wait;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let _runtime_context = runtime.enter();
    let client = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(1800))
        .build()
        .map_err(|e| e.to_string())?;
    let Some(response) = wait(&runtime, cancel, client.post(url).json(payload).send()) else {
        return Ok(StreamEnd::Cancelled);
    };
    let mut response = response.map_err(|e| {
        if engine == "Strata" {
            format!("Нет ответа от Strata: {e}")
        } else {
            format!("{engine}: {e}")
        }
    })?;
    if !response.status().is_success() {
        let status = response.status();
        let Some(body) = wait(&runtime, cancel, response.text()) else {
            return Ok(StreamEnd::Cancelled);
        };
        let body = body.unwrap_or_default();
        return Err(format!(
            "{engine}: {}",
            if body.trim().is_empty() {
                status.to_string()
            } else {
                body
            }
        ));
    }
    let _guard = on_open();
    let mut decoder = crate::agent::Sse::default();
    loop {
        let Some(chunk) = wait(&runtime, cancel, response.chunk()) else {
            return Ok(StreamEnd::Cancelled);
        };
        let Some(chunk) = chunk.map_err(|e| format!("Соединение прервалось: {e}"))? else {
            break;
        };
        for event in decoder.push(&chunk)? {
            if on_event(&event)? {
                return Ok(StreamEnd::Stopped);
            }
        }
    }
    for event in decoder.push(b"\n\n")? {
        if on_event(&event)? {
            return Ok(StreamEnd::Stopped);
        }
    }
    Ok(StreamEnd::Closed)
}

pub fn client_stream_rate(tokens: u64, first: f64, last: f64) -> Option<f64> {
    if tokens > 1 && last > first {
        Some((tokens - 1) as f64 / (last - first))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_identity_is_checked_for_custom_strata_profiles() {
        let h = json!({"model":"other-moe", "loaded":true,"max_context":8192});
        assert_eq!(ready_context_for(&h, "other-moe").unwrap(), Some(8192));
        assert!(ready_context_for(&h, MODEL).is_err());
        assert!(await_strata_ready_for(|| Ok(h.clone()), || Ok(()), || {}, Duration::ZERO, MODEL).is_err());
    }
    #[test]
    fn existing_runtime_loading_is_waited_on_until_healthy() {
        let mut probes = 0;
        let mut pauses = 0;
        let context = await_strata_ready(
            || {
                probes += 1;
                match probes {
                    1 => Err("connection refused while starting".into()),
                    2 => Ok(json!({"model":MODEL,"loaded":false})),
                    _ => Ok(json!({"model":MODEL,"loaded":true,"max_context":32768})),
                }
            },
            || Ok(()),
            || {
                pauses += 1;
            },
            Duration::from_secs(1),
        )
        .unwrap();
        assert_eq!(context, 32768);
        assert_eq!(probes, 3);
        assert_eq!(pauses, 2);
        assert!(managed_active(&json!({"state":"starting"})));
        assert!(managed_active(&json!({"state":"ready"})));
        assert!(!managed_active(&json!({"state":"stopped"})));
        assert!(live_runtime_conflict(
            r#"{"ok":false,"error":{"code":6,"message":"this profile already has a live managed runtime"}}"#
        ));
        assert!(!live_runtime_conflict(
            r#"{"ok":false,"error":{"code":6,"message":"profile_changed_after_start_plan"}}"#
        ));
    }
    #[test]
    fn waiting_rejects_wrong_model_stopped_owner_and_timeout() {
        assert!(
            await_strata_ready(
                || Ok(json!({"model":"other","loaded":true})),
                || Ok(()),
                || panic!("must not wait for wrong model"),
                Duration::from_secs(1)
            )
            .unwrap_err()
            .contains("8081")
        );
        assert_eq!(
            await_strata_ready(
                || Err("not listening".into()),
                || Err("owner failed".into()),
                || panic!("must not wait after owner failure"),
                Duration::from_secs(1)
            )
            .unwrap_err(),
            "owner failed"
        );
        assert!(
            await_strata_ready(
                || Err("not listening".into()),
                || Ok(()),
                || panic!("zero timeout"),
                Duration::ZERO
            )
            .is_err()
        );
        assert_eq!(
            runtime_message(r#"{"ok":false,"error":{"code":5,"message":"missing profile"}}"#),
            "missing profile"
        );
    }
    /// A local server that accepts the request and then replies with `reply`
    /// after `delay` (or never, while the test runs, if `reply` is None).
    fn fake_server(delay: Duration, reply: Option<&'static str>) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1/chat/completions", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 4096];
            let _ = socket.read(&mut buffer);
            std::thread::sleep(delay);
            if let Some(body) = reply {
                let _ = socket.write_all(
                    format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}").as_bytes(),
                );
            }
        });
        url
    }
    #[test]
    fn stop_interrupts_prompt_processing_before_first_token() {
        // The server stays silent for 30 s, like a long prefill.
        let url = fake_server(Duration::from_secs(30), None);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            flag.store(true, Ordering::Relaxed);
        });
        let start = Instant::now();
        let mut opened = false;
        let end = stream_events(&url, &json!({}), &cancel, "Strata", || opened = true, |_| {
            panic!("no events expected")
        })
        .unwrap();
        assert_eq!(end, StreamEnd::Cancelled);
        assert!(!opened);
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    }
    #[test]
    fn stop_interrupts_silence_between_tokens() {
        let url = fake_server(
            Duration::ZERO,
            Some("data: {\"choices\":[{\"delta\":{\"content\":\"Привет\"}}]}\n\n"),
        );
        // The fake server closes after one event, so emulate a stall by
        // cancelling from inside the first event and checking the next wait.
        let cancel = AtomicBool::new(false);
        let mut seen = vec![];
        let end = stream_events(&url, &json!({}), &cancel, "Strata", || (), |event| {
            seen.push(event.to_string());
            cancel.store(true, Ordering::Relaxed);
            Ok(false)
        })
        .unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(end, StreamEnd::Cancelled);
    }
    #[test]
    fn streams_events_until_done_marker() {
        let url = fake_server(
            Duration::from_millis(50),
            Some("data: {\"choices\":[{\"delta\":{\"content\":\"При\"}}]}\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"вет\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"),
        );
        let cancel = AtomicBool::new(false);
        let mut text = String::new();
        let mut opened = false;
        let end = stream_events(&url, &json!({}), &cancel, "Strata", || opened = true, |event| {
            match parse_sse(event)? {
                None => Ok(true),
                Some((chunk, _, _)) => {
                    text.push_str(&chunk);
                    Ok(false)
                }
            }
        })
        .unwrap();
        assert!(opened);
        assert_eq!(end, StreamEnd::Stopped);
        assert_eq!(text, "Привет");
    }
    #[test]
    fn live_counter_matches_browser_rolling_speed() {
        let (current, mean) = live_speeds(&json!({"tok_s":25.9,"tok_s_mean":22.4}));
        assert_eq!(current, Some(25.9));
        assert_eq!(mean, Some(22.4));
    }
    #[test]
    fn measured_stream_rate_uses_server_tokens_not_sse_fragments() {
        assert_eq!(client_stream_rate(21, 0.5, 1.5), Some(20.0));
        assert!(client_stream_rate(1, 1.0, 1.0).is_none());
    }
    #[test]
    fn reads_engine_token_timings_without_counting_chunks() {
        let v = json!({"usage":{"prompt_tokens":40,"completion_tokens":12,"prompt_tokens_details":{"cached_tokens":20}},"timings":{"predicted_per_second":32.5,"prompt_per_second":300.0}});
        let s = stats_from_value(&v);
        assert_eq!(s.output_tokens, Some(12));
        assert_eq!(s.tokens_per_s, Some(32.5));
        assert_eq!(s.cached_tokens, Some(20));
        assert!(
            stats_from_value(&json!({"choices":[{"delta":{"content":"several tokens"}}]}))
                .output_tokens
                .is_none()
        );
    }
    #[test]
    fn reads_lm_studio_stats() {
        let s = stats_from_value(
            &json!({"stats":{"tokens_per_second":51.4,"time_to_first_token":0.2},"usage":{"completion_tokens":19}}),
        );
        assert_eq!(s.tokens_per_s, Some(51.4));
        assert_eq!(s.ttft_s, Some(0.2));
    }
    #[test]
    fn sse_parses_russian_and_usage() {
        let p = parse_sse(
            r#"{"choices":[{"delta":{"content":"Привет"}}],"usage":{"total_tokens":47}}"#,
        )
        .unwrap()
        .unwrap();
        assert_eq!(p.0, "Привет");
        assert_eq!(p.1, Some(47));
    }
    #[test]
    fn sse_propagates_backend_error() {
        assert!(
            parse_sse(r#"{"error":{"message":"context too long"}}"#)
                .unwrap_err()
                .contains("context too long")
        );
        assert!(parse_sse("[DONE]").unwrap().is_none());
    }
}
