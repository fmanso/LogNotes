//! The AI side of the window: the settings file and form, the state the dump sheet reads, and the
//! detached requests that keep HTTP off both the GUI and the worker.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

use cxx_qt::CxxQtThread;
use cxx_qt_lib::QString;
use lognotes_core::ai::{ChatRequest, Config, Message, Role, Session};
use serde_json::{Value, json};

use crate::journal::qobject::Journal;

pub(crate) use lognotes_core::ai::DumpProposal;

pub(crate) struct DumpFailure {
    pub message: String,
    pub raw: String,
}

pub(crate) fn config_path() -> Option<PathBuf> {
    crate::journal::database_path().map(Config::path_beside)
}

pub(crate) fn initial_state() -> QString {
    let state = match config_path() {
        Some(path) => match Config::load(&path) {
            Ok(_) => state_idle(),
            Err(error) => state_hint(&error.to_string()),
        },
        None => state_hint("no data folder is configured"),
    };
    QString::from(state.as_str())
}

pub(crate) fn state_idle() -> String {
    state(true, "", false, None, false, "", "")
}

pub(crate) fn state_pending() -> String {
    state(true, "", true, None, false, "", "")
}

pub(crate) fn state_applying() -> String {
    state(true, "", false, None, true, "", "")
}

pub(crate) fn state_ready(generation: u64, proposal: &DumpProposal) -> String {
    let lines: Vec<Value> = proposal
        .lines()
        .into_iter()
        .map(|line| {
            json!({
                "index": line.index,
                "depth": line.depth,
                "text": line.node.text,
                "marker": line.node.marker.map(|marker| marker.label()).unwrap_or(""),
                "scheduled": line.node.scheduled_date.clone().unwrap_or_default(),
            })
        })
        .collect();
    let sheet = json!({
        "generation": generation,
        "dropped": proposal.dropped,
        "truncated": proposal.truncated,
        "lines": lines,
    });
    state(true, "", false, Some(sheet), false, "", "")
}

pub(crate) fn state_error(message: &str, raw: &str) -> String {
    state(true, "", false, None, false, message, raw)
}

fn state_hint(hint: &str) -> String {
    state(false, hint, false, None, false, "", "")
}

fn state(
    ready: bool,
    hint: &str,
    pending: bool,
    sheet: Option<Value>,
    applying: bool,
    error: &str,
    raw: &str,
) -> String {
    json!({
        "ready": ready,
        "hint": hint,
        "pending": pending,
        "sheet": sheet,
        "applying": applying,
        "error": error,
        "raw": raw,
    })
    .to_string()
}

const DEFAULT_TIMEOUT: u64 = 45;
const FORM_ERROR: &str = "The settings form could not be read.";

struct Display {
    base_url: String,
    model: String,
    api_key: String,
    session_header: String,
    session_id: String,
    timeout: u64,
    headers: Vec<(String, String)>,
}

impl Default for Display {
    fn default() -> Display {
        Display {
            base_url: String::new(),
            model: String::new(),
            api_key: String::new(),
            session_header: String::new(),
            session_id: String::new(),
            timeout: DEFAULT_TIMEOUT,
            headers: Vec::new(),
        }
    }
}

impl Display {
    fn from_config(config: &Config) -> Display {
        let session_header = config
            .session
            .as_ref()
            .map(|session| session.header.clone())
            .unwrap_or_default();
        Display {
            base_url: config.base_url.clone(),
            model: config.model.clone(),
            api_key: config
                .api_key
                .clone()
                .or_else(|| bearer(&config.headers))
                .unwrap_or_default(),
            session_header: session_header.clone(),
            session_id: config
                .session
                .as_ref()
                .map(|session| session.id.clone())
                .unwrap_or_default(),
            timeout: config.timeout.as_secs(),
            headers: config
                .headers
                .iter()
                .filter(|(name, _)| {
                    !name.eq_ignore_ascii_case("authorization")
                        && (session_header.is_empty()
                            || !name.eq_ignore_ascii_case(&session_header))
                })
                .cloned()
                .collect(),
        }
    }
}

pub(crate) fn settings_json() -> String {
    settings_for(config_path().as_deref())
}

fn settings_for(path: Option<&Path>) -> String {
    let Some(path) = path else {
        return form(&Display::default(), "no data folder is configured");
    };
    match Config::load_unexpanded(path) {
        Ok(config) => {
            let hint = match config.clone().resolve_env() {
                Ok(()) => String::new(),
                Err(error) => error.to_string(),
            };
            form(&Display::from_config(&config), &hint)
        }
        Err(error) => form(&Display::default(), &error.to_string()),
    }
}

fn string_field(object: &serde_json::Map<String, Value>, name: &str) -> String {
    object
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn bearer(headers: &[(String, String)]) -> Option<String> {
    let value = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        .map(|(_, value)| value.trim())?;
    if !value.get(..7)?.eq_ignore_ascii_case("bearer ") {
        return None;
    }
    let key = value[7..].trim();
    (!key.is_empty()).then(|| key.to_string())
}

fn form(display: &Display, hint: &str) -> String {
    let headers: serde_json::Map<String, Value> = display
        .headers
        .iter()
        .map(|(name, value)| (name.clone(), Value::String(value.clone())))
        .collect();
    json!({
        "hint": hint,
        "base_url": display.base_url.as_str(),
        "model": display.model.as_str(),
        "api_key": display.api_key.as_str(),
        "session_header": display.session_header.as_str(),
        "session_id": display.session_id.as_str(),
        "timeout": display.timeout,
        "headers": headers,
    })
    .to_string()
}

pub(crate) fn save_settings(form: &str) -> Result<String, String> {
    let config = build_config(form)?;
    let Some(path) = config_path() else {
        return Err("no data folder is configured".to_string());
    };
    Config::save(&path, &config).map_err(|error| error.to_string())?;
    Ok(format!("Saved. /dump will use {}.", config.model))
}

pub(crate) fn build_config(form: &str) -> Result<Config, String> {
    let value: Value = serde_json::from_str(form).map_err(|_| FORM_ERROR.to_string())?;
    let Value::Object(fields) = value else {
        return Err(FORM_ERROR.to_string());
    };

    let base_url = string_field(&fields, "base_url").trim().to_string();
    if base_url.is_empty() {
        return Err("\"base_url\" is required.".to_string());
    }
    let model = string_field(&fields, "model").trim().to_string();
    if model.is_empty() {
        return Err("\"model\" is required.".to_string());
    }

    let mut config = base_config();
    config.base_url = base_url;
    config.model = model;
    config.timeout = Duration::from_secs(timeout_field(&fields)?);
    config.headers = headers_field(fields.get("headers"))?
        .into_iter()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("authorization"))
        .collect();
    let api_key = string_field(&fields, "api_key");
    config.api_key = (!api_key.trim().is_empty()).then_some(api_key);
    let session_header = string_field(&fields, "session_header").trim().to_string();
    let session_id = string_field(&fields, "session_id").trim().to_string();
    config.session = (!session_header.is_empty() && !session_id.is_empty()).then_some(Session {
        header: session_header,
        id: session_id,
    });
    Ok(config)
}

fn timeout_field(fields: &serde_json::Map<String, Value>) -> Result<u64, String> {
    match fields.get("timeout") {
        None => Ok(DEFAULT_TIMEOUT),
        Some(value) => match value.as_u64() {
            Some(seconds) if (1..=600).contains(&seconds) => Ok(seconds),
            _ => Err("\"timeout\" must be a whole number from 1 to 600.".to_string()),
        },
    }
}

fn headers_field(raw: Option<&Value>) -> Result<Vec<(String, String)>, String> {
    let Some(value) = raw else {
        return Ok(Vec::new());
    };
    let Value::Object(headers) = value else {
        return Err("\"headers\" must be a JSON object whose values are strings.".to_string());
    };
    headers
        .iter()
        .map(|(name, value)| {
            let value = value
                .as_str()
                .ok_or_else(|| format!("\"headers\" value for \"{name}\" must be a string."))?;
            Ok((name.clone(), value.to_string()))
        })
        .collect()
}

fn base_config() -> Config {
    config_path()
        .and_then(|path| Config::load_unexpanded(&path).ok())
        .unwrap_or_default()
}

pub(crate) fn test_settings(queue: CxxQtThread<Journal>, generation: u64, form: String) {
    std::thread::spawn(move || {
        let result = test(&form);
        let _ = queue.queue(move |journal: Pin<&mut Journal>| {
            journal.apply_ai_test(generation, result)
        });
    });
}

fn test(form: &str) -> Result<String, String> {
    let mut config = build_config(form)?;
    config.resolve_env().map_err(|error| error.to_string())?;
    config.json.field = None;

    let request = ChatRequest {
        messages: vec![Message {
            role: Role::User,
            content: "Reply with the single word ok.".to_string(),
        }],
    };
    let reply = lognotes_core::ai::complete(&config, &request).map_err(|error| error.note())?;
    Ok(format!(
        "Connected. The model answered: {}.",
        one_line(&reply)
    ))
}

fn one_line(reply: &str) -> String {
    let line = reply.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(40).collect()
}

pub(crate) fn fetch(
    queue: CxxQtThread<Journal>,
    generation: u64,
    source: String,
    pages: Vec<String>,
) {
    std::thread::spawn(move || {
        let result = interpret(&source, &pages);
        let _ = queue.queue(move |journal: Pin<&mut Journal>| {
            journal.apply_dump(generation, result)
        });
    });
}

pub(crate) fn interpret(source: &str, pages: &[String]) -> Result<DumpProposal, DumpFailure> {
    let Some(path) = config_path() else {
        return Err(DumpFailure {
            message: "no data folder is configured".to_string(),
            raw: String::new(),
        });
    };
    let config = Config::load(&path).map_err(|error| DumpFailure {
        message: error.to_string(),
        raw: String::new(),
    })?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let parsed = lognotes_core::ai::interpret(&config, source, pages, &today).map_err(|error| {
        DumpFailure {
            message: error.note(),
            raw: error.raw().to_string(),
        }
    })?;
    Ok(DumpProposal::new(source.to_string(), parsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lognotes_core::ai::parse;

    fn proposal() -> DumpProposal {
        DumpProposal::new(
            "call the dentist".to_string(),
            parse(
                r#"{"children":[{"text":"call the dentist","marker":"TODO","scheduled":"2026-12-01"}]}"#,
                200,
            )
            .expect("a parsed tree"),
        )
    }

    #[test]
    fn a_ready_state_projects_the_flat_pre_order_lines() {
        let text = state_ready(7, &proposal());
        let value: Value = serde_json::from_str(&text).expect("state is JSON");
        assert_eq!(value["ready"], true);
        assert_eq!(value["sheet"]["generation"], 7);
        assert_eq!(value["sheet"]["lines"][0]["index"], 0);
        assert_eq!(value["sheet"]["lines"][0]["depth"], 0);
        assert_eq!(value["sheet"]["lines"][0]["text"], "call the dentist");
        assert_eq!(value["sheet"]["lines"][0]["marker"], "TODO");
        assert_eq!(value["sheet"]["lines"][0]["scheduled"], "2026-12-01");
    }

    #[test]
    fn an_error_state_carries_the_sentence_and_the_raw_reply() {
        let value: Value =
            serde_json::from_str(&state_error("the model refused", "nope")).expect("state is JSON");
        assert_eq!(value["error"], "the model refused");
        assert_eq!(value["raw"], "nope");
        assert_eq!(value["pending"], false);
        assert_eq!(value["sheet"], Value::Null);
    }

    #[test]
    fn the_form_writes_the_key_and_drops_an_authorization_header() {
        let form = json!({
            "base_url": " https://example.test/v1 ",
            "model": " model ",
            "api_key": "secret",
            "session_header": "x-session",
            "session_id": "abc",
            "timeout": 30,
            "headers": {
                "Authorization": "Bearer old",
                "User-Agent": "lognotes/0.1.0"
            }
        })
        .to_string();

        let config = build_config(&form).expect("a config");
        assert_eq!(config.base_url, "https://example.test/v1");
        assert_eq!(config.model, "model");
        assert_eq!(config.api_key.as_deref(), Some("secret"));
        assert_eq!(
            config.session,
            Some(Session {
                header: "x-session".to_string(),
                id: "abc".to_string(),
            })
        );
        assert_eq!(config.timeout, Duration::from_secs(30));
        assert!(
            config
                .headers
                .iter()
                .all(|(name, _)| !name.eq_ignore_ascii_case("authorization"))
        );
        assert!(
            config
                .headers
                .iter()
                .any(|(name, value)| name == "User-Agent" && value == "lognotes/0.1.0")
        );
        assert_eq!(config.endpoint, Config::default().endpoint);
    }

    #[test]
    fn a_half_session_is_no_session() {
        let form = json!({
            "base_url": "https://example.test",
            "model": "m",
            "session_header": "x-session",
            "session_id": "",
            "headers": {}
        })
        .to_string();
        let config = build_config(&form).expect("a config");
        assert_eq!(config.session, None);
    }

    #[test]
    fn invalid_headers_name_the_field() {
        for headers in [Value::Null, json!([]), json!({"X-One": 1})] {
            let form = json!({
                "base_url": "https://example.test",
                "model": "m",
                "headers": headers
            })
            .to_string();
            let error = build_config(&form).expect_err("bad headers");
            assert!(error.contains("headers"), "{error}");
        }
    }

    #[test]
    fn a_timeout_outside_the_range_names_the_field() {
        for timeout in [json!(0), json!(601), json!("60")] {
            let form = json!({
                "base_url": "https://example.test",
                "model": "m",
                "timeout": timeout,
                "headers": {}
            })
            .to_string();
            let error = build_config(&form).expect_err("bad timeout");
            assert!(error.contains("timeout"), "{error}");
        }
    }

    #[test]
    fn the_display_reads_the_key_from_the_header_and_keeps_placeholders() {
        let path = std::env::temp_dir().join(format!(
            "lognotes-ai-display-{}.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"{
                "base_url": "https://example.test/v1",
                "model": "m",
                "api_key": "${env:OPENCODE_API_KEY}",
                "headers": {
                    "Authorization": "Bearer old",
                    "x-opencode-session": "abc",
                    "User-Agent": "lognotes/0.1.0"
                },
                "session": {"header": "x-opencode-session", "id": "abc"},
                "timeout": 90
            }"#,
        )
        .expect("a written file");

        let display =
            Display::from_config(&Config::load_unexpanded(&path).expect("the file reads"));
        assert_eq!(display.api_key, "${env:OPENCODE_API_KEY}");
        assert_eq!(display.timeout, 90);
        assert_eq!(display.session_header, "x-opencode-session");
        assert_eq!(display.session_id, "abc");
        assert_eq!(
            display.headers,
            vec![("User-Agent".to_string(), "lognotes/0.1.0".to_string())]
        );

        std::fs::write(
            &path,
            r#"{
                "base_url": "https://example.test/v1",
                "model": "m",
                "headers": {"Authorization": "Bearer old"}
            }"#,
        )
        .expect("a written file");
        let display =
            Display::from_config(&Config::load_unexpanded(&path).expect("the file reads"));
        assert_eq!(display.api_key, "old");
        assert!(display.headers.is_empty());

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_missing_variable_still_fills_the_form() {
        let path = std::env::temp_dir().join(format!(
            "lognotes-ai-missing-env-{}.json",
            std::process::id()
        ));
        let name = "LOGNOTES_AI_UNSET_FOR_SETTINGS_TEST";
        assert!(std::env::var(name).is_err(), "{name} must stay unset");
        std::fs::write(
            &path,
            format!(
                r#"{{
                    "base_url": "https://example.test/v1",
                    "model": "m",
                    "api_key": "${{env:{name}}}",
                    "timeout": 90,
                    "headers": {{"User-Agent": "lognotes/0.1.0"}},
                    "session": {{"header": "x-opencode-session", "id": "abc"}}
                }}"#
            ),
        )
        .expect("a written file");

        let value: Value =
            serde_json::from_str(&settings_for(Some(&path))).expect("the form is JSON");
        assert!(
            value["hint"]
                .as_str()
                .is_some_and(|hint| hint.contains(name)),
            "{}",
            value["hint"]
        );
        assert_eq!(value["base_url"], "https://example.test/v1");
        assert_eq!(value["model"], "m");
        assert_eq!(
            value["api_key"].as_str(),
            Some(format!("${{env:{name}}}").as_str())
        );
        assert_eq!(value["session_header"], "x-opencode-session");
        assert_eq!(value["session_id"], "abc");
        assert_eq!(value["timeout"], 90);
        assert_eq!(value["headers"]["User-Agent"], "lognotes/0.1.0");

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_missing_file_has_a_blank_form_and_a_hint() {
        let path = std::env::temp_dir().join(format!(
            "lognotes-ai-absent-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        let value: Value =
            serde_json::from_str(&settings_for(Some(&path))).expect("the form is JSON");
        assert_eq!(value["base_url"], "");
        assert_eq!(value["timeout"], DEFAULT_TIMEOUT);
        assert!(
            value["hint"]
                .as_str()
                .is_some_and(|hint| hint.contains(&path.display().to_string())),
            "{}",
            value["hint"]
        );

        let value: Value = serde_json::from_str(&settings_for(None)).expect("the form is JSON");
        assert_eq!(value["hint"], "no data folder is configured");
    }
}
