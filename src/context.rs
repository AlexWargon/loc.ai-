//! Fits a plain chat history into the model's context window.
//!
//! Token counts are estimated without a tokenizer, deliberately on the high
//! side: ASCII ≈ 0.3 token/char, two-byte UTF-8 (Cyrillic, Greek…) ≈ 0.5,
//! everything else (CJK, emoji) ≈ 1. Oldest turns are dropped first; the
//! newest turn is always kept or the request is refused with a clear error.
use serde_json::Value;

/// Approximate cost of one attached image in a vision model.
pub const IMAGE_TOKENS: u64 = 1536;
/// Chat template overhead per turn (role markers, separators).
const TURN_TOKENS: u64 = 8;
/// Space kept free for the template's own prefix/suffix.
pub const RESERVE_TOKENS: u64 = 256;

pub fn text_tokens(text: &str) -> u64 {
    let tenths: u64 = text
        .chars()
        .map(|c| match c.len_utf8() {
            1 => 3,
            2 => 5,
            _ => 10,
        })
        .sum();
    tenths.div_ceil(10)
}

pub fn turn_tokens(turn: &Value) -> u64 {
    TURN_TOKENS
        + match &turn["content"] {
            Value::String(text) => text_tokens(text),
            Value::Array(parts) => parts
                .iter()
                .map(|part| {
                    if part.get("image_url").is_some() {
                        IMAGE_TOKENS
                    } else {
                        part["text"].as_str().map_or(0, text_tokens)
                    }
                })
                .sum(),
            _ => 0,
        }
}

/// Reply length actually requested and the token budget left for the input,
/// for a model with `context` tokens and the user's maximum reply length.
pub fn reply_budget(context: u64, max_tokens: u32) -> (u64, u64) {
    let reply = (max_tokens as u64).min(context.saturating_sub(128).max(64));
    (reply, context.saturating_sub(reply + RESERVE_TOKENS))
}

/// Estimated cost of one message (text plus attachments) as it will be sent.
/// Mirrors `attachments::request_text`/`turns` without building the request,
/// so the composer can show it every frame without copying images.
pub fn draft_tokens(text: &str, files: &[crate::attachments::Attachment]) -> u64 {
    TURN_TOKENS
        + text_tokens(text)
        + files
            .iter()
            .map(|file| {
                // File name and the label around it in the request text.
                10 + text_tokens(&file.name)
                    + if file.image_data.is_some() {
                        IMAGE_TOKENS
                    } else {
                        text_tokens(&file.text)
                    }
            })
            .sum::<u64>()
}

/// Fixed agent instructions sent with every agent request (the text in
/// agent.rs plus the plan/execute notes), measured once, rounded up.
const AGENT_INSTRUCTIONS: u64 = 600;
/// What the next request will carry, by part, in calibrated tokens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Breakdown {
    pub context: u64,
    pub instructions: u64,
    /// Agent instructions and tool definitions (0 in plain chat).
    pub agent: u64,
    pub messages: u64,
    pub sent_messages: usize,
    pub attachments: u64,
    pub attachment_count: usize,
    /// Reply length kept free, plus the template reserve.
    pub reply: u64,
    pub free: u64,
    /// Older messages that no longer fit and are not sent.
    pub omitted: usize,
}
impl Breakdown {
    pub fn used(&self) -> u64 {
        self.instructions + self.agent + self.messages + self.attachments
    }
}
pub fn breakdown(
    system_prompt: &str,
    agent_tools: Option<&str>,
    messages: &[crate::model::Message],
    window_start: usize,
    context: u64,
    max_tokens: u32,
    scale: f32,
) -> Breakdown {
    let start = window_start.min(messages.len());
    let sent = &messages[start..];
    let mut messages_cost = 0;
    let mut files = 0;
    let mut files_cost = 0;
    for m in sent {
        messages_cost += TURN_TOKENS + text_tokens(&m.content);
        messages_cost += m.agent_wire.iter().map(turn_tokens).sum::<u64>();
        for file in &m.attachments {
            files += 1;
            files_cost += 10 + text_tokens(&file.name) + if file.image_data.is_some() { IMAGE_TOKENS } else { text_tokens(&file.text) };
        }
    }
    let instructions = if system_prompt.trim().is_empty() { 0 } else { TURN_TOKENS + text_tokens(system_prompt) };
    let agent = agent_tools.map_or(0, |tools| AGENT_INSTRUCTIONS + text_tokens(tools));
    let (reply, _) = reply_budget(context, max_tokens);
    let mut b = Breakdown {
        context,
        instructions: scaled(instructions, scale).min(context),
        agent: scaled(agent, scale),
        messages: scaled(messages_cost, scale),
        sent_messages: sent.len(),
        attachments: scaled(files_cost, scale),
        attachment_count: files,
        reply: reply + RESERVE_TOKENS,
        free: 0,
        omitted: start,
    };
    if instructions == 0 {
        b.instructions = 0;
    }
    b.free = context.saturating_sub(b.used() + b.reply);
    b
}
pub struct Fitted {
    pub turns: Vec<Value>,
    /// History turns left out of the request.
    pub omitted: usize,
    /// Message index where the sent history begins; remembered per chat so
    /// the next request can keep the same prefix (and the engine's cache).
    pub start: usize,
    /// Unscaled estimate of everything sent, compared later with the real
    /// prompt size reported by the server.
    pub estimate: u64,
}

/// Measured real/estimated token ratio is applied with this safety margin.
const SCALE_MARGIN: f32 = 1.05;
pub fn scaled(tokens: u64, scale: f32) -> u64 {
    (tokens as f32 * scale.clamp(0.3, 2.0) * SCALE_MARGIN).ceil() as u64
}
/// Blends a new measurement into the stored ratio; ignores implausible ones
/// (tiny prompts, or servers that report only the uncached part).
pub fn calibrate(previous: f32, estimate: u64, actual: u64) -> f32 {
    if estimate < 400 || actual == 0 {
        return previous;
    }
    let measured = actual as f32 / estimate as f32;
    if !(0.35..=1.6).contains(&measured) {
        return previous;
    }
    (previous * 0.5 + measured * 0.5).clamp(0.35, 1.6)
}

/// `system` turns are always sent; `history` (message index, turn) is trimmed
/// from the oldest end to fit `budget` tokens, after scaling estimates by the
/// measured `scale`.
///
/// To keep the prompt prefix stable for the engine's cache, the window keeps
/// starting at `previous_start` while that still fits. Only when it no longer
/// does is it moved, and then far enough (to ~3/4 of the budget) that the
/// next several turns fit without moving it again.
pub fn fit(
    system: Vec<Value>,
    history: Vec<(usize, Value)>,
    budget: u64,
    previous_start: usize,
    scale: f32,
) -> Result<Fitted, String> {
    let cost = |turn: &Value| scaled(turn_tokens(turn), scale);
    let system_cost: u64 = system.iter().map(cost).sum();
    let costs: Vec<u64> = history.iter().map(|(_, t)| cost(t)).collect();
    let total = history.len();
    let fits = |from: usize| system_cost + costs[from..].iter().sum::<u64>() <= budget;
    let mut first = 0;
    if total > 0 && !fits(0) {
        if system_cost + costs[total - 1] > budget {
            let need = system.iter().map(turn_tokens).sum::<u64>() + turn_tokens(&history[total - 1].1);
            return Err(crate::lformat!(
                "Сообщение не помещается в контекст модели: примерно {} из {} токенов. Сократите текст или вложения, уменьшите «Макс. длину ответа» или выберите модель с большим контекстом.",
                "The message does not fit into the model context: about {} of {} tokens. Shorten the text or attachments, lower the maximum reply length, or choose a model with a larger context.",
                need,
                budget
            ));
        }
        let previous = history
            .iter()
            .position(|(index, _)| *index >= previous_start)
            .filter(|&p| p > 0);
        first = match previous {
            Some(p) if fits(p) => p,
            _ => {
                let target = budget * 3 / 4;
                let mut used = system_cost;
                let mut from = total;
                for i in (0..total).rev() {
                    if from < total && used + costs[i] > target {
                        break;
                    }
                    used += costs[i];
                    from = i;
                }
                from
            }
        };
        // Some chat templates reject a conversation that starts with the
        // assistant; after trimming, begin with a user turn.
        while first + 1 < total && history[first].1["role"] == "assistant" {
            first += 1;
        }
    }
    let start = history.get(first).map_or(0, |(index, _)| *index);
    let mut turns = system;
    turns.extend(history.into_iter().skip(first).map(|(_, t)| t));
    let estimate = turns.iter().map(turn_tokens).sum();
    Ok(Fitted {
        turns,
        omitted: first,
        start,
        estimate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn breakdown_splits_the_window_and_skips_omitted_messages() {
        use crate::model::Message;
        let mut old = Message::new("user", "старое сообщение, уже не влезает".repeat(50));
        old.time = 1;
        let ask = Message::new("user", "a".repeat(1000));
        let mut answer = Message::new("assistant", "b".repeat(1000));
        answer.agent_wire = vec![json!({"role":"tool","content":"c".repeat(1000)})];
        let mut with_file = Message::new("user", "see file".into());
        with_file.attachments = vec![crate::attachments::Attachment { name: "a.txt".into(), size: 1000, text: "d".repeat(1000), image_data: None, truncated: false, preview_png: None }];
        let messages = vec![old, ask, answer, with_file];
        let b = breakdown("Отвечай кратко", None, &messages, 1, 32768, 2048, 1.0);
        assert_eq!((b.omitted, b.sent_messages, b.attachment_count, b.agent), (1, 3, 1, 0));
        assert!(b.instructions > 0 && b.instructions < 30);
        // 3 turns of 1000 ASCII chars ≈ 300 tokens each, plus the short one.
        assert!((900..1100).contains(&b.messages), "{}", b.messages);
        assert!((300..340).contains(&b.attachments), "{}", b.attachments);
        assert_eq!(b.reply, 2048 + RESERVE_TOKENS);
        assert_eq!(b.used() + b.reply + b.free, 32768);
        let agent = breakdown("", Some(&"x".repeat(3000)), &messages, 1, 32768, 2048, 1.0);
        assert_eq!(agent.instructions, 0);
        assert!(agent.agent > AGENT_INSTRUCTIONS);
        // A full window leaves nothing free rather than underflowing.
        assert_eq!(breakdown("", None, &messages, 0, 1000, 2048, 1.0).free, 0);
    }
    fn turn(role: &str, text: &str) -> Value {
        json!({"role":role,"content":text})
    }
    #[test]
    fn estimates_cyrillic_heavier_than_ascii_and_counts_images() {
        assert_eq!(text_tokens("abcdefghij"), 3);
        assert_eq!(text_tokens("абвгдежзик"), 5);
        assert_eq!(text_tokens("你好"), 2);
        let image = json!({"role":"user","content":[{"type":"text","text":"abc"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}]});
        assert_eq!(turn_tokens(&image), TURN_TOKENS + 1 + IMAGE_TOKENS);
    }
    #[test]
    fn composer_estimate_is_not_lower_than_the_request_estimate() {
        use crate::attachments::Attachment;
        let mut message = crate::model::Message::new("user", "Проверь файл".into());
        message.attachments.push(Attachment {
            name: "заметки.txt".into(),
            size: 10,
            text: "Содержимое файла ".repeat(50),
            image_data: None,
            truncated: false,
            preview_png: None,
        });
        message.attachments.push(crate::attachments::from_rgba(1, 1, vec![0; 4]).unwrap());
        let mut model = crate::backends::ModelChoice::strata();
        model.vision = true;
        let turn = &crate::attachments::turns(std::slice::from_ref(&message), &model).unwrap()[0];
        let sent = turn_tokens(turn);
        let shown = draft_tokens(&message.content, &message.attachments);
        assert!(shown >= sent, "shown {shown} < sent {sent}");
        assert!(shown <= sent + 40, "shown {shown} far above sent {sent}");
        assert_eq!(reply_budget(32768, 2048), (2048, 32768 - 2048 - RESERVE_TOKENS));
        assert_eq!(reply_budget(4096, 100_000).0, 4096 - 128);
    }
    fn indexed(turns: Vec<Value>) -> Vec<(usize, Value)> {
        turns.into_iter().enumerate().collect()
    }
    #[test]
    fn short_history_is_sent_unchanged() {
        let history = vec![turn("user", "привет"), turn("assistant", "здравствуйте"), turn("user", "как дела?")];
        let fitted = fit(vec![turn("system", "Будь краток")], indexed(history.clone()), 10_000, 0, 1.0).unwrap();
        assert_eq!((fitted.omitted, fitted.start), (0, 0));
        assert_eq!(fitted.turns.len(), 4);
        assert_eq!(fitted.turns[1..], history[..]);
        assert_eq!(fitted.estimate, fitted.turns.iter().map(turn_tokens).sum::<u64>());
    }
    #[test]
    fn trimming_jumps_ahead_then_keeps_the_same_start_for_the_engine_cache() {
        let long = "x".repeat(1000); // 308 estimated, 324 with the safety margin
        let mut history = vec![
            turn("user", &long),
            turn("assistant", &long),
            turn("user", &long),
            turn("assistant", &long),
            turn("user", "q"),
        ];
        let first = fit(vec![], indexed(history.clone()), 1000, 0, 1.0).unwrap();
        assert_eq!((first.omitted, first.start), (2, 2));
        assert_eq!(first.turns[0]["role"], "user");
        // Two more messages: the old start still fits, so the prefix is unchanged.
        history.extend([turn("assistant", &long), turn("user", "q")]);
        let second = fit(vec![], indexed(history.clone()), 1000, first.start, 1.0).unwrap();
        assert_eq!(second.start, 2);
        assert_eq!(second.turns[..3], first.turns[..3]);
        // Two more: now it has to move, and it moves well ahead in one step.
        history.extend([turn("assistant", &long), turn("user", "q")]);
        let third = fit(vec![], indexed(history), 1000, second.start, 1.0).unwrap();
        assert_eq!(third.start, 4);
        assert_eq!(third.turns[0]["content"], "q");
    }
    #[test]
    fn leading_assistant_turn_is_skipped_after_trimming() {
        let history = vec![turn("user", &"x".repeat(1000)), turn("assistant", "ok"), turn("user", "q")];
        let fitted = fit(vec![], indexed(history), 300, 0, 1.0).unwrap();
        assert_eq!((fitted.omitted, fitted.start), (2, 2));
        assert_eq!(fitted.turns.len(), 1);
        assert_eq!(fitted.turns[0]["role"], "user");
    }
    #[test]
    fn oversized_newest_message_is_refused_and_scale_changes_the_fit() {
        let big = vec![turn("user", &"x".repeat(4000))]; // 1208 estimated
        let error = fit(vec![], indexed(big.clone()), 1000, 0, 1.0).err().unwrap();
        assert!(error.contains("1000"));
        // The server measured ~70% of our estimate: the same message now fits.
        assert!(fit(vec![], indexed(big), 1000, 0, 0.7).is_ok());
    }
    #[test]
    fn calibration_follows_real_counts_and_ignores_implausible_ones() {
        assert!((calibrate(1.0, 1000, 800) - 0.9).abs() < 1e-6);
        assert_eq!(calibrate(1.0, 100, 80), 1.0);
        assert_eq!(calibrate(1.0, 1000, 100), 1.0);
        assert_eq!(calibrate(0.8, 1000, 0), 0.8);
        let mut scale = 1.0;
        for _ in 0..12 {
            scale = calibrate(scale, 10_000, 7_200);
        }
        assert!((scale - 0.72).abs() < 0.01);
    }
}
