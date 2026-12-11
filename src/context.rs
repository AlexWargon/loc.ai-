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

pub struct Fitted {
    pub turns: Vec<Value>,
    /// History turns left out of the request.
    pub omitted: usize,
}

/// `system` turns are always sent; `history` is trimmed from the oldest end
/// so that everything fits into `budget` estimated tokens.
pub fn fit(system: Vec<Value>, history: Vec<Value>, budget: u64) -> Result<Fitted, String> {
    let mut used: u64 = system.iter().map(turn_tokens).sum();
    let total = history.len();
    let mut keep = 0;
    for turn in history.iter().rev() {
        let cost = turn_tokens(turn);
        if used + cost > budget {
            break;
        }
        used += cost;
        keep += 1;
    }
    if keep == 0 && total > 0 {
        let need = system.iter().map(turn_tokens).sum::<u64>() + turn_tokens(&history[total - 1]);
        return Err(crate::lformat!(
            "Сообщение не помещается в контекст модели: примерно {} из {} токенов. Сократите текст или вложения, уменьшите «Макс. длину ответа» или выберите модель с большим контекстом.",
            "The message does not fit into the model context: about {} of {} tokens. Shorten the text or attachments, lower the maximum reply length, or choose a model with a larger context.",
            need,
            budget
        ));
    }
    let mut start = total - keep;
    // Some chat templates reject a conversation that starts with the
    // assistant; after trimming, begin with a user turn.
    while start > 0 && start < total && history[start]["role"] == "assistant" {
        start += 1;
    }
    let mut turns = system;
    turns.extend(history.into_iter().skip(start));
    Ok(Fitted {
        turns,
        omitted: start,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
    fn short_history_is_sent_unchanged() {
        let history = vec![turn("user", "привет"), turn("assistant", "здравствуйте"), turn("user", "как дела?")];
        let fitted = fit(vec![turn("system", "Будь краток")], history.clone(), 10_000).unwrap();
        assert_eq!(fitted.omitted, 0);
        assert_eq!(fitted.turns.len(), 4);
        assert_eq!(fitted.turns[1..], history[..]);
    }
    #[test]
    fn drops_oldest_turns_and_starts_with_user() {
        let long = "слово ".repeat(200); // ≈ 600 tokens
        let history = vec![
            turn("user", &long),
            turn("assistant", &long),
            turn("user", &long),
            turn("assistant", &long),
            turn("user", "последний вопрос"),
        ];
        // Room for the last three turns only: user, assistant, user.
        let fitted = fit(vec![], history.clone(), 1300).unwrap();
        assert_eq!(fitted.omitted, 2);
        assert_eq!(fitted.turns[..], history[2..]);
        // Room for two turns would start with the assistant: skip it.
        let fitted = fit(vec![], history, 700).unwrap();
        assert_eq!(fitted.omitted, 4);
        assert_eq!(fitted.turns.len(), 1);
        assert_eq!(fitted.turns[0]["content"], "последний вопрос");
    }
    #[test]
    fn leading_assistant_turn_is_skipped_after_trimming() {
        let long = "x".repeat(3000); // ≈ 900 tokens
        let history = vec![
            turn("user", &long),
            turn("assistant", "короткий ответ"),
            turn("user", "вопрос"),
        ];
        let fitted = fit(vec![], history, 500).unwrap();
        assert_eq!(fitted.omitted, 2);
        assert_eq!(fitted.turns.len(), 1);
        assert_eq!(fitted.turns[0]["role"], "user");
    }
    #[test]
    fn system_prompt_counts_and_oversized_newest_message_is_refused() {
        let history = vec![turn("user", &"я".repeat(2000))]; // ≈ 1000 tokens
        assert!(fit(vec![], history.clone(), 1100).is_ok());
        let error = fit(vec![turn("system", &"a".repeat(1000))], history, 1100)
            .err()
            .unwrap();
        assert!(error.contains("1100"));
    }
}
