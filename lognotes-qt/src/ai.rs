//! Dump and sort on the window's side: where the settings file is, the state the sheet reads, and the
//! detached fetch that keeps HTTP off both the GUI and the worker.

use std::path::PathBuf;
use std::pin::Pin;

use cxx_qt::CxxQtThread;
use cxx_qt_lib::QString;
use lognotes_core::ai::Config;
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
}
