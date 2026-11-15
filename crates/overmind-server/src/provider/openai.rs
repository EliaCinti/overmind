//! OpenAI / ChatGPT provider (M34 / Step 6).
//!
//! Connects OpenAI accounts and drives OpenAI/Codex models.

use serde_json::Value;

use super::{ParsedCost, Provider, TurnSpec};
use crate::economy::{Economy, PlanWindow};
use crate::sign_in::SignIn;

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
        "codex exec --model \"$OVERMIND_AGENT_MODEL\" \"$OVERMIND_TASK_PROMPT\"".to_string()
    }

    fn text_delta(&self, line: &str) -> Option<String> {
        let v: Value = serde_json::from_str(line).ok()?;
        let content = v.pointer("/choices/0/delta/content")?.as_str()?;
        Some(content.to_string())
    }

    fn activity(&self, _line: &str) -> Option<Value> {
        None
    }

    fn cost(&self, output: &str) -> Option<ParsedCost> {
        for line in output.lines().rev() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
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

    fn read_economy(&self, _status: &Value) -> Economy {
        Economy::Key {
            overrides_login: false,
        }
    }

    fn plan_window(&self, _output: &str) -> Option<PlanWindow> {
        None
    }

    fn session_id(&self, _output: &str) -> Option<String> {
        None
    }

    fn sign_in(&self, kind: crate::accounts::Kind) -> SignIn {
        match kind {
            crate::accounts::Kind::Key => SignIn::Key,
            crate::accounts::Kind::Subscription => SignIn::Unavailable(
                "Codex subscription login requires the codex CLI installed on the host",
            ),
        }
    }

    fn account_label(&self, status: &Value) -> Option<String> {
        status
            .get("email")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or_else(|| Some("OpenAI Account".into()))
    }
}
