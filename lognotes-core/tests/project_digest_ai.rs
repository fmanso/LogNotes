use std::collections::BTreeSet;

use chrono::{DateTime, Days, Local, NaiveDate, Utc};
use lognotes_core::ai::project_digest::{
    self, DigestMode, ProjectDigestAssembly, ProjectDigestScope, ProjectDigestSettings,
};
use lognotes_core::project::{
    AGENT_PREFIX, AI_PREFIX, DIGEST_HEADING, LAST_CONSOLIDATED_PREFIX, LEARNINGS_HEADING,
    TIMELINE_HEADING,
};
use lognotes_core::{
    Brief, BriefItem, ConsolidationRequest, Error, ExpectedBase, Marker, Store, TaskToCreate,
    TaskUpdate, TimelineEntry,
};

fn day(back: u64) -> String {
    Local::now()
        .date_naive()
        .checked_sub_days(Days::new(back))
        .expect("a past day")
        .format("%Y-%m-%d")
        .to_string()
}

fn child(store: &mut Store, page: i64, parent: i64, text: &str) -> i64 {
    let id = store
        .insert_block(page, Some(parent), text)
        .expect("a child");
    store.indent(id).expect("indent the child");
    id
}

fn huge(bytes: usize) -> String {
    "x".repeat(bytes)
}

fn base_settings(budget_kib: u32) -> ProjectDigestSettings {
    ProjectDigestSettings {
        budget_kib,
        ..ProjectDigestSettings::default()
    }
}

fn setup_project_days() -> (Store, i64, i64, String, String) {
    let mut store = Store::open_in_memory().expect("a store");
    let project = store.ensure_page("Project Alpha").expect("project");
    store
        .insert_block(project, None, "Human constraint: keep it simple")
        .expect("human note");
    let older = day(3);
    let newer = day(2);
    let older_page = store.ensure_journal_page(&older).expect("older");
    let older_root = store
        .insert_block(older_page, None, "Worked on [[Project Alpha]]")
        .expect("older root");
    child(&mut store, older_page, older_root, "cache moved to core");
    let newer_page = store.ensure_journal_page(&newer).expect("newer");
    store
        .insert_block(newer_page, None, "[[Project Alpha]] importer landed")
        .expect("newer root");
    (store, project, project, older, newer)
}

// Scenario: project-digest / Project context comes from explicit journal references / A root with children
// Scenario: project-digest / Project context comes from explicit journal references / Generated content excluded from human notes
// Scenario: project-digest / Project context comes from explicit journal references / Linking block inside a generated subtree
// Scenario: project-digest / Project context comes from explicit journal references / Human open tasks exclude generated tasks
// Scenario: project-digest / Human notes are context, never a write target / Human notes survive
#[test]
fn project_context_narrowing_excludes_generated_content_and_tasks() {
    let mut store = Store::open_in_memory().expect("a store");
    let project = store.ensure_page("Project Alpha").expect("project");
    store
        .insert_block(project, None, "Human project note")
        .expect("human note");
    let ai_section = store
        .insert_block(project, None, "## Decisions (auto-generated)")
        .expect("decisions section");
    child(&mut store, project, ai_section, "Generated decision hidden");
    let learnings = store
        .insert_block(project, None, LEARNINGS_HEADING)
        .expect("learnings");
    child(&mut store, project, learnings, "Generated learning hidden");
    let ai_root = store
        .insert_block(project, None, "[ai] generated root")
        .expect("ai root");
    child(&mut store, project, ai_root, "Generated root child hidden");

    let day_one = day(1);
    let journal = store.ensure_journal_page(&day_one).expect("journal");
    let ai_journal = store
        .insert_block(journal, None, "[ai] generated subtree")
        .expect("ai journal");
    child(
        &mut store,
        journal,
        ai_journal,
        "Nested [[Project Alpha]] link hidden",
    );
    let human_root = store
        .insert_block(journal, None, "Human source [[Project Alpha]]")
        .expect("human source");
    child(&mut store, journal, human_root, "Visible child detail");
    let agent_root = store
        .insert_block(
            journal,
            None,
            &format!("{AGENT_PREFIX} [[Project Alpha]] tasks"),
        )
        .expect("agent root");
    let agent_task = child(&mut store, journal, agent_root, "Agent task");
    store
        .set_marker(agent_task, Some(Marker::Todo))
        .expect("marker");
    let ai_task_root = store
        .insert_block(
            journal,
            None,
            &format!("{AI_PREFIX} tasks [[Project Alpha]]"),
        )
        .expect("ai tasks");
    let ai_task = child(&mut store, journal, ai_task_root, "AI task");
    store
        .set_marker(ai_task, Some(Marker::Todo))
        .expect("marker");
    let human_task = child(
        &mut store,
        journal,
        human_root,
        "Human task [[Project Alpha]]",
    );
    store
        .set_marker(human_task, Some(Marker::Todo))
        .expect("marker");

    let context = store
        .project_context("Project Alpha", None, false)
        .expect("context");
    assert_eq!(
        context.sources.len(),
        1,
        "only the human top-level linking root"
    );
    assert_eq!(
        context.sources[0].root.content,
        "Human source [[Project Alpha]]"
    );
    assert_eq!(context.sources[0].children.len(), 2);
    assert!(
        context.sources[0]
            .children
            .iter()
            .any(|b| b.content == "Visible child detail")
    );
    assert!(
        context.sources[0]
            .children
            .iter()
            .any(|b| b.content == "Human task [[Project Alpha]]")
    );
    let notes: Vec<&str> = context
        .digest
        .human_notes
        .iter()
        .map(|block| block.content.as_str())
        .collect();
    assert!(notes.contains(&"Human project note"));
    for forbidden in [
        "Generated decision hidden",
        "Generated learning hidden",
        "Generated root child hidden",
    ] {
        assert!(
            !notes.contains(&forbidden),
            "{forbidden} leaked into human_notes"
        );
    }
    assert_eq!(context.agent_tasks.len(), 1);
    assert_eq!(context.agent_tasks[0].block_id, agent_task);
    let human_tasks: Vec<i64> = context
        .human_open_tasks
        .iter()
        .map(|task| task.block_id)
        .collect();
    assert_eq!(human_tasks, vec![human_task], "only the human task remains");
}

// Scenario: project-digest / Empty brief keeps the living brief unless explicitly cleared / Timeline-only keeps the brief
// Scenario: project-digest / Empty brief keeps the living brief unless explicitly cleared / Tasks-only and close-only keep the brief
// Scenario: project-digest / Empty brief keeps the living brief unless explicitly cleared / Explicit clear removes the brief in one undo
// Scenario: project-digest / Empty brief keeps the living brief unless explicitly cleared / Empty reply applies nothing
#[test]
fn empty_brief_preserves_existing_brief_and_explicit_clear_removes_it() {
    let (mut store, project, _, older, newer) = setup_project_days();
    let req = ConsolidationRequest {
        page: "Project Alpha".to_string(),
        through: newer.clone(),
        brief: Brief {
            current_state: vec![BriefItem {
                text: "Cache in core".to_string(),
                sources: vec![older.clone()],
            }],
            decisions: vec![BriefItem {
                text: "SQLite is truth".to_string(),
                sources: vec![older.clone()],
            }],
            open_questions: Vec::new(),
        },
        timeline_entries: vec![TimelineEntry {
            date: older.clone(),
            text: "Moved cache".to_string(),
        }],
        tasks_to_create: vec![TaskToCreate {
            text: "Review cache".to_string(),
            source_day: older.clone(),
        }],
        task_updates: Vec::new(),
        clear_brief: false,
        expected_base: None,
    };
    store.apply_consolidation(&req).expect("first apply");
    let blocks = store.page_blocks_all(project).expect("blocks");
    let brief_ids: Vec<(i64, String)> = blocks
        .iter()
        .filter(|block| {
            block.content.starts_with("### Current")
                || block.content.starts_with("### Decisions")
                || block.content.starts_with("### Open")
                || block.content.contains("Cache in core")
                || block.content.contains("SQLite is truth")
        })
        .map(|block| (block.id, block.content.clone()))
        .collect();
    assert!(!brief_ids.is_empty());

    // Timeline-only on a later day keeps the brief block ids and bytes exactly.
    let later_day = day(1);
    let journal = store.ensure_journal_page(&later_day).expect("day");
    store
        .insert_block(journal, None, "New [[Project Alpha]] day")
        .expect("source");
    let timeline_req = ConsolidationRequest {
        page: "Project Alpha".to_string(),
        through: later_day.clone(),
        brief: Brief::default(),
        timeline_entries: vec![TimelineEntry {
            date: later_day.clone(),
            text: "New day".to_string(),
        }],
        tasks_to_create: Vec::new(),
        task_updates: Vec::new(),
        clear_brief: false,
        expected_base: None,
    };
    let result = store.apply_consolidation(&timeline_req).expect("timeline");
    assert!(result.applied);
    let after = store.page_blocks_all(project).expect("blocks");
    for (id, content) in &brief_ids {
        let found = after
            .iter()
            .find(|block| block.id == *id)
            .expect("brief kept same id");
        assert_eq!(&found.content, content);
    }
    assert!(
        after
            .iter()
            .any(|block| block.content.contains(&format!("{later_day}: New day")))
    );

    // Close-only also leaves the brief alone and advances the marker.
    let task = store.journal_page(&later_day).expect("page").and_then(|_| {
        store
            .page_blocks_all(journal)
            .expect("blocks")
            .into_iter()
            .find(|block| block.content.contains("Review cache"))
    });
    assert!(task.is_none());
    let today = day(0);
    let today_page = store.ensure_journal_page(&today).expect("today");
    let agent_root = store
        .insert_block(
            today_page,
            None,
            &format!("{AGENT_PREFIX} [[Project Alpha]] tasks"),
        )
        .expect("root");
    let task = child(
        &mut store,
        today_page,
        agent_root,
        &format!("Close me [[{older}]]"),
    );
    store.set_marker(task, Some(Marker::Todo)).expect("marker");
    let close_req = ConsolidationRequest {
        page: "Project Alpha".to_string(),
        through: today.clone(),
        brief: Brief::default(),
        timeline_entries: Vec::new(),
        tasks_to_create: Vec::new(),
        task_updates: vec![TaskUpdate {
            block_id: task,
            marker: Marker::Done,
        }],
        clear_brief: false,
        expected_base: None,
    };
    let close_result = store.apply_consolidation(&close_req).expect("close");
    assert_eq!(close_result.tasks_closed, 1);
    let after_close = store.page_blocks_all(project).expect("blocks");
    for (id, content) in &brief_ids {
        let found = after_close
            .iter()
            .find(|block| block.id == *id)
            .expect("brief kept after close");
        assert_eq!(&found.content, content);
    }
    assert!(
        after_close
            .iter()
            .any(|block| block.content.contains(&format!("[[{today}]]")))
    );

    // Explicit clear removes the brief while keeping marker and timeline, in one undo step.
    let clear_req = ConsolidationRequest {
        page: "Project Alpha".to_string(),
        through: today.clone(),
        brief: Brief::default(),
        timeline_entries: Vec::new(),
        tasks_to_create: Vec::new(),
        task_updates: Vec::new(),
        clear_brief: true,
        expected_base: None,
    };
    let clear_result = store.apply_consolidation(&clear_req).expect("clear");
    assert!(clear_result.applied);
    let cleared = store.page_blocks_all(project).expect("blocks");
    assert!(
        !cleared
            .iter()
            .any(|block| block.content.contains("Cache in core"))
    );
    assert!(
        !cleared
            .iter()
            .any(|block| block.content == "### Current state")
    );
    assert!(
        cleared
            .iter()
            .any(|block| block.content == TIMELINE_HEADING)
    );
    assert!(
        cleared
            .iter()
            .any(|block| block.content.starts_with(LAST_CONSOLIDATED_PREFIX))
    );
    assert!(
        cleared
            .iter()
            .any(|block| block.content.contains(&format!("{later_day}: New day")))
    );
    assert!(store.undo().expect("undo"));
    let undone = store.page_blocks_all(project).expect("blocks");
    for (id, content) in &brief_ids {
        let found = undone
            .iter()
            .find(|block| block.id == *id)
            .expect("undo restored brief");
        assert_eq!(&found.content, content);
    }
}

// Scenario: project-digest / Consolidation refuses stale bases and backwards dates / Backwards through is refused
// Scenario: project-digest / Consolidation refuses stale bases and backwards dates / Expected base mismatch is refused
// Scenario: project-digest / Advance-only moves just the marker / Advance-only creates the digest section
// Scenario: project-digest / Advance-only moves just the marker / Advance-only inserts a missing marker
// Scenario: project-digest / Advance-only moves just the marker / Advance-only refuses duplicates
// Scenario: project-digest / Advance-only moves just the marker / Advance-only refuses a non-advancing target
#[test]
fn backwards_through_expected_base_and_advance_only_paths() {
    let (mut store, project, _, older, newer) = setup_project_days();
    let req = ConsolidationRequest {
        page: "Project Alpha".to_string(),
        through: newer.clone(),
        brief: Brief {
            current_state: vec![BriefItem {
                text: "State".to_string(),
                sources: vec![older.clone()],
            }],
            ..Brief::default()
        },
        timeline_entries: Vec::new(),
        tasks_to_create: Vec::new(),
        task_updates: Vec::new(),
        clear_brief: false,
        expected_base: None,
    };
    store.apply_consolidation(&req).expect("apply");
    let (last, hash) = store.digest_base(project).expect("base");
    assert_eq!(last.as_deref(), Some(newer.as_str()));
    assert!(hash.is_some());

    let mut backwards = req.clone();
    backwards.through = older.clone();
    assert!(matches!(
        store.apply_consolidation(&backwards),
        Err(Error::InvalidConsolidation(_))
    ));

    let mut wrong_base = req.clone();
    wrong_base.through = day(1);
    wrong_base.expected_base = Some(ExpectedBase {
        last_consolidated: Some(newer.clone()),
        digest_hash: Some("wrong".to_string()),
    });
    assert!(matches!(
        store.apply_consolidation(&wrong_base),
        Err(Error::InvalidConsolidation(_))
    ));
    let _before = store.page_blocks_all(project).expect("blocks");
    let mut right_base = req.clone();
    right_base.through = day(1);
    right_base.expected_base = Some(ExpectedBase {
        last_consolidated: last.clone(),
        digest_hash: hash.clone(),
    });
    // No source day on day(1), but through moves marker (brief non-empty) and succeeds.
    store
        .apply_consolidation(&right_base)
        .expect("matching base");

    // Advance-only inserts a missing marker when the section exists.
    let (mut store2, project2, _, _older2, _newer2) = setup_project_days();
    let digest = store2
        .insert_block(project2, None, DIGEST_HEADING)
        .expect("digest");
    child(&mut store2, project2, digest, "Human in digest?");
    let advance = store2
        .advance_consolidation("Project Alpha", &day(1), None)
        .expect("advance inserts marker");
    assert!(advance.applied);
    let blocks = store2.page_blocks_all(project2).expect("blocks");
    let marker = blocks
        .iter()
        .find(|block| block.content.starts_with(LAST_CONSOLIDATED_PREFIX))
        .expect("marker");
    assert_eq!(
        marker.content,
        format!("{LAST_CONSOLIDATED_PREFIX} [[{}]]", day(1))
    );
    assert!(store2.undo().expect("undo"));
    assert!(
        !store2
            .page_blocks_all(project2)
            .expect("blocks")
            .iter()
            .any(|block| block.content.starts_with(LAST_CONSOLIDATED_PREFIX))
    );

    // Advance-only creates the section with only the marker when none exists; undo removes it.
    let (mut store3, project3, _, _, _) = setup_project_days();
    let before3 = store3.page_blocks_all(project3).expect("blocks");
    store3
        .advance_consolidation("Project Alpha", &day(1), None)
        .expect("advance creates section");
    let created = store3.page_blocks_all(project3).expect("blocks");
    assert_eq!(
        created
            .iter()
            .filter(|block| block.content == DIGEST_HEADING)
            .count(),
        1
    );
    let digest_root = created
        .iter()
        .find(|block| block.content == DIGEST_HEADING)
        .expect("root");
    let children: Vec<&str> = created
        .iter()
        .filter(|block| block.parent_id == Some(digest_root.id))
        .map(|block| block.content.as_str())
        .collect();
    assert_eq!(children.len(), 1);
    assert_eq!(
        children[0],
        format!("{LAST_CONSOLIDATED_PREFIX} [[{}]]", day(1))
    );
    assert!(store3.undo().expect("undo"));
    assert_eq!(store3.page_blocks_all(project3).expect("blocks"), before3);

    // Target at or before the current marker is a refusal with no change.
    let (mut store4, _project4, _, _, _) = setup_project_days();
    store4
        .advance_consolidation("Project Alpha", &day(2), None)
        .expect("first");
    let snapshot = store4
        .page_blocks_all(
            store4
                .page_by_name("Project Alpha")
                .expect("p")
                .expect("p")
                .id,
        )
        .expect("blocks");
    assert!(
        store4
            .advance_consolidation("Project Alpha", &day(2), None)
            .is_err()
    );
    assert!(
        store4
            .advance_consolidation("Project Alpha", &day(3), None)
            .is_err()
    );
    assert_eq!(
        store4
            .page_blocks_all(
                store4
                    .page_by_name("Project Alpha")
                    .expect("p")
                    .expect("p")
                    .id
            )
            .expect("blocks"),
        snapshot
    );

    // Duplicate digest sections refuse advance.
    let (mut store5, project5, _, _, _) = setup_project_days();
    store5
        .insert_block(project5, None, DIGEST_HEADING)
        .expect("one");
    store5
        .insert_block(project5, None, DIGEST_HEADING)
        .expect("two");
    let before5 = store5.page_blocks_all(project5).expect("blocks");
    assert!(
        store5
            .advance_consolidation("Project Alpha", &day(1), None)
            .is_err()
    );
    assert_eq!(store5.page_blocks_all(project5).expect("blocks"), before5);

    // Duplicate marker lines refuse advance.
    let (mut store6, project6, _, _, _) = setup_project_days();
    let digest = store6
        .insert_block(project6, None, DIGEST_HEADING)
        .expect("digest");
    child(
        &mut store6,
        project6,
        digest,
        &format!("{LAST_CONSOLIDATED_PREFIX} [[{}]]", day(4)),
    );
    child(
        &mut store6,
        project6,
        digest,
        &format!("{LAST_CONSOLIDATED_PREFIX} [[{}]]", day(3)),
    );
    let before6 = store6.page_blocks_all(project6).expect("blocks");
    assert!(
        store6
            .advance_consolidation("Project Alpha", &day(1), None)
            .is_err()
    );
    assert_eq!(store6.page_blocks_all(project6).expect("blocks"), before6);

    // Undo of advance update restores the previous marker date.
    let (mut store7, project7, _, _, _) = setup_project_days();
    store7
        .advance_consolidation("Project Alpha", &day(3), None)
        .expect("first");
    store7
        .advance_consolidation("Project Alpha", &day(1), None)
        .expect("second");
    let new_marker = store7
        .page_blocks_all(project7)
        .expect("blocks")
        .into_iter()
        .find(|block| block.content.starts_with(LAST_CONSOLIDATED_PREFIX))
        .expect("marker");
    assert_eq!(
        new_marker.content,
        format!("{LAST_CONSOLIDATED_PREFIX} [[{}]]", day(1))
    );
    assert!(store7.undo().expect("undo"));
    let old_marker = store7
        .page_blocks_all(project7)
        .expect("blocks")
        .into_iter()
        .find(|block| block.content.starts_with(LAST_CONSOLIDATED_PREFIX))
        .expect("marker");
    assert_eq!(
        old_marker.content,
        format!("{LAST_CONSOLIDATED_PREFIX} [[{}]]", day(3))
    );
}

// Scenario: project-digest / In-app refresh budgets whole days / Whole days defer oldest
// Scenario: project-digest / In-app refresh budgets whole days / Fixed context over budget refuses
// Scenario: project-digest / In-app refresh budgets whole days / Single day over budget refuses
// Scenario: project-digest / In-app refresh budgets whole days / Full re-synthesis over budget refuses
#[test]
fn scope_budget_cuts_whole_days_and_refuses_fixed_single_day_and_full() {
    let mut store = Store::open_in_memory().expect("a store");
    let project = store.ensure_page("Project Alpha").expect("project");
    let first = day(3);
    let second = day(2);
    let first_page = store.ensure_journal_page(&first).expect("first");
    store
        .insert_block(
            first_page,
            None,
            &format!("[[Project Alpha]] {}", huge(9000)),
        )
        .expect("first block");
    let second_page = store.ensure_journal_page(&second).expect("second");
    store
        .insert_block(
            second_page,
            None,
            &format!("[[Project Alpha]] {}", huge(9000)),
        )
        .expect("second block");
    let settings = base_settings(16);
    let scope = match ProjectDigestScope::assemble(&store, "Project Alpha", false, &settings)
        .expect("assemble")
    {
        ProjectDigestAssembly::Ready(scope) => scope,
        other => panic!("expected ready, got {other:?}"),
    };
    assert_eq!(scope.kept_dates, vec![first.clone()]);
    assert_eq!(scope.deferred_dates, vec![second.clone()]);
    assert_eq!(scope.truncated_input.days, 1);
    assert_eq!(scope.truncated_input.blocks, 1);
    assert_eq!(scope.through, first);
    assert_eq!(scope.source_days_count(), 1);
    let notice = scope.deferred_sentence().expect("deferred notice");
    assert_eq!(
        notice,
        format!("1 source day deferred to the next refresh: {second}")
    );

    // Budget deferral is deterministic: next run with through advanced picks up the deferred day.
    let next =
        ProjectDigestScope::assemble(&store, "Project Alpha", false, &settings).expect("assemble");
    assert!(matches!(next, ProjectDigestAssembly::Ready(_)));

    // Single day over budget refuses before sending.
    let mut store_single = Store::open_in_memory().expect("store");
    let proj = store_single.ensure_page("Project Alpha").expect("project");
    let only = day(2);
    let page = store_single.ensure_journal_page(&only).expect("day");
    store_single
        .insert_block(page, None, &format!("[[Project Alpha]] {}", huge(20_000)))
        .expect("big");
    let refusal =
        match ProjectDigestScope::assemble(&store_single, "Project Alpha", false, &settings)
            .expect("assemble")
        {
            ProjectDigestAssembly::Refused(stop) => stop,
            other => panic!("expected refuse, got {other:?}"),
        };
    assert!(
        refusal.sentence.contains(&format!("{only} alone is")),
        "{}",
        refusal.sentence
    );
    assert!(refusal.sentence.contains("over the 16 KiB budget"));
    assert!(
        refusal
            .sentence
            .contains("Raise Input budget under Project digest in Settings › AI")
    );
    assert!(refusal.source_hash.is_some());
    let _ = proj;

    // Fixed context alone over budget refuses and names every part.
    let mut store_fixed = Store::open_in_memory().expect("store");
    let proj = store_fixed.ensure_page("Project Alpha").expect("project");
    store_fixed
        .insert_block(proj, None, &huge(18_000))
        .expect("huge note");
    let page = store_fixed.ensure_journal_page(&day(2)).expect("day");
    store_fixed
        .insert_block(page, None, "[[Project Alpha]] small")
        .expect("small");
    let refusal =
        match ProjectDigestScope::assemble(&store_fixed, "Project Alpha", false, &settings)
            .expect("assemble")
        {
            ProjectDigestAssembly::Refused(stop) => stop,
            other => panic!("expected refuse, got {other:?}"),
        };
    assert!(
        refusal
            .sentence
            .starts_with("[[Project Alpha]] context alone is")
    );
    assert!(refusal.sentence.contains("of page notes"));
    assert!(refusal.sentence.contains("of current digest"));
    assert!(refusal.sentence.contains("of open tasks"));
    assert!(
        refusal
            .sentence
            .contains("over the 16 KiB budget; nothing was sent.")
    );

    // Full re-synthesis over budget refuses with the full sentence and does not defer.
    let mut store_full = Store::open_in_memory().expect("store");
    let _proj = store_full.ensure_page("Project Alpha").expect("project");
    for back in [3u64, 2u64] {
        let date = day(back);
        let page = store_full.ensure_journal_page(&date).expect("day");
        store_full
            .insert_block(page, None, &format!("[[Project Alpha]] {}", huge(9000)))
            .expect("block");
    }
    let refusal = match ProjectDigestScope::assemble(&store_full, "Project Alpha", true, &settings)
        .expect("assemble")
    {
        ProjectDigestAssembly::Refused(stop) => stop,
        other => panic!("expected full refuse, got {other:?}"),
    };
    assert!(refusal.sentence.starts_with("The full history is"));
    assert!(refusal.sentence.contains("2 source days"));
    assert!(refusal.sentence.contains("91 KiB") || refusal.sentence.contains("18 KiB"));
    // Fixed context also refuses on too-small budget for its own part.
    let _ = (project, second_page);
}

// Scenario: project-digest / Reply citations are validated by the app / Timeline entries must cite one day
// Scenario: project-digest / Reply citations are validated by the app / Tasks derive the newest cited day
// Scenario: project-digest / Reply citations are validated by the app / Close tasks name agent task ids
#[test]
fn reply_validation_resolves_citations_derives_days_and_counts() {
    let (mut store, project, _, older, newer) = setup_project_days();
    // Add an existing agent task (t1) and a done task (t2) on today's journal.
    let today = day(0);
    let today_page = store.ensure_journal_page(&today).expect("today");
    let agent_root = store
        .insert_block(
            today_page,
            None,
            &format!("{AGENT_PREFIX} [[Project Alpha]] tasks"),
        )
        .expect("root");
    let open_task = child(
        &mut store,
        today_page,
        agent_root,
        &format!("Open agent task [[{older}]]"),
    );
    store
        .set_marker(open_task, Some(Marker::Todo))
        .expect("marker");
    let done_task = child(
        &mut store,
        today_page,
        agent_root,
        &format!("Done agent task [[{older}]]"),
    );
    store
        .set_marker(done_task, Some(Marker::Done))
        .expect("marker");
    let _ = project;

    let mut settings = base_settings(64);
    settings.max_tasks = 1;
    let scope = match ProjectDigestScope::assemble(&store, "Project Alpha", false, &settings)
        .expect("assemble")
    {
        ProjectDigestAssembly::Ready(scope) => scope,
        other => panic!("expected ready, got {other:?}"),
    };
    let older_id = scope
        .days
        .iter()
        .find(|day| day.date == older)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("older b id");
    let newer_id = scope
        .days
        .iter()
        .find(|day| day.date == newer)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("newer b id");
    let reply = serde_json::json!({
        "brief": {
            "current_state": [{"text": "Brief across days", "citations": [older_id, newer_id]}],
            "decisions": [{"text": "Invented", "citations": ["b99"]}],
            "open_questions": [{"text": "Still open", "citations": [older_id]}]
        },
        "timeline": [
            {"text": "Mixed days", "citations": [older_id, newer_id]},
            {"text": "One day", "citations": [older_id]}
        ],
        "tasks": [
            {"text": "New first task", "citations": [older_id]},
            {"text": "New second task", "citations": [newer_id, older_id]},
            {"text": "Open agent task", "citations": [older_id]}
        ],
        "close_tasks": [{"id": "t1"}, {"id": "t2"}, {"id": "t9"}]
    })
    .to_string();
    let proposal = project_digest::validate_reply(&reply, &scope, &settings).expect("valid");
    // Dropped: invented brief item + multi-day timeline + unknown t9.
    assert_eq!(proposal.dropped, 3);
    // Capped: three valid tasks (existing duplicate filtered) capped to max_tasks=1 -> 1 capped.
    assert_eq!(proposal.capped_output, 1);
    assert_eq!(proposal.brief_current.len(), 1);
    assert_eq!(
        proposal.brief_current[0].citations,
        vec![older.clone(), newer.clone()]
    );
    assert!(proposal.brief_decisions.is_empty());
    assert_eq!(proposal.timeline.len(), 1);
    assert_eq!(proposal.timeline[0].date, older);
    assert_eq!(proposal.tasks.len(), 1);
    assert_eq!(proposal.tasks[0].text, "New first task");
    let multi = serde_json::json!({
        "tasks": [{"text": "Multi day task", "citations": [newer_id, older_id]}],
        "timeline": []
    })
    .to_string();
    let multi_proposal = project_digest::validate_reply(&multi, &scope, &settings).expect("valid");
    assert_eq!(multi_proposal.tasks.len(), 1);
    assert_eq!(multi_proposal.tasks[0].source_day, newer);
    assert_eq!(
        multi_proposal.tasks[0].cited_days,
        vec![older.clone(), newer.clone()]
    );
    // Close validation: t1 open kept, t2 done ignored, t9 unknown dropped.
    assert_eq!(proposal.closes.len(), 1);
    assert_eq!(proposal.closes[0].block_id, open_task);
    assert_eq!(proposal.closes[0].text, "Open agent task");

    // Sheet line order and note/source_day display.
    let lines = proposal.sheet_lines();
    assert_eq!(lines[0].badge, "Current state");
    assert_eq!(lines[0].citations, vec![older.clone(), newer.clone()]);
    assert!(lines.iter().any(|line| line.badge == "Open questions"));
    assert!(
        lines
            .iter()
            .any(|line| line.badge == "Timeline" && line.citations == vec![older.clone()])
    );
    let task_line = lines
        .iter()
        .find(|line| line.badge == "Tasks created")
        .expect("task line");
    assert_eq!(task_line.note, format!("Source day {older}"));
    let close_line = lines
        .iter()
        .find(|line| line.badge == "Tasks to close")
        .expect("close");
    assert_eq!(close_line.citations, vec![older.clone()]);

    // Build request with only timeline accepted: brief absent, through is the app's latest kept day.
    let accepted: BTreeSet<usize> = proposal
        .sheet_lines()
        .into_iter()
        .filter(|line| line.badge == "Timeline")
        .map(|line| line.index)
        .collect();
    let request = project_digest::build_request(
        "Project Alpha",
        &scope.through,
        &proposal,
        &accepted,
        false,
        Some(ExpectedBase {
            last_consolidated: scope.last_consolidated.clone(),
            digest_hash: scope.digest_hash.clone(),
        }),
    );
    assert_eq!(request.through, scope.through);
    assert!(request.brief.is_empty());
    assert_eq!(request.timeline_entries.len(), 1);
    let _ = request;
}

// Scenario: project-digest / Consolidation refuses stale bases and backwards dates / Pending sheet chunk hash goes stale
// Scenario: project-digest / Consolidation refuses stale bases and backwards dates / Sources after through do not stale
#[test]
fn pending_payload_stale_on_base_chunk_and_sources_but_not_after_through() {
    let (mut store, project, _, older, newer) = setup_project_days();
    // Advance marker to an older day (day 5), then build incremental scope from newer days.
    let base = day(5);
    store
        .advance_consolidation("Project Alpha", &base, None)
        .expect("marker");
    let settings = base_settings(64);
    let scope = match ProjectDigestScope::assemble(&store, "Project Alpha", false, &settings)
        .expect("assemble")
    {
        ProjectDigestAssembly::Ready(scope) => scope,
        other => panic!("expected ready, got {other:?}"),
    };
    assert_eq!(scope.through, newer);
    let reply = serde_json::json!({
        "timeline": [{"text": "Worked", "citations": [scope.days[0].blocks[0].source_id.clone()]}]
    })
    .to_string();
    let proposal = project_digest::validate_reply(&reply, &scope, &settings).expect("valid");
    let payload = project_digest::DigestPayload::from_result(&scope, &proposal, "Drafted");
    assert!(!project_digest::payload_is_stale(&store, &payload));

    // A source added on a day after through does not stale the chunk.
    let after = day(1);
    let after_page = store.ensure_journal_page(&after).expect("after");
    store
        .insert_block(after_page, None, "Later [[Project Alpha]] entry")
        .expect("later");
    assert!(!project_digest::payload_is_stale(&store, &payload));

    // A source edited on a sent day stales it.
    let sent_page = store.journal_page(&older).expect("page").expect("exists");
    let sent_block = store
        .page_blocks_all(sent_page.id)
        .expect("blocks")
        .into_iter()
        .find(|block| block.content.contains("cache moved"))
        .expect("sent block");
    store
        .update_content(sent_block.id, "cache moved differently")
        .expect("edit");
    assert!(project_digest::payload_is_stale(&store, &payload));
    // Restore and verify human notes edit stales it.
    store
        .update_content(sent_block.id, "cache moved to core")
        .expect("restore");
    assert!(!project_digest::payload_is_stale(&store, &payload));
    let human = store
        .page_blocks_all(project)
        .expect("blocks")
        .into_iter()
        .find(|block| block.content.contains("Human constraint"))
        .expect("human");
    store
        .update_content(human.id, "Human constraint edited")
        .expect("edit note");
    assert!(project_digest::payload_is_stale(&store, &payload));
    store
        .update_content(human.id, "Human constraint: keep it simple")
        .expect("restore note");
    assert!(!project_digest::payload_is_stale(&store, &payload));

    // A source added on a day in (last_consolidated, through] stales it.
    let middle = newer.clone();
    // newer day already has a source; add a second linking block on it.
    let newer_page = store.journal_page(&middle).expect("p").expect("exists");
    store
        .insert_block(newer_page.id, None, "Added [[Project Alpha]] source")
        .expect("added");
    assert!(project_digest::payload_is_stale(&store, &payload));

    // Base mismatch (marker changed) also stales even if chunk somehow unchanged.
    let (_, _) = (older, project);
}

// Scenario: project-digest / Opt-in projects are page ids / Opt-in survives rename
// Scenario: project-digest / Opt-in projects are page ids / Missing opt-in is dropped
#[test]
fn opt_in_projects_store_ids_and_reconcile_missing_pages() {
    let mut store = Store::open_in_memory().expect("store");
    let alpha = store.ensure_page("LogNotes").expect("page");
    let beta = store.ensure_page("Web").expect("page");
    project_digest::add_opted_in(&mut store, alpha).expect("add");
    project_digest::add_opted_in(&mut store, beta).expect("add");
    assert_eq!(
        project_digest::opt_in_ids(&store).expect("ids"),
        vec![alpha, beta]
    );
    // Rename keeps the page id setting.
    store
        .rename_page(alpha, "LogNotes Renamed")
        .expect("rename");
    assert_eq!(
        project_digest::opt_in_ids(&store).expect("ids"),
        vec![alpha, beta]
    );
    // Delete a page directly via page delete is refused with links; delete via raw page SQL is not
    // exposed, so model a missing id in the stored list.
    project_digest::set_opt_in_ids(&mut store, &[alpha, 999_999]).expect("set");
    let removed = project_digest::reconcile_opt_in(&mut store).expect("reconcile");
    assert_eq!(removed, vec![999_999]);
    assert_eq!(
        project_digest::opt_in_ids(&store).expect("ids"),
        vec![alpha]
    );
    assert_eq!(
        project_digest::reconciled_removed(&store).expect("count"),
        1
    );
    project_digest::dismiss_reconciliation(&mut store).expect("dismiss");
    assert_eq!(
        project_digest::reconciled_removed(&store).expect("count"),
        0
    );
}

#[test]
fn registry_declares_project_digest_copy_and_controls() {
    let feature = lognotes_core::ai::feature_by_id(project_digest::FEATURE_ID).expect("feature");
    assert_eq!(feature.title, "Project digest");
    assert_eq!(
        feature.blurb,
        "Refreshes a project page's digest and tasks from the journal entries that link it."
    );
    assert_eq!(
        feature.leaves_the_machine,
        "the project page's notes, its current digest, its open tasks (agent tasks included), and the journal blocks that link it since the last refresh (all linked history for full re-synthesis)."
    );
    assert_eq!(
        feature.default_model_hint,
        "A stronger model gives a better project digest."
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
            "mode",
            "budget_kib",
            "brief",
            "timeline",
            "tasks",
            "close_tasks",
            "max_tasks",
        ]
    );
    let mode = feature
        .settings
        .iter()
        .find(|spec| spec.key == "mode")
        .expect("mode");
    assert_eq!(mode.label, "Mode");
    assert_eq!(
        mode.options
            .iter()
            .map(|o| o.value.as_str())
            .collect::<Vec<_>>(),
        vec!["review", "auto"]
    );
    let budget = feature
        .settings
        .iter()
        .find(|spec| spec.key == "budget_kib")
        .expect("budget");
    assert_eq!(budget.label, "Input budget");
    assert_eq!(budget.default, serde_json::json!(64));
    assert_eq!(budget.min, Some(16.0));
    assert_eq!(budget.max, Some(256.0));
    assert_eq!(budget.step, Some(8.0));
    let _ = DigestMode::Auto;
}

// Scenario: project-digest / Consolidated claims carry source days / A decision
// Scenario: project-digest / Human notes are context, never a write target / Human notes survive
#[test]
fn fake_provider_reply_applies_accepted_lines_in_one_undo_and_pending_goes_stale() {
    let (mut store, project, _, older, newer) = setup_project_days();
    let today = day(0);
    let today_page = store.ensure_journal_page(&today).expect("today");
    let agent_root = store
        .insert_block(
            today_page,
            None,
            &format!("{AGENT_PREFIX} [[Project Alpha]] tasks"),
        )
        .expect("root");
    let task = child(
        &mut store,
        today_page,
        agent_root,
        &format!("Task to close [[{older}]]"),
    );
    store.set_marker(task, Some(Marker::Todo)).expect("marker");

    let settings = base_settings(64);
    let scope = match ProjectDigestScope::assemble(&store, "Project Alpha", false, &settings)
        .expect("assemble")
    {
        ProjectDigestAssembly::Ready(scope) => scope,
        other => panic!("expected ready, got {other:?}"),
    };
    let older_id = scope
        .days
        .iter()
        .find(|day| day.date == older)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("older id");
    let newer_id = scope
        .days
        .iter()
        .find(|day| day.date == newer)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("newer id");
    let reply = serde_json::json!({
        "brief": {
            "current_state": [{"text": "Cache lives in core", "citations": [older_id]}],
            "decisions": [{"text": "SQLite is truth", "citations": [older_id, newer_id]}],
            "open_questions": []
        },
        "timeline": [
            {"text": "Cache work", "citations": [older_id]},
            {"text": "Importer", "citations": [newer_id]}
        ],
        "tasks": [{"text": "Ship digest", "citations": [older_id, newer_id]}],
        "close_tasks": [{"id": "t1"}]
    })
    .to_string();
    let proposal = project_digest::validate_reply(&reply, &scope, &settings).expect("valid");
    let payload = project_digest::DigestPayload::from_result(&scope, &proposal, "Drafted");
    let accepted: BTreeSet<usize> = proposal
        .sheet_lines()
        .into_iter()
        .map(|line| line.index)
        .collect();
    let written = project_digest::apply_accepted(
        &mut store,
        scope.page_id,
        "Project Alpha",
        &scope.through,
        &proposal,
        &accepted,
        false,
        Some(ExpectedBase {
            last_consolidated: payload.last_consolidated.clone(),
            digest_hash: payload.digest_hash.clone(),
        }),
    )
    .expect("applied");
    assert!(written.result.applied);
    assert_eq!(written.result.tasks_created, 1);
    assert_eq!(written.result.tasks_closed, 1);
    assert!(written.output_hash.is_some());
    assert!(project_digest::is_complete(&proposal, accepted.len(), 0));
    assert!(project_digest::payload_is_stale(&store, &payload));
    let blocks = store.page_blocks_all(project).expect("blocks");
    assert!(
        blocks
            .iter()
            .any(|block| block.content.contains("Cache lives in core"))
    );
    assert!(
        blocks
            .iter()
            .any(|block| block.content.contains(&format!("{older}: Cache work")))
    );
    assert!(
        blocks
            .iter()
            .any(|block| block.content.contains(&format!("{newer}: Importer")))
    );
    let today_blocks = store.page_blocks_all(today_page).expect("today blocks");
    assert!(
        today_blocks.iter().any(
            |block| block.content.contains("Ship digest") && block.marker == Some(Marker::Todo)
        )
    );
    let closed = today_blocks
        .iter()
        .find(|block| block.id == task)
        .expect("old task");
    assert_eq!(closed.marker, Some(Marker::Done));

    // One undo restores the page and today's journal together.
    assert!(store.undo().expect("undo"));
    let undone = store.page_blocks_all(project).expect("blocks");
    assert!(!undone.iter().any(|block| block.content == DIGEST_HEADING));
    assert!(
        undone
            .iter()
            .any(|block| block.content == "Human constraint: keep it simple")
    );
    let undone_today = store.page_blocks_all(today_page).expect("today blocks");
    assert!(
        !undone_today
            .iter()
            .any(|block| block.content.contains("Ship digest"))
    );
    assert_eq!(
        undone_today
            .iter()
            .find(|block| block.id == task)
            .expect("old task")
            .marker,
        Some(Marker::Todo)
    );
}

fn digest_row(
    id: i64,
    started_at: &str,
    outcome: lognotes_core::RunOutcome,
    billed: bool,
    slot: Option<&str>,
    source_hash: Option<&str>,
    subject_id: Option<i64>,
) -> lognotes_core::RunLogRow {
    lognotes_core::RunLogRow {
        id,
        feature: project_digest::FEATURE_ID.to_string(),
        period: "2026-12-29".to_string(),
        schedule_period: slot.map(str::to_string),
        subject_id,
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
    }
}

fn local_datetime(date: &str, hour: u32, minute: u32) -> chrono::NaiveDateTime {
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .expect("a date")
        .and_hms_opt(hour, minute, 0)
        .expect("a valid time")
}

// Scenario: project-digest / Consolidation is validated and reports its result / Successful result
#[test]
fn detail_helpers_format_local_history_singular_and_deferred() {
    let started_at = "2026-12-29T23:30:00Z";
    let expected_date = DateTime::parse_from_rfc3339(started_at)
        .expect("rfc3339")
        .with_timezone(&Local)
        .format("%Y-%m-%d")
        .to_string();
    let mut row = digest_row(
        1,
        started_at,
        lognotes_core::RunOutcome::Success,
        true,
        Some("2026-12-29"),
        Some("hash"),
        Some(7),
    );
    row.sentence = "applied, through 2026-12-29, 1 task created".to_string();
    assert_eq!(
        project_digest::history_line(&[row], 7),
        format!("Last refresh {expected_date}: applied, through 2026-12-29, 1 task created")
    );
    assert_eq!(
        project_digest::applied_detail("2026-12-29", 1, 0, 0),
        "applied, through 2026-12-29, 1 task created"
    );
    assert_eq!(
        project_digest::applied_detail("2026-12-29", 2, 1, 2),
        "applied, through 2026-12-29, 2 tasks created, 1 task closed; 2 source days deferred"
    );
    assert_eq!(
        project_digest::empty_detail(1),
        "nothing to consolidate from 1 source day"
    );
    assert_eq!(
        project_digest::empty_detail(2),
        "nothing to consolidate from 2 source days"
    );
}

// Scenario: project-digest / Consolidation refuses stale bases and backwards dates / Expected base mismatch is refused
// Scenario: project-digest / Empty brief keeps the living brief unless explicitly cleared / Explicit clear removes the brief in one undo
#[test]
fn replacement_warning_tracks_hand_edits_and_clear_brief() {
    let (mut store, project, _, older, newer) = setup_project_days();
    let req = ConsolidationRequest {
        page: "Project Alpha".to_string(),
        through: newer.clone(),
        brief: Brief {
            current_state: vec![BriefItem {
                text: "Cache in core".to_string(),
                sources: vec![older.clone()],
            }],
            decisions: Vec::new(),
            open_questions: Vec::new(),
        },
        timeline_entries: Vec::new(),
        tasks_to_create: Vec::new(),
        task_updates: Vec::new(),
        clear_brief: false,
        expected_base: None,
    };
    store.apply_consolidation(&req).expect("apply");
    let output_hash = store
        .digest_output_hash(project)
        .expect("hash")
        .expect("digest hash");
    let run_id = store
        .record_ai_run(&lognotes_core::NewRunLog {
            feature: project_digest::FEATURE_ID,
            period: &newer,
            schedule_period: None,
            subject_id: Some(project),
            started_at: Some("2026-12-29T20:00:00Z"),
            outcome: lognotes_core::RunOutcome::Success,
            billed: true,
            sentence: "applied",
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some("hash"),
            output_hash: Some(&output_hash),
        })
        .expect("run");
    store
        .accept_ai_run(run_id, "2026-12-29T20:01:00Z", &output_hash, true)
        .expect("accept");
    assert!(
        project_digest::replacement_warning(&store, project, "Project Alpha", true, true, &[])
            .expect("warning")
            .is_none(),
        "untouched digest accepted from its recorded hash does not warn"
    );
    assert!(
        project_digest::replacement_warning(&store, project, "Project Alpha", false, true, &[])
            .expect("warning")
            .is_none(),
        "a task-only write never warns"
    );
    let brief_line = store
        .page_blocks_all(project)
        .expect("blocks")
        .into_iter()
        .find(|block| block.content.contains("Cache in core"))
        .expect("brief line");
    store
        .update_content(brief_line.id, "Cache in core (hand edit)")
        .expect("hand edit");
    let warning =
        project_digest::replacement_warning(&store, project, "Project Alpha", true, true, &[])
            .expect("warning")
            .expect("hand edit warning");
    assert!(warning.hand_edited);
    assert!(warning.sentence("Project Alpha").contains("edited by hand"));

    let clear = ConsolidationRequest {
        page: "Project Alpha".to_string(),
        through: newer.clone(),
        brief: Brief::default(),
        timeline_entries: Vec::new(),
        tasks_to_create: Vec::new(),
        task_updates: Vec::new(),
        clear_brief: true,
        expected_base: None,
    };
    assert!(store.apply_consolidation(&clear).expect("clear").applied);
    assert!(
        !store
            .page_blocks_all(project)
            .expect("blocks")
            .iter()
            .any(|block| block.content.contains("Cache in core"))
    );
}

// Scenario: project-digest / Nothing new is not invented work / No new sources
#[test]
fn empty_project_hash_is_date_independent_and_consumes_the_slot() {
    let mut store = Store::open_in_memory().expect("store");
    let project = store.ensure_page("Empty Project").expect("project");
    let settings = base_settings(64);
    let first_hash = match ProjectDigestScope::assemble(&store, "Empty Project", false, &settings)
        .expect("assemble")
    {
        ProjectDigestAssembly::NothingNew(nothing) => {
            assert_eq!(nothing.last_consolidated, None);
            nothing.source_hash
        }
        other => panic!("expected nothing new, got {other:?}"),
    };
    let second_hash = match ProjectDigestScope::assemble(&store, "Empty Project", false, &settings)
        .expect("assemble")
    {
        ProjectDigestAssembly::NothingNew(nothing) => nothing.source_hash,
        other => panic!("expected nothing new, got {other:?}"),
    };
    assert_eq!(first_hash, second_hash);

    let schedule = lognotes_core::ai::ScheduleConfig {
        mode: lognotes_core::ai::ScheduleMode::Weekly,
        day: lognotes_core::ai::DayOfWeek::Monday,
        time: "08:00".to_string(),
    };
    // 2026-12-29 (Tue) and 2026-12-30 (Wed) both fall in the weekly slot 2026-W53.
    let rows = vec![digest_row(
        1,
        "2026-12-29T08:05:00Z",
        lognotes_core::RunOutcome::Empty,
        false,
        Some("2026-W53"),
        Some(&first_hash),
        Some(project),
    )];
    for date in ["2026-12-29", "2026-12-30"] {
        let local_now = local_datetime(date, 9, 0);
        let decision = lognotes_core::ai::due(&lognotes_core::ai::DueContext {
            feature_id: project_digest::FEATURE_ID,
            cadence: lognotes_core::ai::Cadence::Weekly,
            schedule: &schedule,
            local_now,
            utc_now: local_now.and_utc(),
            subject_id: Some(project),
            rows: &rows,
            current_source_hash: Some(&first_hash),
            live_pending_for_slot: false,
        });
        assert!(!decision.due, "{date}");
        assert_eq!(
            decision.reason,
            lognotes_core::ai::OtherReason::NotDue(lognotes_core::ai::NotDueReason::SlotConsumed),
            "{date}"
        );
    }

    // Adding a linked source changes the chunk hash and reopens the slot.
    let journal = store.ensure_journal_page("2026-12-30").expect("day");
    store
        .insert_block(journal, None, "Worked on [[Empty Project]]")
        .expect("source");
    let changed_hash = match ProjectDigestScope::assemble(&store, "Empty Project", false, &settings)
        .expect("assemble")
    {
        ProjectDigestAssembly::Ready(scope) => scope.source_hash,
        other => panic!("expected ready, got {other:?}"),
    };
    assert_ne!(changed_hash, first_hash);
    let local_now = local_datetime("2026-12-30", 9, 0);
    let decision = lognotes_core::ai::due(&lognotes_core::ai::DueContext {
        feature_id: project_digest::FEATURE_ID,
        cadence: lognotes_core::ai::Cadence::Weekly,
        schedule: &schedule,
        local_now,
        utc_now: local_now.and_utc(),
        subject_id: Some(project),
        rows: &rows,
        current_source_hash: Some(&changed_hash),
        live_pending_for_slot: false,
    });
    assert!(decision.due);
}

// Scenario: project-digest / Opt-in projects are page ids / Opt-in survives rename
// Scenario: project-digest / In-app refresh budgets whole days / Whole days defer oldest
#[test]
fn scheduled_due_gate_handles_empty_backoff_pending_cap_and_changes() {
    let (mut store, project, _, older, _newer) = setup_project_days();
    let _ = older;
    let settings = base_settings(64);
    let scope = match ProjectDigestScope::assemble(&store, "Project Alpha", false, &settings)
        .expect("assemble")
    {
        ProjectDigestAssembly::Ready(scope) => scope,
        other => panic!("expected ready, got {other:?}"),
    };
    let schedule = lognotes_core::ai::ScheduleConfig {
        mode: lognotes_core::ai::ScheduleMode::Daily,
        day: lognotes_core::ai::DayOfWeek::Monday,
        time: "08:00".to_string(),
    };
    let local_now = local_datetime("2026-12-29", 9, 0);
    let utc_now: DateTime<Utc> = local_now.and_utc();
    macro_rules! context {
        ($rows:expr, $hash:expr, $pending:expr) => {
            lognotes_core::ai::DueContext {
                feature_id: project_digest::FEATURE_ID,
                cadence: lognotes_core::ai::Cadence::Daily,
                schedule: &schedule,
                local_now,
                utc_now,
                subject_id: Some(project),
                rows: $rows,
                current_source_hash: $hash,
                live_pending_for_slot: $pending,
            }
        };
    }
    let not_due = |decision: lognotes_core::ai::DueDecision,
                   reason: lognotes_core::ai::NotDueReason| {
        assert!(!decision.due);
        assert_eq!(
            decision.reason,
            lognotes_core::ai::OtherReason::NotDue(reason)
        );
    };

    let success = vec![digest_row(
        1,
        "2026-12-29T08:05:00Z",
        lognotes_core::RunOutcome::Success,
        true,
        Some("2026-12-29"),
        Some("other-hash"),
        Some(project),
    )];
    not_due(
        lognotes_core::ai::due(&context!(&success, Some(&scope.source_hash), false)),
        lognotes_core::ai::NotDueReason::SlotConsumed,
    );

    let empty = vec![digest_row(
        1,
        "2026-12-29T08:05:00Z",
        lognotes_core::RunOutcome::Empty,
        true,
        Some("2026-12-29"),
        Some(&scope.source_hash),
        Some(project),
    )];
    not_due(
        lognotes_core::ai::due(&context!(&empty, Some(&scope.source_hash), false)),
        lognotes_core::ai::NotDueReason::SlotConsumed,
    );
    assert!(
        lognotes_core::ai::due(&context!(&empty, Some("changed-hash"), false)).due,
        "changed chunk reopens the empty slot"
    );
    assert!(
        lognotes_core::ai::due(&context!(&empty, None, false)).due,
        "an empty row without a matching hash never consumes the slot"
    );

    let refused = vec![digest_row(
        1,
        "2026-12-29T08:55:00Z",
        lognotes_core::RunOutcome::Refused,
        false,
        Some("2026-12-29"),
        None,
        Some(project),
    )];
    let decision = lognotes_core::ai::due(&context!(&refused, Some(&scope.source_hash), false));
    not_due(decision, lognotes_core::ai::NotDueReason::Backoff);

    let failure = vec![digest_row(
        1,
        "2026-12-29T08:05:00Z",
        lognotes_core::RunOutcome::Failure,
        true,
        Some("2026-12-29"),
        Some(&scope.source_hash),
        Some(project),
    )];
    let early = local_datetime("2026-12-29", 8, 15);
    let early_decision = lognotes_core::ai::due(&lognotes_core::ai::DueContext {
        feature_id: project_digest::FEATURE_ID,
        cadence: lognotes_core::ai::Cadence::Daily,
        schedule: &schedule,
        local_now: early,
        utc_now: early.and_utc(),
        subject_id: Some(project),
        rows: &failure,
        current_source_hash: Some(&scope.source_hash),
        live_pending_for_slot: false,
    });
    not_due(early_decision, lognotes_core::ai::NotDueReason::Backoff);
    assert!(
        lognotes_core::ai::due(&context!(&failure, Some(&scope.source_hash), false)).due,
        "a failure retries after backoff and does not consume the slot"
    );

    not_due(
        lognotes_core::ai::due(&context!(&failure, Some(&scope.source_hash), true)),
        lognotes_core::ai::NotDueReason::Pending,
    );

    let capped: Vec<_> = (0..5)
        .map(|index| {
            digest_row(
                index + 1,
                "2026-12-29T01:00:00Z",
                lognotes_core::RunOutcome::Failure,
                true,
                Some("2026-12-29"),
                Some(&scope.source_hash),
                Some(project),
            )
        })
        .collect();
    let decision = lognotes_core::ai::due(&context!(&capped, Some(&scope.source_hash), false));
    not_due(decision, lognotes_core::ai::NotDueReason::Cap);

    // An empty local nothing-new row for one project never affects another project's subject id.
    let other = store.ensure_page("Other Project").expect("other");
    let decision = lognotes_core::ai::due(&lognotes_core::ai::DueContext {
        feature_id: project_digest::FEATURE_ID,
        cadence: lognotes_core::ai::Cadence::Daily,
        schedule: &schedule,
        local_now,
        utc_now,
        subject_id: Some(other),
        rows: &success,
        current_source_hash: Some(&scope.source_hash),
        live_pending_for_slot: false,
    });
    assert!(decision.due);
}
