//! Extracted from `journal.rs` (agent-efficiency split): same code, smaller file to read
//! and recompile around. Items are `pub(super)`; `super` re-exports them for existing call sites.

use super::*;

/// A folder as a `file://` URL, so QML can hand it to the system's file manager.
pub(super) fn url_of(path: &Path) -> QString {
    QString::from(
        QUrl::from_local_file(&QString::from(path.to_string_lossy().as_ref()))
            .to_string()
            .to_string()
            .as_str(),
    )
}

pub(super) fn page_names_list(json: &str) -> Vec<String> {
    serde_json::from_str(json).unwrap_or_default()
}

/// The backups there are, newest first, as `[{"name": "…", "bytes": 1234}]`.
pub(super) fn page_names_json(store: &Store) -> String {
    let pages = store.pages().unwrap_or_default();
    let mut out = String::from("[");
    for (index, page) in pages.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(&page.name));
    }
    out.push(']');
    out
}

/// The board pages' names as JSON, in name order.
pub(super) fn board_names_json(store: &Store) -> String {
    let names = store.board_names().unwrap_or_default();
    let mut out = String::from("[");
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(name));
    }
    out.push(']');
    out
}

pub(super) fn backups_json() -> String {
    let copies = DATABASE_PATH
        .get()
        .map(|database| crate::backup::copies(&crate::backup::directory(database)))
        .unwrap_or_default();

    let mut out = String::from("[");
    for (index, copy) in copies.iter().rev().enumerate() {
        let Some(name) = copy.path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let bytes = std::fs::metadata(&copy.path)
            .map(|meta| meta.len())
            .unwrap_or(0);
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"name\": \"{name}\", \"bytes\": {bytes}, \"kind\": \"{}\", \"failedCheck\": {}, \"path\": {}}}",
            copy.kind.label(),
            copy.failed_check,
            json_string(&copy.path.to_string_lossy())
        ));
    }
    out.push(']');
    out
}

/// The disk-use figures for Settings, computed off the GUI thread. `None` means the value could not
/// be read and must reach QML as unavailable (`-1`), never as zero.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct StorageUse {
    pub(super) image_count: Option<u64>,
    pub(super) image_bytes: Option<u64>,
    pub(super) cache_bytes: Option<u64>,
    pub(super) backup_count: Option<u64>,
    pub(super) backup_bytes: Option<u64>,
}

impl StorageUse {
    pub(super) fn qml_values(&self) -> (i64, i64, i64, i64, i64) {
        let value =
            |bytes: Option<u64>| bytes.map_or(-1, |bytes| i64::try_from(bytes).unwrap_or(i64::MAX));
        (
            value(self.image_count),
            value(self.image_bytes),
            value(self.cache_bytes),
            value(self.backup_count),
            value(self.backup_bytes),
        )
    }
}

/// Read the stored image aggregate, cache size, and backup count/total for a database folder.
/// Kept separate from the global database path so the aggregates are unit-testable.
pub(super) fn storage_use(store: Option<&Store>, database: Option<&Path>) -> StorageUse {
    let (image_count, image_bytes) = match store.map(Store::asset_usage) {
        Some(Ok((count, bytes))) => (Some(count), Some(bytes)),
        Some(Err(_)) | None => (None, None),
    };
    let cache_bytes = database.and_then(crate::images::cache_bytes);
    let (backup_count, backup_bytes) = match database
        .and_then(|database| crate::backup::usage(&crate::backup::directory(database)))
    {
        Some((count, bytes)) => (Some(count), Some(bytes)),
        None => (None, None),
    };
    StorageUse {
        image_count,
        image_bytes,
        cache_bytes,
        backup_count,
        backup_bytes,
    }
}

/// The backups list, the persistent check warning, and the storage figures, computed together on
/// the worker.
pub(super) fn settings_state(store: Option<&Store>) -> (String, String, StorageUse) {
    let database = DATABASE_PATH.get().map(PathBuf::as_path);
    (
        backups_json(),
        backup_warning_json(),
        storage_use(store, database),
    )
}

/// Queue the refreshed settings state onto the GUI thread, optionally with a restore-check state.
pub(super) fn queue_settings(
    queue: &CxxQtThread<Journal>,
    note: String,
    store: Option<&Store>,
    restore: Option<(String, String)>,
) {
    let (backups, warning, usage) = settings_state(store);
    let (image_count, image_bytes, cache_bytes, backup_count, backup_bytes) = usage.qml_values();
    let ai_data = store.map(ai::store_state);
    let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
        journal.as_mut().apply_settings(
            note,
            backups,
            warning,
            image_count,
            image_bytes,
            cache_bytes,
            backup_count,
            backup_bytes,
        );
        if let Some(data) = ai_data {
            journal.as_mut().apply_ai_store_data(data);
        }
        if let Some((state, error)) = restore {
            journal.as_mut().apply_restore_check(state, error);
        }
    });
}

/// The failed-check warning as one JSON value: the copy that failed, the newest copy that has not
/// failed, and whether the byte ceiling is currently crossed while pruning is frozen.
pub(super) fn backup_warning_json() -> String {
    let Some(database) = DATABASE_PATH.get() else {
        return String::new();
    };
    let dir = crate::backup::directory(database);
    let Some(failure) = crate::backup::CheckFailure::read(&dir) else {
        return String::new();
    };
    let copies = crate::backup::copies(&dir);
    let last_good = copies
        .iter()
        .rev()
        .find(|copy| {
            !copy.failed_check
                && copy
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_none_or(|name| name != failure.copy)
        })
        .and_then(|copy| copy.path.file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let failed_kind = copies
        .iter()
        .find(|copy| {
            copy.path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name == failure.copy)
        })
        .map(|copy| copy.kind.label())
        .unwrap_or("daily");
    let ceiling_exceeded = crate::backup::folder_bytes(&dir) > crate::backup::BACKUP_CEILING_BYTES;
    format!(
        "{{\"failed\": {}, \"failedKind\": {}, \"lastGood\": {}, \"ceilingExceeded\": {}}}",
        json_string(&failure.copy),
        json_string(failed_kind),
        json_string(last_good),
        ceiling_exceeded
    )
}

pub(super) fn failed_outcome(error: String) -> Outcome {
    Outcome {
        error: Some(error),
        days: Vec::new(),
        agenda: Vec::new(),
        diagrams: HashMap::new(),
        images: HashMap::new(),
        page: None,
        sidebar: "{\"favourites\":[],\"recent\":[]}".to_string(),
        theme: "light".to_string(),
        themes: theme::builtins_json(),
        font_family: String::new(),
        note_size: lognotes_core::NOTE_SIZE_DEFAULT,
        view: "journal",
        board: None,
        search_rows: Vec::new(),
        page_favourite: false,
        note: None,
        backup_warning: String::new(),
        page_names: "[]".to_string(),
        board_names: "[]".to_string(),
        dump_state: None,
        focus_row: None,
        mode: Mode::Journal,
        ready: false,
        can_undo: false,
        can_redo: false,
        remote: RemoteSummary::default(),
    }
}

pub(super) fn deliver(queue: CxxQtThread<Journal>, outcome: Outcome) {
    let _ = queue.queue(move |journal: Pin<&mut Journal>| journal.apply(outcome));
}

/// The export/import report line, with the images it moved and the ones it could not.
pub(super) fn moved_note(base: &str, moved: &lognotes_core::Moved) -> String {
    let mut note = base.to_string();
    if moved.images > 0 {
        note.push_str(&format!(
            ", {} image{}",
            moved.images,
            if moved.images == 1 { "" } else { "s" }
        ));
    }
    if moved.images_missing > 0 {
        note.push_str(&format!(
            " ({} image{} missing)",
            moved.images_missing,
            if moved.images_missing == 1 { "" } else { "s" }
        ));
    }
    note
}

/// Run one command. The answer is a note for the quiet line — an image refusal names its file
/// there — or an error, which the caller shows instead of the column unless the command is soft.
pub(super) fn run_command(store: &mut Store, command: Command) -> Result<Option<String>, String> {
    // The image routes answer with a note rather than an error: a refusal is one quiet line,
    // and the column — token, typing and all — stays exactly as it was.
    match command {
        Command::AttachImage {
            destination,
            block_id,
            content,
            caret,
            bytes,
            alt,
        } => {
            return Ok(attach_images(
                store,
                &destination,
                block_id,
                &content,
                caret,
                &[(bytes, alt)],
            ));
        }
        Command::AttachImageFiles {
            destination,
            block_id,
            content,
            caret,
            paths,
        } => {
            return Ok(attach_image_files(
                store,
                &destination,
                block_id,
                &content,
                caret,
                &paths,
            ));
        }
        command => run_plain_command(store, command).map(|()| None),
    }
}

/// The length in characters of the reference an alt will be inserted as:
/// `![<sanitised alt>](asset:<64 hex>)`. The shell puts the caret past it.
pub(super) fn reference_len(alt: &str) -> i32 {
    (lognotes_core::markdown::sanitise_alt(alt).chars().count() + 75) as i32
}

/// Attach validated-or-not image bytes to a block (or materialise its placeholder), answering
/// with the refusal line when the core says no. Nothing changes on a refusal.
pub(super) fn attach_images(
    store: &mut Store,
    destination: &Destination,
    block_id: i32,
    content: &str,
    caret: usize,
    images: &[(Vec<u8>, String)],
) -> Option<String> {
    let borrowed: Vec<(&[u8], &str)> = images
        .iter()
        .map(|(bytes, alt)| (bytes.as_slice(), alt.as_str()))
        .collect();
    let done = if block_id < 0 {
        page_for(store, destination).and_then(|page| {
            store
                .insert_block_with_images(page, content, caret, &borrowed)
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
    } else {
        store
            .attach_images_with_content(block_id as i64, content, caret, &borrowed)
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    done.err()
        .map(|error| format!("could not attach image: {error}"))
}

/// Read dropped or picked files on the worker, refuse each non-image by name, and land the
/// images in drop order as one undo step. The note names every refusal, and only refusals.
pub(super) fn attach_image_files(
    store: &mut Store,
    destination: &Destination,
    block_id: i32,
    content: &str,
    caret: usize,
    paths: &[String],
) -> Option<String> {
    let mut images: Vec<(Vec<u8>, String)> = Vec::new();
    let mut refusals: Vec<String> = Vec::new();
    for path in paths {
        let name = Path::new(path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        match std::fs::read(path) {
            Ok(bytes) => match lognotes_core::validate_image(&bytes) {
                Ok(_) => {
                    let alt = Path::new(path)
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .filter(|stem| !stem.trim().is_empty())
                        .unwrap_or_else(|| "Image".to_string());
                    images.push((bytes, alt));
                }
                Err(error) => refusals.push(format!("{name}: {error}")),
            },
            Err(error) => refusals.push(format!("{name}: {error}")),
        }
    }
    let mut note = if images.is_empty() {
        None
    } else {
        attach_images(store, destination, block_id, content, caret, &images)
    };
    if !refusals.is_empty() {
        let refused = format!("could not attach {}", refusals.join("; "));
        note = Some(match note {
            Some(note) => format!("{note}; {refused}"),
            None => refused,
        });
    }
    note
}

pub(super) fn run_plain_command(store: &mut Store, command: Command) -> Result<(), String> {
    let fail = |error: lognotes_core::Error| error.to_string();

    match command {
        Command::BoardCreate { name } => store.create_board(&name).map(|_| ()).map_err(fail),
        Command::Update { block_id, text } => {
            store.update_content(block_id as i64, &text).map_err(fail)
        }
        Command::OpenPage { name } => {
            // Opening a page from a link can name one that was never written: create it, so the
            // click lands on a page you can type in, and record the visit for the sidebar.
            let page = store.ensure_page(&name).map_err(fail)?;
            store.record_visit(page).map_err(fail)?;
            Ok(())
        }
        Command::SetTheme { name } => theme::activate_theme(store, &name),
        Command::SetFontFamily { name } => theme::apply_font(store, &name),
        Command::SaveCustomTheme { json } => theme::save_custom(store, &json).map(|_| ()),
        Command::DeleteCustomTheme { id } => theme::delete_custom(store, &id),
        Command::SetNoteSize { size } => store
            .set_setting("note_size", &size.to_string())
            .map_err(fail),
        Command::SetFavourite { name, favourite } => {
            let page = store.ensure_page(&name).map_err(fail)?;
            store.set_favourite(page, favourite).map_err(fail)
        }
        Command::Materialize { destination, text } => {
            let page = page_for(store, &destination)?;
            store.insert_block(page, None, &text).map_err(fail)?;
            Ok(())
        }
        Command::Submit {
            destination,
            block_id,
            text,
            offset,
        } => {
            let page = page_for(store, &destination)?;
            let boundary = text
                .char_indices()
                .nth(offset)
                .map(|(index, _)| index)
                .unwrap_or(text.len());
            // Write the whole text first: `split_block` cuts what is stored, so trimming it to the left
            // half beforehand would throw the tail away.
            let target = if block_id < 0 {
                store.insert_block(page, None, &text).map_err(fail)?
            } else {
                store.update_content(block_id as i64, &text).map_err(fail)?;
                block_id as i64
            };
            if boundary >= text.len() {
                store.insert_block(page, Some(target), "").map_err(fail)?;
            } else {
                store.split_block(target, boundary).map_err(fail)?;
            }
            Ok(())
        }
        Command::Indent { block_id } => store.indent(block_id as i64).map_err(fail),
        Command::Outdent { block_id } => store.outdent(block_id as i64).map_err(fail),
        Command::IndentWithContent { block_id, text } => store
            .indent_with_content(block_id as i64, &text)
            .map_err(fail),
        Command::OutdentWithContent { block_id, text } => store
            .outdent_with_content(block_id as i64, &text)
            .map_err(fail),
        Command::Delete { block_id } => store.delete_block(block_id as i64).map_err(fail),
        Command::SetMarker { block_id, marker } => {
            store.set_marker(block_id as i64, marker).map_err(fail)
        }
        Command::SetMarkerWithContent {
            block_id,
            marker,
            text,
        } => store
            .set_marker_with_content(block_id as i64, marker, &text)
            .map_err(fail),
        Command::SetScheduled { block_id, date } => store
            .set_scheduled(block_id as i64, date.as_deref())
            .map_err(fail),
        Command::SetScheduledWithContent {
            block_id,
            date,
            text,
        } => store
            .set_scheduled_with_content(block_id as i64, date.as_deref(), &text)
            .map_err(fail),
        Command::SetCollapsed {
            block_id,
            collapsed,
        } => store
            .set_collapsed(block_id as i64, collapsed)
            .map_err(fail),
        Command::SetDayMode { date, mode } => store.set_day_mode(&date, mode).map_err(fail),
        // The calendar offset is the worker loop's view state, applied there before this runs;
        // the store has nothing to write for it.
        Command::ShiftRemoteCalendar { .. } | Command::ResetRemoteCalendar => Ok(()),
        // The image routes are answered in `run_command`, which owns the note line.
        Command::AttachImage { .. } | Command::AttachImageFiles { .. } => Ok(()),
        Command::Undo => store.undo().map(|_| ()).map_err(fail),
        Command::Redo => store.redo().map(|_| ()).map_err(fail),
    }
}

/// The full results of a query, as rows: a heading, then the pages whose name matched and the blocks
/// whose text did. Block rows carry the block and where it lives, so their "from …" label can go there.
pub(super) fn search_outcome(store: &Store, query: &str, calendar_offset: i32) -> Outcome {
    let bundle = theme::resolve_bundle(store);
    let colours = bundle.active.ink();
    let found = store
        .search(query, ALL_PAGES, ALL_BLOCKS)
        .unwrap_or_default();
    let mut rows = vec![section_row(
        Kind::PageHeader,
        &format!("All results ({}) · {query}", found.total),
    )];

    if !found.pages.is_empty() {
        rows.push(section_row(Kind::ReferenceHeader, "Pages"));
        for page in &found.pages {
            rows.push(Row {
                kind: Kind::SearchPage,
                date: String::new(),
                block_id: -1,
                depth: 0,
                html: markdown::to_html(&page.name, &colours),
                text: page.name.clone(),
                marker: None,
                scheduled: None,
                source: String::new(),
                overdue: false,
                diagram: String::new(),
                diagram_error: String::new(),
                images: String::new(),
                collapsed: false,
                children: 0,
                day_mode: None,
                written: false,
                closed: false,
            });
        }
    }

    if !found.blocks.is_empty() {
        rows.push(section_row(Kind::ReferenceHeader, "Blocks"));
        for hit in &found.blocks {
            let entry = ReferenceRow {
                block: hit.block.clone(),
                page_name: hit.page_name.clone(),
                journal_date: hit.journal_date.clone(),
                kind: ReferenceKind::Mention,
            };
            let mut row = reference_row(&entry, Kind::ReferenceRow, &bundle.active);
            row.html = highlighted(&hit.snippet, hit.matched, &colours);
            rows.push(row);
        }
    }

    let remote = remote_summary(store, calendar_offset);
    Outcome {
        error: None,
        days: Vec::new(),
        agenda: Vec::new(),
        diagrams: HashMap::new(),
        images: HashMap::new(),
        page: None,
        sidebar: sidebar_json(store),
        theme: bundle.active.id.clone(),
        themes: bundle.to_json(),
        font_family: theme::effective_font_family(store, &bundle),
        note_size: note_size_value(store),
        view: "search",
        board: None,
        search_rows: rows,
        page_favourite: false,
        note: bundle.notice.clone(),
        backup_warning: String::new(),
        page_names: page_names_json(store),
        board_names: board_names_json(store),
        dump_state: None,
        focus_row: None,
        mode: Mode::Search(query.to_string()),
        ready: true,
        can_undo: store.can_undo(),
        can_redo: store.can_redo(),
        remote,
    }
}

/// A block snippet rendered like any other row, with the words that matched picked out.
/// The core's marked rendering brackets an image reference to its alt and highlights a
/// match inside that alt, so the bridge only forwards the matched range.
pub(super) fn highlighted(
    snippet: &str,
    matched: Option<(usize, usize)>,
    colours: &markdown::Ink,
) -> String {
    match matched {
        Some(range) => markdown::to_html_marked(snippet, range, colours),
        None => markdown::to_html(snippet, colours),
    }
}

/// The page a block should be created on, making it — and its day, or its name — exist if it does not.
pub(super) fn page_for(store: &mut Store, destination: &Destination) -> Result<i64, String> {
    let fail = |error: lognotes_core::Error| error.to_string();
    match destination {
        Destination::Day(date) => store.ensure_journal_page(date).map_err(fail),
        Destination::Page(name) => store.ensure_page(name).map_err(fail),
    }
}

pub(super) fn snapshot(
    store: &mut Store,
    dates: &[String],
    mode: &Mode,
    diagrams: &mut WorkerArt,
    calendar_offset: i32,
) -> Outcome {
    let outcome = build_snapshot(store, dates, mode, diagrams, calendar_offset);
    let hashes: HashSet<String> = outcome
        .images
        .values()
        .flatten()
        .map(|picture| picture.hash.clone())
        .collect();
    diagrams.images.finish_snapshot(store, hashes);
    outcome
}

pub(super) fn build_snapshot(
    store: &mut Store,
    dates: &[String],
    mode: &Mode,
    diagrams: &mut WorkerArt,
    calendar_offset: i32,
) -> Outcome {
    let bundle = theme::resolve_bundle(store);
    let theme = &bundle.active;
    if let Mode::Search(query) = mode {
        return search_outcome(store, query, calendar_offset);
    }
    if let Mode::Page(name) = mode {
        let page = store.page_by_name(name).ok().flatten();
        if page
            .as_ref()
            .is_some_and(|page| store.board_of_page(page.id).ok().flatten().is_some())
        {
            return board_outcome(store, name, calendar_offset);
        }
        let (blocks, references) = match &page {
            Some(page) => (
                store.page_blocks(page.id).unwrap_or_default(),
                store.references(page.id).unwrap_or_default(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let journal_date = page
            .as_ref()
            .and_then(|page| page.journal_date.clone())
            .or_else(|| {
                // A date can be opened before it has a row: the header still reads as the day, and the
                // empty page gets a placeholder. The first keystroke creates the row.
                if lognotes_core::is_date_name(name) {
                    Some(name.clone())
                } else {
                    None
                }
            });
        let linked_count = references
            .iter()
            .filter(|row| row.kind == ReferenceKind::Linked)
            .count();
        let day_mode = journal_date
            .as_deref()
            .and_then(|date| store.day_mode(date).ok())
            .flatten();
        let drawn = drawn_for(&blocks, &mut diagrams.diagrams, theme);
        let pictures = pictures_for(store, &blocks, &mut diagrams.images);
        let view = PageView {
            name: name.clone(),
            journal_date,
            blocks,
            references,
            linked_count,
            mode: day_mode,
        };
        let remote = remote_summary(store, calendar_offset);
        return Outcome {
            error: None,
            days: Vec::new(),
            agenda: Vec::new(),
            diagrams: drawn,
            images: pictures,
            view: "page",
            board: None,
            search_rows: Vec::new(),
            // A day is never starred: the sidebar lists named pages, so a star on one would lead
            // nowhere. Everything else follows the store.
            page_favourite: match (&view.journal_date, &page) {
                (Some(_), _) => false,
                (None, Some(page)) => store.is_favourite(page.id).ok().unwrap_or(false),
                (None, None) => false,
            },
            note: bundle.notice.clone(),
            backup_warning: String::new(),
            page_names: page_names_json(store),
            board_names: board_names_json(store),
            dump_state: None,
            focus_row: None,
            mode: mode.clone(),
            page: Some(view),
            sidebar: sidebar_json(store),
            theme: bundle.active.id.clone(),
            themes: bundle.to_json(),
            font_family: theme::effective_font_family(store, &bundle),
            note_size: note_size_value(store),
            ready: true,
            can_undo: store.can_undo(),
            can_redo: store.can_redo(),
            remote,
        };
    }

    let days: Vec<JournalDay> = dates
        .iter()
        .map(|date| {
            store.day(date).unwrap_or_else(|_| JournalDay {
                journal_date: date.clone(),
                page_id: None,
                blocks: Vec::new(),
                mode: None,
            })
        })
        .collect();

    // The agenda is anchored to the newest day in the column, which is today's page.
    let agenda = dates
        .first()
        .and_then(|today| store.agenda(today, AGENDA_HORIZON_DAYS).ok())
        .unwrap_or_default();

    let drawn = days
        .iter()
        .flat_map(|day| drawn_for(&day.blocks, &mut diagrams.diagrams, theme))
        .collect();
    let mut pictures = HashMap::new();
    for day in &days {
        pictures.extend(pictures_for(store, &day.blocks, &mut diagrams.images));
    }
    let remote = remote_summary(store, calendar_offset);

    Outcome {
        error: None,
        days,
        agenda,
        diagrams: drawn,
        images: pictures,
        page: None,
        sidebar: sidebar_json(store),
        theme: bundle.active.id.clone(),
        themes: bundle.to_json(),
        font_family: theme::effective_font_family(store, &bundle),
        note_size: note_size_value(store),
        view: "journal",
        board: None,
        search_rows: Vec::new(),
        page_favourite: false,
        note: bundle.notice.clone(),
        backup_warning: String::new(),
        page_names: page_names_json(store),
        board_names: board_names_json(store),
        dump_state: None,
        focus_row: None,
        mode: mode.clone(),
        ready: true,
        can_undo: store.can_undo(),
        can_redo: store.can_redo(),
        remote,
    }
}

pub(super) fn block_map_json(store: &Store, ids: &[i64], diagrams: &mut WorkerArt) -> String {
    let bundle = theme::resolve_bundle(store);
    let theme = &bundle.active;
    let mut map = serde_json::Map::new();
    let cards = store.board_blocks(ids, &theme.ink()).unwrap_or_default();
    for (index, card) in cards.into_iter().enumerate() {
        let Some(id) = ids.get(index).copied() else {
            continue;
        };
        let mut entry = serde_json::Map::new();
        entry.insert("blockId".to_string(), json!(id));
        match card {
            Some(card) => {
                let drawn = diagrams.diagrams.for_text(&card.content, theme);
                entry.insert("html".to_string(), json!(card.html));
                entry.insert(
                    "marker".to_string(),
                    json!(card.marker.map(Marker::label).unwrap_or("")),
                );
                entry.insert(
                    "scheduled".to_string(),
                    json!(card.scheduled_date.clone().unwrap_or_default()),
                );
                entry.insert("source".to_string(), json!(card.source_label()));
                entry.insert(
                    "date".to_string(),
                    json!(card.journal_date.clone().unwrap_or_default()),
                );
                entry.insert("missing".to_string(), json!(false));
                entry.insert(
                    "diagram".to_string(),
                    json!(
                        drawn
                            .as_ref()
                            .map(|drawn| drawn.source.clone())
                            .unwrap_or_default()
                    ),
                );
                entry.insert(
                    "diagramError".to_string(),
                    json!(
                        drawn
                            .as_ref()
                            .map(|drawn| drawn.error.clone())
                            .unwrap_or_default()
                    ),
                );
            }
            None => {
                for key in [
                    "html",
                    "marker",
                    "scheduled",
                    "source",
                    "date",
                    "diagram",
                    "diagramError",
                ] {
                    entry.insert(key.to_string(), json!(""));
                }
                entry.insert("missing".to_string(), json!(true));
            }
        }
        map.insert(id.to_string(), serde_json::Value::Object(entry));
    }
    serde_json::Value::Object(map).to_string()
}

/// The canvas bundle's `file://` URL: a packaged copy beside the binary, or the build output in a
/// development tree. `LOGNOTES_WEB` overrides both for a smoke test.
pub(super) fn board_web_url() -> String {
    let mut candidates = Vec::new();
    if let Some(path) = std::env::var_os("LOGNOTES_WEB") {
        candidates.push(PathBuf::from(path));
    }
    if let Ok(executable) = std::env::current_exe()
        && let Some(folder) = executable.parent()
    {
        candidates.push(folder.join("web/index.html"));
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("web/dist/index.html"));
    let path = candidates
        .into_iter()
        .find(|path| path.exists())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("web/dist/index.html"));
    QUrl::from_local_file(&QString::from(path.to_string_lossy().as_ref())).to_string()
}

pub(super) fn board_outcome(store: &mut Store, name: &str, calendar_offset: i32) -> Outcome {
    let bundle = theme::resolve_bundle(store);
    let Some(board) = store.board_by_name(name).ok().flatten() else {
        return failed_outcome(format!("no board named {name}"));
    };
    let page_favourite = store.is_favourite(board.page_id).unwrap_or(false);
    let remote = remote_summary(store, calendar_offset);

    Outcome {
        error: None,
        days: Vec::new(),
        agenda: Vec::new(),
        diagrams: HashMap::new(),
        images: HashMap::new(),
        page: None,
        sidebar: sidebar_json(store),
        theme: bundle.active.id.clone(),
        themes: bundle.to_json(),
        font_family: theme::effective_font_family(store, &bundle),
        note_size: note_size_value(store),
        view: "board",
        board: Some(board),
        search_rows: Vec::new(),
        page_favourite,
        note: bundle.notice.clone(),
        backup_warning: String::new(),
        page_names: page_names_json(store),
        board_names: board_names_json(store),
        dump_state: None,
        focus_row: None,
        mode: Mode::Page(name.to_string()),
        ready: true,
        can_undo: store.can_undo(),
        can_redo: store.can_redo(),
        remote,
    }
}

/// The images of every block that carries one, as JSON by block id. Materialising is
/// content-hashed, so a snapshot that changes one block elsewhere rewrites nothing.
pub(super) fn pictures_for(
    store: &Store,
    blocks: &[BlockRow],
    cache: &mut ImageCache,
) -> HashMap<i64, Vec<Picture>> {
    let mut pictures = HashMap::new();
    for block in blocks {
        if block.content.contains("](asset:") {
            let found = cache.for_block(store, block.id);
            if !found.is_empty() {
                pictures.insert(block.id, found);
            }
        }
    }
    pictures
}

/// The stored hashes in a row's images JSON: the same set `day_rows` rendered with, so a
/// click maps through exactly the references the line omitted.
pub(super) fn stored_hashes(images_json: &str) -> HashSet<String> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str(images_json) else {
        return HashSet::new();
    };
    items
        .iter()
        .filter(|item| item["stored"].as_bool() == Some(true))
        .filter_map(|item| item["hash"].as_str().map(str::to_string))
        .collect()
}

/// Draw the diagrams of every block that has a mermaid fence. Content-hashed, so a snapshot that changes
/// one block elsewhere in the column redraws nothing.
pub(super) fn drawn_for(
    blocks: &[BlockRow],
    diagrams: &mut Diagrams,
    theme: &ResolvedTheme,
) -> HashMap<i64, Drawn> {
    let mut drawn = HashMap::new();
    for block in blocks {
        if let Some(diagram) = diagrams.for_text(&block.content, theme) {
            drawn.insert(block.id, diagram);
        }
    }
    drawn
}

pub(super) fn heading(date: &str, mode: Option<DayMode>, written: bool, closed: bool) -> Row {
    Row {
        kind: Kind::Heading,
        date: date.to_string(),
        block_id: -1,
        depth: 0,
        text: String::new(),
        marker: None,
        scheduled: None,
        source: String::new(),
        overdue: false,
        html: String::new(),
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: mode,
        written,
        closed,
    }
}

/// Whether a day has a block with text — written, in the fact's sense. The keyboard announcement
/// needs it per row, and the column only holds some of a day's delegates on screen at once.
pub(super) fn day_written(blocks: &[BlockRow]) -> bool {
    blocks.iter().any(|block| !block.content.trim().is_empty())
}

pub(super) fn has_close_root(blocks: &[BlockRow]) -> bool {
    blocks.iter().any(|block| {
        block.parent_id.is_none() && block.content.trim() == lognotes_core::ai::day_close::ROOT_TEXT
    })
}

/// Whether a day at this position in the column is worth a heading. The newest day always is — that is
/// where the cursor goes — and every day after it only if someone wrote in it: the journal is a record
/// of what was written, not of the calendar.
pub(super) fn shows_day(index: usize, blocks: &[BlockRow]) -> bool {
    index == 0 || !blocks.is_empty()
}

/// A block at rest as HTML: a stored reference is omitted and the drawn image below the
/// line represents it; a remote, file, or dangling one shows its alt in brackets. The one
/// call site for block HTML, sharing its stored predicate with the click mapping.
pub(super) fn block_html(
    content: &str,
    colours: &markdown::Ink,
    stored: &HashSet<String>,
) -> String {
    markdown::to_html_block(content, colours, &|hash| stored.contains(hash))
}

pub(super) fn day_rows(
    date: &str,
    blocks: &[BlockRow],
    drawn: &HashMap<i64, Drawn>,
    images: &HashMap<i64, Vec<Picture>>,
    theme: &ResolvedTheme,
    mode: Option<DayMode>,
    closed: bool,
) -> Vec<Row> {
    let colours = theme.ink();
    let written = day_written(blocks);
    let mut rows = vec![heading(date, mode, written, closed)];

    if blocks.is_empty() {
        // The empty block the cursor lands in. It is never persisted: the first keystroke
        // materialises it, so scrolling a year back cannot fill the database with empty days.
        rows.push(Row {
            kind: Kind::Placeholder,
            marker: None,
            scheduled: None,
            source: String::new(),
            overdue: false,
            ..heading(date, mode, written, closed)
        });
        return rows;
    }

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    rows.extend(blocks.iter().map(|block| {
        let diagram = drawn.get(&block.id).cloned().unwrap_or_default();
        let pictures = images.get(&block.id).map(Vec::as_slice).unwrap_or(&[]);
        let stored: HashSet<String> = pictures
            .iter()
            .filter(|picture| picture.stored)
            .map(|picture| picture.hash.clone())
            .collect();
        Row {
            kind: Kind::Block,
            date: date.to_string(),
            block_id: block.id as i32,
            depth: block.depth,
            // A block is shown as this until it is clicked, so it keeps its line breaks — a fence has to
            // still read as a block of code.
            html: block_html(&block.content, &colours, &stored),
            text: block.content.clone(),
            marker: block.marker,
            scheduled: block.scheduled_date.clone(),
            source: String::new(),
            overdue: is_overdue(block.marker, block.scheduled_date.as_deref(), &today),
            diagram: diagram.source,
            diagram_error: diagram.error,
            images: pictures_json(pictures),
            collapsed: block.collapsed,
            children: block.child_count as u32,
            day_mode: mode,
            written,
            closed,
        }
    }));
    rows
}

pub(super) fn page_header(
    name: &str,
    journal_date: Option<&str>,
    mode: Option<DayMode>,
    written: bool,
    closed: bool,
) -> Row {
    Row {
        kind: Kind::PageHeader,
        // A day page's header reads as a day; a named page's header carries no date at all.
        date: journal_date.unwrap_or_default().to_string(),
        block_id: -1,
        depth: 0,
        text: name.to_string(),
        marker: None,
        scheduled: None,
        source: String::new(),
        overdue: false,
        html: String::new(),
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: mode,
        written,
        closed,
    }
}

/// The reference panels: explicit links first, then a collapsed group of plain mentions.
pub(super) fn reference_rows(references: &[ReferenceRow], theme: &ResolvedTheme) -> Vec<Row> {
    let mut rows = Vec::new();
    let linked: Vec<&ReferenceRow> = references
        .iter()
        .filter(|entry| entry.kind == ReferenceKind::Linked)
        .collect();
    let mentions: Vec<&ReferenceRow> = references
        .iter()
        .filter(|entry| entry.kind == ReferenceKind::Mention)
        .collect();

    if !linked.is_empty() {
        rows.push(section_row(Kind::ReferenceHeader, "Linked References"));
        rows.extend(
            linked
                .into_iter()
                .map(|entry| reference_row(entry, Kind::ReferenceRow, theme)),
        );
    }

    if !mentions.is_empty() {
        rows.push(section_row(
            Kind::UnlinkedHeader,
            &format!("Unlinked mentions ({})", mentions.len()),
        ));
        rows.extend(
            mentions
                .into_iter()
                .map(|entry| reference_row(entry, Kind::UnlinkedRow, theme)),
        );
    }

    rows
}

pub(super) fn section_row(kind: Kind, text: &str) -> Row {
    Row {
        kind,
        date: String::new(),
        block_id: -1,
        depth: 0,
        text: text.to_string(),
        marker: None,
        scheduled: None,
        source: String::new(),
        overdue: false,
        html: String::new(),
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: None,
        written: false,
        closed: false,
    }
}

pub(super) fn reference_row(entry: &ReferenceRow, kind: Kind, theme: &ResolvedTheme) -> Row {
    Row {
        kind,
        date: String::new(),
        block_id: entry.block.id as i32,
        depth: 0,
        // A summary row has no editor, so its styling comes ready-made as HTML.
        html: markdown::to_html(&entry.block.content, &theme.ink()),
        text: entry.block.content.clone(),
        marker: entry.block.marker,
        scheduled: None,
        source: entry
            .journal_date
            .clone()
            .unwrap_or_else(|| entry.page_name.clone()),
        overdue: false,
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: None,
        written: false,
        closed: false,
    }
}

/// The row holding `block_id`, or -1 when this snapshot does not contain it.
pub(super) fn row_of_block(rows: &[Row], block_id: i32) -> i32 {
    if block_id < 0 {
        return -1;
    }
    rows.iter()
        .position(|row| row.block_id == block_id)
        .map(|index| index as i32)
        .unwrap_or(-1)
}

/// A search answer the view can read: `{"error": "", "query": "…", "total": 0, "hits": […]}`. The
/// query echoes what was dispatched so QML can tell whether an answer belongs to the text being typed.
pub(super) fn search_failed(error: &str, query: &str) -> String {
    format!(
        "{{\"error\":{},\"query\":{},\"total\":0,\"hits\":[]}}",
        json_string(error),
        json_string(query)
    )
}

pub(super) fn search_json(results: &SearchResults, colours: &markdown::Ink, query: &str) -> String {
    let mut hits: Vec<String> = Vec::new();

    for page in &results.pages {
        hits.push(format!(
            "{{\"kind\":\"page\",\"title\":{},\"where\":\"page\",\"blockId\":-1,\"page\":{},\"date\":\"\"}}",
            json_string(&page.name),
            json_string(&page.name)
        ));
    }

    for hit in &results.blocks {
        let where_ = hit
            .journal_date
            .clone()
            .unwrap_or_else(|| hit.page_name.clone());
        hits.push(format!(
            "{{\"kind\":\"block\",\"title\":{},\"where\":{},\"blockId\":{},\"page\":{},\"date\":{}}}",
            // The block's text is rendered here as it is everywhere else it is read: marks gone.
            json_string(&markdown::to_html(&hit.snippet, colours)),
            json_string(&where_),
            hit.block.id,
            json_string(&hit.page_name),
            json_string(hit.journal_date.as_deref().unwrap_or(""))
        ));
    }

    format!(
        "{{\"error\":\"\",\"query\":{},\"total\":{},\"hits\":[{}]}}",
        json_string(query),
        results.total,
        hits.join(",")
    )
}

/// A completion answer: the ranked names core chose, the total behind them, and the generation
/// that asked so the property always changes. A failed query answers empty rather than stale.
pub(super) fn completion_json(store: &Store, kind: &str, query: &str, generation: u64) -> String {
    let kind = completion_kind(kind);
    match store.completion_candidates(query, kind, COMPLETION_LIMIT) {
        Ok(found) => {
            let names: Vec<String> = found.names.iter().map(|name| json_string(name)).collect();
            format!(
                "{{\"kind\":{},\"query\":{},\"generation\":{generation},\"total\":{},\"names\":[{}]}}",
                json_string(kind.as_str()),
                json_string(query),
                found.total,
                names.join(",")
            )
        }
        Err(_) => completion_json_empty(kind.as_str(), query, generation),
    }
}

pub(super) fn completion_json_empty(kind: &str, query: &str, generation: u64) -> String {
    format!(
        "{{\"kind\":{},\"query\":{},\"generation\":{generation},\"total\":0,\"names\":[]}}",
        json_string(kind),
        json_string(query)
    )
}

pub(super) fn completion_kind(kind: &str) -> markdown::CompletionKind {
    if kind == markdown::CompletionKind::Tag.as_str() {
        markdown::CompletionKind::Tag
    } else {
        markdown::CompletionKind::Link
    }
}

pub(super) fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if (other as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", other as u32)),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// The stored note size, bounded to what Settings offers and defaulting to 16.
pub(super) fn note_size_value(store: &Store) -> u32 {
    lognotes_core::note_size_from_setting(store.setting("note_size").ok().flatten().as_deref())
}

/// The cumulative fact over every quarter with written days: the sums behind the statistics page's
/// total line, whose percentage is remote over written across all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RemoteTotals {
    pub(super) remote: usize,
    pub(super) office: usize,
    pub(super) written: usize,
}

impl RemoteTotals {
    pub(super) fn percent(&self) -> Option<String> {
        (self.written > 0)
            .then(|| format!("{:.2}", self.remote as f64 / self.written as f64 * 100.0))
    }
}

/// Everything the remote-work surfaces read from one snapshot: the fact (current quarter and history),
/// the current quarter's forecast, and the calendar of the quarter the bridge currently shows.
/// Computed in core queries on the worker, so QML never filters days into shape.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RemoteSummary {
    pub(super) current: RemoteQuarter,
    pub(super) history: Vec<RemoteQuarter>,
    pub(super) forecast: RemoteForecast,
    pub(super) totals: RemoteTotals,
    pub(super) calendar: RemoteCalendar,
}

/// The current quarter and every quarter with written days, newest first. The current quarter is always
/// present, with zero counts when it has no written days, so the strip has something to show.
pub(super) fn remote_summary(store: &Store, calendar_offset: i32) -> RemoteSummary {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let history = store.remote_quarters(&today).unwrap_or_default();
    let (year, quarter) = lognotes_core::quarter_of(&today).unwrap_or((0, 1));
    let current = history
        .iter()
        .find(|entry| entry.year == year && entry.quarter == quarter)
        .cloned()
        .unwrap_or(RemoteQuarter {
            year,
            quarter,
            remote: 0,
            office: 0,
            written: 0,
        });
    let mut totals = RemoteTotals::default();
    for entry in &history {
        totals.remote += entry.remote;
        totals.office += entry.office;
        totals.written += entry.written;
    }
    RemoteSummary {
        current,
        history,
        forecast: store.remote_forecast(&today).unwrap_or(RemoteForecast {
            year,
            quarter,
            ..RemoteForecast::default()
        }),
        totals,
        // The calendar is asked as of the same today the rest of the summary reads, with the
        // worker's offset; the query clamps it, and the fallback keeps the echo's shape if the
        // read itself fails (today here is the clock's, so it validates).
        calendar: store
            .remote_calendar(&today, calendar_offset)
            .unwrap_or_else(|_| remote_calendar_fallback(&today, year, quarter, calendar_offset)),
    }
}

/// What the calendar reads as when its query fails: the same echo shape, counts at zero like every
/// other fallback here — but the shown year and quarter are the ones the clamped offset names
/// (the same euclid arithmetic core uses), so a failed read never paints today's quarter beside a
/// shifted offset. `year`/`quarter` are today's, as the summary already read them.
pub(super) fn remote_calendar_fallback(
    today: &str,
    year: i32,
    quarter: u8,
    calendar_offset: i32,
) -> RemoteCalendar {
    let limit = lognotes_core::REMOTE_CALENDAR_OFFSET_LIMIT;
    let offset = calendar_offset.clamp(-limit, limit);
    let total = year * 4 + (i32::from(quarter) - 1) + offset;
    RemoteCalendar {
        today: today.to_string(),
        year: total.div_euclid(4),
        quarter: (total.rem_euclid(4) + 1) as u8,
        offset,
        ..RemoteCalendar::default()
    }
}

pub(super) fn percent_json(percent: Option<String>) -> String {
    match percent {
        Some(value) => json_string(&value),
        None => "null".to_string(),
    }
}

pub(super) fn remote_quarter_json(quarter: &RemoteQuarter) -> String {
    format!(
        "{{\"label\":{},\"year\":{},\"quarter\":{},\"remote\":{},\"office\":{},\
         \"written\":{},\"percent\":{}}}",
        json_string(&quarter.label()),
        quarter.year,
        quarter.quarter,
        quarter.remote,
        quarter.office,
        quarter.written,
        percent_json(quarter.percent())
    )
}

pub(super) fn remote_forecast_json(forecast: &RemoteForecast) -> String {
    format!(
        "{{\"label\":{},\"year\":{},\"quarter\":{},\"remote\":{},\"office\":{},\"known\":{},\
         \"plannedRemote\":{},\"plannedOffice\":{},\"unmarkedRemaining\":{},\"percent\":{}}}",
        json_string(&forecast.label()),
        forecast.year,
        forecast.quarter,
        forecast.remote,
        forecast.office,
        forecast.known,
        forecast.planned_remote,
        forecast.planned_office,
        forecast.unmarked_remaining,
        percent_json(forecast.percent())
    )
}

/// The shown quarter's calendar as one atomic payload: the offset, today, year, and quarter the
/// query echoed, the counts in their wire names, and each day's saved mode (`null` for none), its
/// effective mode, and whether it was written. The view paints from this echo alone.
pub(super) fn remote_calendar_json(calendar: &RemoteCalendar) -> String {
    let days: Vec<String> = calendar
        .days
        .iter()
        .map(|day| {
            let mode = match day.saved_mode {
                Some(mode) => json_string(mode.label()),
                None => "null".to_string(),
            };
            format!(
                "{{\"date\":{},\"mode\":{},\"effective\":{},\"written\":{}}}",
                json_string(&day.date),
                mode,
                json_string(day.effective_mode.label()),
                day.written
            )
        })
        .collect();
    format!(
        "{{\"offset\":{},\"today\":{},\"year\":{},\"quarter\":{},\
         \"counts\":{{\"writtenRemote\":{},\"writtenOffice\":{},\"plannedRemote\":{},\
         \"plannedOffice\":{},\"unmarkedFuture\":{}}},\"days\":[{}]}}",
        calendar.offset,
        json_string(&calendar.today),
        calendar.year,
        calendar.quarter,
        calendar.counts.written_remote,
        calendar.counts.written_office,
        calendar.counts.planned_remote,
        calendar.counts.planned_office,
        calendar.counts.unmarked_future,
        days.join(",")
    )
}

pub(super) fn remote_totals_json(totals: &RemoteTotals) -> String {
    format!(
        "{{\"remote\":{},\"office\":{},\"written\":{},\"percent\":{}}}",
        totals.remote,
        totals.office,
        totals.written,
        percent_json(totals.percent())
    )
}

pub(super) fn remote_history_json(quarters: &[RemoteQuarter]) -> String {
    let items: Vec<String> = quarters.iter().map(remote_quarter_json).collect();
    format!("[{}]", items.join(","))
}

/// The sidebar as the view reads it: the starred pages, then the most recently opened ones.
pub(super) fn sidebar_json(store: &Store) -> String {
    let names = |pages: Vec<lognotes_core::Page>| -> String {
        let quoted: Vec<String> = pages.iter().map(|page| json_string(&page.name)).collect();
        format!("[{}]", quoted.join(","))
    };

    let favourites = names(store.pages_by_favourite().unwrap_or_default());
    let recent = names(store.recent_pages(SIDEBAR_RECENT).unwrap_or_default());
    format!("{{\"favourites\":{favourites},\"recent\":{recent}}}")
}

/// The scheduled section that sits directly under today's blocks. Absent entirely when nothing is due.
pub(super) fn agenda_rows(agenda: &[AgendaRow], theme: &ResolvedTheme) -> Vec<Row> {
    let colours = theme.ink();
    if agenda.is_empty() {
        return Vec::new();
    }

    let mut rows = vec![Row {
        kind: Kind::AgendaHeader,
        date: String::new(),
        block_id: -1,
        depth: 0,
        text: "Scheduled".to_string(),
        marker: None,
        scheduled: None,
        source: String::new(),
        overdue: false,
        html: String::new(),
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: None,
        written: false,
        closed: false,
    }];

    rows.extend(agenda.iter().map(|entry| {
        Row {
            kind: Kind::AgendaRow,
            date: entry.block.scheduled_date.clone().unwrap_or_default(),
            block_id: entry.block.id as i32,
            depth: 0,
            html: markdown::to_html(&entry.block.content, &colours),
            text: entry.block.content.clone(),
            marker: entry.block.marker,
            scheduled: entry.block.scheduled_date.clone(),
            source: entry
                .journal_date
                .clone()
                .unwrap_or_else(|| entry.page_name.clone()),
            overdue: entry.overdue,
            diagram: String::new(),
            diagram_error: String::new(),
            images: String::new(),
            collapsed: false,
            children: 0,
            day_mode: None,
            written: false,
            closed: false,
        }
    }));
    rows
}

pub(super) fn today_chunk(count: u32) -> Vec<String> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    chunk_from(&today, count)
}

/// A QML caret position counts UTF-16 units; the markdown scanner counts bytes.
pub(super) fn link_query_json(text: &str, position: u32) -> String {
    let bytes = byte_offset(text, position);
    let Some(open) = markdown::open_completion(text, bytes) else {
        return String::new();
    };
    let start = text[..open.start].encode_utf16().count();
    let end = text[..open.end].encode_utf16().count();
    format!(
        "{{\"kind\":{},\"start\":{start},\"end\":{end},\"query\":{}}}",
        json_string(open.kind.as_str()),
        json_string(&open.query)
    )
}

pub(super) fn byte_offset(text: &str, position: u32) -> usize {
    let mut utf16 = 0;
    for (byte, character) in text.char_indices() {
        if utf16 >= position {
            return byte;
        }
        utf16 += character.len_utf16() as u32;
    }
    text.len()
}

pub(super) fn older_chunk(oldest: &str, count: u32) -> Vec<String> {
    match chrono::NaiveDate::parse_from_str(oldest, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.checked_sub_days(chrono::Days::new(1)))
    {
        Some(previous) => chunk_from(&previous.format("%Y-%m-%d").to_string(), count),
        None => Vec::new(),
    }
}

pub(super) fn chunk_from(start: &str, count: u32) -> Vec<String> {
    match chrono::NaiveDate::parse_from_str(start, "%Y-%m-%d") {
        Ok(date) => (0..count)
            .filter_map(|back| date.checked_sub_days(chrono::Days::new(back as u64)))
            .map(|day| day.format("%Y-%m-%d").to_string())
            .collect(),
        Err(_) => Vec::new(),
    }
}
