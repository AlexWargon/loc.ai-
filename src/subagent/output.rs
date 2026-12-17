//! Tolerant reading of what the model sends, and short tool output back.
use serde_json::Value;

/// Lines of command or compiler output a worker gets, from the end.
pub const TAIL_LINES: usize = 50;
/// Earlier lines that still matter (errors) kept in front of the tail.
const KEY_LINES: usize = 12;

/// `{"a":1,}` → `{"a":1}`: the most common slip of small models. Commas
/// inside strings are left alone.
pub fn without_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
            if matches!(next, Some('}') | Some(']')) {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// The arguments of a tool call as a JSON object. Repairs what is safe to
/// repair (empty arguments, a code fence, trailing commas, an object sent
/// as a JSON string); anything else is an error the model can act on.
pub fn parse_arguments(name: &str, raw: &str) -> Result<Value, String> {
    let mut text = raw.trim();
    if text.is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    if let Some(rest) = text.strip_prefix("```") {
        let rest = rest.strip_prefix("json").unwrap_or(rest);
        text = rest.trim().strip_suffix("```").unwrap_or(rest).trim();
    }
    let parsed = serde_json::from_str::<Value>(text).or_else(|_| serde_json::from_str(&without_trailing_commas(text)));
    let value = match parsed {
        Ok(Value::String(inner)) => serde_json::from_str(&inner).unwrap_or(Value::String(inner)),
        Ok(value) => value,
        Err(e) => {
            return Err(format!(
                "Validation error: the arguments of {name} are not valid JSON ({e}). Send the call again with one JSON object; escape quotes and newlines inside strings."
            ));
        }
    };
    if !value.is_object() {
        return Err(format!("Validation error: the arguments of {name} must be a JSON object, not {}.", kind(&value)));
    }
    Ok(value)
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

/// Checks the arguments against the tool's schema from its definition:
/// required fields present, string fields strings, no unknown fields.
pub fn validate(definitions: &Value, name: &str, args: &Value) -> Result<(), String> {
    let Some(function) = definitions
        .as_array()
        .and_then(|tools| tools.iter().find(|t| t["function"]["name"] == name))
        .map(|t| &t["function"])
    else {
        let names: Vec<&str> = definitions
            .as_array()
            .map(|tools| tools.iter().filter_map(|t| t["function"]["name"].as_str()).collect())
            .unwrap_or_default();
        return Err(format!("Validation error: there is no tool {name}. Use one of: {}.", names.join(", ")));
    };
    let schema = &function["parameters"];
    let properties = schema["properties"].as_object().cloned().unwrap_or_default();
    let fields = args.as_object().cloned().unwrap_or_default();
    let expected = || properties.keys().cloned().collect::<Vec<_>>().join(", ");
    for key in fields.keys() {
        if !properties.contains_key(key) {
            return Err(format!("Validation error: {name} has no field \"{key}\". Its fields: {}.", expected()));
        }
    }
    for key in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !fields.contains_key(key) {
            return Err(format!("Validation error: {name} needs \"{key}\". Its fields: {}.", expected()));
        }
    }
    for (key, value) in &fields {
        let wanted = properties[key]["type"].as_str().unwrap_or("");
        let ok = match wanted {
            "string" => value.is_string(),
            "integer" => value.is_i64() || value.is_u64(),
            "array" => value.is_array(),
            "object" => value.is_object(),
            "boolean" => value.is_boolean(),
            _ => true,
        };
        if !ok {
            return Err(format!("Validation error: \"{key}\" of {name} must be {wanted}, not {}.", kind(value)));
        }
        if let (Some(options), Some(text)) = (properties[key]["enum"].as_array(), value.as_str()) {
            if !options.iter().any(|o| o == text) {
                return Err(format!("Validation error: \"{key}\" of {name} must be one of {}.", Value::Array(options.clone())));
            }
        }
    }
    Ok(())
}

fn key_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("error") || lower.contains("panicked") || lower.contains("failed") || lower.starts_with("test result")
}

/// The last `max` lines of long output, with the error lines from before
/// them kept in front (up to `KEY_LINES`), so the first error is not lost.
pub fn tail(text: &str, max: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max {
        return text.to_string();
    }
    let cut = lines.len() - max;
    let head = lines[0];
    let keys: Vec<&str> = lines[1..cut].iter().copied().filter(|l| key_line(l)).take(KEY_LINES).collect();
    let mut out = vec![head.to_string()];
    out.extend(keys.iter().map(|l| l.to_string()));
    out.push(format!("[… {} lines omitted …]", cut - 1 - keys.len()));
    out.extend(lines[cut..].iter().map(|l| l.to_string()));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn broken_arguments_are_repaired_or_explained() {
        assert_eq!(parse_arguments("check", "").unwrap(), json!({}));
        assert_eq!(parse_arguments("read_file", "{\"path\":\"a, b\",}").unwrap(), json!({"path":"a, b"}));
        assert_eq!(parse_arguments("read_file", "```json\n{\"path\":\"a\"}\n```").unwrap(), json!({"path":"a"}));
        assert_eq!(parse_arguments("read_file", "\"{\\\"path\\\":\\\"a\\\"}\"").unwrap(), json!({"path":"a"}));
        let error = parse_arguments("search_replace", "{\"path\": \"a\", \"search\": \"x}").unwrap_err();
        assert!(error.starts_with("Validation error") && error.contains("search_replace"), "{error}");
        assert!(parse_arguments("x", "[1]").unwrap_err().contains("not an array"));
    }

    #[test]
    fn arguments_follow_the_tool_schema() {
        let tools = json!([{"type":"function","function":{"name":"finish_step","parameters":{"type":"object","properties":{
            "status":{"type":"string","enum":["done","failed"]},"summary":{"type":"string"},"turns":{"type":"integer"}},"required":["status","summary"]}}}]);
        assert!(validate(&tools, "finish_step", &json!({"status":"done","summary":"s"})).is_ok());
        assert!(validate(&tools, "finish_step", &json!({"status":"done"})).unwrap_err().contains("needs \"summary\""));
        assert!(validate(&tools, "finish_step", &json!({"status":"ok","summary":"s"})).unwrap_err().contains("one of"));
        assert!(validate(&tools, "finish_step", &json!({"status":"done","summary":1})).unwrap_err().contains("must be string"));
        assert!(validate(&tools, "finish_step", &json!({"status":"done","summary":"s","x":1})).unwrap_err().contains("no field \"x\""));
        assert!(validate(&tools, "nope", &json!({})).unwrap_err().contains("Use one of: finish_step"));
    }

    #[test]
    fn long_output_keeps_its_tail_and_the_errors_before_it() {
        let mut lines = vec!["Exit code: 101".to_string(), "error[E0425]: cannot find value `x`".into()];
        lines.extend((0..200).map(|i| format!("   Compiling crate{i}")));
        let text = lines.join("\n");
        let short = tail(&text, 50);
        assert_eq!(short.lines().count(), 1 + 1 + 1 + 50);
        assert!(short.starts_with("Exit code: 101\nerror[E0425]"));
        assert!(short.contains("lines omitted"));
        assert!(short.ends_with("Compiling crate199"));
        assert_eq!(tail("a\nb", 50), "a\nb");
    }
}
