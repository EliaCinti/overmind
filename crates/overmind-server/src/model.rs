//! The models an agent may run on (ADR-0021).
//!
//! Until M14 slice 3 `AgentTraits.model` was seeded, patched and versioned by
//! nobody's benefit: no code read it, and the adapter was invoked without a
//! `--model` flag at all. So "the CEO runs on the strongest model" was a
//! sentence in a roadmap rather than a fact about the system, and the hire
//! dialog offered `claude-sonnet` / `claude-opus` / `claude-haiku` — none of
//! which is a model identifier.
//!
//! This module is the one place that knows which models exist. A model the
//! catalog does not name is refused at the API boundary rather than stored and
//! handed to a prompt later, which is the rule M16 already applies to language
//! codes: validate where the value enters, not where it finally breaks.

/// A model an agent may be put on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Model {
    pub id: &'static str,
    /// Shown in the hire dialog. Not translated: a model name is a proper
    /// noun, like an archetype slug (ADR-0021).
    pub display_name: &'static str,
    /// Which provider family bills for and runs this model (`anthropic`,
    /// `openai`, `google`).
    pub provider: &'static str,
    /// Whether the model can read images. Every model here can, which makes
    /// the multimodal check against it vacuous *today* — see `AgentTraits`
    /// for why it is written down anyway.
    pub vision: bool,
}

/// Ordered strongest-first within provider: the founding CEO takes the head of the list, and
/// the hire dialog offers them in this order.
const CATALOG: &[Model] = &[
    // Anthropic
    Model {
        id: "claude-opus-5-5",
        display_name: "Claude Opus 5.5",
        provider: "anthropic",
        vision: true,
    },
    Model {
        id: "claude-opus-fable",
        display_name: "Claude Opus Fable",
        provider: "anthropic",
        vision: true,
    },
    Model {
        id: "claude-opus-5",
        display_name: "Claude Opus 5",
        provider: "anthropic",
        vision: true,
    },
    Model {
        id: "claude-opus-4-8",
        display_name: "Claude Opus 4.8",
        provider: "anthropic",
        vision: true,
    },
    Model {
        id: "claude-sonnet-5",
        display_name: "Claude Sonnet 5",
        provider: "anthropic",
        vision: true,
    },
    Model {
        id: "claude-haiku-4-5",
        display_name: "Claude Haiku 4.5",
        provider: "anthropic",
        vision: true,
    },
    // OpenAI
    Model {
        id: "gpt-6-astra",
        display_name: "GPT-6 Astra",
        provider: "openai",
        vision: true,
    },
    Model {
        id: "gpt-6-1",
        display_name: "GPT-6.1",
        provider: "openai",
        vision: true,
    },
    Model {
        id: "gpt-5",
        display_name: "GPT-5",
        provider: "openai",
        vision: true,
    },
    Model {
        id: "o3",
        display_name: "o3",
        provider: "openai",
        vision: true,
    },
    Model {
        id: "o1",
        display_name: "o1",
        provider: "openai",
        vision: true,
    },
    Model {
        id: "gpt-4o",
        display_name: "GPT-4o",
        provider: "openai",
        vision: true,
    },
    Model {
        id: "gpt-4o-mini",
        display_name: "GPT-4o mini",
        provider: "openai",
        vision: true,
    },
    // Google
    Model {
        id: "gemini-argon",
        display_name: "Gemini Argon",
        provider: "google",
        vision: true,
    },
    Model {
        id: "gemini-hydrogen",
        display_name: "Gemini Hydrogen",
        provider: "google",
        vision: true,
    },
    Model {
        id: "gemini-2.5-pro",
        display_name: "Gemini 2.5 Pro",
        provider: "google",
        vision: true,
    },
    Model {
        id: "gemini-2.5-flash",
        display_name: "Gemini 2.5 Flash",
        provider: "google",
        vision: true,
    },
    Model {
        id: "gemini-2.0-flash",
        display_name: "Gemini 2.0 Flash",
        provider: "google",
        vision: true,
    },
];

/// The whole catalog, for the hire dialog.
pub fn catalog() -> &'static [Model] {
    CATALOG
}

pub fn lookup(id: &str) -> Option<&'static Model> {
    let canonical = match id {
        "opus-5.5" | "opus-5-5" | "claude-opus-5.5" => "claude-opus-5-5",
        "fable" | "opus-fable" | "claude-opus-fable" => "claude-opus-fable",
        "astra" | "gpt-6-astra" => "gpt-6-astra",
        "gpt-6.1" | "gpt-6.1-sol" | "gpt-6-1-sol" => "gpt-6-1",
        "argon" => "gemini-argon",
        "hydrogen" => "gemini-hydrogen",
        other => other,
    };
    CATALOG.iter().find(|m| m.id == canonical || m.id == id)
}

pub fn is_known(id: &str) -> bool {
    lookup(id).is_some()
}

/// The provider family (`anthropic`, `openai`, `google`) for a model.
pub fn provider_of(id: &str) -> Option<&'static str> {
    lookup(id).map(|m| m.provider)
}

/// All models belonging to a specific provider family.
pub fn for_provider(provider: &str) -> Vec<&'static Model> {
    CATALOG.iter().filter(|m| m.provider == provider).collect()
}

/// Whether this model can be given an image. An unknown model is treated as
/// sightless: we do not guess capabilities for something we do not ship.
pub fn supports_vision(id: &str) -> bool {
    lookup(id).is_some_and(|m| m.vision)
}

/// What the founding CEO runs on (M15). A lookup rather than a constant, so
/// "the strongest model" stays true as the catalog moves instead of being true
/// on the day it was typed.
pub fn strongest() -> &'static Model {
    // The catalog is a non-empty const; the fallback exists so this function
    // is total without an `unwrap` in non-test code.
    CATALOG.first().unwrap_or(&Model {
        id: "claude-opus-5",
        display_name: "Claude Opus 5",
        provider: "anthropic",
        vision: true,
    })
}

/// What an archetype seeds its agents with unless tuned: the balanced middle
/// of the catalog, not its most expensive entry.
pub fn default_model() -> &'static Model {
    lookup("claude-sonnet-5").unwrap_or_else(|| strongest())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_ids_are_unique_and_sane() {
        for (i, m) in CATALOG.iter().enumerate() {
            assert!(!m.id.is_empty(), "model {i} has no id");
            assert_eq!(
                CATALOG.iter().filter(|o| o.id == m.id).count(),
                1,
                "duplicate model id `{}`",
                m.id
            );
        }
    }

    #[test]
    fn the_defaults_are_in_the_catalog() {
        // Guards the one way this module can lie: a default that names a model
        // the catalog does not carry would be refused by our own validation.
        assert!(is_known(strongest().id));
        assert!(is_known(default_model().id));
    }

    #[test]
    fn an_unknown_model_is_neither_known_nor_sighted() {
        assert!(!is_known("claude-sonnet"));
        assert!(!supports_vision("claude-sonnet"));
    }
}
