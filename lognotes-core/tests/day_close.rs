//! Day close: scope, budget, validation, replacement, hashes and the local standup draft.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use lognotes_core::Store;
use lognotes_core::ai::day_close::{
    self, DayCloseScope, DayCloseSettings, Section, close_roots, replacement_warning,
    standup_from_proposal, standup_from_root, validate_reply, write_close,
};
use lognotes_core::ai::settings::feature_key;
use lognotes_core::ai::{
    self, Config, DayOfWeek, DueContext, JsonMode, NewRunLog, NotDueReason, OtherReason,
    RunOutcome, ScheduleConfig, ScheduleMode, Session,
};

fn add(store: &mut Store, page: i64, parent: Option<i64>, text: &str) -> i64 {
    store.insert_block(page, parent, text).expect("insert")
}

#[test]
fn agenda_sources_excludes_generated_roots_and_sections_and_keeps_human_rows() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    let human = add(&mut store, day, None, "human task");
    store
        .set_scheduled(human, Some("2026-12-29"))
        .expect("schedule");
    let ai_root = add(&mut store, day, None, "[ai] tasks");
    let ai_task = add(&mut store, day, None, "under ai root");
    store.indent(ai_task).expect("indent");
    store
        .set_scheduled(ai_task, Some("2026-12-29"))
        .expect("schedule");
    let agent_root = add(&mut store, day, None, "[agent] tasks");
    let agent_task = add(&mut store, day, None, "under agent root");
    store.indent(agent_task).expect("indent");
    store
        .set_scheduled(agent_task, Some("2026-12-29"))
        .expect("schedule");
    let decisions = add(&mut store, day, None, "## Decisions (auto-generated)");
    let section_task = add(&mut store, day, None, "under ai heading");
    store.indent(section_task).expect("indent");
    store
        .set_scheduled(section_task, Some("2026-12-29"))
        .expect("schedule");
    let _ = (ai_root, agent_root, decisions);

    let rows = store
        .agenda_sources("2026-12-29", 0)
        .expect("agenda sources");
    assert_eq!(rows.len(), 1, "only the human task is a source: {rows:?}");
    assert_eq!(rows[0].block.id, human);

    // The agenda view itself is unchanged and still sees every open task.
    assert_eq!(store.agenda("2026-12-29", 0).expect("agenda").len(), 4);
}

#[test]
fn scope_includes_folded_children_excludes_ai_and_dedupes_agenda_with_citations() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    let parent = add(&mut store, day, None, "parent");
    let folded_child = add(&mut store, day, None, "folded child");
    store.indent(folded_child).expect("indent");
    let human = add(&mut store, day, None, "human task");
    store
        .set_scheduled(human, Some("2026-12-29"))
        .expect("schedule");
    let previous_close = add(&mut store, day, None, "[ai] Day close");
    let old_child = add(&mut store, day, None, "old ai text");
    store.indent(old_child).expect("indent old child");
    store.set_collapsed(parent, true).expect("fold");
    store
        .set_collapsed(previous_close, true)
        .expect("fold close");

    // An overdue task on a journal day and a task on a named page.
    let earlier_day = store.ensure_journal_page("2026-12-20").expect("older day");
    let overdue = add(&mut store, earlier_day, None, "overdue task");
    store
        .set_scheduled(overdue, Some("2026-12-20"))
        .expect("schedule");
    let infra = store.ensure_page("Infra").expect("named page");
    let page_task = add(&mut store, infra, None, "staging certificate");
    store
        .set_scheduled(page_task, Some("2026-12-28"))
        .expect("schedule");

    let scope = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    let texts: Vec<&str> = scope.sources.iter().map(|s| s.content.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "parent",
            "folded child",
            "human task",
            "overdue task",
            "staging certificate"
        ]
    );
    assert!(
        scope
            .sources
            .iter()
            .all(|source| source.content != "old ai text"),
        "the previous [ai] Day close is never a source"
    );
    assert_eq!(scope.block_count(), 3);
    assert_eq!(scope.agenda_count(), 2);
    assert_eq!(scope.agenda_count(), 2);
    assert_eq!(scope.oldest_agenda_due().as_deref(), Some("2026-12-20"));
    assert_eq!(
        scope.agenda_count() + scope.block_count(),
        scope.sources.len()
    );
    // The scheduled task that is one of D's own blocks is sent once, under D's id.
    assert_eq!(
        scope
            .sources
            .iter()
            .filter(|source| source.block_id == human)
            .count(),
        1
    );

    let citations = scope.citation_sources();
    let human_id = scope
        .sources
        .iter()
        .position(|source| source.block_id == human)
        .map(|index| format!("b{}", index + 1))
        .expect("human source");
    let overdue_id = scope
        .sources
        .iter()
        .position(|source| source.block_id == overdue)
        .map(|index| format!("b{}", index + 1))
        .expect("overdue source");
    let page_id = scope
        .sources
        .iter()
        .position(|source| source.block_id == page_task)
        .map(|index| format!("b{}", index + 1))
        .expect("page source");
    assert_eq!(
        citations.get(&human_id).cloned().flatten().as_deref(),
        Some("2026-12-29")
    );
    assert_eq!(
        citations.get(&overdue_id).cloned().flatten().as_deref(),
        Some("2026-12-20")
    );
    assert_eq!(
        citations.get(&page_id).cloned().flatten().as_deref(),
        Some("Infra")
    );
    // No citation renders the scheduled date of the named-page row.
    assert!(
        !citations
            .values()
            .filter_map(|v| v.as_deref())
            .any(|v| v == "2026-12-28")
    );

    let confirm = scope.confirm_line("opencode.ai", "deepseek-v4.1-flash");
    assert_eq!(
        confirm,
        "Sending 3 blocks from 2026-12-29 plus 2 agenda rows (oldest due 2026-12-20) to opencode.ai · deepseek-v4.1-flash."
    );

    // Editing then restoring one agenda row changes the source hash; restoring it matches again.
    let before_hash = scope.source_hash.clone();
    store
        .update_content(page_task, "staging certificate renewed")
        .expect("edit");
    let changed = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    assert_ne!(changed.source_hash, before_hash);
    store
        .update_content(page_task, "staging certificate")
        .expect("restore");
    assert_eq!(
        DayCloseScope::assemble(&store, "2026-12-29")
            .expect("scope")
            .source_hash,
        before_hash
    );

    // The scope is anchored to D, not to a different actual day.
    let scope_other = DayCloseScope::assemble(&store, "2026-12-28").expect("scope 28");
    assert_ne!(scope_other.source_hash, before_hash);
    assert!(
        scope_other
            .sources
            .iter()
            .any(|s| s.content == "staging certificate")
    );
}

#[test]
fn validation_drops_uncited_and_unknown_and_caps_with_units() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    add(&mut store, day, None, "first block");
    add(&mut store, day, None, "second block");
    let infra = store.ensure_page("Infra").expect("page");
    let waiting = add(&mut store, infra, None, "waiting on cert");
    store
        .set_scheduled(waiting, Some("2026-12-28"))
        .expect("schedule");
    let scope = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    let settings = DayCloseSettings {
        max_items: 2,
        ..DayCloseSettings::default()
    };
    let reply = r#"{
      "moved": [
        {"text": "one", "citations": ["b1"]},
        {"text": "uncited", "citations": []},
        {"text": "invented", "citations": ["b9"]},
        {"text": "two", "citations": ["b1"]},
        {"text": "three", "citations": ["b2"]}
      ],
      "blocked": [
        {"text": "waiting", "citations": ["b3"]}
      ],
      "tomorrow": [],
      "decisions": []
    }"#;
    let proposal = validate_reply(reply, &scope, &settings).expect("valid shape");
    assert_eq!(proposal.dropped, 2, "uncited and unsent ids");
    assert_eq!(proposal.capped_output, 1, "over the per-section cap");
    assert_eq!(proposal.truncated_input.blocks, 0);
    assert_eq!(proposal.truncated_input.days, 0);
    assert_eq!(proposal.lines.len(), 3);
    assert_eq!(proposal.lines[0].text, "one");
    assert_eq!(proposal.lines[0].destinations, vec!["2026-12-29"]);
    assert!(
        proposal
            .lines
            .iter()
            .any(|line| line.section == Section::Blocked && line.destinations == vec!["Infra"])
    );
    assert!(
        !proposal.complete_when_accepting(3),
        "drops/caps are partial"
    );

    // Disabling a section leaves it out and marks the close partial even when all lines pass.
    let moved_only = DayCloseSettings {
        blocked: false,
        ..DayCloseSettings::default()
    };
    let disabled = validate_reply(
        r#"{"moved":[{"text":"one","citations":["b1"]}],"blocked":[{"text":"x","citations":["b9"]}]}"#,
        &scope,
        &moved_only,
    )
    .expect("valid");
    assert_eq!(disabled.lines.len(), 1);
    assert_eq!(disabled.dropped, 0, "disabled sections are not validated");
    assert!(!disabled.all_sections_enabled);
    assert!(!disabled.complete_when_accepting(1));

    let all = DayCloseSettings {
        max_items: 5,
        ..DayCloseSettings::default()
    };
    let complete = validate_reply(
        r#"{"moved":[{"text":"one","citations":["b1"]}],"blocked":[],"decisions":[],"tomorrow":[]}"#,
        &scope,
        &all,
    )
    .expect("valid");
    assert!(complete.complete_when_accepting(1));
    assert!(!complete.complete_when_accepting(0));

    // A malformed section type is a parse error rather than a drop.
    assert!(validate_reply(r#"{"moved":"no"}"#, &scope, &all).is_err());
    assert!(validate_reply("not json", &scope, &all).is_err());
    assert!(
        validate_reply("```json\n{\"moved\":[]}\n```", &scope, &all)
            .expect("fenced json")
            .lines
            .is_empty()
    );

    let empty = validate_reply(
        r#"{"moved":[],"blocked":[],"decisions":[],"tomorrow":[]}"#,
        &scope,
        &all,
    )
    .expect("valid empty");
    assert!(empty.lines.is_empty());
}

fn record_run(store: &mut Store, outcome: RunOutcome) -> i64 {
    store
        .record_ai_run(&NewRunLog {
            feature: "day_close",
            period: "2026-12-29",
            schedule_period: Some("2026-12-29"),
            subject_id: None,
            started_at: Some("2026-12-29T19:00:00Z"),
            outcome,
            billed: outcome == RunOutcome::Success,
            sentence: "Drafted",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some("scope"),
            output_hash: None,
        })
        .expect("run row")
}

#[test]
fn writing_replacing_undo_and_output_hash_detects_hand_edits() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    let human = add(&mut store, day, None, "  keep spaces\r\nbyte-identical  ");
    let scope = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    let settings = DayCloseSettings::default();
    let reply = r#"{
      "moved": [{"text": "Fixed the leak", "citations": ["b1"]}],
      "blocked": [{"text": "Waiting on infra", "citations": ["b1"]}],
      "decisions": [],
      "tomorrow": [{"text": "Review the archive PR", "citations": ["b1"]}]
    }"#;
    let proposal = validate_reply(reply, &scope, &settings).expect("proposal");
    let selected: Vec<&day_close::DayCloseLine> = proposal.lines.iter().collect();
    let written = write_close(&mut store, "2026-12-29", None, &selected).expect("write");
    assert!(
        close_roots(&store, "2026-12-29")
            .expect("roots")
            .contains(&written.root_id)
    );

    // The root's structure: root -> section headings -> plain lines, no markers anywhere.
    let blocks = store
        .page_blocks_all(
            store
                .journal_page("2026-12-29")
                .expect("page")
                .expect("exists")
                .id,
        )
        .expect("blocks");
    let root = blocks
        .iter()
        .find(|b| b.id == written.root_id)
        .expect("root");
    assert_eq!(root.content, "[ai] Day close");
    let sections: Vec<&str> = blocks
        .iter()
        .filter(|b| b.parent_id == Some(written.root_id))
        .map(|b| b.content.as_str())
        .collect();
    assert_eq!(sections, vec!["Moved", "Blocked", "Tomorrow"]);
    for block in &blocks {
        if block.id != human && block.id != written.root_id {
            assert_eq!(block.marker, None, "tomorrow and close lines are not tasks");
            assert_eq!(block.scheduled_date, None);
        }
    }
    assert!(
        blocks
            .iter()
            .any(|b| b.content == "Review the archive PR [[2026-12-29]]")
    );
    // Tomorrow lines are not in the agenda.
    let agenda = store.agenda("2026-12-30", 0).expect("agenda");
    assert!(
        agenda
            .iter()
            .all(|row| !row.block.content.contains("archive PR")),
        "tomorrow must not enter the agenda"
    );
    // Human block byte-identical.
    assert_eq!(
        blocks
            .iter()
            .find(|b| b.id == human)
            .expect("human")
            .content,
        "  keep spaces\r\nbyte-identical  "
    );

    // Accept the run with the written output hash, then edit the close by hand.
    let run = record_run(&mut store, RunOutcome::Success);
    store
        .accept_ai_run(run, "2026-12-29T20:00:00Z", &written.output_hash, true)
        .expect("accept");
    let rows = store.ai_run_log().expect("rows");
    let row = rows.iter().find(|row| row.id == run).expect("row");
    assert_eq!(row.accepted_at.as_deref(), Some("2026-12-29T20:00:00Z"));
    assert_eq!(row.complete, Some(true));
    assert_eq!(row.source_hash.as_deref(), Some("scope"));
    assert_eq!(
        replacement_warning(&store, "2026-12-29", written.root_id).expect("warning"),
        None
    );
    let line = blocks
        .iter()
        .find(|b| b.content.contains("Fixed the leak"))
        .expect("line")
        .id;
    store
        .update_content(line, "Fixed the leak by hand")
        .expect("edit");
    assert_eq!(
        replacement_warning(&store, "2026-12-29", written.root_id).expect("warning"),
        Some(day_close::ReplaceWarning::HandEdited)
    );

    // Replacing deletes the old root and inserts the new one in one undo group; undo restores
    // the old (hand-edited) root byte-identical.
    let replacement = validate_reply(
        r#"{"moved":[{"text":"New moved line","citations":["b1"]}],"blocked":[],"decisions":[],"tomorrow":[]}"#,
        &scope,
        &settings,
    )
    .expect("proposal");
    let replaced = write_close(
        &mut store,
        "2026-12-29",
        Some(written.root_id),
        &replacement.lines.iter().collect::<Vec<_>>(),
    )
    .expect("replace");
    let roots = close_roots(&store, "2026-12-29").expect("roots");
    assert_eq!(roots, vec![replaced.root_id]);
    assert!(store.undo().expect("undo"));
    let roots_after_undo = close_roots(&store, "2026-12-29").expect("roots");
    assert_eq!(roots_after_undo, vec![written.root_id]);
    let blocks_after_undo = store
        .page_blocks_all(
            store
                .journal_page("2026-12-29")
                .expect("page")
                .expect("exists")
                .id,
        )
        .expect("blocks");
    assert!(
        blocks_after_undo
            .iter()
            .any(|b| b.content.contains("Fixed the leak by hand"))
    );
    assert_eq!(
        blocks_after_undo
            .iter()
            .find(|b| b.id == human)
            .expect("human")
            .content,
        "  keep spaces\r\nbyte-identical  "
    );
    assert!(store.redo().expect("redo"));
    assert_eq!(
        close_roots(&store, "2026-12-29").expect("roots"),
        vec![replaced.root_id]
    );

    // A close that predates the run log warns that the hash is unknown.
    let mut store2 = Store::open_in_memory().expect("store2");
    let day2 = store2.ensure_journal_page("2026-12-30").expect("day");
    let old = add(&mut store2, day2, None, "[ai] Day close");
    assert_eq!(
        replacement_warning(&store2, "2026-12-30", old).expect("warning"),
        Some(day_close::ReplaceWarning::UnknownHash)
    );
    assert!(
        day_close::ReplaceWarning::UnknownHash
            .sentence("2026-12-30")
            .contains("predates the run history")
    );
}

#[test]
fn budget_counts_blocks_and_agenda_and_over_budget_sentence_names_both() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    let big = "x".repeat(5 * 1024);
    add(&mut store, day, None, &big);
    let scope = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    assert!(scope.over_budget(4));
    let sentence = scope.budget_sentence(4);
    assert!(sentence.contains("2026-12-29"), "{sentence}");
    assert!(sentence.contains("over the 4 KiB budget"), "{sentence}");
    assert!(sentence.contains("of blocks"), "{sentence}");
    assert!(!sentence.contains("with agenda rows"), "{sentence}");
    assert!(sentence.contains("Raise “Input budget” under Day close in Settings › AI"));

    // Add an overdue agenda row so both halves appear.
    let other = store.ensure_journal_page("2026-12-20").expect("old day");
    let task = add(&mut store, other, None, &"y".repeat(2048));
    store
        .set_scheduled(task, Some("2026-12-20"))
        .expect("schedule");
    let scope = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    let sentence = scope.budget_sentence(4);
    assert!(sentence.contains("with agenda rows"), "{sentence}");
    assert!(sentence.contains("KiB of blocks"), "{sentence}");
    assert!(sentence.contains("KiB of agenda"), "{sentence}");
    assert_eq!(scope.block_count(), 1);
    assert_eq!(scope.agenda_count(), 1);
    assert!(scope.over_budget(4));
    assert!(!scope.over_budget(128));
    let total_kib = scope.total_bytes.div_ceil(1024);
    assert!(
        sentence.contains(&format!("2026-12-29 is {total_kib} KiB with agenda rows")),
        "the total rounds from total_bytes, not the sum of rounded parts: {sentence}"
    );

    // A refused row is unbilled, keeps the scope hash, and leaves the billed cap untouched.
    let mut refused_store = Store::open_in_memory().expect("refused store");
    refused_store
        .log_ai_refusal(
            day_close::FEATURE_ID,
            "2026-12-29",
            Some("2026-12-29"),
            None,
            Some("2026-12-29T19:00:00Z"),
            &sentence,
            Some(&scope.source_hash),
        )
        .expect("refusal row");
    let rows = refused_store.ai_run_log().expect("run log");
    let row = rows.first().expect("refused row");
    assert_eq!(row.outcome, RunOutcome::Refused);
    assert!(!row.billed);
    assert_eq!(row.period, "2026-12-29");
    assert_eq!(row.schedule_period.as_deref(), Some("2026-12-29"));
    assert_eq!(row.source_hash.as_deref(), Some(scope.source_hash.as_str()));
    assert_eq!(row.accepted_at, None);
    assert_eq!(
        ai::billed_attempts(&rows, day_close::FEATURE_ID, "2026-12-29", None),
        0
    );
}

#[test]
fn standup_from_sheet_and_written_root_dedupes_and_excludes_generated() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    let review = add(&mut store, day, None, "Review the archive PR");
    let ship = add(&mut store, day, None, "Ship the AI foundation");
    store
        .set_scheduled(review, Some("2026-12-30"))
        .expect("schedule");
    store
        .set_scheduled(ship, Some("2026-12-30"))
        .expect("schedule");
    let overdue_day = store.ensure_journal_page("2026-12-27").expect("old");
    let overdue = add(
        &mut store,
        overdue_day,
        None,
        "Call the printer before noon",
    );
    store
        .set_scheduled(overdue, Some("2026-12-27"))
        .expect("schedule");
    let ai_root = add(&mut store, day, None, "[ai] Open threads");
    let generated = add(&mut store, day, None, "Generated task");
    store.indent(generated).expect("indent");
    store
        .set_scheduled(generated, Some("2026-12-30"))
        .expect("schedule");
    let _ = ai_root;

    let scope = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    let review_id = scope
        .sources
        .iter()
        .position(|s| s.block_id == review)
        .map(|i| format!("b{}", i + 1))
        .expect("review source");
    let reply = format!(
        r#"{{
          "moved": [{{"text":"Fixed the resize leak in the Qt bridge","citations":["{review_id}"]}}],
          "blocked": [{{"text":"Waiting on infra for the staging certificate","citations":["{review_id}"]}}],
          "decisions": [],
          "tomorrow": [{{"text":"Review the archive PR","citations":["{review_id}"]}}]
        }}"#
    );
    let settings = DayCloseSettings::default();
    let proposal = validate_reply(&reply, &scope, &settings).expect("proposal");
    let accepted: BTreeSet<usize> = (0..proposal.lines.len()).collect();
    let standup =
        standup_from_proposal(&store, "2026-12-29", &proposal, &accepted).expect("standup");
    assert_eq!(standup.morning, "2026-12-30");
    assert_eq!(
        standup.sentence,
        "Copied standup for the morning of 2026-12-30 (day closed: 2026-12-29)."
    );
    assert_eq!(
        standup.text,
        "Yesterday: Fixed the resize leak in the Qt bridge\nToday: Review the archive PR; Call the printer before noon (overdue 2026-12-27); Ship the AI foundation\nBlockers: Waiting on infra for the staging certificate"
    );
    assert!(!standup.text.contains("Generated task"));
    assert!(!standup.text.contains("TODO"));
    assert!(!standup.text.contains("[["));

    // Unchecked lines are excluded from both the sheet text and the exact dedupe: without the
    // tomorrow line, the agenda row is listed.
    let subset: BTreeSet<usize> = proposal
        .lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.section == Section::Moved)
        .map(|(index, _)| index)
        .collect();
    let subset_standup =
        standup_from_proposal(&store, "2026-12-29", &proposal, &subset).expect("standup");
    assert_eq!(
        subset_standup.text,
        "Yesterday: Fixed the resize leak in the Qt bridge\nToday: Call the printer before noon (overdue 2026-12-27); Review the archive PR; Ship the AI foundation\nBlockers: none"
    );

    // Written close: copy from that root's day, dedupe by normalised text and strip links/markers.
    let written = write_close(
        &mut store,
        "2026-12-29",
        None,
        &proposal.lines.iter().collect::<Vec<_>>(),
    )
    .expect("write");
    let line = store
        .page_blocks_all(
            store
                .journal_page("2026-12-29")
                .expect("page")
                .expect("exists")
                .id,
        )
        .expect("blocks")
        .into_iter()
        .find(|b| b.content.contains("Review the archive PR"))
        .expect("line");
    store
        .update_content(line.id, "TODO - Review the archive PR [[2026-12-29]]")
        .expect("edit");
    let root_standup = standup_from_root(&store, written.root_id)
        .expect("root standup")
        .expect("a standup");
    assert_eq!(
        root_standup.text,
        "Yesterday: Fixed the resize leak in the Qt bridge\nToday: Review the archive PR; Call the printer before noon (overdue 2026-12-27); Ship the AI foundation\nBlockers: Waiting on infra for the staging certificate"
    );
}

fn config(port: u16) -> Config {
    Config {
        base_url: format!("http://127.0.0.1:{port}"),
        endpoint: "/chat/completions".to_string(),
        model: "local-model".to_string(),
        headers: vec![],
        session: Some(Session {
            header: "x-session".to_string(),
            id: "s".to_string(),
        }),
        timeout: Duration::from_secs(10),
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

#[test]
fn fake_provider_receives_the_scope_and_reply_writes_the_close() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    add(&mut store, day, None, "human root");
    let child = add(&mut store, day, None, "folded descendant");
    store.indent(child).expect("indent");
    add(&mut store, day, None, "[ai] Day close");
    let scope = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let scope_text = scope.scope_text();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(5));
        let raw = read_request(&mut stream);
        let body: serde_json::Value =
            serde_json::from_str(raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(""))
                .expect("json body");
        let user = body["messages"][1]["content"].as_str().unwrap_or("");
        assert!(user.contains("human root"));
        assert!(user.contains("folded descendant"));
        assert!(
            !user.contains("Day close"),
            "the previous close is not sent: {user}"
        );
        let reply = serde_json::json!({
            "choices": [{"message": {"content": "{\"moved\":[{\"text\":\"Did it\",\"citations\":[\"b1\"]}],\"blocked\":[{\"text\":\"Waited\",\"citations\":[\"b1\"]}],\"decisions\":[],\"tomorrow\":[{\"text\":\"Review\",\"citations\":[\"b1\"]}]}"}}]
        })
        .to_string();
        write!(
            &mut stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
        .expect("write");
        stream.flush().expect("flush");
        user.to_string()
    });
    let request = ai::feature_request(
        "day_close",
        &config(port),
        ai::Language::Auto,
        "2026-12-29",
        &scope_text,
    )
    .expect("request");
    let reply = ai::complete(&config(port), &request).expect("reply");
    let user = server.join().expect("server");
    assert!(user.contains("[b1] 2026-12-29"));
    let proposal = validate_reply(&reply, &scope, &DayCloseSettings::default()).expect("proposal");
    assert_eq!(proposal.lines.len(), 3);
    let written = write_close(
        &mut store,
        "2026-12-29",
        None,
        &proposal.lines.iter().collect::<Vec<_>>(),
    )
    .expect("write");
    assert!(
        close_roots(&store, "2026-12-29")
            .expect("roots")
            .contains(&written.root_id)
    );
    let standup = standup_from_root(&store, written.root_id)
        .expect("local standup")
        .expect("written close has a standup");
    assert_eq!(
        standup.text, "Yesterday: Did it\nToday: Review\nBlockers: Waited",
        "the standup is built locally from the written close"
    );
}

#[test]
fn feature_settings_declare_the_day_close_keys() {
    let mut store = Store::open_in_memory().expect("store");
    let feature = ai::feature_by_id("day_close").expect("day_close");
    assert_eq!(
        feature.blurb,
        "Closes a day into what moved, what is blocked, decisions and what tomorrow starts with."
    );
    assert_eq!(
        feature.leaves_the_machine,
        "the day's blocks, plus its open scheduled tasks (due or overdue on that day)."
    );
    assert_eq!(
        feature.default_model_hint,
        "A quick model is enough for one day."
    );
    let keys: Vec<&str> = feature
        .settings
        .iter()
        .map(|spec| spec.key.as_str())
        .collect();
    assert_eq!(
        keys,
        vec![
            "budget_kib",
            "moved",
            "blocked",
            "decisions",
            "tomorrow",
            "max_items",
            "standup",
            "schedule",
        ]
    );
    let settings = DayCloseSettings::from_store(&store).expect("settings");
    assert_eq!(settings.budget_kib, 24);
    assert_eq!(settings.max_items, 5);
    assert!(settings.moved && settings.blocked && settings.decisions && settings.tomorrow);
    assert!(settings.standup);
    let schedule = ai::settings::read_schedule(&store, "day_close").expect("schedule");
    assert_eq!(schedule.mode, ai::ScheduleMode::Manual);
    assert_eq!(schedule.time, "18:30");
    assert!(
        ai::settings::set_setting(&mut store, &feature_key("day_close", "budget_kib"), "16")
            .is_ok()
    );
    assert_eq!(
        DayCloseSettings::from_store(&store)
            .expect("settings")
            .budget_kib,
        16
    );
    assert!(
        ai::settings::set_setting(&mut store, &feature_key("day_close", "budget_kib"), "3")
            .is_err()
    );
    assert_eq!(
        DayCloseSettings::from_store(&store)
            .expect("settings")
            .budget_kib,
        16
    );
    assert!(
        ai::settings::set_setting(&mut store, &feature_key("day_close", "standup"), "false")
            .is_ok()
    );
    assert!(
        !DayCloseSettings::from_store(&store)
            .expect("settings")
            .standup,
        "the standup setting switches the copy affordance off"
    );
}

#[test]
fn section_off_acceptance_records_complete_false_with_hashes() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    add(&mut store, day, None, "moved block");
    let scope = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    let settings = DayCloseSettings {
        decisions: false,
        ..DayCloseSettings::default()
    };
    let reply = r#"{
      "moved": [{"text": "Shipped", "citations": ["b1"]}],
      "blocked": [{"text": "Waiting", "citations": ["b1"]}],
      "decisions": [{"text": "Not kept", "citations": ["b1"]}],
      "tomorrow": []
    }"#;
    let proposal = validate_reply(reply, &scope, &settings).expect("proposal");
    assert!(!proposal.all_sections_enabled);
    assert_eq!(proposal.lines.len(), 2);
    assert!(
        proposal
            .lines
            .iter()
            .all(|line| line.section != Section::Decisions)
    );
    let selected: Vec<&day_close::DayCloseLine> = proposal.lines.iter().collect();
    let written = write_close(&mut store, "2026-12-29", None, &selected).expect("write");
    let complete = proposal.complete_when_accepting(selected.len());
    assert!(!complete, "a section switched off is a partial close");
    let run = store
        .record_ai_run(&NewRunLog {
            feature: day_close::FEATURE_ID,
            period: "2026-12-29",
            schedule_period: Some("2026-12-29"),
            subject_id: None,
            started_at: Some("2026-12-29T19:00:00Z"),
            outcome: RunOutcome::Success,
            billed: true,
            sentence: "Drafted",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(&scope.source_hash),
            output_hash: None,
        })
        .expect("run row");
    store
        .accept_ai_run(run, "2026-12-29T20:00:00Z", &written.output_hash, complete)
        .expect("accept");
    let rows = store.ai_run_log().expect("rows");
    let accepted = rows.iter().find(|row| row.id == run).expect("accepted row");
    assert_eq!(
        accepted.accepted_at.as_deref(),
        Some("2026-12-29T20:00:00Z")
    );
    assert_eq!(accepted.complete, Some(false));
    assert_eq!(
        accepted.source_hash.as_deref(),
        Some(scope.source_hash.as_str())
    );
    assert_eq!(
        accepted.output_hash.as_deref(),
        Some(written.output_hash.as_str())
    );
    assert_eq!(accepted.schedule_period.as_deref(), Some("2026-12-29"));
    assert_eq!(accepted.subject_id, None);
}

#[test]
fn fake_provider_failure_and_malformed_leave_the_day_unchanged() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    add(&mut store, day, None, "human root");
    let scope = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let server = std::thread::spawn(move || {
        for response in [
            ("401 Unauthorized", "{\"error\":\"bad key\"}"),
            (
                "200 OK",
                "{\"choices\":[{\"message\":{\"content\":\"not json\"}}]}",
            ),
        ] {
            let (mut stream, _) = accept(&listener, Duration::from_secs(5));
            let _ = read_request(&mut stream);
            let body = response.1;
            write!(
                &mut stream,
                "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                response.0,
                body.len()
            )
            .expect("write");
            stream.flush().expect("flush");
        }
    });
    let request = ai::feature_request(
        day_close::FEATURE_ID,
        &config(port),
        ai::Language::Auto,
        "2026-12-29",
        &scope.scope_text(),
    )
    .expect("request");
    let unauthorized = ai::complete(&config(port), &request).expect_err("401");
    assert_eq!(
        unauthorized.note(),
        "the model refused the credentials (401): bad key"
    );
    assert_eq!(unauthorized.raw(), "");
    let malformed_reply = ai::complete(&config(port), &request).expect("200 reply");
    let parse_error =
        validate_reply(&malformed_reply, &scope, &DayCloseSettings::default()).expect_err("bad");
    let malformed = ai::FetchError::Malformed {
        detail: parse_error.to_string(),
        raw: malformed_reply.clone(),
    };
    assert_eq!(malformed.raw(), "not json");
    assert!(malformed.note().contains("something unreadable"));
    server.join().expect("server");
    let before = store
        .page_blocks_all(
            store
                .journal_page("2026-12-29")
                .expect("page")
                .expect("exists")
                .id,
        )
        .expect("blocks");
    assert!(close_roots(&store, "2026-12-29").expect("roots").is_empty());
    let run = store
        .record_ai_run(&NewRunLog {
            feature: day_close::FEATURE_ID,
            period: "2026-12-29",
            schedule_period: Some("2026-12-29"),
            subject_id: None,
            started_at: Some("2026-12-29T19:00:00Z"),
            outcome: RunOutcome::Failure,
            billed: true,
            sentence: &malformed.note(),
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(&scope.source_hash),
            output_hash: None,
        })
        .expect("failure row");
    let rows = store.ai_run_log().expect("rows");
    let row = rows.iter().find(|row| row.id == run).expect("row");
    assert_eq!(row.outcome, RunOutcome::Failure);
    assert!(row.billed);
    assert_eq!(row.accepted_at, None);
    assert_eq!(row.source_hash.as_deref(), Some(scope.source_hash.as_str()));
    let after = store
        .page_blocks_all(
            store
                .journal_page("2026-12-29")
                .expect("page")
                .expect("exists")
                .id,
        )
        .expect("blocks");
    assert_eq!(after, before, "failures leave the day unchanged");
}

#[test]
fn scheduled_due_day_close_refusals_backoff_cap_and_slot_rules() {
    let schedule = ScheduleConfig {
        mode: ScheduleMode::Daily,
        day: DayOfWeek::Monday,
        time: "08:30".to_string(),
    };
    let local_now = chrono::NaiveDate::from_ymd_opt(2026, 12, 28)
        .expect("monday")
        .and_hms_opt(7, 0, 0)
        .expect("time");
    let slot_date = schedule.latest_slot_date(local_now).expect("due slot");
    assert_eq!(slot_date.format("%Y-%m-%d").to_string(), "2026-12-27");
    let slot = "2026-12-27";
    fn due_for<'a>(
        schedule: &'a ScheduleConfig,
        local_now: chrono::NaiveDateTime,
        utc_now: &str,
        rows: &'a [ai::RunLogRow],
        hash: &'a str,
        pending: bool,
    ) -> DueContext<'a> {
        DueContext {
            feature_id: day_close::FEATURE_ID,
            cadence: ai::Cadence::Daily,
            schedule,
            local_now,
            utc_now: chrono::DateTime::parse_from_rfc3339(utc_now)
                .expect("utc")
                .with_timezone(&chrono::Utc),
            subject_id: None,
            rows,
            current_source_hash: Some(hash),
            live_pending_for_slot: pending,
        }
    }
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page(slot).expect("slot day");
    add(&mut store, day, None, "sunday material");
    let scope = DayCloseScope::assemble(&store, slot).expect("scope");
    let hash = scope.source_hash.as_str();

    // No rows: due for the latest slot date. A live pending run stops a second prepare.
    let empty_rows = store.ai_run_log().expect("rows");
    assert!(
        ai::due(&due_for(
            &schedule,
            local_now,
            "2026-12-28T06:00:00Z",
            &empty_rows,
            hash,
            false
        ))
        .due
    );
    assert_eq!(
        ai::due(&due_for(
            &schedule,
            local_now,
            "2026-12-28T06:00:00Z",
            &empty_rows,
            hash,
            true
        ))
        .reason,
        OtherReason::NotDue(NotDueReason::Pending)
    );

    // A refused row is unbilled, backs off, and does not hit the cap.
    store
        .log_ai_refusal(
            day_close::FEATURE_ID,
            slot,
            Some(slot),
            None,
            Some("2026-12-28T06:00:00Z"),
            "over budget",
            Some(hash),
        )
        .expect("refusal");
    let refused_rows = store.ai_run_log().expect("rows");
    assert_eq!(
        ai::due(&due_for(
            &schedule,
            local_now,
            "2026-12-28T06:05:00Z",
            &refused_rows,
            hash,
            false
        ))
        .reason,
        OtherReason::NotDue(NotDueReason::Backoff)
    );
    assert!(
        ai::due(&due_for(
            &schedule,
            local_now,
            "2026-12-28T06:16:00Z",
            &refused_rows,
            hash,
            false
        ))
        .due
    );
    assert_eq!(
        ai::billed_attempts(&refused_rows, day_close::FEATURE_ID, slot, None),
        0
    );

    // Five billed failures hit the cap even after backoff has elapsed.
    for index in 0..5 {
        store
            .record_ai_run(&NewRunLog {
                feature: day_close::FEATURE_ID,
                period: slot,
                schedule_period: Some(slot),
                subject_id: None,
                started_at: Some(&format!("2026-12-28T06:1{index}:00Z")),
                outcome: RunOutcome::Failure,
                billed: true,
                sentence: "failed",
                dropped: 0,
                capped_output: 0,
                truncated_input_blocks: 0,
                truncated_input_days: 0,
                source_hash: Some(hash),
                output_hash: None,
            })
            .expect("failure row");
    }
    let capped_rows = store.ai_run_log().expect("rows");
    let capped = ai::due(&due_for(
        &schedule,
        local_now,
        "2026-12-28T10:00:00Z",
        &capped_rows,
        hash,
        false,
    ));
    assert!(!capped.due);
    assert_eq!(capped.reason, OtherReason::NotDue(NotDueReason::Cap));
    assert_eq!(capped.billed_attempts, 5);

    // An accepted/empty slot is consumed for its chunk; a changed chunk reopens it.
    let mut consumed_store = Store::open_in_memory().expect("consumed store");
    let day = consumed_store.ensure_journal_page(slot).expect("day");
    add(&mut consumed_store, day, None, "material");
    let consumed_scope = DayCloseScope::assemble(&consumed_store, slot).expect("scope");
    consumed_store
        .record_ai_run(&NewRunLog {
            feature: day_close::FEATURE_ID,
            period: slot,
            schedule_period: Some(slot),
            subject_id: None,
            started_at: Some("2026-12-28T06:00:00Z"),
            outcome: RunOutcome::Empty,
            billed: false,
            sentence: "empty",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(&consumed_scope.source_hash),
            output_hash: None,
        })
        .expect("empty row");
    let consumed_rows = consumed_store.ai_run_log().expect("rows");
    assert_eq!(
        ai::due(&due_for(
            &schedule,
            local_now,
            "2026-12-28T06:16:00Z",
            &consumed_rows,
            &consumed_scope.source_hash,
            false
        ))
        .reason,
        OtherReason::NotDue(NotDueReason::SlotConsumed)
    );
    assert!(
        ai::due(&due_for(
            &schedule,
            local_now,
            "2026-12-28T06:16:00Z",
            &consumed_rows,
            "different-chunk",
            false
        ))
        .due
    );
}

#[test]
fn latest_slot_examples_hold_thursday_to_saturday_and_friday_to_monday() {
    use chrono::{Datelike, NaiveDate, Weekday};

    let day =
        |month: u32, date: u32| NaiveDate::from_ymd_opt(2026, month, date).expect("a 2026 date");
    let schedule = ScheduleConfig {
        mode: ScheduleMode::Daily,
        day: DayOfWeek::Monday,
        time: "18:30".to_string(),
    };
    assert_eq!(day(12, 24).weekday(), Weekday::Thu);
    assert_eq!(day(12, 25).weekday(), Weekday::Fri);
    assert_eq!(day(12, 26).weekday(), Weekday::Sat);
    assert_eq!(day(12, 27).weekday(), Weekday::Sun);
    assert_eq!(day(12, 28).weekday(), Weekday::Mon);

    // Closed Thursday afternoon, opened Saturday morning: Friday is the latest due slot.
    let saturday_morning = day(12, 26).and_hms_opt(9, 0, 0).expect("time");
    assert_eq!(
        schedule.latest_slot_date(saturday_morning),
        Some(day(12, 25))
    );

    // Closed Friday afternoon, opened Monday morning: Sunday is the latest due slot, never Monday.
    let monday_morning = day(12, 28).and_hms_opt(9, 0, 0).expect("time");
    assert_eq!(schedule.latest_slot_date(monday_morning), Some(day(12, 27)));

    // An empty Sunday resolves locally as empty and consumes its slot for that chunk hash.
    let mut empty_store = Store::open_in_memory().expect("empty store");
    let sunday = "2026-12-27";
    let empty_scope = DayCloseScope::assemble(&empty_store, sunday).expect("empty scope");
    assert!(empty_scope.is_empty());
    empty_store
        .record_ai_run(&NewRunLog {
            feature: day_close::FEATURE_ID,
            period: sunday,
            schedule_period: Some(sunday),
            subject_id: None,
            started_at: Some("2026-12-27T19:00:00Z"),
            outcome: RunOutcome::Empty,
            billed: false,
            sentence: "Nothing to close on 2026-12-27: no blocks and no scheduled tasks.",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(&empty_scope.source_hash),
            output_hash: None,
        })
        .expect("empty row");
    let empty_rows = empty_store.ai_run_log().expect("rows");
    let consumed = ai::due(&DueContext {
        feature_id: day_close::FEATURE_ID,
        cadence: ai::Cadence::Daily,
        schedule: &schedule,
        local_now: monday_morning,
        utc_now: monday_morning.and_utc(),
        subject_id: None,
        rows: &empty_rows,
        current_source_hash: Some(&empty_scope.source_hash),
        live_pending_for_slot: false,
    });
    assert!(!consumed.due);
    assert_eq!(
        consumed.reason,
        OtherReason::NotDue(NotDueReason::SlotConsumed)
    );
    assert_eq!(consumed.slot.as_deref(), Some(sunday));
    assert!(
        empty_rows.iter().all(|row| row.period != "2026-12-28"),
        "Monday before 18:30 is never prepared, and no backlog is queued"
    );

    // A Sunday with notes prepares Sunday's close, still not Monday.
    let mut noted_store = Store::open_in_memory().expect("noted store");
    let sunday_page = noted_store
        .ensure_journal_page(sunday)
        .expect("sunday page");
    add(&mut noted_store, sunday_page, None, "Sunday note");
    let noted_scope = DayCloseScope::assemble(&noted_store, sunday).expect("noted scope");
    assert!(!noted_scope.is_empty());
    let noted_rows = noted_store.ai_run_log().expect("rows");
    let decision = ai::due(&DueContext {
        feature_id: day_close::FEATURE_ID,
        cadence: ai::Cadence::Daily,
        schedule: &schedule,
        local_now: monday_morning,
        utc_now: monday_morning.and_utc(),
        subject_id: None,
        rows: &noted_rows,
        current_source_hash: Some(&noted_scope.source_hash),
        live_pending_for_slot: false,
    });
    assert!(decision.due);
    assert_eq!(decision.slot.as_deref(), Some(sunday));

    // Monday evening is the newest slot; the missed days are not a backlog.
    let monday_evening = day(12, 28).and_hms_opt(19, 0, 0).expect("time");
    assert_eq!(schedule.latest_slot_date(monday_evening), Some(day(12, 28)));
}

fn accept(listener: &TcpListener, limit: Duration) -> (TcpStream, SocketAddr) {
    listener.set_nonblocking(true).expect("nonblocking");
    let deadline = Instant::now() + limit;
    loop {
        match listener.accept() {
            Ok((stream, address)) => {
                stream.set_nonblocking(false).expect("blocking");
                return (stream, address);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "client never connected");
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("accept failed: {error}"),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let body_start = loop {
        let read = stream.read(&mut chunk).expect("headers");
        assert!(read > 0, "closed before headers");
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
        let read = stream.read(&mut chunk).expect("body");
        assert!(read > 0, "closed before body");
        buffer.extend_from_slice(&chunk[..read]);
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

#[test]
fn empty_scope_hash_changes_when_material_is_added() {
    let mut store = Store::open_in_memory().expect("store");
    let empty = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    assert!(empty.is_empty());
    assert_eq!(empty.total_bytes, 0);
    assert_eq!(
        empty.confirm_line("host", "model"),
        "Sending 0 blocks from 2026-12-29 to host · model."
    );
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    add(&mut store, day, None, "now there is material");
    let filled = DayCloseScope::assemble(&store, "2026-12-29").expect("scope");
    assert_ne!(filled.source_hash, empty.source_hash);
    assert!(!filled.is_empty());
}
