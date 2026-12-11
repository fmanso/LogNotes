//! Completion candidates: the ranking and limit the `[[` and `#` menus paint, decided in core.

use lognotes_core::Store;
use lognotes_core::markdown::CompletionKind;

fn store() -> Store {
    Store::open_in_memory().expect("in-memory store")
}

// Scenario: link-authoring / Completion ranking and limit live in core / Levels before recency
#[test]
fn exact_then_prefix_then_substring_beat_recency() {
    let mut store = store();
    let exact = store.ensure_page("Alp").expect("store.ensure_page");
    let substring = store.ensure_page("Scalpel").expect("store.ensure_page");
    let prefix_recent = store.ensure_page("Alpine").expect("store.ensure_page");
    store.ensure_page("Alps").expect("store.ensure_page");

    // The substring match is opened after the exact one, and the recent prefix last of all:
    // levels still lead, and recency only orders inside the prefix level.
    store.record_visit(exact).expect("store.record_visit");
    store.record_visit(substring).expect("store.record_visit");
    store
        .record_visit(prefix_recent)
        .expect("store.record_visit");

    let found = store
        .completion_candidates("alp", CompletionKind::Link, 8)
        .expect("store.completion_candidates");

    assert_eq!(found.names, ["Alp", "Alpine", "Alps", "Scalpel"]);
    assert_eq!(found.total, 4);
}

// Scenario: link-authoring / Completion ranking and limit live in core / Recency inside a level
#[test]
fn the_more_recent_prefix_wins_over_alphabetical_order() {
    let mut store = store();
    let alphabetical_first = store.ensure_page("Zappar").expect("store.ensure_page");
    let recent = store.ensure_page("Zapzoo").expect("store.ensure_page");

    store
        .record_visit(alphabetical_first)
        .expect("store.record_visit");
    store.record_visit(recent).expect("store.record_visit");

    let found = store
        .completion_candidates("zap", CompletionKind::Link, 8)
        .expect("store.completion_candidates");

    assert_eq!(found.names, ["Zapzoo", "Zappar"]);
}

// Scenario: link-authoring / Completion ranking and limit live in core / An empty query leads with recency
#[test]
fn an_empty_query_ranks_by_recency_then_name() {
    let mut store = store();
    store.ensure_page("Never").expect("store.ensure_page");
    let older = store.ensure_page("Older").expect("store.ensure_page");
    let newer = store.ensure_page("Newer").expect("store.ensure_page");

    store.record_visit(older).expect("store.record_visit");
    store.record_visit(newer).expect("store.record_visit");

    let found = store
        .completion_candidates("", CompletionKind::Link, 8)
        .expect("store.completion_candidates");

    assert_eq!(found.names, ["Newer", "Older", "Never"]);
}

// Scenario: link-authoring / Completion ranking and limit live in core / More than the limit
#[test]
fn the_limit_caps_the_names_but_not_the_total() {
    let mut store = store();
    for index in 1..=10 {
        store
            .ensure_page(&format!("Limit{index:02}"))
            .expect("store.ensure_page");
    }

    let found = store
        .completion_candidates("limit", CompletionKind::Link, 8)
        .expect("store.completion_candidates");

    assert_eq!(found.total, 10);
    assert_eq!(found.names.len(), 8);
    assert_eq!(found.names.first().expect("a first name"), "Limit01");
    assert_eq!(found.names.last().expect("a last name"), "Limit08");
}

// Scenario: link-authoring / Typing `#` opens tag completion / Only single-token names
// Scenario: link-authoring / Typing `#` opens tag completion / Written day as a tag
#[test]
fn tags_only_offer_names_writable_as_one_token() {
    let mut store = store();
    store.ensure_page("Two Words").expect("store.ensure_page");
    store.ensure_page("OneWord").expect("store.ensure_page");
    store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");

    let tags = store
        .completion_candidates("", CompletionKind::Tag, 8)
        .expect("store.completion_candidates");
    assert_eq!(tags.names, ["2026-04-13", "OneWord"]);
    assert_eq!(tags.total, 2);

    let links = store
        .completion_candidates("two", CompletionKind::Link, 8)
        .expect("store.completion_candidates");
    assert_eq!(links.names, ["Two Words"]);
}

// Scenario: link-authoring / Typing `[[` opens page completion / Written days are offered
#[test]
fn written_days_are_link_candidates() {
    let mut store = store();
    store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");

    let found = store
        .completion_candidates("2026-04", CompletionKind::Link, 8)
        .expect("store.completion_candidates");

    assert_eq!(found.names, ["2026-04-13"]);
}

#[test]
fn matching_is_case_insensitive() {
    let mut store = store();
    store.ensure_page("MiXed").expect("store.ensure_page");

    let found = store
        .completion_candidates("MIXED", CompletionKind::Link, 8)
        .expect("store.completion_candidates");

    assert_eq!(found.names, ["MiXed"]);
    assert_eq!(found.total, 1);
}
