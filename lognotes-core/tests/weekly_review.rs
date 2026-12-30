//! Weekly review: ISO weeks, scope and freshness, agenda, page-name tiers, budget, validation,
//! writing/undo, replacement warnings, manager update, empty weeks and scheduling refusals.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use chrono::{Datelike, NaiveDate, Weekday};
use lognotes_core::ai::day_close::{
    self, DayCloseScope, DayCloseSettings, validate_reply as validate_close, write_close,
};
use lognotes_core::ai::settings::feature_key;
use lognotes_core::ai::weekly_review::{
    self, DraftTone, WeekSetting, WeeklyAssembly, WeeklyReplaceWarning, WeeklyReviewSettings,
    WeeklyScope,
};
use lognotes_core::ai::{
    self, Config, DayOfWeek, DueContext, JsonMode, NewRunLog, NotDueReason, OtherReason,
    RunOutcome, ScheduleConfig, ScheduleMode, Session,
};
use lognotes_core::{BlockRow, Marker, Store};

fn add(store: &mut Store, page: i64, parent: Option<i64>, text: &str) -> i64 {
    store.insert_block(page, parent, text).expect("insert")
}

fn date(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("date")
}

fn week_range(start: &str) -> weekly_review::WeekRange {
    weekly_review::WeekRange::from_date(date(start))
}

fn ready(assembly: WeeklyAssembly) -> WeeklyScope {
    match assembly {
        WeeklyAssembly::Ready(scope) => scope,
        WeeklyAssembly::OverBudget(stop) => panic!("expected ready scope, got refusal: {stop:?}"),
    }
}

fn refused(assembly: WeeklyAssembly) -> weekly_review::BudgetStop {
    match assembly {
        WeeklyAssembly::Ready(scope) => panic!("expected refusal, got scope: {scope:?}"),
        WeeklyAssembly::OverBudget(stop) => stop,
    }
}

fn weekly_due(
    schedule: &ScheduleConfig,
    rows: &[ai::RunLogRow],
    hash: &str,
    now: chrono::NaiveDateTime,
) -> ai::DueDecision {
    ai::due(&DueContext {
        feature_id: weekly_review::FEATURE_ID,
        cadence: ai::Cadence::Weekly,
        schedule,
        local_now: now,
        utc_now: now.and_utc(),
        subject_id: None,
        rows,
        current_source_hash: Some(hash),
        live_pending_for_slot: false,
    })
}

fn accept_complete_close(store: &mut Store, day: &str) {
    let scope = DayCloseScope::assemble(store, day).expect("close scope");
    assert!(!scope.sources.is_empty(), "a close needs a citable source");
    let reply = format!(
        r#"{{"moved":[{{"text":"Close summary for {day}","citations":["b1"]}}],"blocked":[],"decisions":[],"tomorrow":[]}}"#
    );
    let proposal =
        validate_close(&reply, &scope, &DayCloseSettings::default()).expect("valid close");
    let selected: Vec<&day_close::DayCloseLine> = proposal.lines.iter().collect();
    let written = write_close(store, day, None, &selected).expect("write close");
    let run = store
        .record_ai_run(&NewRunLog {
            feature: day_close::FEATURE_ID,
            period: day,
            schedule_period: Some(day),
            subject_id: None,
            started_at: Some("2026-12-29T10:00:00Z"),
            outcome: RunOutcome::Success,
            billed: true,
            sentence: "Closed",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(&scope.source_hash),
            output_hash: None,
        })
        .expect("run row");
    store
        .accept_ai_run(run, "2026-12-29T10:05:00Z", &written.output_hash, true)
        .expect("accept close");
}

#[test]
fn iso_week_labels_and_week_selection_setting_and_monday_preselect() {
    // 2025-12-29 is Monday of ISO week 2026-W01; 2027-01-01 still belongs to 2026-W53.
    assert_eq!(
        weekly_review::iso_week_label(date("2025-12-29")),
        "2026-W01"
    );
    assert_eq!(
        weekly_review::iso_week_label(date("2026-12-31")),
        "2026-W53"
    );
    assert_eq!(
        weekly_review::iso_week_label(date("2027-01-01")),
        "2026-W53"
    );
    assert_eq!(
        weekly_review::iso_week_label(date("2027-01-04")),
        "2027-W01"
    );
    let new_year = week_range("2025-12-29");
    assert_eq!(new_year.label, "2026-W01");
    assert_eq!(new_year.start_string(), "2025-12-29");
    assert_eq!(new_year.end_string(), "2026-01-04");
    assert_eq!(
        weekly_review::parse_week_label("2026-W01").expect("parse"),
        new_year
    );
    assert_eq!(weekly_review::parse_week_label("2026-W54"), None);

    let mut store = Store::open_in_memory().expect("store");
    let monday = date("2026-12-28");
    assert_eq!(monday.weekday(), Weekday::Mon);
    // Monday with an empty current week pre-selects last complete week, leaving the setting alone.
    store
        .set_setting(&feature_key("weekly_review", "week"), "current")
        .expect("set");
    let selected =
        weekly_review::default_manual_week(&store, monday, WeekSetting::Current).expect("default");
    assert_eq!(selected.label, "2026-W52");
    assert_eq!(
        store
            .setting(&feature_key("weekly_review", "week"))
            .expect("read")
            .as_deref(),
        Some("current"),
        "pre-selection never writes the setting"
    );
    // On another day the setting wins; a written Monday also keeps current week.
    let tuesday = date("2026-12-29");
    assert_eq!(
        weekly_review::default_manual_week(&store, tuesday, WeekSetting::Current)
            .expect("default")
            .label,
        "2026-W53"
    );
    assert_eq!(
        weekly_review::default_manual_week(&store, tuesday, WeekSetting::LastComplete)
            .expect("default")
            .start_string(),
        "2026-12-21"
    );
    let page = store.ensure_journal_page("2026-12-28").expect("day");
    add(&mut store, page, None, "Monday entry");
    assert_eq!(
        weekly_review::default_manual_week(&store, monday, WeekSetting::Current)
            .expect("default")
            .start_string(),
        "2026-12-28"
    );
    // Setting wins even on a Monday when it is LastComplete.
    let empty = Store::open_in_memory().expect("empty store");
    assert_eq!(
        weekly_review::default_manual_week(&empty, monday, WeekSetting::LastComplete)
            .expect("default")
            .label,
        "2026-W52"
    );
}

#[test]
fn day_close_substitution_requires_complete_and_matching_hash() {
    let mut store = Store::open_in_memory().expect("store");
    // Week 2026-W52: Mon 2026-12-21 .. Sun 2026-12-27, reviewed on Monday 2026-12-28.
    let week = week_range("2026-12-21");
    let today = date("2026-12-28");
    let settings = WeeklyReviewSettings::default();

    let fresh_day = store.ensure_journal_page("2026-12-22").expect("fresh");
    add(&mut store, fresh_day, None, "Fresh full block");
    accept_complete_close(&mut store, "2026-12-22");

    let edited_day = store.ensure_journal_page("2026-12-23").expect("edited");
    let edited_block = add(&mut store, edited_day, None, "Edited full block");
    accept_complete_close(&mut store, "2026-12-23");
    store
        .update_content(edited_block, "Edited after close")
        .expect("edit");

    let partial_day = store.ensure_journal_page("2026-12-24").expect("partial");
    add(&mut store, partial_day, None, "Partial full block");
    let partial_scope = DayCloseScope::assemble(&store, "2026-12-24").expect("scope");
    let partial_reply = r#"{"moved":[{"text":"Partial close summary","citations":["b1"]}],"blocked":[],"decisions":[],"tomorrow":[]}"#;
    let partial_proposal =
        validate_close(partial_reply, &partial_scope, &DayCloseSettings::default()).expect("valid");
    let partial_written = write_close(
        &mut store,
        "2026-12-24",
        None,
        &partial_proposal.lines.iter().collect::<Vec<_>>(),
    )
    .expect("write partial close");
    let partial_run = store
        .record_ai_run(&NewRunLog {
            feature: day_close::FEATURE_ID,
            period: "2026-12-24",
            schedule_period: Some("2026-12-24"),
            subject_id: None,
            started_at: Some("2026-12-24T19:00:00Z"),
            outcome: RunOutcome::Success,
            billed: true,
            sentence: "Partial",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(&partial_scope.source_hash),
            output_hash: None,
        })
        .expect("run");
    store
        .accept_ai_run(
            partial_run,
            "2026-12-24T19:05:00Z",
            &partial_written.output_hash,
            false,
        )
        .expect("accept partial");

    let agenda_day = store.ensure_journal_page("2026-12-25").expect("agenda day");
    add(&mut store, agenda_day, None, "Agenda day block");
    let agenda_page = store.ensure_page("Ops").expect("ops");
    let agenda_task = add(&mut store, agenda_page, None, "Renew certificate");
    store
        .set_scheduled(agenda_task, Some("2026-12-25"))
        .expect("schedule");
    accept_complete_close(&mut store, "2026-12-25");
    // Completing the sent agenda row after the close changes D's recomputed scope hash.
    store
        .set_marker(agenda_task, Some(Marker::Done))
        .expect("complete task");

    let no_hash_day = store.ensure_journal_page("2026-12-26").expect("no hash");
    add(&mut store, no_hash_day, None, "No hash full block");
    let no_hash_root = add(&mut store, no_hash_day, None, "[ai] Day close");
    let no_hash_line = add(&mut store, no_hash_day, None, "Legacy close summary");
    store.indent(no_hash_line).expect("indent under close");
    let _ = no_hash_root;

    let generated_day = store.ensure_journal_page("2026-12-27").expect("generated");
    add(&mut store, generated_day, None, "Human Sunday block");
    let ai_root = add(&mut store, generated_day, None, "[ai] Open threads");
    let ai_child = add(&mut store, generated_day, None, "Generated summary secret");
    store.indent(ai_child).expect("indent");
    let decisions = add(
        &mut store,
        generated_day,
        None,
        "## Decisions (auto-generated)",
    );
    let decision_child = add(&mut store, generated_day, None, "Generated decision secret");
    store.indent(decision_child).expect("indent");
    let _ = (ai_root, decisions);

    let scope = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble"));
    assert_eq!(
        scope.page_names.len(),
        1,
        "Ops is the only named page: {:?}",
        scope.page_names
    );
    let text = scope.text.clone();
    assert!(text.contains("Close summary for 2026-12-22"), "{text}");
    assert!(
        !text.contains("Fresh full block"),
        "fresh close hides full day blocks: {text}"
    );
    assert!(
        text.contains("Edited after close"),
        "edited day sends full day: {text}"
    );
    assert!(!text.contains("Close summary for 2026-12-23"), "{text}");
    assert!(
        text.contains("Partial full block"),
        "partial close sends full day: {text}"
    );
    assert!(!text.contains("Partial close summary"), "{text}");
    assert!(
        text.contains("Agenda day block"),
        "agenda-changed day sends full day: {text}"
    );
    assert!(!text.contains("Close summary for 2026-12-25"), "{text}");
    assert!(
        text.contains("No hash full block"),
        "no recorded hash sends full day: {text}"
    );
    assert!(!text.contains("Legacy close summary"), "{text}");
    assert!(text.contains("Human Sunday block"), "{text}");
    assert!(!text.contains("Generated summary secret"), "{text}");
    assert!(!text.contains("Generated decision secret"), "{text}");
    assert_eq!(
        scope
            .days
            .iter()
            .filter(|day| day.substituted)
            .map(|day| day.date.as_str())
            .collect::<Vec<_>>(),
        vec!["2026-12-22"],
        "only the fresh complete matching close substitutes"
    );
    // The fresh close line cites its day, not the hidden original block.
    let citations = scope.citation_sources();
    let fresh_line_id = scope
        .citable_blocks()
        .into_iter()
        .find(|block| block.content.starts_with("Close summary for 2026-12-22"))
        .map(|block| block.source_id)
        .expect("close summary source");
    assert_eq!(
        citations.get(&fresh_line_id).cloned().flatten().as_deref(),
        Some("2026-12-22"),
        "close summary cites its day"
    );
    assert!(!text.contains("TODO"), "close summary keeps no task marker");
}

#[test]
fn agenda_anchor_horizon_dedupe_citations_and_generated_exclusion() {
    let mut store = Store::open_in_memory().expect("store");
    let week = week_range("2026-12-21");
    let today = date("2026-12-28");
    let settings = WeeklyReviewSettings::default();
    let monday = store.ensure_journal_page("2026-12-21").expect("monday");
    let in_day_task = add(&mut store, monday, None, "Monday task");
    store
        .set_scheduled(in_day_task, Some("2026-12-21"))
        .expect("schedule");
    let earlier = store.ensure_journal_page("2026-12-18").expect("earlier");
    let completed = add(&mut store, earlier, None, "Completed since Sunday");
    store
        .set_scheduled(completed, Some("2026-12-18"))
        .expect("schedule");
    store
        .set_marker(completed, Some(Marker::Done))
        .expect("done");
    let ops = store.ensure_page("Ops").expect("ops page");
    let named_task = add(&mut store, ops, None, "Named page open task");
    store
        .set_scheduled(named_task, Some("2026-12-26"))
        .expect("schedule");
    let late_task = add(&mut store, ops, None, "Created later due by anchor");
    store
        .set_scheduled(late_task, Some("2026-12-27"))
        .expect("schedule");
    let future_task = add(&mut store, ops, None, "Due after anchor");
    store
        .set_scheduled(future_task, Some("2026-12-28"))
        .expect("schedule");
    let ai_root = add(&mut store, earlier, None, "[ai] tasks");
    let ai_task = add(&mut store, earlier, None, "Generated task");
    store.indent(ai_task).expect("indent");
    store
        .set_scheduled(ai_task, Some("2026-12-26"))
        .expect("schedule");
    let _ = ai_root;

    let scope = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble"));
    assert_eq!(
        scope.anchor, "2026-12-27",
        "past week anchors on its Sunday"
    );
    let agenda_contents: Vec<&str> = scope
        .agenda
        .iter()
        .map(|source| source.content.as_str())
        .collect();
    assert!(agenda_contents.contains(&"Named page open task"));
    assert!(agenda_contents.contains(&"Created later due by anchor"));
    assert!(!agenda_contents.contains(&"Completed since Sunday"));
    assert!(!agenda_contents.contains(&"Due after anchor"));
    assert!(!agenda_contents.contains(&"Generated task"));
    assert!(
        !agenda_contents.contains(&"Monday task"),
        "a row already sent inside a full week day is deduped by block id"
    );
    assert_eq!(
        scope
            .days
            .iter()
            .flat_map(|day| day.sources.iter())
            .filter(|source| source.content == "Monday task")
            .count(),
        1,
        "Monday task is sent once as part of the full day"
    );
    let citations = scope.citation_sources();
    let named_id = scope
        .source_id_for("Named page open task")
        .expect("named source");
    assert_eq!(
        citations.get(&named_id).cloned().flatten().as_deref(),
        Some("Ops")
    );
    let late_id = scope
        .source_id_for("Created later due by anchor")
        .expect("late source");
    assert_eq!(
        citations.get(&late_id).cloned().flatten().as_deref(),
        Some("Ops")
    );
    assert!(
        !citations
            .values()
            .filter_map(|value| value.as_deref())
            .any(|value| value == "2026-12-26" || value == "2026-12-27"),
        "a scheduled date is never a citation target"
    );
    let confirm = scope.confirm_line("opencode.ai", "model");
    assert_eq!(
        confirm,
        "Sending 2026-12-21…2026-12-27: 1 day (1 in full); 2 open agenda rows due by 2026-12-27; 1 page name; to opencode.ai · model."
    );

    // Current week anchors on today, and a Sunday close day's agenda row stays as an agenda source.
    let current = week_range("2026-12-21");
    let current_today = date("2026-12-23");
    let current_scope =
        ready(WeeklyScope::assemble(&store, &current, current_today, &settings).expect("current"));
    assert_eq!(current_scope.anchor, "2026-12-23");

    let close_day = store.ensure_journal_page("2026-12-24").expect("close day");
    add(&mut store, close_day, None, "Close day human");
    let close_task = add(&mut store, close_day, None, "Close day open task");
    store
        .set_scheduled(close_task, Some("2026-12-24"))
        .expect("schedule");
    accept_complete_close(&mut store, "2026-12-24");
    let scope2 = ready(
        WeeklyScope::assemble(&store, &current, date("2026-12-28"), &settings).expect("assemble"),
    );
    let close_day_entry = scope2
        .days
        .iter()
        .find(|day| day.date == "2026-12-24")
        .expect("close day");
    assert!(close_day_entry.substituted);
    assert!(
        scope2
            .agenda
            .iter()
            .any(|source| source.content == "Close day open task"),
        "a row from a day substituted by its close stays an agenda source"
    );
}

trait ScopeTestExt {
    fn source_id_for(&self, needle: &str) -> Option<String>;
}

impl ScopeTestExt for WeeklyScope {
    fn source_id_for(&self, needle: &str) -> Option<String> {
        self.citable_blocks()
            .into_iter()
            .find(|block| block.content == needle)
            .map(|block| block.source_id)
    }
}

#[test]
fn page_name_selection_uses_tiers_and_reports_omitted_only_in_context() {
    let mut store = Store::open_in_memory().expect("store");
    let week = week_range("2026-12-21");
    let today = date("2026-12-28");
    let mut settings = WeeklyReviewSettings {
        max_pages: 3,
        ..WeeklyReviewSettings::default()
    };
    for name in ["Alpha", "Beta", "Delta", "Gamma", "Zeta"] {
        store.ensure_page(name).expect("named page");
    }
    let board = store.create_board("Board").expect("board");
    let _ = board;
    store.ensure_page("Weekly review").expect("fixed page");
    let day = store.ensure_journal_page("2026-12-22").expect("day");
    let earlier = store.ensure_journal_page("2026-12-21").expect("older day");
    let late = store.ensure_journal_page("2026-12-23").expect("newer");
    add(&mut store, day, None, "Work on [[Zeta]]");
    add(&mut store, earlier, None, "More [[Zeta]] work");
    add(&mut store, late, None, "One [[Alpha]] mention");
    let agenda_page = store.ensure_page("AgendaPage").expect("agenda page");
    let task = add(&mut store, agenda_page, None, "Agenda page task");
    store
        .set_scheduled(task, Some("2026-12-27"))
        .expect("schedule");

    let scope = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble"));
    assert_eq!(scope.page_names_total, 6, "five names plus AgendaPage");
    assert_eq!(scope.page_names.len(), 3);
    assert_eq!(scope.page_names_omitted, 3);
    assert!(
        scope.page_names.contains(&"Zeta".to_string())
            && scope.page_names.contains(&"Alpha".to_string())
            && scope.page_names.contains(&"AgendaPage".to_string()),
        "linked pages and the agenda page beat alphabetical/recent fills: {:?}",
        scope.page_names
    );
    assert!(
        !scope.page_names.iter().any(|name| name == "Weekly review")
            && !scope.page_names.iter().any(|name| name == "Board")
            && !scope.page_names.iter().any(|name| name == "2026-12-22"),
        "journal days, boards and the fixed page never consume slots"
    );
    let mut sorted = scope.page_names.clone();
    sorted.sort();
    assert_eq!(
        scope.page_names, sorted,
        "selected names are presented sorted"
    );
    assert_eq!(scope.truncated_input.blocks, 0);
    assert_eq!(scope.truncated_input.days, 0);
    let text = scope.text.clone();
    for name in &scope.page_names {
        assert!(text.contains(name), "{name} sent");
    }
    for name in ["Beta", "Delta", "Gamma"] {
        assert!(!text.contains(name), "omitted {name} not sent");
    }
    let confirm = scope.confirm_line("host", "model");
    assert!(confirm.contains("3 page names (3 omitted)"), "{confirm}");
    // Deterministic selection: repeating the assembly yields the same names and hash.
    let again =
        ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble again"));
    assert_eq!(again.page_names, scope.page_names);
    assert_eq!(again.source_hash, scope.source_hash);

    // Tier 1 alone over the cap falls out by least-linked first, still deterministic.
    settings.max_pages = 1;
    let one = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble one"));
    assert_eq!(one.page_names, vec!["Zeta".to_string()]);
    assert_eq!(one.page_names_omitted, 5);
}

#[test]
fn budget_drops_oldest_whole_days_prefers_close_and_refuses_single_or_fixed() {
    let mut store = Store::open_in_memory().expect("store");
    let week = week_range("2026-12-21");
    let today = date("2026-12-28");
    let settings = WeeklyReviewSettings {
        budget_kib: 16,
        ..WeeklyReviewSettings::default()
    };
    let d1 = store.ensure_journal_page("2026-12-21").expect("d1");
    add(&mut store, d1, None, &"a".repeat(6 * 1024));
    let d2 = store.ensure_journal_page("2026-12-22").expect("d2");
    add(&mut store, d2, None, &"b".repeat(6 * 1024));
    let d3 = store.ensure_journal_page("2026-12-23").expect("d3");
    add(&mut store, d3, None, &"c".repeat(6 * 1024));

    let scope = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble"));
    assert_eq!(scope.total_days, 3);
    assert_eq!(scope.days.len(), 2);
    assert_eq!(scope.truncated_input.days, 1);
    assert_eq!(scope.truncated_input.blocks, 1);
    assert_eq!(scope.dropped_dates, vec!["2026-12-21".to_string()]);
    assert!(
        scope.days.iter().all(|day| day.sources.len() == 1),
        "whole days only, never a partial day"
    );
    let confirm = scope.confirm_line("host", "model");
    assert!(
        confirm.starts_with(
            "Sending 2026-12-21…2026-12-27: 3 days (2 in full, 1 oldest day dropped: 2026-12-21);"
        ),
        "{confirm}"
    );
    let sentence = scope.success_sentence();
    assert!(
        sentence.starts_with(
            "Drafted the review for 2026-W52 from 3 days (2 in full, 1 oldest day dropped: 2026-12-21),"
        ),
        "{sentence}"
    );
    let partial = scope
        .partial_days_sentence()
        .expect("dropped day partial sentence");
    assert_eq!(
        partial,
        "This review will be partial: 1 oldest day was not sent (2026-12-21); open commitments and next week may be incomplete."
    );
    assert!(scope.partial_always());

    // A fresh complete close on the oldest day is shorter than the full day and is preferred
    // instead of dropping that day.
    accept_complete_close(&mut store, "2026-12-21");
    let with_close =
        ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble close"));
    assert_eq!(with_close.truncated_input, Default::default());
    assert_eq!(with_close.total_days, 3);
    assert_eq!(with_close.close_days, 1);
    assert_eq!(with_close.full_days, 2);
    let confirm_close = with_close.confirm_line("host", "model");
    assert!(
        confirm_close.contains("3 days (2 in full, 1 from its day close)"),
        "{confirm_close}"
    );
    assert!(with_close.text.contains("Close summary for 2026-12-21"));
    assert!(!with_close.text.contains(&"a".repeat(6 * 1024)));

    // A single remaining day plus fixed context over budget stops before sending and names the day.
    let mut single = Store::open_in_memory().expect("single store");
    let day = single.ensure_journal_page("2026-12-29").expect("day");
    add(&mut single, day, None, &"x".repeat(20 * 1024));
    let single_week = week_range("2026-12-28");
    let stop = refused(
        WeeklyScope::assemble(&single, &single_week, date("2026-12-29"), &settings)
            .expect("assemble"),
    );
    assert_eq!(stop.day.as_deref(), Some("2026-12-29"));
    assert_eq!(stop.budget_kib, 16);
    assert!(
        stop.sentence.contains("2026-12-29 alone is "),
        "{}",
        stop.sentence
    );
    assert!(stop.sentence.contains("KiB, plus "), "{}", stop.sentence);
    assert!(
        stop.sentence.contains("of agenda and page names"),
        "{}",
        stop.sentence
    );
    assert!(
        stop.sentence
            .contains("over the 16 KiB budget; nothing was sent"),
        "{}",
        stop.sentence
    );
    assert!(
        stop.sentence
            .contains("Raise “Input budget” under Weekly review in Settings › AI"),
        "{}",
        stop.sentence
    );

    // Fixed context (agenda + page names) alone over budget stops without a day clause.
    let mut fixed = Store::open_in_memory().expect("fixed store");
    let ops = fixed.ensure_page("Ops").expect("ops");
    let task = add(&mut fixed, ops, None, &"t".repeat(18 * 1024));
    fixed
        .set_scheduled(task, Some("2026-12-27"))
        .expect("schedule");
    let fixed_stop =
        refused(WeeklyScope::assemble(&fixed, &week, today, &settings).expect("assemble"));
    assert!(fixed_stop.day.is_none());
    assert!(
        fixed_stop
            .sentence
            .contains("KiB of agenda and page names — over the 16 KiB budget; nothing was sent")
    );
    assert!(!fixed_stop.sentence.contains("alone is"));
    assert!(
        fixed_stop
            .sentence
            .contains("Raise “Input budget” under Weekly review in Settings › AI")
    );
}

#[test]
fn validation_groups_invented_projects_into_other_drops_uncited_and_caps_with_units() {
    let mut store = Store::open_in_memory().expect("store");
    let week = week_range("2026-12-21");
    let today = date("2026-12-28");
    store.ensure_page("LogNotes").expect("project");
    let day = store.ensure_journal_page("2026-12-22").expect("day");
    add(&mut store, day, None, "Shipped block images [[LogNotes]]");
    add(&mut store, day, None, "Second block [[LogNotes]]");
    let scope = ready(
        WeeklyScope::assemble(&store, &week, today, &WeeklyReviewSettings::default())
            .expect("assemble"),
    );
    let settings = WeeklyReviewSettings {
        max_items: 2,
        ..WeeklyReviewSettings::default()
    };
    let reply = r#"{
      "projects": [
        {
          "name": "LogNotes",
          "progress": [
            {"text": "Shipped", "citations": ["b1"]},
            {"text": "Uncited", "citations": []},
            {"text": "Unknown id", "citations": ["b99"]},
            {"text": "Also shipped", "citations": ["b1"]},
            {"text": "Capped progress", "citations": ["b1"]}
          ],
          "blocked": [
            {"text": "Waiting on cert", "citations": ["b2"]}
          ]
        },
        {
          "name": "Invented Project",
          "progress": [
            {"text": "Invented work", "citations": ["b2"]}
          ],
          "blocked": []
        }
      ],
      "achievements": [
        {"text": "Won", "citations": ["b1"]}
      ],
      "recurring_blockers": [],
      "open_commitments": [
        {"text": "Send application", "citations": ["b1"]}
      ],
      "next_week": [
        {"text": "Review PR", "citations": ["b2"]}
      ]
    }"#;
    let proposal = weekly_review::validate_reply(reply, &scope, &settings).expect("valid reply");
    assert_eq!(proposal.dropped, 2, "uncited and unknown citations drop");
    assert_eq!(proposal.capped_output, 1, "one over the per-section cap");
    assert_eq!(proposal.truncated_input, Default::default());
    assert_eq!(proposal.projects.len(), 2);
    assert_eq!(proposal.projects[0].name, "LogNotes");
    assert_eq!(proposal.projects[0].progress.len(), 2);
    assert_eq!(proposal.projects[0].blocked.len(), 1);
    assert_eq!(proposal.projects[1].name, "Other");
    assert!(proposal.projects[1].other);
    assert_eq!(proposal.projects[1].progress[0].text, "Invented work");
    assert!(
        !proposal
            .projects
            .iter()
            .any(|project| project.name == "Invented Project"),
        "an invented project name is never kept as a fact"
    );
    assert_eq!(
        proposal.projects[0].progress[0].destinations,
        vec!["2026-12-22"]
    );

    let lines = proposal.sheet_lines();
    let shape: Vec<(usize, u32, String, String)> = lines
        .iter()
        .map(|line| {
            (
                line.index,
                line.depth,
                line.text.clone(),
                line.badge.clone(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        vec![
            (0, 0, "LogNotes".to_string(), "Project".to_string()),
            (1, 1, "Shipped".to_string(), "Progress".to_string()),
            (2, 1, "Also shipped".to_string(), "Progress".to_string()),
            (3, 1, "Waiting on cert".to_string(), "Blocked".to_string()),
            (4, 0, "Other".to_string(), "Project".to_string()),
            (5, 1, "Invented work".to_string(), "Progress".to_string()),
            (6, 0, "Won".to_string(), "Achievements".to_string()),
            (
                7,
                0,
                "Send application".to_string(),
                "Open commitments".to_string()
            ),
            (8, 0, "Review PR".to_string(), "Next week".to_string()),
        ]
    );
    assert!(
        lines
            .iter()
            .filter(|line| line.badge == "Project")
            .all(|line| line.citations.is_empty()),
        "project headings carry no citations"
    );
    assert_eq!(
        lines[6].citations,
        vec!["2026-12-22"],
        "flat lines cite destinations"
    );
    assert!(
        !proposal.complete_with(lines.len()),
        "drops and capped items make an acceptance incomplete"
    );
    assert!(!proposal.complete_with(lines.len() - 1));

    // A section switch off removes it from validation and the sheet, and does not count its drops.
    let off = WeeklyReviewSettings {
        achievements: false,
        ..WeeklyReviewSettings::default()
    };
    let trimmed = weekly_review::validate_reply(
        r#"{"achievements":[{"text":"ignored","citations":["b99"]}],"projects":[]}"#,
        &scope,
        &off,
    )
    .expect("valid");
    assert!(trimmed.achievements.is_empty());
    assert_eq!(trimmed.dropped, 0);
    assert!(trimmed.is_empty());

    assert!(weekly_review::validate_reply(r#"{"projects":"nope"}"#, &scope, &settings).is_err());
    assert!(weekly_review::validate_reply("not json", &scope, &settings).is_err());
}

#[test]
fn writing_review_creation_undo_replacement_warning_and_manager_update() {
    let mut store = Store::open_in_memory().expect("store");
    let week = week_range("2026-12-28");
    let today = date("2026-12-29");
    store.ensure_page("LogNotes").expect("project");
    let day = store.ensure_journal_page("2026-12-28").expect("day");
    add(&mut store, day, None, "Shipped block images [[LogNotes]]");
    let scope = ready(
        WeeklyScope::assemble(&store, &week, today, &WeeklyReviewSettings::default())
            .expect("assemble"),
    );
    let reply = r#"{
      "projects": [
        {"name": "LogNotes", "progress": [{"text": "Block images shipped end to end", "citations": ["b1"]}], "blocked": []}
      ],
      "achievements": [],
      "recurring_blockers": [],
      "open_commitments": [{"text": "Send the signing application", "citations": ["b1"]}],
      "next_week": []
    }"#;
    let proposal = weekly_review::validate_reply(reply, &scope, &WeeklyReviewSettings::default())
        .expect("valid");
    let all: BTreeSet<usize> = (0..proposal.sheet_lines().len()).collect();
    let written = weekly_review::write_review(
        &mut store,
        "2026-W53",
        None,
        &proposal,
        &all,
        Some("Achievements: Shipped block images\n\nAsks: Review the signing decision"),
    )
    .expect("write review");

    let page = store
        .page_by_name(weekly_review::PAGE_NAME)
        .expect("read")
        .expect("page created");
    let blocks = store.page_blocks_all(page.id).expect("blocks");
    let root = blocks
        .iter()
        .find(|block| block.id == written.root_id)
        .expect("root");
    assert_eq!(root.content, "[ai] Weekly review · 2026-W53");
    let top_level: Vec<&str> = blocks
        .iter()
        .filter(|block| block.parent_id == Some(written.root_id))
        .map(|block| block.content.as_str())
        .collect();
    assert_eq!(
        top_level,
        vec!["[[LogNotes]]", "Open commitments", "Manager update"]
    );
    let project_heading = blocks
        .iter()
        .find(|block| block.content == "[[LogNotes]]")
        .expect("project heading");
    let project_items: Vec<&str> = blocks
        .iter()
        .filter(|block| block.parent_id == Some(project_heading.id))
        .map(|block| block.content.as_str())
        .collect();
    assert_eq!(
        project_items,
        vec!["Block images shipped end to end [[2026-12-28]]"]
    );
    let manager_heading = blocks
        .iter()
        .find(|block| block.content == "Manager update")
        .expect("manager heading");
    assert_eq!(manager_heading.parent_id, Some(written.root_id));
    let draft_blocks: Vec<&BlockRow> = blocks
        .iter()
        .filter(|block| block.parent_id == Some(manager_heading.id))
        .collect();
    assert_eq!(draft_blocks.len(), 2);
    assert_eq!(
        draft_blocks[0].content,
        "Achievements: Shipped block images"
    );
    assert_eq!(draft_blocks[1].content, "Asks: Review the signing decision");
    for block in &blocks {
        if block.id != written.root_id && block.id != project_heading.id && !top_level.is_empty() {
            assert_eq!(
                block.marker, None,
                "review and draft lines are plain blocks"
            );
            assert_eq!(block.scheduled_date, None);
        }
    }

    // Recording and accepting keeps full acceptance complete with hashes and period/slot.
    let run = store
        .record_ai_run(&NewRunLog {
            feature: weekly_review::FEATURE_ID,
            period: "2026-W53",
            schedule_period: Some("2026-W53"),
            subject_id: None,
            started_at: Some("2026-12-29T12:00:00Z"),
            outcome: RunOutcome::Success,
            billed: true,
            sentence: "Drafted",
            dropped: proposal.dropped,
            capped_output: proposal.capped_output,
            truncated_input_blocks: proposal.truncated_input.blocks,
            truncated_input_days: proposal.truncated_input.days,
            source_hash: Some(&scope.source_hash),
            output_hash: None,
        })
        .expect("run");
    store
        .accept_ai_run(run, "2026-12-29T12:05:00Z", &written.output_hash, true)
        .expect("accept");
    let rows = store.ai_run_log().expect("rows");
    let row = rows.iter().find(|row| row.id == run).expect("row");
    assert_eq!(row.period, "2026-W53");
    assert_eq!(row.schedule_period.as_deref(), Some("2026-W53"));
    assert_eq!(row.subject_id, None);
    assert_eq!(row.complete, Some(true));
    assert_eq!(row.accepted_at.as_deref(), Some("2026-12-29T12:05:00Z"));
    assert_eq!(row.source_hash.as_deref(), Some(scope.source_hash.as_str()));
    assert_eq!(
        row.output_hash.as_deref(),
        Some(written.output_hash.as_str())
    );
    assert_eq!(
        weekly_review::replacement_warning(&store, "2026-W53", written.root_id).expect("warning"),
        None
    );
    assert!(
        weekly_review::week_roots(&store, "2026-W53")
            .expect("roots")
            .contains(&written.root_id)
    );

    // Hand-edit the root: warning points at the week and replacement keeps human blocks.
    store
        .update_content(project_heading.id, "[[LogNotes]] by hand")
        .expect("edit");
    assert_eq!(
        weekly_review::replacement_warning(&store, "2026-W53", written.root_id).expect("warning"),
        Some(WeeklyReplaceWarning::HandEdited)
    );
    assert_eq!(
        WeeklyReplaceWarning::HandEdited.sentence("2026-W53"),
        "The existing review for 2026-W53 was edited by hand; replacing it loses those edits."
    );
    assert_eq!(
        WeeklyReplaceWarning::UnknownHash.sentence("2026-W53"),
        "The existing review for 2026-W53 predates the run history, so I can't tell whether it was edited; replacing it may lose changes."
    );
    let human = add(
        &mut store,
        page.id,
        None,
        "  human notes\r\nbyte-identical  ",
    );
    // Move human above the root by reordering? Insert at end keeps it after; check it survives.
    let all_but_heading: BTreeSet<usize> =
        all.iter().copied().filter(|index| *index != 0).collect();
    let replaced = weekly_review::write_review(
        &mut store,
        "2026-W53",
        Some(written.root_id),
        &proposal,
        &all_but_heading,
        None,
    )
    .expect("replace");
    let roots = weekly_review::week_roots(&store, "2026-W53").expect("roots");
    assert_eq!(roots, vec![replaced.root_id]);
    let after = store.page_blocks_all(page.id).expect("blocks");
    assert_eq!(
        after
            .iter()
            .find(|block| block.id == human)
            .expect("human block")
            .content,
        "  human notes\r\nbyte-identical  "
    );
    assert!(
        !after.iter().any(|block| block.content.contains("by hand")),
        "hand-edited project heading was replaced"
    );
    // Undo restores the old hand-edited root and removes the new one in one step.
    assert!(store.undo().expect("undo"));
    assert_eq!(
        weekly_review::week_roots(&store, "2026-W53").expect("roots"),
        vec![written.root_id]
    );
    let undone = store.page_blocks_all(page.id).expect("blocks");
    assert!(
        undone
            .iter()
            .any(|block| block.content == "[[LogNotes]] by hand")
    );
    assert_eq!(
        undone
            .iter()
            .find(|block| block.id == human)
            .expect("human block")
            .content,
        "  human notes\r\nbyte-identical  "
    );
    assert!(store.redo().expect("redo"));
    assert_eq!(
        weekly_review::week_roots(&store, "2026-W53").expect("roots"),
        vec![replaced.root_id]
    );

    // A root with no accepted run warns that the hash is unknown.
    let mut fresh = Store::open_in_memory().expect("fresh");
    let page = fresh
        .ensure_page(weekly_review::PAGE_NAME)
        .expect("weekly page");
    let old = add(&mut fresh, page, None, "[ai] Weekly review · 2026-W01");
    assert_eq!(
        weekly_review::replacement_warning(&fresh, "2026-W01", old).expect("warning"),
        Some(WeeklyReplaceWarning::UnknownHash)
    );
    // Duplicate roots are reported, never silently chosen.
    add(&mut fresh, page, None, "[ai] Weekly review · 2026-W01");
    assert_eq!(
        weekly_review::week_roots(&fresh, "2026-W01")
            .expect("roots")
            .len(),
        2
    );
    assert_eq!(
        weekly_review::duplicate_roots_sentence("2026-W01"),
        "There is more than one [ai] Weekly review · 2026-W01 on the Weekly review page. Delete the extra ones, then run the review again; nothing was written."
    );

    // On a newly created page, undo removes the root and the page together.
    let mut created = Store::open_in_memory().expect("created");
    let day = created.ensure_journal_page("2026-12-29").expect("day");
    add(&mut created, day, None, "Work [[OnlyProject]]");
    created.ensure_page("OnlyProject").expect("project");
    let scope = ready(
        WeeklyScope::assemble(
            &created,
            &week_range("2026-12-28"),
            date("2026-12-29"),
            &WeeklyReviewSettings::default(),
        )
        .expect("scope"),
    );
    let proposal = weekly_review::validate_reply(
        r#"{"achievements":[{"text":"Only win","citations":["b1"]}]}"#,
        &scope,
        &WeeklyReviewSettings::default(),
    )
    .expect("valid");
    let all: BTreeSet<usize> = (0..proposal.sheet_lines().len()).collect();
    weekly_review::write_review(&mut created, "2026-W53", None, &proposal, &all, None)
        .expect("write");
    assert!(
        created
            .page_by_name(weekly_review::PAGE_NAME)
            .expect("read")
            .is_some()
    );
    assert!(created.undo().expect("undo"));
    assert!(
        created
            .page_by_name(weekly_review::PAGE_NAME)
            .expect("read")
            .is_none(),
        "undo removes the newly created page in the same step"
    );
    assert!(created.redo().expect("redo"));
    let redone_roots = weekly_review::week_roots(&created, "2026-W53").expect("roots");
    assert_eq!(
        redone_roots.len(),
        1,
        "redo restores the created page and its root"
    );
    let redone_page = created
        .page_by_name(weekly_review::PAGE_NAME)
        .expect("read")
        .expect("page restored");
    let redone_blocks = created.page_blocks_all(redone_page.id).expect("blocks");
    assert!(
        redone_blocks
            .iter()
            .any(|block| block.content.starts_with("Only win")),
        "redo restores the written children too: {redone_blocks:?}"
    );

    // Partial acceptance stores complete=false while keeping source_hash; zero accepted is not accepted.
    let mut partial_store = Store::open_in_memory().expect("partial");
    let run = partial_store
        .record_ai_run(&NewRunLog {
            feature: weekly_review::FEATURE_ID,
            period: "2026-W53",
            schedule_period: Some("2026-W53"),
            subject_id: None,
            started_at: Some("2026-12-29T12:00:00Z"),
            outcome: RunOutcome::Success,
            billed: true,
            sentence: "Drafted",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some("source"),
            output_hash: None,
        })
        .expect("run");
    partial_store
        .accept_ai_run(run, "2026-12-29T12:05:00Z", "output", false)
        .expect("partial accept");
    let rows = partial_store.ai_run_log().expect("rows");
    let row = rows.iter().find(|row| row.id == run).expect("row");
    assert_eq!(row.complete, Some(false));
    assert_eq!(row.source_hash.as_deref(), Some("source"));
    assert_eq!(row.output_hash.as_deref(), Some("output"));
}

#[test]
fn empty_week_resolves_locally_with_chunk_hash_and_reopens_on_material() {
    let mut store = Store::open_in_memory().expect("store");
    let week = week_range("2026-12-28");
    let today = date("2026-12-29");
    let settings = WeeklyReviewSettings::default();
    let empty = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble"));
    assert!(empty.is_empty());
    assert_eq!(
        weekly_review::empty_local_sentence("2026-W53"),
        "Nothing to review for 2026-W53: no blocks and no scheduled tasks in that week."
    );
    assert_eq!(
        weekly_review::empty_billed_sentence("2026-W53"),
        "Nothing to review for 2026-W53: none of the drafted lines could be kept."
    );
    let empty_hash = empty.source_hash.clone();
    assert!(
        weekly_review::empty_local_sentence("2026-W53")
            .contains("no blocks and no scheduled tasks in that week")
    );
    let run = store
        .record_ai_run(&NewRunLog {
            feature: weekly_review::FEATURE_ID,
            period: "2026-W53",
            schedule_period: Some("2026-W53"),
            subject_id: None,
            started_at: Some("2026-12-29T12:00:00Z"),
            outcome: RunOutcome::Empty,
            billed: false,
            sentence: &weekly_review::empty_local_sentence("2026-W53"),
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(&empty_hash),
            output_hash: None,
        })
        .expect("empty row");
    let rows = store.ai_run_log().expect("rows");
    let schedule = ScheduleConfig {
        mode: ScheduleMode::Weekly,
        day: DayOfWeek::Tuesday,
        time: "12:00".to_string(),
    };
    let now = today.and_hms_opt(13, 0, 0).expect("time");
    fn due_for<'a>(
        schedule: &'a ScheduleConfig,
        rows: &'a [ai::RunLogRow],
        hash: &'a str,
        now: chrono::NaiveDateTime,
    ) -> DueContext<'a> {
        DueContext {
            feature_id: weekly_review::FEATURE_ID,
            cadence: ai::Cadence::Weekly,
            schedule,
            local_now: now,
            utc_now: now.and_utc(),
            subject_id: None,
            rows,
            current_source_hash: Some(hash),
            live_pending_for_slot: false,
        }
    }
    let consumed = ai::due(&due_for(&schedule, &rows, &empty_hash, now));
    assert!(!consumed.due, "empty consumes the slot for its chunk hash");
    assert_eq!(
        consumed.reason,
        OtherReason::NotDue(NotDueReason::SlotConsumed)
    );
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    add(&mut store, day, None, "Later material");
    let changed = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble"));
    assert_ne!(changed.source_hash, empty_hash);
    assert!(
        ai::due(&due_for(&schedule, &rows, &changed.source_hash, now)).due,
        "new material changes the chunk and reopens the slot"
    );
    assert_eq!(run, rows[0].id);
}

#[test]
fn empty_week_hash_is_stable_across_days_and_consumes_the_slot() {
    let mut store = Store::open_in_memory().expect("store");
    let week = week_range("2026-12-21");
    let settings = WeeklyReviewSettings::default();
    let friday =
        ready(WeeklyScope::assemble(&store, &week, date("2026-12-25"), &settings).expect("friday"));
    let saturday = ready(
        WeeklyScope::assemble(&store, &week, date("2026-12-26"), &settings).expect("saturday"),
    );
    let sunday =
        ready(WeeklyScope::assemble(&store, &week, date("2026-12-27"), &settings).expect("sunday"));
    let monday =
        ready(WeeklyScope::assemble(&store, &week, date("2026-12-28"), &settings).expect("monday"));
    assert!(friday.is_empty());
    assert_eq!(friday.anchor, "2026-12-25");
    assert_eq!(saturday.anchor, "2026-12-26");
    assert_eq!(sunday.anchor, "2026-12-27");
    assert_eq!(monday.anchor, "2026-12-27");
    let empty_hash = friday.source_hash.clone();
    for scope in [&friday, &saturday, &sunday, &monday] {
        assert_eq!(
            scope.source_hash, empty_hash,
            "an empty week's chunk hash must not move with today's date"
        );
    }
    store
        .record_ai_run(&NewRunLog {
            feature: weekly_review::FEATURE_ID,
            period: "2026-W52",
            schedule_period: Some("2026-W52"),
            subject_id: None,
            started_at: Some("2026-12-25T17:02:00Z"),
            outcome: RunOutcome::Empty,
            billed: false,
            sentence: &weekly_review::empty_local_sentence("2026-W52"),
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(&empty_hash),
            output_hash: None,
        })
        .expect("empty row");
    let rows = store.ai_run_log().expect("rows");
    let schedule = ScheduleConfig {
        mode: ScheduleMode::Weekly,
        day: DayOfWeek::Friday,
        time: "17:00".to_string(),
    };
    for (day, hour) in [
        ("2026-12-25", 18),
        ("2026-12-26", 10),
        ("2026-12-27", 10),
        ("2026-12-28", 10),
    ] {
        let day = date(day);
        let scope = ready(WeeklyScope::assemble(&store, &week, day, &settings).expect("assemble"));
        assert_eq!(scope.source_hash, empty_hash);
        let now = day.and_hms_opt(hour, 0, 0).expect("time");
        let slot = schedule.latest_slot_date(now).expect("slot");
        assert_eq!(ai::schedule_period(ai::Cadence::Weekly, slot), "2026-W52");
        let decision = weekly_due(&schedule, &rows, &scope.source_hash, now);
        assert!(
            !decision.due,
            "the local empty row consumes the slot on {day}"
        );
        assert_eq!(
            decision.reason,
            OtherReason::NotDue(NotDueReason::SlotConsumed)
        );
    }
}

#[test]
fn billed_empty_week_hash_is_stable_across_days_and_consumes_the_slot() {
    let mut store = Store::open_in_memory().expect("store");
    let week = week_range("2026-12-21");
    let settings = WeeklyReviewSettings::default();
    let friday =
        ready(WeeklyScope::assemble(&store, &week, date("2026-12-25"), &settings).expect("friday"));
    let saturday = ready(
        WeeklyScope::assemble(&store, &week, date("2026-12-26"), &settings).expect("saturday"),
    );
    let sunday =
        ready(WeeklyScope::assemble(&store, &week, date("2026-12-27"), &settings).expect("sunday"));
    let monday =
        ready(WeeklyScope::assemble(&store, &week, date("2026-12-28"), &settings).expect("monday"));
    let empty_hash = friday.source_hash.clone();
    for scope in [&friday, &saturday, &sunday, &monday] {
        assert_eq!(scope.source_hash, empty_hash);
    }
    store
        .record_ai_run(&NewRunLog {
            feature: weekly_review::FEATURE_ID,
            period: "2026-W52",
            schedule_period: Some("2026-W52"),
            subject_id: None,
            started_at: Some("2026-12-25T17:02:00Z"),
            outcome: RunOutcome::Empty,
            billed: true,
            sentence: &weekly_review::empty_billed_sentence("2026-W52"),
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some(&empty_hash),
            output_hash: None,
        })
        .expect("billed empty row");
    let rows = store.ai_run_log().expect("rows");
    let schedule = ScheduleConfig {
        mode: ScheduleMode::Weekly,
        day: DayOfWeek::Friday,
        time: "17:00".to_string(),
    };
    for (day, hour) in [("2026-12-26", 10), ("2026-12-27", 10), ("2026-12-28", 10)] {
        let day = date(day);
        let scope = ready(WeeklyScope::assemble(&store, &week, day, &settings).expect("assemble"));
        assert_eq!(scope.source_hash, empty_hash);
        let now = day.and_hms_opt(hour, 0, 0).expect("time");
        let decision = weekly_due(&schedule, &rows, &scope.source_hash, now);
        assert!(
            !decision.due,
            "a billed empty row must not re-invoke the provider on {day}"
        );
        assert_eq!(
            decision.reason,
            OtherReason::NotDue(NotDueReason::SlotConsumed)
        );
        assert_eq!(decision.billed_attempts, 1);
    }
}

#[test]
fn weekly_refusals_back_off_and_do_not_consume_or_count_capacity() {
    let mut store = Store::open_in_memory().expect("store");
    let schedule = ScheduleConfig {
        mode: ScheduleMode::Weekly,
        day: DayOfWeek::Friday,
        time: "17:00".to_string(),
    };
    // Friday 2026-12-25 18:00 is the slot; the due week is 2026-W52.
    let local_now = date("2026-12-25").and_hms_opt(18, 0, 0).expect("time");
    let slot = schedule.latest_slot_date(local_now).expect("slot");
    assert_eq!(weekly_review::iso_week_label(slot), "2026-W52");
    store
        .log_ai_refusal(
            weekly_review::FEATURE_ID,
            "2026-W52",
            Some("2026-W52"),
            None,
            Some("2026-12-25T17:02:00Z"),
            "over budget",
            None,
        )
        .expect("refusal");
    let rows = store.ai_run_log().expect("rows");
    let due_at = |rows: &[ai::RunLogRow], utc: &str| {
        ai::due(&DueContext {
            feature_id: weekly_review::FEATURE_ID,
            cadence: ai::Cadence::Weekly,
            schedule: &schedule,
            local_now,
            utc_now: chrono::DateTime::parse_from_rfc3339(utc)
                .expect("utc")
                .with_timezone(&chrono::Utc),
            subject_id: None,
            rows,
            current_source_hash: Some("chunk"),
            live_pending_for_slot: false,
        })
    };
    let backoff = due_at(&rows, "2026-12-25T17:10:00Z");
    assert!(!backoff.due);
    assert_eq!(backoff.reason, OtherReason::NotDue(NotDueReason::Backoff));
    assert_eq!(
        ai::billed_attempts(&rows, weekly_review::FEATURE_ID, "2026-W52", None),
        0
    );
    assert!(due_at(&rows, "2026-12-25T17:18:00Z").due);
    assert_eq!(rows[0].outcome, RunOutcome::Refused);
    assert!(!rows[0].billed);
    assert_eq!(rows[0].accepted_at, None);
    assert_eq!(rows[0].period, "2026-W52");
    assert_eq!(rows[0].schedule_period.as_deref(), Some("2026-W52"));
    assert_eq!(rows[0].subject_id, None);
}

#[test]
fn feature_settings_declare_the_weekly_review_copy_and_controls() {
    let mut store = Store::open_in_memory().expect("store");
    let feature = ai::feature_by_id("weekly_review").expect("weekly feature");
    assert_eq!(
        feature.blurb,
        "Reviews a week of journal days by project: what moved, achievements, recurring blockers, open commitments and next week."
    );
    assert_eq!(
        feature.leaves_the_machine,
        "the week's journal days (or their complete day closes), open agenda rows due by the week's Sunday, and up to 300 page names."
    );
    assert_eq!(
        feature.default_model_hint,
        "This is the feature that benefits from a stronger model."
    );
    let keys: Vec<&str> = feature
        .settings
        .iter()
        .map(|spec| spec.key.as_str())
        .collect();
    assert_eq!(
        keys,
        vec![
            "schedule",
            "week",
            "budget_kib",
            "max_pages",
            "progress",
            "achievements",
            "recurring_blockers",
            "open_commitments",
            "next_week",
            "draft_button",
            "draft_tone",
            "max_items",
        ]
    );
    let spec = |key: &str| {
        feature
            .settings
            .iter()
            .find(|spec| spec.key == key)
            .expect("spec")
    };
    assert_eq!(spec("week").label, "Week");
    assert_eq!(
        spec("week").description,
        "Which week a manual review reads. On a Monday with nothing written yet this week, the sheet starts on Last complete week; you can change it before sending. With Confirm before sending off the run uses this setting."
    );
    assert_eq!(spec("budget_kib").label, "Input budget");
    assert_eq!(spec("budget_kib").unit.as_deref(), Some("KiB"));
    assert_eq!(spec("budget_kib").default, serde_json::json!(64));
    assert_eq!(spec("budget_kib").min, Some(16.0));
    assert_eq!(spec("budget_kib").max, Some(256.0));
    assert_eq!(spec("budget_kib").step, Some(8.0));
    assert_eq!(spec("max_pages").label, "Page names sent");
    assert_eq!(spec("max_pages").default, serde_json::json!(300));
    assert_eq!(spec("max_pages").min, Some(10.0));
    assert_eq!(spec("max_pages").max, Some(1000.0));
    assert_eq!(spec("max_pages").step, Some(25.0));
    assert_eq!(spec("draft_button").label, "Manager update draft");
    assert_eq!(
        spec("draft_button").description,
        "Offer Draft update in the review sheet."
    );
    assert_eq!(spec("draft_button").default, serde_json::json!(false));
    assert_eq!(spec("draft_tone").label, "Update tone");
    assert_eq!(
        spec("draft_tone").description,
        "Tone of the manager update draft."
    );
    assert_eq!(
        spec("draft_tone")
            .options
            .iter()
            .map(|option| (option.value.as_str(), option.label.as_str()))
            .collect::<Vec<_>>(),
        vec![("plain", "Plain"), ("formal", "Formal"), ("brief", "Brief")]
    );
    assert_eq!(spec("max_items").label, "Items per section");
    assert_eq!(spec("max_items").default, serde_json::json!(7));
    assert_eq!(spec("max_items").min, Some(1.0));
    assert_eq!(spec("max_items").max, Some(20.0));

    let settings = WeeklyReviewSettings::from_store(&store).expect("read");
    assert_eq!(settings.week, WeekSetting::Current);
    assert_eq!(settings.budget_kib, 64);
    assert_eq!(settings.max_pages, 300);
    assert!(settings.progress && settings.achievements && settings.recurring_blockers);
    assert!(settings.open_commitments && settings.next_week);
    assert!(!settings.draft_button);
    assert_eq!(settings.draft_tone, DraftTone::Plain);
    assert_eq!(settings.max_items, 7);
    let schedule = ai::settings::read_schedule(&store, "weekly_review").expect("schedule");
    assert_eq!(schedule.mode, ScheduleMode::Manual);
    assert_eq!(schedule.day, DayOfWeek::Friday);
    assert_eq!(schedule.time, "17:00");
    assert!(
        ai::settings::set_setting(&mut store, &feature_key("weekly_review", "budget_kib"), "8")
            .is_err(),
        "below the declared minimum is refused"
    );
    assert!(
        ai::settings::set_setting(
            &mut store,
            &feature_key("weekly_review", "budget_kib"),
            "72"
        )
        .is_ok()
    );
    assert!(
        ai::settings::set_setting(
            &mut store,
            &feature_key("weekly_review", "draft_tone"),
            "formal"
        )
        .is_ok()
    );
    assert_eq!(
        WeeklyReviewSettings::from_store(&store)
            .expect("read")
            .draft_tone,
        DraftTone::Formal
    );
    assert_eq!(
        weekly_review::draft_confirm_line("2026-W01", 14, "opencode.ai", "deepseek-v4.1-flash"),
        "Sending 14 selected review lines for 2026-W01 — no journal blocks — to opencode.ai · deepseek-v4.1-flash."
    );
    assert_eq!(
        weekly_review::draft_paragraphs("Achievements: A\n\nAsks: B"),
        vec!["Achievements: A".to_string(), "Asks: B".to_string()]
    );
    let lines = vec![weekly_review::DraftLine {
        text: "Shipped".to_string(),
        depth: 0,
        badge: "Achievements".to_string(),
        citations: vec!["2026-12-28".to_string()],
    }];
    let request = weekly_review::draft_request(
        ai::settings::Language::English,
        "2026-W01",
        DraftTone::Brief,
        &lines,
        "2026-12-29",
    );
    assert!(request.messages[0].content.contains("Tone: brief"));
    assert!(request.messages[1].content.contains("Shipped"));
    assert!(!request.messages[1].content.contains("journal"));
}

fn config(port: u16) -> Config {
    Config {
        base_url: format!("http://127.0.0.1:{port}"),
        endpoint: "/chat/completions".to_string(),
        model: "weekly-model".to_string(),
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
fn fake_provider_receives_scope_and_reply_writes_the_week() {
    let mut store = Store::open_in_memory().expect("store");
    store.ensure_page("LogNotes").expect("project");
    store.ensure_page("Ops").expect("ops");
    let day = store.ensure_journal_page("2026-12-22").expect("day");
    add(&mut store, day, None, "Shipped block images [[LogNotes]]");
    let ops_day = store.ensure_journal_page("2026-12-20").expect("ops day");
    let task = add(&mut store, ops_day, None, "Renew certificate");
    store
        .set_scheduled(task, Some("2026-12-27"))
        .expect("schedule");
    let week = week_range("2026-12-21");
    let today = date("2026-12-28");
    let settings = WeeklyReviewSettings::default();
    let scope = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("assemble"));
    assert_eq!(
        scope.page_names,
        vec!["LogNotes".to_string(), "Ops".to_string()]
    );
    let scope_text = scope.scope_text();
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(5));
        let raw = read_request(&mut stream);
        let body: serde_json::Value =
            serde_json::from_str(raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(""))
                .expect("json body");
        let user = body["messages"][1]["content"].as_str().unwrap_or("");
        assert!(user.contains("Shipped block images"), "{user}");
        assert!(user.contains("Renew certificate"), "{user}");
        assert!(user.contains("LogNotes"), "{user}");
        assert!(user.contains("PAGE NAMES"), "{user}");
        let reply = serde_json::json!({
            "choices": [{"message": {"content": "{\"projects\":[{\"name\":\"LogNotes\",\"progress\":[{\"text\":\"Block images shipped\",\"citations\":[\"b1\"]}],\"blocked\":[]}],\"achievements\":[],\"recurring_blockers\":[],\"open_commitments\":[],\"next_week\":[{\"text\":\"Renew cert\",\"citations\":[\"b2\"]}]}"}}]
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
        weekly_review::FEATURE_ID,
        &config(port),
        ai::Language::Auto,
        "2026-12-28",
        &scope_text,
    )
    .expect("request");
    let reply = ai::complete(&config(port), &request).expect("reply");
    let user = server.join().expect("server");
    assert!(user.contains("[b1] 2026-12-22"), "{user}");
    assert!(user.contains("[b2] 2026-12-20"), "{user}");
    let proposal = weekly_review::validate_reply(&reply, &scope, &settings).expect("proposal");
    assert_eq!(proposal.projects.len(), 1);
    assert_eq!(
        proposal.projects[0].progress[0].destinations,
        vec!["2026-12-22"]
    );
    assert_eq!(proposal.next_week[0].destinations, vec!["2026-12-20"]);
    let all: BTreeSet<usize> = (0..proposal.sheet_lines().len()).collect();
    let written = weekly_review::write_review(&mut store, "2026-W52", None, &proposal, &all, None)
        .expect("write");
    assert_eq!(
        weekly_review::week_roots(&store, "2026-W52").expect("roots"),
        vec![written.root_id]
    );
    // Record the run exactly as the worker does, with the period and weekly slot.
    let run = store
        .record_ai_run(&NewRunLog {
            feature: weekly_review::FEATURE_ID,
            period: "2026-W52",
            schedule_period: Some("2026-W52"),
            subject_id: None,
            started_at: Some("2026-12-28T10:00:00Z"),
            outcome: RunOutcome::Success,
            billed: true,
            sentence: &scope.success_sentence(),
            dropped: proposal.dropped,
            capped_output: proposal.capped_output,
            truncated_input_blocks: proposal.truncated_input.blocks,
            truncated_input_days: proposal.truncated_input.days,
            source_hash: Some(&scope.source_hash),
            output_hash: None,
        })
        .expect("run");
    store
        .accept_ai_run(run, "2026-12-28T10:05:00Z", &written.output_hash, true)
        .expect("accept");
    let row = store
        .ai_run_log()
        .expect("rows")
        .into_iter()
        .find(|row| row.id == run)
        .expect("row");
    assert_eq!(row.complete, Some(true));
    assert_eq!(row.period, "2026-W52");
    assert_eq!(row.schedule_period.as_deref(), Some("2026-W52"));
}

#[test]
fn manager_draft_is_written_only_when_included_and_defaults_to_plain_paragraphs() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-29").expect("day");
    add(&mut store, day, None, "Shipped it");
    let week = week_range("2026-12-28");
    let scope = ready(
        WeeklyScope::assemble(
            &store,
            &week,
            date("2026-12-29"),
            &WeeklyReviewSettings::default(),
        )
        .expect("scope"),
    );
    let proposal = weekly_review::validate_reply(
        r#"{"achievements":[{"text":"Shipped it","citations":["b1"]}]}"#,
        &scope,
        &WeeklyReviewSettings::default(),
    )
    .expect("valid");
    let all: BTreeSet<usize> = (0..proposal.sheet_lines().len()).collect();
    let without = weekly_review::write_review(&mut store, "2026-W53", None, &proposal, &all, None)
        .expect("write without draft");
    let page = store
        .page_by_name(weekly_review::PAGE_NAME)
        .expect("read")
        .expect("page");
    let blocks = store.page_blocks_all(page.id).expect("blocks");
    assert!(
        !blocks.iter().any(|block| block.content == "Manager update"),
        "accepting without Include writes no Manager update section"
    );
    assert_eq!(
        weekly_review::week_roots(&store, "2026-W53").expect("roots"),
        vec![without.root_id]
    );
    // A draft written with the review shares the same undo step as the review.
    let included = weekly_review::write_review(
        &mut store,
        "2026-W53",
        Some(without.root_id),
        &proposal,
        &all,
        Some("First paragraph\nsecond line\n\nSecond paragraph"),
    )
    .expect("write with draft");
    let blocks = store.page_blocks_all(page.id).expect("blocks");
    let heading = blocks
        .iter()
        .find(|block| block.content == "Manager update")
        .expect("heading");
    let paragraphs: Vec<&str> = blocks
        .iter()
        .filter(|block| block.parent_id == Some(heading.id))
        .map(|block| block.content.as_str())
        .collect();
    assert_eq!(
        paragraphs,
        vec!["First paragraph\nsecond line", "Second paragraph"]
    );
    assert!(store.undo().expect("undo"));
    assert_eq!(
        weekly_review::week_roots(&store, "2026-W53").expect("roots"),
        vec![without.root_id]
    );
    let after = store.page_blocks_all(page.id).expect("blocks");
    assert!(!after.iter().any(|block| block.content == "Manager update"));
    let _ = included;
}

#[test]
fn tier_three_prefers_recently_updated_named_pages_with_name_key_ties() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-22").expect("day");
    add(&mut store, day, None, "Week work");
    for name in ["Alpha", "Beta", "Gamma"] {
        store.ensure_page(name).expect("named page");
    }
    let zeta = store.ensure_page("Zeta").expect("zeta page");
    let zeta_block = add(&mut store, zeta, None, "zeta initial");
    std::thread::sleep(Duration::from_millis(1100));
    store
        .update_content(zeta_block, "zeta recent edit")
        .expect("touch zeta");
    let settings = WeeklyReviewSettings {
        max_pages: 3,
        ..WeeklyReviewSettings::default()
    };
    let scope = ready(
        WeeklyScope::assemble(
            &store,
            &week_range("2026-12-21"),
            date("2026-12-28"),
            &settings,
        )
        .expect("assemble"),
    );
    assert_eq!(scope.page_names_total, 4);
    assert_eq!(scope.page_names_omitted, 1);
    assert_eq!(
        scope.page_names,
        vec!["Alpha".to_string(), "Beta".to_string(), "Zeta".to_string()],
        "the most recently edited Zeta enters tier 3 and displaces alphabetical Gamma"
    );
    assert!(
        scope
            .success_sentence()
            .contains("3 page names (1 omitted)")
    );
    let logged = scope.run_log_sentence();
    assert!(logged.contains("3 page names"), "{logged}");
    assert!(
        !logged.contains("omitted"),
        "the run-log sentence never records omitted page names: {logged}"
    );
}

#[test]
fn folded_descendants_are_sent_in_weekly_scope_and_affect_the_hash() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-22").expect("day");
    add(&mut store, day, None, "Weekly parent work");
    let child = add(&mut store, day, None, "Folded child detail");
    store.indent(child).expect("indent");
    let parent = store
        .page_blocks_all(day)
        .expect("blocks")
        .into_iter()
        .find(|block| block.content == "Weekly parent work")
        .expect("parent")
        .id;
    store.set_collapsed(parent, true).expect("fold parent");
    let week = week_range("2026-12-21");
    let today = date("2026-12-28");
    let settings = WeeklyReviewSettings::default();
    let scope = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("scope"));
    assert!(scope.text.contains("Weekly parent work"), "{}", scope.text);
    assert!(
        scope.text.contains("Folded child detail"),
        "folded descendants are still read through page_blocks_all: {}",
        scope.text
    );
    let sources: Vec<&weekly_review::WeeklySource> =
        scope.days.iter().flat_map(|day| &day.sources).collect();
    assert_eq!(sources.len(), 2);
    assert_eq!(sources[0].depth, 0);
    assert_eq!(sources[1].depth, 1);
    let before = scope.source_hash.clone();
    store
        .update_content(child, "Folded child edited")
        .expect("edit folded child");
    let edited = ready(WeeklyScope::assemble(&store, &week, today, &settings).expect("scope"));
    assert!(edited.text.contains("Folded child edited"));
    assert_ne!(edited.source_hash, before);
}

#[test]
fn source_hash_covers_agenda_anchor_and_selected_page_names() {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-22").expect("day");
    add(&mut store, day, None, "Work on [[Alpha]] and [[Zeta]]");
    store.ensure_page("Alpha").expect("alpha");
    store.ensure_page("Zeta").expect("zeta");
    let settings = WeeklyReviewSettings::default();
    let week = week_range("2026-12-21");
    let tuesday = ready(
        WeeklyScope::assemble(&store, &week, date("2026-12-22"), &settings).expect("tuesday"),
    );
    let wednesday = ready(
        WeeklyScope::assemble(&store, &week, date("2026-12-23"), &settings).expect("wednesday"),
    );
    assert_eq!(tuesday.days, wednesday.days);
    assert_eq!(tuesday.agenda, wednesday.agenda);
    assert_eq!(tuesday.anchor, "2026-12-22");
    assert_eq!(wednesday.anchor, "2026-12-23");
    assert_ne!(
        tuesday.source_hash, wednesday.source_hash,
        "a changed agenda anchor changes the sent header and therefore the hash"
    );

    let one = ready(
        WeeklyScope::assemble(
            &store,
            &week,
            date("2026-12-22"),
            &WeeklyReviewSettings {
                max_pages: 1,
                ..WeeklyReviewSettings::default()
            },
        )
        .expect("one page"),
    );
    let two = ready(
        WeeklyScope::assemble(
            &store,
            &week,
            date("2026-12-22"),
            &WeeklyReviewSettings {
                max_pages: 2,
                ..WeeklyReviewSettings::default()
            },
        )
        .expect("two pages"),
    );
    assert_eq!(one.days, two.days);
    assert_eq!(one.agenda, two.agenda);
    assert_eq!(one.page_names, vec!["Alpha".to_string()]);
    assert_eq!(one.page_names_omitted, 1);
    assert_eq!(
        two.page_names,
        vec!["Alpha".to_string(), "Zeta".to_string()]
    );
    assert_ne!(
        one.source_hash, two.source_hash,
        "different selected page names change the sent scope and hash"
    );
    assert!(one.success_sentence().contains("1 page name (1 omitted)"));
    let logged = one.run_log_sentence();
    assert!(logged.contains("1 page name"), "{logged}");
    assert!(!logged.contains("omitted"), "{logged}");
}

fn draft_scope_for_test() -> (Store, WeeklyScope, WeeklyReviewSettings) {
    let mut store = Store::open_in_memory().expect("store");
    let day = store.ensure_journal_page("2026-12-22").expect("day");
    add(
        &mut store,
        day,
        None,
        "SECRET_RAW_JOURNAL_BLOCK weekly detail [[LogNotes]]",
    );
    store.ensure_page("LogNotes").expect("project");
    for name in ["Alpha", "Zeta"] {
        store.ensure_page(name).expect("candidate");
    }
    let scope = ready(
        WeeklyScope::assemble(
            &store,
            &week_range("2026-12-21"),
            date("2026-12-28"),
            &WeeklyReviewSettings::default(),
        )
        .expect("scope"),
    );
    (store, scope, WeeklyReviewSettings::default())
}

#[test]
fn weekly_payload_decode_round_trips_and_accepts() {
    let (mut store, scope, settings) = draft_scope_for_test();
    let source = scope
        .citable_blocks()
        .into_iter()
        .find(|block| block.content.contains("SECRET_RAW_JOURNAL_BLOCK"))
        .map(|block| block.source_id)
        .expect("source id");
    let reply = format!(
        r#"{{
          "achievements": [
            {{"text":"Ships","citations":["{source}"]}},
            {{"text":"Uncited drop","citations":[]}},
            {{"text":"Second","citations":["{source}"]}}
          ],
          "next_week": [{{"text":"Follow up","citations":["{source}"]}}]
        }}"#
    );
    let capped_settings = WeeklyReviewSettings {
        max_items: 1,
        max_pages: 1,
        ..settings
    };
    let scope = ready(
        WeeklyScope::assemble(
            &store,
            &week_range("2026-12-21"),
            date("2026-12-28"),
            &capped_settings,
        )
        .expect("capped scope"),
    );
    let proposal =
        weekly_review::validate_reply(&reply, &scope, &capped_settings).expect("valid reply");
    assert_eq!(proposal.dropped, 1);
    assert_eq!(proposal.capped_output, 1);
    let success_sentence = scope.success_sentence();
    assert!(success_sentence.contains("(2 omitted)"));
    let partial_notice = scope.partial_notice();
    let partial_always = scope.partial_always();
    let payload = proposal.pending_payload(
        "2026-W52",
        &success_sentence,
        &partial_notice,
        partial_always,
    );
    let decoded = weekly_review::WeeklyPayload::decode(&payload).expect("valid pending payload");
    assert_eq!(decoded.week, "2026-W52");
    assert_eq!(decoded.sentence, success_sentence);
    assert_eq!(decoded.partial_notice, partial_notice);
    assert_eq!(decoded.partial_always, partial_always);
    assert_eq!(decoded.dropped, proposal.dropped);
    assert_eq!(decoded.capped_output, proposal.capped_output);
    let decoded_proposal = decoded.proposal();
    assert_eq!(decoded_proposal.sheet_lines(), proposal.sheet_lines());
    assert_eq!(decoded_proposal.truncated_input, proposal.truncated_input);
    assert!(weekly_review::WeeklyPayload::decode("{}").is_none());
    assert!(
        weekly_review::WeeklyPayload::decode(&payload.replace("2026-W52", "not-a-week")).is_none()
    );

    let accepted: BTreeSet<usize> = (0..decoded_proposal.sheet_lines().len()).collect();
    let written = weekly_review::write_review(
        &mut store,
        "2026-W52",
        None,
        &decoded_proposal,
        &accepted,
        Some("Achievements: Decoded draft"),
    )
    .expect("write decoded review");
    let run = store
        .record_ai_run(&NewRunLog {
            feature: weekly_review::FEATURE_ID,
            period: "2026-W52",
            schedule_period: Some("2026-W52"),
            subject_id: None,
            started_at: Some("2026-12-28T10:00:00Z"),
            outcome: RunOutcome::Success,
            billed: true,
            sentence: &scope.run_log_sentence(),
            dropped: decoded.dropped,
            capped_output: decoded.capped_output,
            truncated_input_blocks: decoded.truncated_input_blocks,
            truncated_input_days: decoded.truncated_input_days,
            source_hash: Some(&scope.source_hash),
            output_hash: None,
        })
        .expect("run");
    let pending = store
        .create_ai_pending_run(&lognotes_core::NewPendingRun {
            run_id: run,
            feature: weekly_review::FEATURE_ID,
            period: "2026-W52",
            subject_id: None,
            payload: &payload,
            created_at: Some("2026-12-28T10:00:00Z"),
            expires_at: None,
        })
        .expect("pending");
    let complete = decoded_proposal.complete_with(accepted.len());
    assert!(
        !complete,
        "drops and capped items make the acceptance partial"
    );
    store
        .accept_ai_pending_run(
            pending,
            "2026-12-28T11:00:00Z",
            &written.output_hash,
            complete,
        )
        .expect("accept pending");
    assert!(store.ai_pending_runs().expect("pending").is_empty());
    let row = store
        .ai_run_log()
        .expect("rows")
        .into_iter()
        .find(|row| row.id == run)
        .expect("row");
    assert_eq!(row.accepted_at.as_deref(), Some("2026-12-28T11:00:00Z"));
    assert_eq!(row.complete, Some(false));
    assert_eq!(row.source_hash.as_deref(), Some(scope.source_hash.as_str()));
    assert_eq!(
        row.output_hash.as_deref(),
        Some(written.output_hash.as_str())
    );
    assert_eq!(row.sentence, scope.run_log_sentence());
    assert!(
        !row.sentence.contains("omitted"),
        "the run-log sentence has no omitted page names"
    );
    let page = store
        .page_of_block(written.root_id)
        .expect("written root page");
    let blocks = store.page_blocks_all(page.id).expect("blocks");
    assert!(
        blocks
            .iter()
            .any(|block| block.content == "Achievements: Decoded draft")
    );
}

#[test]
fn fake_provider_receives_checked_draft_lines_without_journal_blocks() {
    let (mut store, scope, settings) = draft_scope_for_test();
    let source = scope
        .citable_blocks()
        .into_iter()
        .find(|block| block.content.contains("SECRET_RAW_JOURNAL_BLOCK"))
        .map(|block| block.source_id)
        .expect("source");
    let reply = format!(
        r#"{{
          "achievements": [
            {{"text":"Checked win","citations":["{source}"]}},
            {{"text":"Unchecked win","citations":["{source}"]}}
          ]
        }}"#
    );
    let proposal = weekly_review::validate_reply(&reply, &scope, &settings).expect("proposal");
    let accepted: BTreeSet<usize> = [0usize].into_iter().collect();
    let lines = weekly_review::draft_lines_from_selection(&proposal, &accepted);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, "Checked win");
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let draft_reply = "Achievements: Checked win shipped\n\nAsks: Review it";
    let expected_reply = draft_reply.to_string();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(5));
        let raw = read_request(&mut stream);
        let body: serde_json::Value =
            serde_json::from_str(raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(""))
                .expect("json body");
        let user = body["messages"][1]["content"].as_str().unwrap_or("");
        assert!(user.contains("Checked win"), "selected line sent: {user}");
        assert!(
            !user.contains("Unchecked win"),
            "unchecked line not sent: {user}"
        );
        assert!(
            !user.contains("SECRET_RAW_JOURNAL_BLOCK"),
            "journal block content never leaves: {user}"
        );
        let system = body["messages"][0]["content"].as_str().unwrap_or("");
        assert!(system.contains("manager or 1:1 update"));
        let reply = serde_json::json!({
            "choices": [{"message": {"content": draft_reply}}]
        })
        .to_string();
        write!(
            &mut stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
        .expect("write draft reply");
        stream.flush().expect("flush");
    });
    let request = weekly_review::draft_request(
        ai::Language::English,
        "2026-W52",
        DraftTone::Plain,
        &lines,
        "2026-12-28",
    );
    let reply = ai::complete(&config(port), &request).expect("draft reply");
    server.join().expect("server");
    assert_eq!(reply, expected_reply);
    let all: BTreeSet<usize> = (0..proposal.sheet_lines().len()).collect();
    weekly_review::write_review(&mut store, "2026-W52", None, &proposal, &all, Some(&reply))
        .expect("write with draft");
    let page = store
        .page_by_name(weekly_review::PAGE_NAME)
        .expect("read")
        .expect("page");
    let blocks = store.page_blocks_all(page.id).expect("blocks");
    let heading = blocks
        .iter()
        .find(|block| block.content == "Manager update")
        .expect("manager heading");
    let paragraphs: Vec<&str> = blocks
        .iter()
        .filter(|block| block.parent_id == Some(heading.id))
        .map(|block| block.content.as_str())
        .collect();
    assert_eq!(
        paragraphs,
        vec!["Achievements: Checked win shipped", "Asks: Review it"]
    );
}

#[test]
fn fake_provider_budget_drop_sends_only_kept_days_in_one_request() {
    let mut store = Store::open_in_memory().expect("store");
    let d1 = store.ensure_journal_page("2026-12-21").expect("d1");
    add(
        &mut store,
        d1,
        None,
        &format!("OLDEST_{}", "a".repeat(17 * 1024)),
    );
    let d2 = store.ensure_journal_page("2026-12-22").expect("d2");
    add(&mut store, d2, None, "KEPT_DAY_TWO");
    let d3 = store.ensure_journal_page("2026-12-23").expect("d3");
    add(&mut store, d3, None, "KEPT_DAY_THREE");
    let settings = WeeklyReviewSettings {
        budget_kib: 16,
        ..WeeklyReviewSettings::default()
    };
    let scope = ready(
        WeeklyScope::assemble(
            &store,
            &week_range("2026-12-21"),
            date("2026-12-28"),
            &settings,
        )
        .expect("scope"),
    );
    assert_eq!(scope.dropped_dates, vec!["2026-12-21".to_string()]);
    assert_eq!(scope.truncated_input.days, 1);
    assert_eq!(scope.truncated_input.blocks, 1);
    let kept_source = scope
        .citable_blocks()
        .into_iter()
        .find(|block| block.content == "KEPT_DAY_TWO")
        .map(|block| block.source_id)
        .expect("kept source");
    let scope_text = scope.scope_text();
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(5));
        let raw = read_request(&mut stream);
        let body: serde_json::Value =
            serde_json::from_str(raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(""))
                .expect("json body");
        let user = body["messages"][1]["content"].as_str().unwrap_or("");
        assert!(user.contains("KEPT_DAY_TWO"), "{user}");
        assert!(user.contains("KEPT_DAY_THREE"), "{user}");
        assert!(
            !user.contains("OLDEST_"),
            "dropped oldest day not sent: {user}"
        );
        assert!(user.contains("1 oldest day dropped: 2026-12-21") == false);
        let content =
            format!(r#"{{"achievements":[{{"text":"Kept only","citations":["{kept_source}"]}}]}}"#);
        let reply = serde_json::json!({
            "choices": [{"message": {"content": content}}]
        })
        .to_string();
        write!(
            &mut stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
        .expect("write reply");
        stream.flush().expect("flush");
        // Accept a second connection would mean a second provider request, which fails the test.
        listener.set_nonblocking(true).expect("nonblocking");
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            listener.accept().is_err(),
            "exactly one provider request for a budget-dropped week"
        );
    });
    let request = ai::feature_request(
        weekly_review::FEATURE_ID,
        &config(port),
        ai::Language::Auto,
        "2026-12-28",
        &scope_text,
    )
    .expect("request");
    let reply = ai::complete(&config(port), &request).expect("reply");
    server.join().expect("server");
    let proposal = weekly_review::validate_reply(&reply, &scope, &settings).expect("proposal");
    assert_eq!(proposal.achievements[0].text, "Kept only");
}
