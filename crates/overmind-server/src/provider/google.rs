//! Google / Gemini provider (M34 / Step 7).
//!
//! Connects Google accounts and drives Gemini models.

use serde_json::Value;

use super::{ParsedCost, Provider, TurnSpec};
use crate::economy::{Economy, PlanWindow};
use crate::sign_in::SignIn;

pub struct Google;

impl Provider for Google {
    fn id(&self) -> &'static str {
        "google"
    }

    fn vendor(&self) -> &'static str {
        "google"
    }

    fn credential_var(&self, kind: crate::accounts::Kind) -> &'static str {
        match kind {
            crate::accounts::Kind::Subscription => "GEMINI_AUTH_TOKEN",
            crate::accounts::Kind::Key => "GEMINI_API_KEY",
        }
    }

    fn invoke(&self, _spec: &TurnSpec<'_>) -> String {
        "gemini --model \"$OVERMIND_AGENT_MODEL\" \"$OVERMIND_TASK_PROMPT\"".to_string()
    }

    fn text_delta(&self, line: &str) -> Option<String> {
        let v: Value = serde_json::from_str(line).ok()?;
        let text = v.pointer("/candidates/0/content/parts/0/text")?.as_str()?;
        Some(text.to_string())
    }

    fn activity(&self, _line: &str) -> Option<Value> {
        None
    }

    fn cost(&self, output: &str) -> Option<ParsedCost> {
        for line in output.lines().rev() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if let Some(usage) = v.get("usageMetadata") {
                let prompt = usage
                    .get("promptTokenCount")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let candidates = usage
                    .get("candidatesTokenCount")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                return Some(ParsedCost {
                    model: "gemini".to_string(),
                    input_tokens: prompt,
                    cached_input_tokens: 0,
                    output_tokens: candidates,
                    cost_cents: ((prompt + candidates * 2) / 2000).max(1),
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
            if let Some(msg) = v.pointer("/error/message").and_then(Value::as_str) {
                return Some(msg.to_string());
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
        ("gemini", &["--version"])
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
                "Google AI Pro / personal headless login requires a Gemini API Key",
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
            .or_else(|| Some("Google Account".into()))
    }
}
