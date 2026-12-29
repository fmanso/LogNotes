//! Shared request construction and the provider probe.

use std::time::Instant;

use serde_json::json;

use super::client::{ChatRequest, FetchError, Message, Role, complete};
use super::config::Config;
use super::registry::bundled_prompt;
use super::settings::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    pub latency_ms: u64,
}

/// One instruction line appended to every feature's system prompt.
pub fn language_line(language: Language) -> &'static str {
    match language {
        Language::Auto => "Write your answer in the same language as the note.",
        Language::Spanish => "Write your answer in Spanish.",
        Language::English => "Write your answer in English.",
    }
}

/// Build the two-message request: system prompt + language line + today, then the scope.
pub fn build_request(prompt: &str, language: Language, today: &str, scope: &str) -> ChatRequest {
    ChatRequest {
        messages: vec![
            Message {
                role: Role::System,
                content: format!(
                    "{}\n\n{}\nToday is {today}.",
                    prompt.trim_end(),
                    language_line(language)
                ),
            },
            Message {
                role: Role::User,
                content: scope.to_string(),
            },
        ],
    }
}

/// A feature request always uses its bundled `prompts/<feature>.md`. The `/dump`-only config keys
/// (`prompt`, `max_nodes`, `max_pages`) never replace it.
pub fn feature_request(
    feature_id: &str,
    config: &Config,
    language: Language,
    today: &str,
    scope: &str,
) -> Option<ChatRequest> {
    let prompt = bundled_prompt(feature_id)?;
    let _ = config;
    Some(build_request(prompt, language, today, scope))
}

/// Send a tiny JSON-shaped probe through the same `ai::complete` path as real runs. A small token
/// cap is added only when the user's `params` set none; any 2xx with assistant content succeeds.
pub fn probe(config: &Config) -> Result<Probe, FetchError> {
    let mut probe_config = config.clone();
    if let Some(params) = probe_config.params.as_object_mut()
        && !params.contains_key("max_tokens")
        && !params.contains_key("max_completion_tokens")
    {
        params.insert("max_tokens".to_string(), json!(16));
    }
    let request = ChatRequest {
        messages: vec![
            Message {
                role: Role::System,
                content: "Reply with a tiny JSON object. No prose, no code fence.".to_string(),
            },
            Message {
                role: Role::User,
                content: "Reply with {\"ok\":true}".to_string(),
            },
        ],
    };
    let started = Instant::now();
    let _ = complete(&probe_config, &request)?;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(Probe { latency_ms })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::Config;
    use crate::ai::JsonMode;
    use crate::ai::settings::Language;
    use std::time::Duration;

    fn config() -> Config {
        Config {
            base_url: "http://127.0.0.1:1234".to_string(),
            endpoint: "/chat/completions".to_string(),
            model: "test".to_string(),
            headers: Vec::new(),
            session: None,
            timeout: Duration::from_secs(1),
            json: JsonMode {
                field: Some("response_format".to_string()),
                value: json!({"type": "json_object"}),
                retry_without: false,
            },
            params: json!({}),
            prompt: Some("dump-only prompt".to_string()),
            max_nodes: 10,
            max_pages: 1,
        }
    }

    #[test]
    fn a_feature_request_ignores_the_dump_prompt_and_appends_the_language_line() {
        let config = config();
        let request = feature_request(
            "day_close",
            &config,
            Language::Spanish,
            "2026-12-29",
            "scope",
        )
        .expect("a bundled prompt");
        let system = &request.messages[0].content;
        assert!(!system.contains("dump-only prompt"));
        assert!(system.contains("Write your answer in Spanish."));
        assert!(system.contains("Today is 2026-12-29."));
        assert!(system.contains("day_close") || system.contains("Close"));
        assert_eq!(request.messages[1].content, "scope");
        assert!(feature_request("unknown", &config, Language::Auto, "2026-12-29", "s").is_none());
    }
}
