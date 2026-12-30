//! The shared AI foundation: settings, probe, validation, provenance, persistence, run-log
//! acceptance, scheduling and the composite undo primitive.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, NaiveDate};
use lognotes_core::ai::composite::{CompositeOp, PageRef};
use lognotes_core::ai::persistence::{NewPendingRun, NewProposal, NewRunLog};
use lognotes_core::ai::schedule::{
    self, DayOfWeek, DueContext, OtherReason, ScheduleConfig, ScheduleMode,
};
use lognotes_core::ai::settings::{self, Language};
use lognotes_core::ai::validation::{
    CitableBlock, CitationError, TruncatedInput, Validation, apply_entry_cap, apply_output_cap,
    assemble_scope, numbered, resolve_citations,
};
use lognotes_core::ai::{self, Config, JsonMode, Session};
use lognotes_core::project::{
    self, ConsolidationRequest, DECISIONS_HEADING, DIGEST_HEADING, LEARNINGS_HEADING,
};
use lognotes_core::{Brief, DedupState, Error, Marker, Store, TaskUpdate};

fn temp_dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "lognotes-ai-foundation-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("a temporary directory");
    path
}

fn temp_db(name: &str) -> (PathBuf, PathBuf) {
    let dir = temp_dir(name);
    let path = dir.join("lognotes.db");
    (dir, path)
}

fn config(port: u16) -> Config {
    Config {
        base_url: format!("http://127.0.0.1:{port}"),
        endpoint: "/chat/completions".to_string(),
        model: "test-model".to_string(),
        headers: vec![("Authorization".to_string(), "Bearer s3cret".to_string())],
        session: Some(Session {
            header: "x-opencode-session".to_string(),
            id: "shared".to_string(),
        }),
        timeout: Duration::from_secs(5),
        json: JsonMode {
            field: Some("response_format".to_string()),
            value: serde_json::json!({"type": "json_object"}),
            retry_without: true,
        },
        params: serde_json::json!({}),
        prompt: None,
        max_nodes: ai::MAX_NODES,
        max_pages: 300,
    }
}

fn accept(listener: &TcpListener, limit: Duration) -> (TcpStream, SocketAddr) {
    listener.set_nonblocking(true).expect("nonblocking accept");
    let deadline = Instant::now() + limit;
    loop {
        match listener.accept() {
            Ok((stream, address)) => {
                stream.set_nonblocking(false).expect("blocking stream");
                return (stream, address);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "the client never connected");
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("could not accept: {error}"),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let body_start = loop {
        let read = stream.read(&mut chunk).expect("request headers");
        assert!(read > 0, "closed before headers ended");
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..body_start]).to_string();
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0);
    while buffer.len() < body_start + length {
        let read = stream.read(&mut chunk).expect("request body");
        assert!(read > 0, "closed before body ended");
        buffer.extend_from_slice(&chunk[..read]);
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .expect("the reply");
    stream.flush().expect("flush");
}

#[test]
fn probe_uses_json_mode_a_conditional_cap_and_reports_latency() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("address").port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(5));
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        let raw = read_request(&mut stream);
        let body: serde_json::Value = serde_json::from_str(
            raw.split_once("\r\n\r\n")
                .map(|(_, body)| body)
                .unwrap_or(""),
        )
        .expect("a JSON body");
        assert_eq!(body["response_format"]["type"], "json_object");
        assert_eq!(body["max_tokens"], 16);
        let user = body["messages"][1]["content"].as_str().expect("user text");
        assert!(user.contains("{\"ok\":true}"));
        let reply = serde_json::json!({
            "choices": [{"message": {"content": "{\"ok\":true}"}}]
        })
        .to_string();
        respond(&mut stream, "200 OK", &reply);
        body
    });

    let probe = ai::probe(&config(port)).expect("a probe");
    assert!(probe.latency_ms < 5000);
    server.join().expect("server thread");

    // A user cap in params is respected instead of overridden.
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("address").port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(5));
        let raw = read_request(&mut stream);
        let body: serde_json::Value = serde_json::from_str(
            raw.split_once("\r\n\r\n")
                .map(|(_, body)| body)
                .unwrap_or(""),
        )
        .expect("a JSON body");
        let reply = serde_json::json!({
            "choices": [{"message": {"content": "ok"}}]
        })
        .to_string();
        respond(&mut stream, "200 OK", &reply);
        body
    });
    let mut capped = config(port);
    capped.params = serde_json::json!({"max_tokens": 3});
    ai::probe(&capped).expect("capped probe");
    let body = server.join().expect("server thread");
    assert_eq!(body["max_tokens"], 3);

    // 401 surfaces the FetchError sentence verbatim.
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("address").port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(5));
        let _ = read_request(&mut stream);
        respond(
            &mut stream,
            "401 Unauthorized",
            &serde_json::json!({"error": {"message": "bad key"}}).to_string(),
        );
    });
    let error = ai::probe(&config(port)).expect_err("a refusal");
    assert!(matches!(
        error,
        ai::FetchError::Unauthorized { status: 401, .. }
    ));
    assert!(error.note().contains("bad key"));
    server.join().expect("server thread");

    // An unreachable endpoint is a network FetchError.
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        listener.local_addr().expect("address").port()
    };
    let error = ai::probe(&config(port)).expect_err("unreachable");
    assert!(matches!(error, ai::FetchError::Network(_)));
}

#[test]
fn feature_session_headers_are_shared_by_default_and_inert_without_a_session_block() {
    let mut cfg = config(1);
    cfg.session = Some(Session {
        header: "x-opencode-session".to_string(),
        id: "shared".to_string(),
    });
    assert!(
        cfg.with_feature_session(None)
            .request_headers()
            .contains(&("x-opencode-session".to_string(), "shared".to_string()))
    );
    assert!(
        cfg.with_feature_session(Some("feature-7"))
            .request_headers()
            .contains(&("x-opencode-session".to_string(), "feature-7".to_string()))
    );
    let mut without = cfg.clone();
    without.session = None;
    let headers = without
        .with_feature_session(Some("feature-7"))
        .request_headers();
    assert!(
        headers
            .iter()
            .all(|(name, _)| !name.eq_ignore_ascii_case("x-opencode-session")),
        "no session header name is invented"
    );

    let dump_feature = ai::feature_by_id("dump").expect("dump feature");
    let auto = ai::request_with_language(&cfg, "source", &[], "2026-12-29", Language::Auto);
    let original = ai::request(&cfg, "source", &[], "2026-12-29");
    assert_eq!(auto, original, "Auto keeps the dump request byte-identical");
    let spanish = ai::request_with_language(&cfg, "source", &[], "2026-12-29", Language::Spanish);
    assert!(
        spanish.messages[0]
            .content
            .contains("Write your answer in Spanish.")
    );
    assert!(!original.messages[0].content.contains("Write your answer"));

    let mut store = Store::open_in_memory().expect("a store");
    assert!(settings::feature_active(&store, &dump_feature).expect("active"));
    settings::set_setting(
        &mut store,
        &settings::feature_key("dump", "enabled"),
        "false",
    )
    .expect("dump off");
    assert!(!settings::feature_active(&store, &dump_feature).expect("off"));
    settings::set_setting(
        &mut store,
        &settings::feature_key("dump", "enabled"),
        "true",
    )
    .expect("dump on");
    assert!(settings::feature_active(&store, &dump_feature).expect("active again"));
    settings::set_setting(&mut store, settings::ENABLED_KEY, "false").expect("master off");
    assert!(!settings::feature_active(&store, &dump_feature).expect("master gates dump"));
    settings::set_setting(&mut store, settings::ENABLED_KEY, "true").expect("master on");
    settings::set_setting(&mut store, settings::LANGUAGE_KEY, "en").expect("language");
    settings::set_setting(
        &mut store,
        &settings::feature_key("ask_journal", "enabled"),
        "true",
    )
    .expect("enable");
    let loaded = settings::load(&store).expect("loaded");
    assert_eq!(loaded.language, Language::English);
    assert!(loaded.features["ask_journal"].enabled);
    assert!(!loaded.features["meeting_minutes"].enabled);
    store
        .set_setting(settings::LANGUAGE_KEY, "klingon")
        .expect("raw garbage");
    assert_eq!(
        settings::load(&store).expect("fallback").language,
        Language::Auto
    );
}

#[test]
fn shared_validation_result_reports_units_and_drops_invented_citations() {
    let mut dropped = 0;
    let mut capped = 0;
    let raw: Vec<serde_json::Value> = (0..5)
        .map(|index| serde_json::json!({"text": format!("item {index}")}))
        .collect();
    let entry = apply_entry_cap(raw, 4, &mut dropped);
    assert_eq!(dropped, 1, "entry cap overflow");
    let validated: Vec<serde_json::Value> = entry
        .into_iter()
        .filter(|item| item["text"] != "item 0")
        .collect();
    dropped += 1; // validation drops one malformed item
    let output = apply_output_cap(validated, 2, &mut capped);
    assert_eq!(capped, 1, "output cap trims validated items");

    let scope = assemble_scope(
        numbered(vec![
            CitableBlock {
                source_id: String::new(),
                day: Some("2026-12-28".to_string()),
                page: None,
                content: "one".to_string(),
            },
            CitableBlock {
                source_id: String::new(),
                day: None,
                page: Some("Page".to_string()),
                content: "x".repeat(500),
            },
        ]),
        200,
    );
    assert_eq!(
        scope.truncated_input,
        TruncatedInput { blocks: 1, days: 0 },
        "a named-page block adds no day"
    );
    let sources = scope.citation_sources();
    let good = resolve_citations(&["b1".to_string()], &sources);
    assert_eq!(good.expect("kept").rendered(), "[[2026-12-28]]");
    assert_eq!(
        resolve_citations(&["b1".to_string(), "b9".to_string()], &sources),
        Err(CitationError::Unknown)
    );
    // The citation validation path goes through a fake provider: request -> reply -> parse ->
    // resolve citations, dropping the claim that cites an id that was never sent.
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("address").port();
    let scope_text = scope.text();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(5));
        let raw = read_request(&mut stream);
        let body: serde_json::Value = serde_json::from_str(
            raw.split_once("\r\n\r\n")
                .map(|(_, body)| body)
                .unwrap_or(""),
        )
        .expect("a JSON body");
        let system = body["messages"][0]["content"].as_str().unwrap_or("");
        assert!(system.contains("Write your answer in Spanish."));
        let content = serde_json::json!({
            "claims": [
                {"text": "kept", "citations": ["b1"]},
                {"text": "invented", "citations": ["b1", "b9"]}
            ]
        })
        .to_string();
        let reply = serde_json::json!({"choices": [{"message": {"content": content}}]}).to_string();
        respond(&mut stream, "200 OK", &reply);
    });
    let request = ai::feature_request(
        "day_close",
        &config(port),
        Language::Spanish,
        "2026-12-29",
        &scope_text,
    )
    .expect("a feature request");
    let reply = ai::complete(&config(port), &request).expect("a reply");
    server.join().expect("server thread");
    let parsed: serde_json::Value = serde_json::from_str(&reply).expect("reply JSON");
    let mut kept = 0;
    let mut cited_unknown = 0;
    for claim in parsed["claims"].as_array().expect("claims array") {
        let ids: Vec<String> = claim["citations"]
            .as_array()
            .expect("citations array")
            .iter()
            .filter_map(|id| id.as_str().map(str::to_string))
            .collect();
        match resolve_citations(&ids, &sources) {
            Ok(citations) => {
                assert_eq!(citations.rendered(), "[[2026-12-28]]");
                kept += 1;
            }
            Err(CitationError::Unknown) => cited_unknown += 1,
            Err(other) => panic!("unexpected citation error: {other:?}"),
        }
    }
    assert_eq!(kept, 1);
    assert_eq!(cited_unknown, 1);

    let result = Validation::new(
        output,
        "kept 3",
        dropped,
        capped,
        scope.truncated_input,
        "raw",
    );
    let json = result.to_json();
    assert_eq!(json["dropped"], 2);
    assert_eq!(json["capped_output"], 1);
    assert_eq!(json["truncated_input"]["blocks"], 1);
    assert_eq!(json["truncated_input"]["days"], 0);
    assert_eq!(json["raw_reply"], "raw");
    assert!(json.get("truncated").is_none(), "no bare truncated counter");
}

fn setup_provenance() -> (Store, i64, String) {
    let mut store = Store::open_in_memory().expect("a store");
    let project = store.ensure_page("Project Alpha").expect("project");
    let day = "2026-12-27".to_string();
    let _ = store.ensure_journal_page(&day).expect("day");
    (store, project, day)
}

fn add_root(store: &mut Store, page: i64, text: &str) -> i64 {
    store.insert_block(page, None, text).expect("root")
}

#[test]
fn provenance_excludes_generated_roots_and_sections_from_sources_and_search() {
    let (mut store, project, day) = setup_provenance();
    let day_page = store.ensure_journal_page(&day).expect("day");

    // Human root that links the project: kept.
    let human = add_root(&mut store, day_page, "Human source [[Project Alpha]]");
    // [ai] root and its subtree: excluded.
    let ai_root = add_root(
        &mut store,
        day_page,
        "  [ai] generated summary [[Project Alpha]]",
    );
    let ai_child = store
        .insert_block(day_page, None, "hidden ai child uniqueaichild")
        .expect("child");
    store.indent(ai_child).expect("indent below placeholder");
    // The child above is under the root only if we indent it; insert under ai_root directly instead.
    store.delete_block(ai_child).expect("remove stray");
    let ai_child = store
        .insert_block(day_page, Some(ai_root), "hidden ai child uniqueaichild")
        .expect("child");
    store.indent(ai_child).expect("indent");
    // Legacy [agent] root and subtree: excluded.
    let agent_root = add_root(&mut store, day_page, "[agent]anything [[Project Alpha]]");
    let agent_child = store
        .insert_block(
            day_page,
            Some(agent_root),
            "hidden agent child uniqueagentchild",
        )
        .expect("agent child");
    store.indent(agent_child).expect("indent");
    // Edges that remain human sources.
    let upper = add_root(&mut store, day_page, "[AI] upper case [[Project Alpha]]");
    let no_boundary = add_root(&mut store, day_page, "[ai]foo [[Project Alpha]]");
    let heading_extra = add_root(
        &mut store,
        day_page,
        "## Decisions (auto-generated) draft [[Project Alpha]]",
    );
    let nested_marker = add_root(&mut store, day_page, "Morning [[Project Alpha]]");
    let nested_child = store
        .insert_block(
            day_page,
            Some(nested_marker),
            "nested [ai] mention unique nested",
        )
        .expect("nested");
    store.indent(nested_child).expect("indent nested");
    // Generated sections: heading + subtree excluded; following sibling kept.
    let decisions = add_root(&mut store, day_page, DECISIONS_HEADING);
    let decision_child = store
        .insert_block(
            day_page,
            Some(decisions),
            "decided hidden uniquedecision [[Project Alpha]]",
        )
        .expect("decision child");
    store.indent(decision_child).expect("indent");
    let after_decisions = add_root(
        &mut store,
        day_page,
        "After decisions human [[Project Alpha]]",
    );
    let learnings = add_root(&mut store, day_page, &format!("  {LEARNINGS_HEADING}  "));
    let learning_child = store
        .insert_block(day_page, Some(learnings), "hidden learning uniquelearning")
        .expect("learning child");
    store.indent(learning_child).expect("indent");

    // A human block under a generated heading stays excluded, and exclusion never rewrites it.
    let human_under_generated = store
        .insert_block(
            day_page,
            Some(decisions),
            "human added under heading byte-identical\r\n",
        )
        .expect("human child");
    store.indent(human_under_generated).expect("indent");

    let context = store
        .project_context("Project Alpha", None, true)
        .expect("project context");
    let source_roots: Vec<i64> = context
        .sources
        .iter()
        .map(|source| source.root.id)
        .collect();
    for kept in [
        human,
        upper,
        no_boundary,
        heading_extra,
        nested_marker,
        after_decisions,
    ] {
        assert!(
            source_roots.contains(&kept),
            "kept source {kept}: {source_roots:?}"
        );
    }
    for excluded in [ai_root, agent_root, decisions, learnings] {
        assert!(
            !source_roots.contains(&excluded),
            "generated root {excluded} stayed out: {source_roots:?}"
        );
    }
    assert!(
        context
            .sources
            .iter()
            .all(|source| !source.root.content.contains("unique")),
        "no generated child is a source root"
    );

    // Search excludes generated content and keeps the human siblings.
    for query in [
        "uniqueaichild",
        "uniqueagentchild",
        "uniquedecision",
        "uniquelearning",
    ] {
        assert!(
            store
                .search(query, 5, 20)
                .expect("search")
                .blocks
                .is_empty(),
            "{query} is excluded"
        );
    }
    assert!(
        !store
            .search("Human source", 5, 20)
            .expect("search")
            .blocks
            .is_empty()
    );
    assert!(
        !store
            .search("After decisions", 5, 20)
            .expect("search")
            .blocks
            .is_empty()
    );
    assert!(
        !store
            .search("[AI] upper", 5, 20)
            .expect("search")
            .blocks
            .is_empty()
    );

    // Human blocks around the generated section are untouched byte-identical.
    let before: Vec<(i64, String)> = store
        .page_blocks_all(day_page)
        .expect("blocks")
        .into_iter()
        .filter(|block| block.id == after_decisions || block.id == human)
        .map(|block| (block.id, block.content))
        .collect();
    assert!(
        before
            .iter()
            .any(|(id, text)| *id == human && text.contains("Human source"))
    );

    // Duplicate AI-owned headings refuse the write/replace check before any provider call.
    // Whitespace beyond SQLite's space-trim (tabs/CRLF) must still be recognised as the heading.
    let duplicate = add_root(&mut store, day_page, " \t## Decisions (auto-generated)\r\n");
    let error = store
        .unique_generated_section(day_page, DECISIONS_HEADING)
        .expect_err("duplicate headings refuse");
    let message = error.to_string();
    assert!(message.contains("2026-12-27"), "names the page: {message}");
    assert!(
        message.contains(DECISIONS_HEADING),
        "names the heading: {message}"
    );
    assert_eq!(
        store
            .unique_generated_section(day_page, DIGEST_HEADING)
            .expect("none"),
        None
    );

    // A refused scheduled run leaves a row, billed = false, and does not count toward the cap.
    store
        .log_ai_refusal(
            "decisions",
            "2026-12-27",
            Some("2026-12-27"),
            None,
            Some("2026-12-27T08:00:00Z"),
            &message,
            None,
        )
        .expect("refused row");
    let rows = store.ai_run_log().expect("run log");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, ai::RunOutcome::Refused);
    assert!(!rows[0].billed);
    assert_eq!(rows[0].complete, None);
    assert_eq!(rows[0].accepted_at, None);
    assert_eq!(
        store.search("uniquedecision", 5, 20).expect("search").total,
        0,
        "both duplicate sections stay excluded"
    );
    let after: Vec<(i64, String)> = store
        .page_blocks_all(day_page)
        .expect("blocks")
        .into_iter()
        .filter(|block| block.id == after_decisions || block.id == human)
        .map(|block| (block.id, block.content))
        .collect();
    assert_eq!(before, after, "human blocks stayed byte-identical");

    // `[ai]` tasks are not agent-owned; the agent cannot close them.
    let ai_tasks = add_root(&mut store, day_page, "[ai] tasks");
    let ai_task = store
        .insert_block(day_page, Some(ai_tasks), "review cache")
        .expect("ai task");
    store.indent(ai_task).expect("indent");
    store
        .set_marker(ai_task, Some(Marker::Todo))
        .expect("marker");
    assert!(project::is_agent_root("[agent] tasks"));
    assert!(!project::is_agent_root("[ai] tasks"));
    let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let error = store
        .apply_consolidation(&ConsolidationRequest {
            page: "Project Alpha".to_string(),
            through: today,
            brief: Brief::default(),
            timeline_entries: Vec::new(),
            tasks_to_create: Vec::new(),
            task_updates: vec![TaskUpdate {
                block_id: ai_task,
                marker: Marker::Done,
            }],
            clear_brief: false,
            expected_base: None,
        })
        .expect_err("an [ai] task cannot be closed by the agent");
    assert!(matches!(error, Error::InvalidConsolidation(_)));
    let task = store
        .page_blocks_all(day_page)
        .expect("blocks")
        .into_iter()
        .find(|block| block.id == ai_task)
        .expect("the task");
    assert_eq!(task.marker, Some(Marker::Todo));
    let _ = project;
    let _ = duplicate;
}

#[test]
fn persistence_lifecycle_dedup_badges_and_restart() {
    let (dir, path) = temp_db("persistence");
    let now = "2026-12-29T10:00:00Z";
    let later = "2026-12-29T11:00:00Z";
    let expired_at = "2027-01-01T00:00:00Z";
    {
        let mut store = Store::open(&path).expect("a store");
        let run = store
            .record_ai_run(&NewRunLog {
                feature: "day_close",
                period: "2026-12-29",
                schedule_period: Some("2026-12-29"),
                subject_id: None,
                started_at: Some(now),
                outcome: ai::RunOutcome::Success,
                billed: true,
                sentence: "Closed the day",
                dropped: 0,
                capped_output: 0,
                truncated_input_blocks: 0,
                truncated_input_days: 0,
                source_hash: Some(&ai::hash_text("source snapshot")),
                output_hash: Some(&ai::hash_text("proposed output")),
            })
            .expect("run row");
        store
            .create_ai_pending_run(&NewPendingRun {
                run_id: run,
                feature: "day_close",
                period: "2026-12-29",
                subject_id: None,
                payload: r#"{"text":"a private pending note"}"#,
                created_at: Some(now),
                expires_at: Some("2026-12-31T10:00:00Z"),
            })
            .expect("pending run");
        // A second payload for a proposals feature.
        let proposal = store
            .create_ai_proposal(&NewProposal {
                feature: "curation",
                payload: r#"{"before":"private note","after":"linked note"}"#,
                fingerprint: &ai::hash_text("curation fingerprint"),
                created_at: Some(now),
                expires_at: Some("2027-01-28T10:00:00Z"),
            })
            .expect("proposal");
        let expiring_run = store
            .record_ai_run(&NewRunLog {
                feature: "decisions",
                period: "2026-12-29",
                schedule_period: Some("2026-12-29"),
                subject_id: None,
                started_at: Some(now),
                outcome: ai::RunOutcome::Success,
                billed: true,
                sentence: "Decisions ready",
                dropped: 0,
                capped_output: 0,
                truncated_input_blocks: 0,
                truncated_input_days: 0,
                source_hash: Some("decisions-source"),
                output_hash: None,
            })
            .expect("expiring run");
        store
            .create_ai_pending_run(&NewPendingRun {
                run_id: expiring_run,
                feature: "decisions",
                period: "2026-12-29",
                subject_id: None,
                payload: "decisions payload",
                created_at: Some(now),
                expires_at: Some("2026-12-29T12:00:00Z"),
            })
            .expect("expiring pending");
        assert_eq!(store.ai_badge_count("day_close", now).expect("badge"), 1);
        assert_eq!(store.ai_badge_count("curation", now).expect("badge"), 1);
        assert_eq!(store.ai_badge_count("dump", now).expect("badge"), 0);
        assert_eq!(store.ai_badge_count("learnings", now).expect("badge"), 0);
        // A day_close feature with both a pending run and proposals still counts only its declared
        // badge source (pending_run), never the sum.
        store
            .create_ai_proposal(&NewProposal {
                feature: "day_close",
                payload: "other",
                fingerprint: "fp-day-close",
                created_at: Some(now),
                expires_at: Some("2026-12-31T10:00:00Z"),
            })
            .expect("extra proposal");
        assert_eq!(store.ai_badge_count("day_close", now).expect("badge"), 1);

        // Unexpired before the deadline; expired rows never count even before the sweep.
        assert_eq!(store.ai_badge_count("decisions", now).expect("badge"), 1);
        assert_eq!(
            store
                .ai_badge_count("decisions", expired_at)
                .expect("expired badge"),
            0
        );
        let _ = proposal;
        drop(store);
    }
    // Payloads survive restart.
    {
        let mut store = Store::open(&path).expect("reopened store");
        let pending = store.ai_pending_runs().expect("pending");
        assert_eq!(pending.len(), 2);
        assert!(
            pending
                .iter()
                .any(|row| row.payload.contains("private pending note"))
        );
        assert_eq!(store.ai_proposals().expect("proposals").len(), 2);

        // Expire: pending run transitions its success row to expired; proposal run outcome is not
        // involved (there is no run row for it) and proposals are deleted.
        let removed = store.expire_ai_pending(expired_at).expect("expire");
        assert_eq!(removed, 2);
        let runs = store.ai_run_log().expect("runs");
        assert_eq!(runs[0].outcome, ai::RunOutcome::Expired);
        assert!(runs[0].billed);
        assert_eq!(runs[0].accepted_at, None);
        assert_eq!(runs[0].complete, None);
        assert!(store.ai_pending_runs().expect("pending").is_empty());
        assert_eq!(store.ai_proposals().expect("proposals").len(), 1);
        assert_eq!(store.ai_badge_count("decisions", now).expect("badge"), 0);
        assert_eq!(store.ai_badge_count("curation", now).expect("badge"), 1);

        // Decide a proposal: payload deleted immediately, hash-only dedup record written.
        let proposals = store.ai_proposals().expect("proposals");
        let source_hash = ai::hash_text("source identity");
        let title_hash = ai::hash_text("Normalised Title");
        let record = store
            .decide_ai_proposal(
                proposals[0].id,
                DedupState::Accepted,
                &source_hash,
                &title_hash,
                Some(42),
            )
            .expect("decided");
        assert_eq!(record.state, DedupState::Accepted);
        assert!(store.ai_proposals().expect("proposals").is_empty());
        let dedup = store.ai_dedup_records().expect("dedup");
        assert_eq!(dedup.len(), 1);
        assert_eq!(dedup[0].fingerprint, ai::hash_text("curation fingerprint"));
        assert_eq!(dedup[0].source_hash, source_hash);
        assert_eq!(dedup[0].title_hash, title_hash);
        assert_eq!(dedup[0].target_page_id, Some(42));
        // Rejecting/updating the same fingerprint updates the row instead of adding another.
        let source_hash_2 = ai::hash_text("source identity 2");
        let title_hash_2 = ai::hash_text("Title Two");
        store
            .write_ai_dedup(&lognotes_core::DedupInput {
                feature: "curation",
                state: DedupState::JudgedLeave,
                fingerprint: &ai::hash_text("curation fingerprint"),
                source_hash: &source_hash_2,
                title_hash: &title_hash_2,
                target_page_id: None,
            })
            .expect("upsert");
        let dedup = store.ai_dedup_records().expect("dedup");
        assert_eq!(dedup.len(), 1);
        assert_eq!(dedup[0].state, DedupState::JudgedLeave);
        assert_eq!(dedup[0].target_page_id, None);

        // Pending payloads are purged on feature-off and master-off; dedup and run log survive.
        let weekly_run = store
            .record_ai_run(&NewRunLog {
                feature: "weekly_review",
                period: "2026-W53",
                schedule_period: Some("2026-W53"),
                subject_id: None,
                started_at: Some(now),
                outcome: ai::RunOutcome::Success,
                billed: true,
                sentence: "Weekly ready",
                dropped: 0,
                capped_output: 0,
                truncated_input_blocks: 0,
                truncated_input_days: 0,
                source_hash: None,
                output_hash: None,
            })
            .expect("weekly run");
        store
            .create_ai_pending_run(&NewPendingRun {
                run_id: weekly_run,
                feature: "weekly_review",
                period: "2026-W53",
                subject_id: None,
                payload: "weekly payload",
                created_at: Some(now),
                expires_at: Some("2027-01-05T10:00:00Z"),
            })
            .expect("weekly pending");
        let day_run = store
            .record_ai_run(&NewRunLog {
                feature: "day_close",
                period: "2026-12-30",
                schedule_period: Some("2026-12-30"),
                subject_id: None,
                started_at: Some(now),
                outcome: ai::RunOutcome::Success,
                billed: false,
                sentence: "local close",
                dropped: 0,
                capped_output: 0,
                truncated_input_blocks: 0,
                truncated_input_days: 0,
                source_hash: Some("local-hash"),
                output_hash: None,
            })
            .expect("local run");
        store
            .create_ai_pending_run(&NewPendingRun {
                run_id: day_run,
                feature: "day_close",
                period: "2026-12-30",
                subject_id: None,
                payload: "day payload",
                created_at: Some(now),
                expires_at: Some("2027-01-05T10:00:00Z"),
            })
            .expect("day pending");
        let removed = store
            .purge_ai_pending(Some("day_close"))
            .expect("feature purge");
        assert_eq!(removed, 1);
        let pending = store.ai_pending_runs().expect("pending");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].feature, "weekly_review");
        let runs = store.ai_run_log().expect("runs");
        let day_run_row = runs.iter().find(|row| row.id == day_run).expect("day run");
        assert_eq!(day_run_row.outcome, ai::RunOutcome::Purged);
        let weekly_row = runs
            .iter()
            .find(|row| row.id == weekly_run)
            .expect("weekly run");
        assert_eq!(weekly_row.outcome, ai::RunOutcome::Success);

        // Accepting a pending run records accepted_at, post-edit output hash and complete on its
        // own row; source_hash is untouched and the payload is deleted.
        let output_hash = ai::hash_text("edited output");
        store
            .accept_ai_pending_run(pending[0].id, later, &output_hash, true)
            .expect("accept");
        let runs = store.ai_run_log().expect("runs");
        let weekly_row = runs
            .iter()
            .find(|row| row.id == weekly_run)
            .expect("weekly run");
        assert_eq!(weekly_row.accepted_at.as_deref(), Some(later));
        assert_eq!(
            weekly_row.output_hash.as_deref(),
            Some(output_hash.as_str())
        );
        assert_eq!(weekly_row.complete, Some(true));
        assert!(
            weekly_row.source_hash.is_none(),
            "an unhashed source stays unhashed, never cleared"
        );
        assert_eq!(weekly_row.outcome, ai::RunOutcome::Success);
        assert!(store.ai_pending_runs().expect("pending").is_empty());

        // Master purge keeps dedup and run log.
        assert_eq!(store.ai_dedup_records().expect("dedup").len(), 1);
        store.purge_ai_pending(None).expect("master purge");
        assert_eq!(store.ai_dedup_records().expect("dedup").len(), 1);
        assert!(store.ai_run_log().expect("runs").len() >= 4);
    }

    // Raw dedup row holds only hashes and a page id: no payload/title text and no expiry column.
    {
        let conn = rusqlite::Connection::open(&path).expect("raw connection");
        let columns: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT name FROM pragma_table_info('ai_dedup')")
                .expect("table info");
            stmt.query_map([], |row| row.get(0))
                .expect("columns")
                .collect::<rusqlite::Result<Vec<_>>>()
                .expect("collected")
        };
        assert!(!columns.iter().any(|column| column == "payload"));
        assert!(!columns.iter().any(|column| column == "expires_at"));
        let row: String = conn
            .query_row(
                "SELECT feature || ' ' || fingerprint || ' ' || source_hash || ' ' || title_hash FROM ai_dedup LIMIT 1",
                [],
                |row| row.get(0),
            )
            .expect("a dedup row");
        assert!(!row.contains("private"));
        assert!(!row.contains("Normalised Title"));
        assert!(!row.contains("Title Two"));
        assert!(row.contains(&ai::hash_text("source identity 2")));
        assert!(row.contains(&ai::hash_text("Title Two")));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn record_success_day(store: &mut Store, started_at: &str, source: &str) -> (i64, i64) {
    let run = store
        .record_ai_run(&NewRunLog {
            feature: "day_close",
            period: "2026-12-22",
            schedule_period: Some("2026-12-22"),
            subject_id: None,
            started_at: Some(started_at),
            outcome: ai::RunOutcome::Success,
            billed: true,
            sentence: "Closed",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(source),
            output_hash: Some("initial-output"),
        })
        .expect("run");
    let pending = store
        .create_ai_pending_run(&NewPendingRun {
            run_id: run,
            feature: "day_close",
            period: "2026-12-22",
            subject_id: None,
            payload: "payload",
            created_at: Some(started_at),
            expires_at: Some("2027-01-01T00:00:00Z"),
        })
        .expect("pending");
    (run, pending)
}

#[test]
fn run_log_acceptance_freshness_and_rerun_are_recorded_in_place() {
    let mut store = Store::open_in_memory().expect("a store");
    let (first_run, first_pending) =
        record_success_day(&mut store, "2026-12-22T20:00:00Z", "source-1");
    store
        .accept_ai_pending_run(
            first_pending,
            "2026-12-22T21:00:00Z",
            "edited-output",
            false,
        )
        .expect("partial accept");
    let rows = store.ai_run_log().expect("rows");
    let first = rows.iter().find(|row| row.id == first_run).expect("first");
    assert_eq!(
        first.complete,
        Some(false),
        "partial acceptance is incomplete"
    );
    assert_eq!(
        first.source_hash.as_deref(),
        Some("source-1"),
        "source hash kept"
    );
    assert_eq!(first.output_hash.as_deref(), Some("edited-output"));
    assert_eq!(first.accepted_at.as_deref(), Some("2026-12-22T21:00:00Z"));
    assert_eq!(first.outcome, ai::RunOutcome::Success);
    assert!(!ai::accepted_output_stands_in(
        &rows,
        "day_close",
        "2026-12-22",
        None,
        "source-1"
    ));
    assert_eq!(
        ai::latest_accepted(&rows, "day_close", "2026-12-22", None).map(|row| row.id),
        Some(first_run)
    );

    // A re-run creates a new row and never mutates the accepted first row.
    let (second_run, second_pending) =
        record_success_day(&mut store, "2026-12-22T22:00:00Z", "source-2");
    assert_ne!(first_run, second_run);
    store
        .accept_ai_pending_run(second_pending, "2026-12-22T23:00:00Z", "edited-2", true)
        .expect("complete accept");
    let rows = store.ai_run_log().expect("rows");
    let first_after = rows.iter().find(|row| row.id == first_run).expect("first");
    assert_eq!(
        first_after.accepted_at.as_deref(),
        Some("2026-12-22T21:00:00Z")
    );
    assert_eq!(first_after.complete, Some(false));
    assert_eq!(
        ai::latest_accepted(&rows, "day_close", "2026-12-22", None).map(|row| row.id),
        Some(second_run)
    );
    assert!(ai::accepted_output_stands_in(
        &rows,
        "day_close",
        "2026-12-22",
        None,
        "source-2"
    ));
    assert!(!ai::accepted_output_stands_in(
        &rows,
        "day_close",
        "2026-12-22",
        None,
        "changed-source"
    ));

    // Rejecting a pending run leaves accepted_at/complete null and satisfies the slot.
    let rejected_run = store
        .record_ai_run(&NewRunLog {
            feature: "weekly_review",
            period: "2026-W52",
            schedule_period: Some("2026-W52"),
            subject_id: None,
            started_at: Some("2026-12-22T22:00:00Z"),
            outcome: ai::RunOutcome::Success,
            billed: false,
            sentence: "Ready",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: None,
            output_hash: None,
        })
        .expect("run");
    let rejected_pending = store
        .create_ai_pending_run(&NewPendingRun {
            run_id: rejected_run,
            feature: "weekly_review",
            period: "2026-W52",
            subject_id: None,
            payload: "payload",
            created_at: Some("2026-12-22T22:00:00Z"),
            expires_at: Some("2027-01-01T00:00:00Z"),
        })
        .expect("pending");
    store
        .discard_ai_pending_run(rejected_pending)
        .expect("reject");
    let rows = store.ai_run_log().expect("rows");
    let rejected = rows.iter().find(|row| row.id == rejected_run).expect("row");
    assert_eq!(rejected.outcome, ai::RunOutcome::Success);
    assert_eq!(rejected.accepted_at, None);
    assert_eq!(rejected.complete, None);
    assert!(store.ai_pending_runs().expect("pending").is_empty());
    assert!(ai::slot_consumed(
        &rows,
        "weekly_review",
        "2026-W52",
        None,
        None
    ));

    // Acceptance with drops or capped output can never be complete, even if the caller says so.
    for (period, dropped, capped, started_at) in [
        ("2026-12-23", 1, 0, "2026-12-22T21:30:00Z"),
        ("2026-12-24", 0, 1, "2026-12-22T21:45:00Z"),
    ] {
        let run = store
            .record_ai_run(&NewRunLog {
                feature: "day_close",
                period,
                schedule_period: Some(period),
                subject_id: None,
                started_at: Some(started_at),
                outcome: ai::RunOutcome::Success,
                billed: true,
                sentence: "Partial",
                dropped,
                capped_output: capped,
                truncated_input_blocks: 0,
                truncated_input_days: 0,
                source_hash: Some("partial-source"),
                output_hash: Some("partial-output"),
            })
            .expect("partial run");
        let pending = store
            .create_ai_pending_run(&NewPendingRun {
                run_id: run,
                feature: "day_close",
                period,
                subject_id: None,
                payload: "payload",
                created_at: Some(started_at),
                expires_at: Some("2027-01-01T00:00:00Z"),
            })
            .expect("partial pending");
        store
            .accept_ai_pending_run(pending, started_at, "partial-edited", true)
            .expect("accept partial");
        let rows = store.ai_run_log().expect("rows");
        let row = rows.iter().find(|row| row.id == run).expect("partial row");
        assert_eq!(
            row.complete,
            Some(false),
            "drops={dropped} capped={capped} can never be complete"
        );
    }

    // History derives from the run log, not settings.
    let history = ai::run_history(&rows, "day_close", None);
    assert_eq!(
        history.last_attempt.as_deref(),
        Some("2026-12-22T22:00:00Z")
    );
    assert_eq!(
        history.last_success.as_deref(),
        Some("2026-12-22T22:00:00Z")
    );
    for key in [
        "ai.feature.day_close.last_attempt",
        "ai.feature.day_close.last_success",
    ] {
        assert_eq!(
            store.setting(key).expect("read"),
            None,
            "{key} is never stored"
        );
    }
}

#[test]
fn scheduled_due_uses_injected_clock_run_log_and_chunk_hash() {
    let date = NaiveDate::from_ymd_opt(2026, 12, 29).expect("date");
    let now = date.and_hms_opt(9, 0, 0).expect("time");
    let schedule = ScheduleConfig {
        mode: ScheduleMode::Daily,
        day: DayOfWeek::Monday,
        time: "08:00".to_string(),
    };
    let mut rows = Vec::new();
    let record = |rows: &mut Vec<ai::RunLogRow>,
                  id: i64,
                  started_at: &str,
                  outcome: ai::RunOutcome,
                  billed: bool,
                  schedule_period: Option<&str>,
                  source_hash: Option<&str>| {
        rows.push(ai::RunLogRow {
            id,
            feature: "day_close".to_string(),
            period: "2026-12-29".to_string(),
            schedule_period: schedule_period.map(str::to_string),
            subject_id: None,
            started_at: started_at.to_string(),
            outcome,
            billed,
            complete: None,
            sentence: String::new(),
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: source_hash.map(str::to_string),
            output_hash: None,
            accepted_at: None,
        });
    };

    // Empty local result satisfies the slot for its chunk hash and not for a changed chunk.
    record(
        &mut rows,
        1,
        "2026-12-29T08:00:00Z",
        ai::RunOutcome::Empty,
        false,
        Some("2026-12-29"),
        Some("chunk-a"),
    );
    fn due_for<'a>(
        schedule: &'a ScheduleConfig,
        now: chrono::NaiveDateTime,
        rows: &'a [ai::RunLogRow],
        source: &'a str,
    ) -> DueContext<'a> {
        DueContext {
            feature_id: "day_close",
            cadence: ai::Cadence::Daily,
            schedule,
            local_now: now,
            utc_now: now.and_utc(),
            subject_id: None,
            rows,
            current_source_hash: Some(source),
            live_pending_for_slot: false,
        }
    }
    assert!(!schedule::due(&due_for(&schedule, now, &rows, "chunk-a")).due);
    assert!(schedule::due(&due_for(&schedule, now, &rows, "chunk-b")).due);

    // Refused rows back off exponentially from last_attempt and never count toward the cap.
    let mut refused = Vec::new();
    record(
        &mut refused,
        1,
        "2026-12-29T08:55:00Z",
        ai::RunOutcome::Refused,
        false,
        Some("2026-12-29"),
        None,
    );
    assert!(!schedule::due(&due_for(&schedule, now, &refused, "chunk-a")).due);
    assert_eq!(
        schedule::due(&due_for(&schedule, now, &refused, "chunk-a")).reason,
        OtherReason::NotDue(ai::NotDueReason::Backoff)
    );
    assert_eq!(
        schedule::billed_attempts(&refused, "day_close", "2026-12-29", None),
        0
    );

    // Five billed failures hit the cap; a manual run is not blocked by the helper, the scheduler is.
    let mut billed = Vec::new();
    for index in 0..5 {
        record(
            &mut billed,
            index + 1,
            &format!("2026-12-29T08:0{index}:00Z"),
            ai::RunOutcome::Failure,
            true,
            Some("2026-12-29"),
            Some("chunk-a"),
        );
    }
    let decision = schedule::due(&due_for(&schedule, now, &billed, "chunk-a"));
    assert!(!decision.due);
    assert_eq!(decision.reason, OtherReason::NotDue(ai::NotDueReason::Cap));
    assert_eq!(decision.billed_attempts, 5);

    // Success with deferred scope consumes the slot; expired/purged rows do not.
    let mut expired = vec![ai::RunLogRow {
        outcome: ai::RunOutcome::Expired,
        ..billed[0].clone()
    }];
    expired[0].id = 99;
    expired[0].billed = true;
    expired[0].accepted_at = None;
    assert!(schedule::due(&due_for(&schedule, now, &expired, "chunk-a")).due);
    let history = ai::run_history(&expired, "day_close", None);
    assert_eq!(
        history.last_success.as_deref(),
        Some(expired[0].started_at.as_str()),
        "expired rows are former successes for history"
    );
}

#[test]
fn composite_undo_covers_page_create_insert_delete_content_and_schedule() {
    let mut store = Store::open_in_memory().expect("a store");
    let page = store.ensure_page("Existing").expect("existing page");
    let kept = store
        .insert_block(page, None, "  prior content\r\nbyte-identical  ")
        .expect("kept block");
    store.set_marker(kept, Some(Marker::Todo)).expect("marker");
    store
        .set_scheduled(kept, Some("2026-12-30"))
        .expect("schedule");
    let deleted = store
        .insert_block(page, None, "delete me")
        .expect("deleted block");

    let outcome = store
        .apply_composite(&[
            CompositeOp::CreatePage {
                name: "AI Out".to_string(),
            },
            CompositeOp::Insert {
                page: PageRef::Named("AI Out".to_string()),
                parent_id: None,
                after: None,
                content: "new root".to_string(),
                marker: Some(Marker::Todo),
                scheduled_date: Some("2026-12-31".to_string()),
            },
            CompositeOp::Insert {
                page: PageRef::Named("AI Out".to_string()),
                parent_id: None,
                after: None,
                content: "second root".to_string(),
                marker: None,
                scheduled_date: None,
            },
            CompositeOp::DeleteBlock { block_id: deleted },
            CompositeOp::SetContent {
                block_id: kept,
                content: "updated by AI".to_string(),
            },
            CompositeOp::SetMarker {
                block_id: kept,
                marker: Some(Marker::Done),
            },
            CompositeOp::SetScheduled {
                block_id: kept,
                date: Some("2027-01-02".to_string()),
            },
        ])
        .expect("composite");
    assert_eq!(outcome.inserted.len(), 2);
    let out_page = store
        .page_by_name("AI Out")
        .expect("lookup")
        .expect("new page");
    assert_eq!(
        store
            .page_blocks(out_page.id)
            .expect("blocks")
            .iter()
            .map(|block| block.content.clone())
            .collect::<Vec<_>>(),
        vec!["new root", "second root"]
    );
    let kept_now = store
        .page_blocks(page)
        .expect("blocks")
        .into_iter()
        .find(|block| block.id == kept)
        .expect("kept");
    assert_eq!(kept_now.content, "updated by AI");
    assert_eq!(kept_now.marker, Some(Marker::Done));
    assert_eq!(kept_now.scheduled_date.as_deref(), Some("2027-01-02"));
    assert!(
        store
            .page_blocks(page)
            .expect("blocks")
            .iter()
            .all(|block| block.id != deleted)
    );

    // One undo restores page absence, inserts gone, delete restored, prior content byte-identical,
    // and the prior marker/schedule.
    assert!(store.undo().expect("undo"));
    assert!(store.page_by_name("AI Out").expect("lookup").is_none());
    let rows = store.page_blocks(page).expect("blocks after undo");
    assert_eq!(rows.len(), 2);
    let kept_before = rows.iter().find(|block| block.id == kept).expect("kept");
    assert_eq!(kept_before.content, "  prior content\r\nbyte-identical  ");
    assert_eq!(kept_before.marker, Some(Marker::Todo));
    assert_eq!(kept_before.scheduled_date.as_deref(), Some("2026-12-30"));
    assert!(
        rows.iter()
            .any(|block| block.id == deleted && block.content == "delete me")
    );

    // Redo reapplies the whole group.
    assert!(store.redo().expect("redo"));
    assert!(store.page_by_name("AI Out").expect("lookup").is_some());
    let kept_after = store
        .page_blocks(page)
        .expect("blocks after redo")
        .into_iter()
        .find(|block| block.id == kept)
        .expect("kept");
    assert_eq!(kept_after.content, "updated by AI");
    assert_eq!(kept_after.marker, Some(Marker::Done));
    assert_eq!(kept_after.scheduled_date.as_deref(), Some("2027-01-02"));
    assert!(
        store
            .page_blocks(page)
            .expect("blocks")
            .iter()
            .all(|block| block.id != deleted)
    );
}

#[test]
fn undoing_an_accepted_proposal_does_not_restore_inbox_dedup_or_accepted_at() {
    let mut store = Store::open_in_memory().expect("a store");
    let page = store.ensure_page("Curation").expect("page");
    let block = store
        .insert_block(page, None, "before link")
        .expect("block");
    let run = store
        .record_ai_run(&NewRunLog {
            feature: "curation",
            period: "2026-W53",
            schedule_period: Some("2026-W53"),
            subject_id: None,
            started_at: Some("2026-12-29T10:00:00Z"),
            outcome: ai::RunOutcome::Success,
            billed: false,
            sentence: "Proposed a link",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some("source"),
            output_hash: Some("out"),
        })
        .expect("run");
    let pending = store
        .create_ai_pending_run(&NewPendingRun {
            run_id: run,
            feature: "curation",
            period: "2026-W53",
            subject_id: None,
            payload: "payload",
            created_at: Some("2026-12-29T10:00:00Z"),
            expires_at: Some("2027-01-05T10:00:00Z"),
        })
        .expect("pending");
    let proposal = store
        .create_ai_proposal(&NewProposal {
            feature: "curation",
            payload: "proposal payload",
            fingerprint: "fingerprint",
            created_at: Some("2026-12-29T10:00:00Z"),
            expires_at: Some("2027-01-28T10:00:00Z"),
        })
        .expect("proposal");
    store
        .decide_ai_proposal(
            proposal,
            DedupState::Accepted,
            "source-hash",
            "title-hash",
            Some(page),
        )
        .expect("decide");
    store
        .apply_composite(&[CompositeOp::SetContent {
            block_id: block,
            content: "before link [[Page]]".to_string(),
        }])
        .expect("accept link");
    store
        .accept_ai_pending_run(pending, "2026-12-29T11:00:00Z", "edited-hash", true)
        .expect("accept run");

    assert!(store.undo().expect("undo note change"));
    let restored = store
        .page_blocks(page)
        .expect("blocks")
        .into_iter()
        .find(|row| row.id == block)
        .expect("block");
    assert_eq!(restored.content, "before link");
    assert!(
        store.ai_proposals().expect("proposals").is_empty(),
        "the decided proposal is not resurrected"
    );
    assert_eq!(
        store.ai_dedup_records().expect("dedup").len(),
        1,
        "the dedup record survives undo"
    );
    let rows = store.ai_run_log().expect("runs");
    let accepted = rows.iter().find(|row| row.id == run).expect("run");
    assert_eq!(
        accepted.accepted_at.as_deref(),
        Some("2026-12-29T11:00:00Z")
    );
    assert_eq!(accepted.complete, Some(true));
    assert!(store.ai_pending_runs().expect("pending").is_empty());
}

#[test]
fn turning_master_or_feature_off_purges_payloads_and_keeps_dedup() {
    let mut store = Store::open_in_memory().expect("a store");
    for feature in ["day_close", "weekly_review"] {
        let run = store
            .record_ai_run(&NewRunLog {
                feature,
                period: "2026-12-29",
                schedule_period: Some("2026-12-29"),
                subject_id: None,
                started_at: Some("2026-12-29T10:00:00Z"),
                outcome: ai::RunOutcome::Success,
                billed: true,
                sentence: "Ready",
                dropped: 0,
                capped_output: 0,
                truncated_input_blocks: 0,
                truncated_input_days: 0,
                source_hash: None,
                output_hash: None,
            })
            .expect("run");
        store
            .create_ai_pending_run(&NewPendingRun {
                run_id: run,
                feature,
                period: "2026-12-29",
                subject_id: None,
                payload: "payload",
                created_at: Some("2026-12-29T10:00:00Z"),
                expires_at: Some("2027-01-05T10:00:00Z"),
            })
            .expect("pending");
    }
    store
        .write_ai_dedup(&ai::DedupInput {
            feature: "curation",
            state: DedupState::Rejected,
            fingerprint: "fp",
            source_hash: "source",
            title_hash: "title",
            target_page_id: None,
        })
        .expect("dedup");

    settings::set_setting(
        &mut store,
        &settings::feature_key("day_close", "enabled"),
        "false",
    )
    .expect("feature off");
    let pending = store.ai_pending_runs().expect("pending");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].feature, "weekly_review");
    let runs = store.ai_run_log().expect("runs");
    assert_eq!(
        runs.iter()
            .find(|row| row.feature == "day_close")
            .expect("day")
            .outcome,
        ai::RunOutcome::Purged
    );
    assert_eq!(store.ai_dedup_records().expect("dedup").len(), 1);

    settings::set_setting(&mut store, settings::ENABLED_KEY, "false").expect("master off");
    assert!(store.ai_pending_runs().expect("pending").is_empty());
    let runs = store.ai_run_log().expect("runs");
    assert_eq!(
        runs.iter()
            .find(|row| row.feature == "weekly_review")
            .expect("week")
            .outcome,
        ai::RunOutcome::Purged
    );
    assert_eq!(store.ai_dedup_records().expect("dedup").len(), 1);
    assert_eq!(runs.len(), 2);
}

#[test]
fn predicate_edges_are_exact() {
    assert!(project::is_generated_root("[ai] x"));
    assert!(project::is_generated_root("[agent]x"));
    assert!(!project::is_generated_root("[ai]x"));
    assert!(!project::is_generated_root("[AI] x"));
    assert!(project::is_generated_section(DECISIONS_HEADING));
    assert!(project::is_generated_section(LEARNINGS_HEADING));
    assert!(project::is_generated_section(DIGEST_HEADING));
    assert!(!project::is_generated_section(
        "## Decisions (auto-generated) x"
    ));
    assert!(!project::is_agent_root("[ai] x"));
    // Silence unused chrono import warnings in this test file when built on all targets.
    let _ = NaiveDate::from_ymd_opt(2026, 1, 1).map(|d| d.weekday());
}
