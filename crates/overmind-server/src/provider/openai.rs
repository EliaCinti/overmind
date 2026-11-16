//! OpenAI / ChatGPT provider (M34 / Step 6).
//!
//! Connects OpenAI accounts and drives OpenAI/Codex models.

use serde_json::Value;

use super::{ParsedCost, Provider, TurnSpec};
use crate::economy::{Economy, PlanWindow};
use crate::sign_in::{ExchangeVerdict, PasteBack, SignIn};

pub struct OpenAI;

impl Provider for OpenAI {
    fn id(&self) -> &'static str {
        "openai"
    }

    fn vendor(&self) -> &'static str {
        "openai"
    }

    fn credential_var(&self, kind: crate::accounts::Kind) -> &'static str {
        match kind {
            crate::accounts::Kind::Subscription => "OPENAI_SESSION_TOKEN",
            crate::accounts::Kind::Key => "OPENAI_API_KEY",
        }
    }

    fn invoke(&self, _spec: &TurnSpec<'_>) -> String {
        r#"export CODEX_HOME="$HOME/.codex"
MODEL_ARG=""
case "$OVERMIND_AGENT_MODEL" in
  gpt-6-astra) MODEL_ARG="-m gpt-6-astra" ;;
  gpt-6-1|gpt-6.1|gpt-6.1-sol) MODEL_ARG="-m gpt-6.1-sol" ;;
  "") MODEL_ARG="" ;;
  *) MODEL_ARG="-m $OVERMIND_AGENT_MODEL" ;;
esac
CONFIG_ARG=""
if [ -n "$OVERMIND_REASONING_EFFORT" ]; then
  CONFIG_ARG="-c model_reasoning_effort=\"$OVERMIND_REASONING_EFFORT\""
fi
exec codex exec $MODEL_ARG $CONFIG_ARG --skip-git-repo-check --json --dangerously-bypass-approvals-and-sandbox --ephemeral "$OVERMIND_TASK_PROMPT""#
            .to_string()
    }

    fn text_delta(&self, line: &str) -> Option<String> {
        let v: Value = serde_json::from_str(line).ok()?;
        if v.get("type").and_then(Value::as_str) == Some("item.completed") {
            let item = v.get("item")?;
            if item.get("type").and_then(Value::as_str) == Some("agent_message") {
                return item.get("text").and_then(Value::as_str).map(String::from);
            }
        }
        if let Some(content) = v
            .pointer("/choices/0/delta/content")
            .and_then(Value::as_str)
        {
            return Some(content.to_string());
        }
        None
    }

    fn activity(&self, line: &str) -> Option<Value> {
        let v: Value = serde_json::from_str(line).ok()?;
        let t = v.get("type").and_then(Value::as_str)?;
        match t {
            "item.started" | "item.completed" => {
                let item = v.get("item")?;
                let item_type = item.get("type").and_then(Value::as_str)?;
                if item_type == "command_execution" {
                    return Some(serde_json::json!({
                        "type": "tool_use",
                        "name": "bash",
                        "command": item.get("command"),
                        "status": item.get("status"),
                    }));
                }
            }
            _ => {}
        }
        None
    }

    fn cost(&self, output: &str) -> Option<ParsedCost> {
        for line in output.lines().rev() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if v.get("type").and_then(Value::as_str) == Some("turn.completed") {
                if let Some(usage) = v.get("usage") {
                    let input = usage
                        .get("input_tokens")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let cached = usage
                        .get("cached_input_tokens")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let output_tokens = usage
                        .get("output_tokens")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    return Some(ParsedCost {
                        model: "gpt-6.1-sol".to_string(),
                        input_tokens: input,
                        cached_input_tokens: cached,
                        output_tokens,
                        cost_cents: 0,
                    });
                }
            }
            if let Some(usage) = v.get("usage") {
                let prompt = usage
                    .get("prompt_tokens")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let completion = usage
                    .get("completion_tokens")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let model = v
                    .get("model")
                    .and_then(Value::as_str)
                    .unwrap_or("gpt-4o")
                    .to_string();
                return Some(ParsedCost {
                    model,
                    input_tokens: prompt,
                    cached_input_tokens: 0,
                    output_tokens: completion,
                    cost_cents: ((prompt + completion * 3) / 1000).max(1),
                });
            }
        }
        None
    }

    fn failure_words(&self, output: &str) -> Option<String> {
        for line in output.lines().rev() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                if line.to_lowercase().starts_with("error:") {
                    return Some(line.to_string());
                }
                continue;
            };
            if let Some(err) = v
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
            {
                return Some(err.to_string());
            }
            if let Some(msg) = v.get("message").and_then(Value::as_str) {
                if v.get("type").and_then(Value::as_str) == Some("error") {
                    return Some(msg.to_string());
                }
            }
            if line.to_lowercase().starts_with("error:") {
                return Some(line.to_string());
            }
        }
        None
    }

    fn stopped_at_bound(&self, _output: &str) -> bool {
        false
    }

    fn economy_probe(&self) -> (&'static str, &'static [&'static str]) {
        ("codex", &["login", "status"])
    }

    fn read_economy(&self, status: &Value) -> Economy {
        let raw = status.get("raw").and_then(Value::as_str).unwrap_or("");
        if raw.contains("Logged in using ChatGPT") {
            Economy::Subscription {
                plan: Some("ChatGPT".into()),
            }
        } else {
            Economy::Key {
                overrides_login: false,
            }
        }
    }

    fn plan_window(&self, _output: &str) -> Option<PlanWindow> {
        None
    }

    fn session_id(&self, output: &str) -> Option<String> {
        for line in output.lines() {
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                if v.get("type").and_then(Value::as_str) == Some("thread.started") {
                    if let Some(id) = v.get("thread_id").and_then(Value::as_str) {
                        return Some(id.to_string());
                    }
                }
            }
        }
        None
    }

    fn sign_in(&self, kind: crate::accounts::Kind) -> SignIn {
        match kind {
            crate::accounts::Kind::Key => SignIn::Key,
            crate::accounts::Kind::Subscription => SignIn::PasteBack(PasteBack {
                program: "codex",
                args: &["login", "--device-auth"],
                is_auth_url: |s| s.contains("auth.openai.com") || s.contains("chatgpt.com"),
                find_credential: |_| Some("chatgpt-subscription".to_string()),
                exchange_verdict: |_| ExchangeVerdict::Wait,
                clock_reference: "https://api.openai.com/",
            }),
        }
    }

    fn account_label(&self, status: &Value) -> Option<String> {
        let raw = status.get("raw").and_then(Value::as_str).unwrap_or("");
        if raw.contains("Logged in using ChatGPT") {
            return Some("ChatGPT Plan (Codex)".into());
        }
        status
            .get("email")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or_else(|| Some("OpenAI Account".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codex_stream_and_usage() {
        let p = OpenAI;
        let thread_line = r#"{"type":"thread.started","thread_id":"thread_12345"}"#;
        assert_eq!(p.session_id(thread_line), Some("thread_12345".into()));

        let msg_line = r#"{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Ciao dal modello"}}"#;
        assert_eq!(p.text_delta(msg_line), Some("Ciao dal modello".into()));

        let usage_line = r#"{"type":"turn.completed","usage":{"input_tokens":1000,"cached_input_tokens":500,"output_tokens":150}}"#;
        let cost = p.cost(usage_line).expect("parses cost");
        assert_eq!(cost.input_tokens, 1000);
        assert_eq!(cost.cached_input_tokens, 500);
        assert_eq!(cost.output_tokens, 150);
        assert_eq!(cost.cost_cents, 0); // Flat-rate subscription

        let status = serde_json::json!({ "raw": "Logged in using ChatGPT\n" });
        assert!(matches!(
            p.read_economy(&status),
            Economy::Subscription { .. }
        ));
        assert_eq!(
            p.account_label(&status),
            Some("ChatGPT Plan (Codex)".into())
        );
    }
}
