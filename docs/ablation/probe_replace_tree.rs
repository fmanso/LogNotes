use lognotes_core::{
    Error, MAX_DEPTH, MAX_NODES, Marker, NewBlock, ReferenceKind, ReplaceBlock, Store,
};

fn store() -> Store {
    Store::open_in_memory().expect("in-memory store")
}

fn node(text: &str) -> NewBlock {
    NewBlock {
        text: text.to_string(),
        marker: None,
        scheduled_date: None,
        children: Vec::new(),
    }
}

fn seed(store: &mut Store) -> (i64, i64) {
    let page = store.ensure_journal_page("2026-04-13").unwrap();
    let before = store.insert_block(page, None, "before").unwrap();
    let source = store.insert_block(page, Some(before), "messy paragraph").unwrap();
    store.insert_block(page, Some(source), "after").unwrap();
    (page, source)
}

fn contents(store: &Store, page: i64) -> Vec<String> {
    store
        .page_blocks(page)
        .unwrap()
        .into_iter()
        .map(|block| block.content)
        .collect()
}

fn depths(store: &Store, page: i64) -> Vec<u32> {
    store
        .page_blocks(page)
        .unwrap()
        .into_iter()
        .map(|block| block.depth)
        .collect()
}

fn replace(
    store: &mut Store,
    block_id: i64,
    base_content: &str,
    roots: Vec<NewBlock>,
) -> Result<lognotes_core::Replaced, Error> {
    store.replace_block_with_tree(&ReplaceBlock {
        block_id,
        base_content: base_content.to_string(),
        roots,
    })
}

fn proposal() -> Vec<NewBlock> {
    vec![
        NewBlock {
            text: "call the dentist".to_string(),
            marker: Some(Marker::Todo),
            scheduled_date: None,
            children: Vec::new(),
        },
        NewBlock {
            text: "ship 0.2".to_string(),
            marker: Some(Marker::Todo),
            scheduled_date: Some("2026-12-04".to_string()),
            children: vec![node("write the notes")],
        },
    ]
}

#[test]
fn replaces_in_place_in_order_and_nests() {
    let mut store = store();
    let (page, source) = seed(&mut store);

    let result = replace(&mut store, source, "messy paragraph", proposal()).unwrap();

    assert_eq!(result.block_id, source);
    assert_eq!(result.inserted, 3);
    assert_eq!(
        contents(&store, page),
        ["before", "call the dentist", "ship 0.2", "write the notes", "after"]
    );
    assert_eq!(depths(&store, page), [0, 0, 0, 1, 0]);

    let rows = store.page_blocks(page).unwrap();
    assert_eq!(rows[1].id, result.first_id.expect("first root id"));
    assert_eq!(rows[1].marker, Some(Marker::Todo));
    assert_eq!(rows[2].scheduled_date.as_deref(), Some("2026-12-04"));
    assert_eq!(rows[3].parent_id, Some(rows[2].id));
}

#[test]
fn one_undo_restores_the_source_and_redo_reapplies() {
    let mut store = store();
    let (page, source) = seed(&mut store);
    replace(&mut store, source, "messy paragraph", proposal()).unwrap();

    assert!(store.undo().unwrap());
    let rows = store.page_blocks(page).unwrap();
    assert_eq!(
        rows.iter().map(|b| b.content.as_str()).collect::<Vec<_>>(),
        ["before", "messy paragraph", "after"]
    );
    assert_eq!(rows[1].id, source, "undo restores the same row, not a copy");

    assert!(store.redo().unwrap());
    assert_eq!(
        contents(&store, page),
        ["before", "call the dentist", "ship 0.2", "write the notes", "after"]
    );
}

#[test]
fn refuses_a_source_that_changed_under_the_proposal() {
    let mut store = store();
    let (page, source) = seed(&mut store);

    let error = replace(&mut store, source, "an older draft", proposal()).unwrap_err();
    match error {
        Error::BlockChanged { current } => assert_eq!(current, "messy paragraph"),
        other => panic!("expected BlockChanged, got {other:?}"),
    }
    assert_eq!(contents(&store, page), ["before", "messy paragraph", "after"]);
}

#[test]
fn refuses_a_source_with_children() {
    let mut store = store();
    let (page, source) = seed(&mut store);
    let child = store.insert_block(page, Some(source), "child").unwrap();
    store.indent(child).unwrap();

    let error = replace(&mut store, source, "messy paragraph", proposal()).unwrap_err();
    match error {
        Error::HasChildren(count) => assert_eq!(count, 1),
        other => panic!("expected HasChildren, got {other:?}"),
    }
    assert_eq!(
        contents(&store, page),
        ["before", "messy paragraph", "child", "after"]
    );
}

#[test]
fn refuses_an_empty_or_blank_tree() {
    let mut store = store();
    let (page, source) = seed(&mut store);

    assert!(replace(&mut store, source, "messy paragraph", Vec::new()).is_err());
    assert!(replace(&mut store, source, "messy paragraph", vec![node("   ")]).is_err());
    assert_eq!(contents(&store, page), ["before", "messy paragraph", "after"]);
}

#[test]
fn refuses_a_bad_date_or_an_oversized_tree() {
    let mut store = store();
    let (page, source) = seed(&mut store);

    let bad_date = NewBlock {
        text: "dated".to_string(),
        marker: None,
        scheduled_date: Some("2026-4-3".to_string()),
        children: Vec::new(),
    };
    assert!(replace(&mut store, source, "messy paragraph", vec![bad_date]).is_err());

    let mut too_deep = node("0");
    for level in 1..=MAX_DEPTH + 1 {
        too_deep = NewBlock {
            text: level.to_string(),
            marker: None,
            scheduled_date: None,
            children: vec![too_deep],
        };
    }
    assert!(replace(&mut store, source, "messy paragraph", vec![too_deep]).is_err());

    let too_many: Vec<NewBlock> = (0..=MAX_NODES).map(|i| node(&i.to_string())).collect();
    assert!(replace(&mut store, source, "messy paragraph", too_many).is_err());

    assert_eq!(contents(&store, page), ["before", "messy paragraph", "after"]);
}

#[test]
fn new_text_is_indexed_as_a_link() {
    let mut store = store();
    let (_, source) = seed(&mut store);
    let project = store.ensure_page("Project Alpha").unwrap();

    replace(
        &mut store,
        source,
        "messy paragraph",
        vec![node("Worked on [[Project Alpha]] with Ana")],
    )
    .unwrap();

    let references = store.references(project).unwrap();
    assert_eq!(references.len(), 1);
    assert_eq!(references[0].kind, ReferenceKind::Linked);
    assert_eq!(references[0].block.content, "Worked on [[Project Alpha]] with Ana");
}

#[test]
fn an_unchanged_block_is_not_touched_by_a_refused_write() {
    let mut store = store();
    let (page, source) = seed(&mut store);
    let before = contents(&store, page);

    for roots in [Vec::new(), vec![node("")]] {
        let _ = replace(&mut store, source, "messy paragraph", roots);
        assert_eq!(contents(&store, page), before);
    }
}
