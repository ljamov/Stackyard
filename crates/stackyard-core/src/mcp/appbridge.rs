//! find_app_actions, get_app_info and run_app_action: the Stackyard app's
//! own actions for AI tools (see `crate::appactions`).

use serde_json::{json, Value};

use super::tools::{Args, Ctx};
use crate::appactions;

/// Characters of an answer an AI tool gets; the rest is cut off.
const MAX_ANSWER: usize = 200_000;

pub(super) fn find(ctx: &Ctx, args: &Args) -> Result<Value, String> {
    let query = args.get("query").and_then(Value::as_str).unwrap_or("");
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map_or(12, |n| n.clamp(1, 50) as usize);
    let actions = appactions::list(ctx.home).map_err(|e| e.to_string())?;
    Ok(appactions::search(&actions, query, limit))
}

/// Runs an action; `reads_only` refuses any that is not of kind read.
pub(super) fn run(ctx: &Ctx, args: &Args, reads_only: bool) -> Result<Value, String> {
    let name = args
        .get("action")
        .and_then(Value::as_str)
        .ok_or("action is missing")?;
    let action_args = match args.get("args") {
        None | Some(Value::Null) => json!({}),
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(_) => return Err("args must be an object".into()),
    };
    if reads_only {
        let actions = appactions::list(ctx.home).map_err(|e| e.to_string())?;
        let kind = actions
            .as_array()
            .and_then(|all| all.iter().find(|a| a["name"] == name))
            .and_then(|a| a["kind"].as_str())
            .ok_or_else(|| format!("{name} is not an action; find_app_actions lists them"))?;
        if kind != "read" {
            return Err(format!(
                "{name} is a {kind} action: run it with run_app_action (the user allows that tool in Stackyard)"
            ));
        }
    }
    let value =
        appactions::invoke(ctx.home, name, action_args, ctx.client).map_err(|e| e.to_string())?;
    // Structured results must be objects.
    Ok(match cut(value) {
        Value::Object(map) => Value::Object(map),
        other => json!({ "result": other }),
    })
}

/// A very long answer (a big table, a long log) is cut to what an AI tool
/// can take in.
fn cut(value: Value) -> Value {
    let text = value.to_string();
    if text.len() <= MAX_ANSWER {
        return value;
    }
    let mut end = MAX_ANSWER;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    json!({
        "cut": format!("The answer was {} characters; this is the start of it. Ask for less (a smaller limit, one site, fewer lines).", text.len()),
        "start": &text[..end],
    })
}

/// The arguments in one short line for the activity log.
pub(super) fn short_args(args: &Value) -> String {
    let Some(map) = args.as_object() else {
        return String::new();
    };
    map.iter()
        .map(|(k, v)| {
            let lower = k.to_lowercase();
            let value = if ["password", "secret", "token", "key", "pass"]
                .iter()
                .any(|w| lower.contains(w))
            {
                "********".to_string()
            } else {
                match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                }
            };
            format!("{k}={value}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_answers_are_cut() {
        let long = Value::String("x".repeat(MAX_ANSWER + 10));
        let cut = cut(long);
        assert!(cut["cut"].as_str().unwrap().contains("characters"));
        assert!(cut["start"].as_str().unwrap().len() <= MAX_ANSWER);
        assert_eq!(super::cut(json!({"a": 1})), json!({"a": 1}));
    }

    #[test]
    fn the_log_hides_passwords() {
        let line = short_args(&json!({"domain": "shop.stack", "password": "hunter2"}));
        assert!(line.contains("domain=shop.stack"));
        assert!(!line.contains("hunter2"));
    }
}
