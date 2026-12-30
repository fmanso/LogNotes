//! Extracted from `journal.rs` (agent-efficiency split): same code, smaller file to read
//! and recompile around. Items are `pub(super)`; `super` re-exports them for existing call sites.

use super::day_close::*;
use super::digest::*;
use super::snapshot::*;
use super::weekly::*;
use super::*;

pub(super) fn worker_loop(rx: mpsc::Receiver<Job>, tx: Sender<Job>) {
    let mut store: Option<Store> = None;
    let mut day_close = DayCloseWorker::default();
    let mut weekly = WeeklyWorker::default();
    let mut project_digest = ProjectDigestWorker::default();
    // Diagrams are drawn and images materialised here, off the GUI thread, remembered by hash.
    let mut diagrams = WorkerArt::default();
    // The latest view the app asked for. An agent write refreshes that view after it lands.
    let mut current_dates: Vec<String> = Vec::new();
    let mut current_mode = Mode::Journal;
    // Which quarter the remote-work calendar shows, in quarters from today's. View state of the
    // worker loop, beside the view state above: it survives between snapshots, so a day-mode
    // change (or any other command) never snaps the calendar back to today's quarter.
    let mut current_remote_calendar_offset: i32 = 0;

    while let Ok(job) = rx.recv() {
        match job {
            Job::Start { dates, mode, queue } => {
                current_dates = dates.clone();
                current_mode = mode.clone();
                let opened = match DATABASE_PATH.get() {
                    // The storage error already names the file, so it is not appended again. Opening
                    // through the backup-aware path makes an upgrade write the pre-migration copy.
                    Some(path) => {
                        Store::open_with_migration_backup(path, crate::backup::directory(path))
                            .map_err(|error| error.to_string())
                    }
                    None => Err("no database path was configured".to_string()),
                };
                match opened {
                    Ok(mut opened) => {
                        let _ = opened.expire_ai_pending(&ai::now_utc_string());
                        // A copy before any typing, at most once a day. Failing to write one must not stop
                        // the notes from opening.
                        if let Some(path) = DATABASE_PATH.get() {
                            crate::diagnostics::info(&format!("opened {}", path.display()));
                            if let Some(copy) = opened.migration_copy() {
                                crate::diagnostics::info(&format!(
                                    "pre-migration copy: {}",
                                    copy.display()
                                ));
                            }
                            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                            match crate::backup::daily_and_vacuum(&mut opened, path, &today) {
                                Some(copy) => crate::diagnostics::info(&format!(
                                    "daily backup: {}",
                                    copy.display()
                                )),
                                None => {
                                    crate::diagnostics::warn("could not write the daily backup")
                                }
                            }
                        }
                        // The store swept orphaned assets as it opened; their cache files go
                        // with them, before the first snapshot draws anything.
                        if let Some(path) = DATABASE_PATH.get() {
                            diagrams.images.beside_database(path);
                            diagrams.images.prune(&opened);
                        }
                        let mut outcome = snapshot(
                            &mut opened,
                            &dates,
                            &mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        outcome.backup_warning = backup_warning_json();
                        if !outcome.backup_warning.is_empty() {
                            // Once per launch, on the existing note line: no modal dialog.
                            outcome.note = Some(
                                "A backup copy failed its check — Settings › Backups.".to_string(),
                            );
                        }
                        let _ = reconcile_opt_in_store(&mut opened);
                        let _ = sweep_scheduled_day_close(&mut opened, &mut day_close, &tx, &queue);
                        let _ = sweep_scheduled_weekly(&mut opened, &mut weekly, &tx, &queue);
                        let _ = sweep_scheduled_project_digest(
                            &mut opened,
                            &mut project_digest,
                            &tx,
                            &queue,
                        );
                        let ai_data = ai::store_state(&opened);
                        store = Some(opened);
                        let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                            journal.as_mut().apply_ai_store_data(ai_data);
                        });
                        deliver(queue, outcome);
                    }
                    Err(error) => {
                        crate::diagnostics::error(&format!("could not open the database: {error}"));
                        deliver(
                            queue,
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
                            },
                        )
                    }
                }
            }
            Job::PageAction {
                action,
                dates,
                mode,
                queue,
            } => {
                current_dates = dates.clone();
                current_mode = mode.clone();
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let (note, next) = apply_page_action(store, &mode, action);

                queue_settings(&queue, note, Some(&*store), None);
                if let Some(next) = next {
                    let outcome = snapshot(
                        store,
                        &dates,
                        &next,
                        &mut diagrams,
                        current_remote_calendar_offset,
                    );
                    deliver(queue, outcome);
                }
            }
            Job::Search { query, queue } => {
                let json = match store.as_ref() {
                    Some(store) => match store.search(&query, SEARCH_PAGES, SEARCH_BLOCKS) {
                        Ok(results) => search_json(
                            &results,
                            &theme::resolve_bundle(store).active.ink(),
                            &query,
                        ),
                        Err(error) => search_failed(&error.to_string(), &query),
                    },
                    None => search_failed("the database is not open", &query),
                };
                let _ = queue.queue(move |journal: Pin<&mut Journal>| journal.apply_search(json));
            }
            Job::Completion {
                kind,
                query,
                generation,
                queue,
            } => {
                let json = match store.as_ref() {
                    Some(store) => completion_json(store, &kind, &query, generation),
                    None => completion_json_empty(&kind, &query, generation),
                };
                let _ =
                    queue.queue(move |journal: Pin<&mut Journal>| journal.apply_completion(json));
            }
            Job::Settings {
                action,
                dates,
                mode,
                queue,
            } => {
                current_dates = dates.clone();
                current_mode = mode.clone();
                if let SettingsAction::CheckBackup(backup) = &action {
                    let chosen = Path::new(backup.as_str());
                    let name = chosen
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| backup.clone());
                    if let Err(error) = crate::backup::check_file(chosen) {
                        crate::diagnostics::warn(&format!(
                            "restore check refused {}: {error}",
                            chosen.display()
                        ));
                        let _ = queue.queue(move |journal: Pin<&mut Journal>| {
                            journal.apply_restore_check("failed".to_string(), name)
                        });
                    } else {
                        let _ = queue.queue(move |journal: Pin<&mut Journal>| {
                            journal.apply_restore_check("ok".to_string(), String::new())
                        });
                    }
                    continue;
                }
                if let SettingsAction::Restore(backup) = &action {
                    let Some(database) = DATABASE_PATH.get() else {
                        continue;
                    };
                    let backups_dir = crate::backup::directory(database);
                    let chosen = Path::new(backup.as_str());
                    let chose = chosen
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| backup.clone());
                    crate::diagnostics::info(&format!("restoring {}", chosen.display()));

                    match crate::backup::restore_database(
                        store.as_ref(),
                        database,
                        chosen,
                        &backups_dir,
                    ) {
                        Ok(prepared) => {
                            let pre_restore = prepared.pre_restore().to_path_buf();
                            // The swap needs the file, not the open connection.
                            drop(store.take());
                            let applied = prepared.apply();
                            let applied_ok = applied.is_ok();
                            let saved = applied
                                .as_ref()
                                .map(|path| path.clone())
                                .unwrap_or_else(|_| pre_restore.clone());

                            let reopened = match applied {
                                Ok(_) => Store::open_with_migration_backup(database, &backups_dir),
                                Err(_) => {
                                    // The swap failed. Keep the live graph if it is still there and
                                    // opens; only fall back to the pre-restore copy when it does not.
                                    // Clear stale WAL/SHM sidecars before copying, or the copy would be
                                    // read alongside the old log and come back malformed.
                                    let current = if database.exists() {
                                        Store::open_with_migration_backup(database, &backups_dir)
                                            .ok()
                                    } else {
                                        None
                                    };
                                    match current {
                                        Some(opened) => Ok(opened),
                                        None => {
                                            for suffix in ["-wal", "-shm"] {
                                                let name = database
                                                    .file_name()
                                                    .and_then(|name| name.to_str())
                                                    .unwrap_or("lognotes.db");
                                                let sidecar = database
                                                    .with_file_name(format!("{name}{suffix}"));
                                                let _ = std::fs::remove_file(sidecar);
                                            }
                                            let _ = std::fs::copy(&pre_restore, database);
                                            Store::open_with_migration_backup(
                                                database,
                                                &backups_dir,
                                            )
                                        }
                                    }
                                }
                            };
                            match reopened {
                                Ok(opened) => {
                                    store = Some(opened);
                                    let note = if applied_ok {
                                        format!(
                                            "Restored {chose}; previous database saved as {}",
                                            saved.display()
                                        )
                                    } else {
                                        format!(
                                            "could not finish the restore; previous database saved as {}",
                                            saved.display()
                                        )
                                    };
                                    if applied_ok {
                                        crate::diagnostics::info(&note);
                                    } else {
                                        crate::diagnostics::error(&note);
                                    }
                                    if let Some(path) = DATABASE_PATH.get() {
                                        diagrams.images.beside_database(path);
                                        if let Some(opened) = store.as_ref() {
                                            diagrams.images.prune(opened);
                                        }
                                    }
                                    let outcome = snapshot(
                                        store.as_mut().expect("just opened"),
                                        &dates,
                                        &mode,
                                        &mut diagrams,
                                        current_remote_calendar_offset,
                                    );
                                    queue_settings(
                                        &queue,
                                        note,
                                        store.as_ref(),
                                        Some((String::new(), String::new())),
                                    );
                                    deliver(queue, outcome);
                                }
                                Err(error) => {
                                    let message = format!(
                                        "could not open the restored notes: {error}; the previous database is at {}",
                                        saved.display()
                                    );
                                    crate::diagnostics::error(&message);
                                    deliver(queue, failed_outcome(message));
                                }
                            }
                        }
                        Err(error) => {
                            let check_failed =
                                matches!(error, lognotes_core::Error::BackupCheckFailed(..));
                            let refusal = match &error {
                                lognotes_core::Error::BackupCheckFailed(name, _) => name.clone(),
                                _ => String::new(),
                            };
                            let note = format!("could not restore: {error}");
                            crate::diagnostics::error(&note);
                            if store.is_some() {
                                // The current store was never touched: say so where the user asked.
                                let state = if check_failed { "failed" } else { "" }.to_string();
                                queue_settings(
                                    &queue,
                                    note,
                                    store.as_ref(),
                                    Some((state, refusal)),
                                );
                            } else {
                                deliver(queue, failed_outcome(note));
                            }
                        }
                    }
                    continue;
                }
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let _ = reconcile_opt_in_store(store);
                let (note, reload) = match action {
                    SettingsAction::Refresh => (String::new(), false),
                    SettingsAction::BackUp => {
                        let copied = DATABASE_PATH
                            .get()
                            .and_then(|database| crate::backup::now(store, database));
                        let note = match copied {
                            Some(path) => format!("Copied to {}", path.display()),
                            None => "could not write a backup".to_string(),
                        };
                        if note.starts_with("could not") {
                            crate::diagnostics::error(&note);
                        } else {
                            crate::diagnostics::info(&note);
                        }
                        (note, false)
                    }
                    SettingsAction::Export(directory) => {
                        let note =
                            match lognotes_core::export_markdown(store, Path::new(&directory)) {
                                Ok(moved) => moved_note(
                                    &format!(
                                        "Exported {} pages and {} days to {directory}",
                                        moved.pages, moved.days
                                    ),
                                    &moved,
                                ),
                                Err(error) => format!("could not export: {error}"),
                            };
                        if note.starts_with("could not") {
                            crate::diagnostics::error(&note);
                        } else {
                            crate::diagnostics::info(&note);
                        }
                        (note, false)
                    }
                    SettingsAction::Import(directory, mode) => {
                        let note = match lognotes_core::import_markdown(
                            store,
                            Path::new(&directory),
                            mode,
                        ) {
                            Ok(moved) => moved_note(
                                &format!(
                                    "Imported {} pages and {} days from {directory}",
                                    moved.pages, moved.days
                                ),
                                &moved,
                            ),
                            Err(error) => format!("could not import: {error}"),
                        };
                        if note.starts_with("could not") {
                            crate::diagnostics::error(&note);
                        } else {
                            crate::diagnostics::info(&note);
                        }
                        // Imported notes are notes: show them without asking for a restart.
                        (note, true)
                    }
                    SettingsAction::Restore(_) | SettingsAction::CheckBackup(_) => {
                        (String::new(), false)
                    }
                };
                queue_settings(&queue, note, Some(&*store), None);
                if reload {
                    let outcome = snapshot(
                        store,
                        &dates,
                        &mode,
                        &mut diagrams,
                        current_remote_calendar_offset,
                    );
                    deliver(queue, outcome);
                }
            }
            Job::Agent {
                method,
                params,
                queue,
                reply,
            } => {
                let Some(store) = store.as_mut() else {
                    let _ = reply.send(Err("LogNotes is not ready".to_string()));
                    continue;
                };
                let answer = crate::agent::handle(store, &method, &params);
                if answer.changed {
                    if let Ok(json_text) = &answer.result {
                        if let Some(line) = crate::agent::audit_line(&params, json_text) {
                            crate::diagnostics::info(&line);
                        }
                    }
                    let outcome = snapshot(
                        store,
                        &current_dates,
                        &current_mode,
                        &mut diagrams,
                        current_remote_calendar_offset,
                    );
                    deliver(queue, outcome);
                }
                let _ = reply.send(answer.result);
            }
            Job::AcceptDump {
                row,
                request,
                queue,
            } => {
                let Some(store) = store.as_mut() else {
                    let state = ai::state_error("LogNotes is not ready", "");
                    let _ = queue.queue(move |journal: Pin<&mut Journal>| {
                        journal.set_dump_state(QString::from(state.as_str()))
                    });
                    continue;
                };
                let outcome = match store.replace_block_with_tree(&request) {
                    Ok(replaced) => {
                        let mut outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        outcome.note = Some(format!(
                            "Replaced the dump with {} blocks",
                            replaced.inserted
                        ));
                        outcome.dump_state = Some(ai::state_idle());
                        outcome.focus_row = Some(row);
                        outcome
                    }
                    Err(error) => {
                        let mut outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        let message = error.to_string();
                        outcome.note = Some(message.clone());
                        outcome.dump_state = Some(ai::state_error(&message, ""));
                        outcome
                    }
                };
                deliver(queue, outcome);
            }
            Job::AiSetSetting { key, value, queue } => {
                if let Some(store) = store.as_mut() {
                    let _ = lognotes_core::ai::settings::set_setting(store, &key, &value);
                    if key.ends_with(".projects") {
                        let _ = reconcile_opt_in_store(store);
                    }
                    let data = ai::store_state(store);
                    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_store_data(data);
                    });
                }
            }
            Job::AiProbe { queue } => {
                let enabled = store
                    .as_ref()
                    .map(|store| {
                        lognotes_core::ai::settings::read_bool(
                            store,
                            lognotes_core::ai::settings::ENABLED_KEY,
                            true,
                        )
                        .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if enabled {
                    ai::probe_async(queue);
                } else {
                    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_probe("idle", "");
                    });
                }
            }
            Job::DumpPreflight {
                generation,
                source,
                pages,
                queue,
            } => {
                let (active, language) = match store.as_ref() {
                    Some(store) => {
                        let active = lognotes_core::ai::feature_by_id("dump")
                            .map(|feature| {
                                lognotes_core::ai::feature_active(store, &feature).unwrap_or(false)
                            })
                            .unwrap_or(false);
                        let language = lognotes_core::ai::settings::load(store)
                            .map(|settings| settings.language)
                            .unwrap_or(lognotes_core::ai::Language::Auto);
                        (active, language)
                    }
                    None => (false, lognotes_core::ai::Language::Auto),
                };
                if active {
                    ai::fetch(queue, generation, source, pages, language);
                } else {
                    let failure = ai::DumpFailure {
                        message: "AI features are turned off.".to_string(),
                        raw: String::new(),
                    };
                    let _ = queue.queue(move |journal: Pin<&mut Journal>| {
                        journal.apply_dump(generation, Err(failure));
                    });
                }
            }
            Job::AiReviewPending {
                id,
                generation,
                queue,
            } => {
                let sheet = match store.as_mut() {
                    Some(store) => {
                        let pending = store.ai_pending_run(id).ok().flatten();
                        if let Some(pending) = pending
                            && pending.feature == project_digest::FEATURE_ID
                        {
                            open_digest_pending(store, &mut project_digest, pending, generation)
                        } else {
                            let sheet = ai::pending_sheet(store, id, generation);
                            let pending = store.ai_pending_run(id).ok().flatten();
                            match pending {
                                Some(pending) if pending.feature == weekly_review::FEATURE_ID => {
                                    if let Some(payload) =
                                        weekly_review::WeeklyPayload::decode(&pending.payload)
                                    {
                                        let proposal = payload.proposal();
                                        let roots = weekly_review::week_roots(store, &payload.week)
                                            .unwrap_or_default();
                                        let old_root = if roots.len() == 1 {
                                            roots.first().copied()
                                        } else {
                                            None
                                        };
                                        let warning = old_root.and_then(|root_id| {
                                            weekly_review::replacement_warning(
                                                store,
                                                &payload.week,
                                                root_id,
                                            )
                                            .ok()
                                            .flatten()
                                        });
                                        let token = weekly.token();
                                        let settings =
                                            weekly_review::WeeklyReviewSettings::from_store(store)
                                                .unwrap_or_default();
                                        let (host, model) = ai::feature_destination(
                                            store,
                                            weekly_review::FEATURE_ID,
                                        );
                                        weekly.runs.insert(
                                            token,
                                            WeeklyRun {
                                                token,
                                                generation,
                                                kind: "pending",
                                                week: weekly_review::parse_week_label(
                                                    &payload.week,
                                                )
                                                .unwrap_or_else(|| {
                                                    weekly_review::WeekRange::from_date(
                                                        chrono::Local::now().date_naive(),
                                                    )
                                                }),
                                                week_choice: String::new(),
                                                scheduled: true,
                                                sent: true,
                                                scope: None,
                                                settings,
                                                proposal: Some(proposal),
                                                run_id: Some(pending.run_id),
                                                pending_id: Some(pending.id),
                                                old_root,
                                                warning,
                                                sentence: payload.sentence,
                                                partial_notice: payload.partial_notice,
                                                partial_always: payload.partial_always,
                                                draft: None,
                                                draft_error: None,
                                                draft_revision: 0,
                                                draft_selection: None,
                                                draft_call: None,
                                                host,
                                                model,
                                            },
                                        );
                                        weekly.active = Some(token);
                                    } else {
                                        weekly.active = None;
                                    }
                                }
                                Some(pending)
                                    if pending.feature
                                        == lognotes_core::ai::day_close::FEATURE_ID =>
                                {
                                    if let Some(payload) =
                                        lognotes_core::ai::day_close::DayClosePayload::decode(
                                            &pending.payload,
                                        )
                                    {
                                        let run_row = store.ai_run_log().ok().and_then(|rows| {
                                            rows.into_iter().find(|row| row.id == pending.run_id)
                                        });
                                        let (dropped, capped) = run_row
                                            .map(|row| (row.dropped, row.capped_output))
                                            .unwrap_or((0, 0));
                                        let proposal =
                                            lognotes_core::ai::day_close::DayCloseProposal {
                                                lines: payload.lines.clone(),
                                                dropped,
                                                capped_output: capped,
                                                truncated_input: Default::default(),
                                                raw: String::new(),
                                                all_sections_enabled: payload.all_sections_enabled,
                                            };
                                        let roots = lognotes_core::ai::day_close::close_roots(
                                            store,
                                            &payload.date,
                                        )
                                        .unwrap_or_default();
                                        let old_root = if roots.len() == 1 {
                                            roots.first().copied()
                                        } else {
                                            None
                                        };
                                        let token = day_close.token();
                                        let settings =
                                        lognotes_core::ai::day_close::DayCloseSettings::from_store(
                                            store,
                                        )
                                        .unwrap_or_default();
                                        day_close.runs.insert(
                                            token,
                                            DayCloseRun {
                                                token,
                                                generation,
                                                date: payload.date,
                                                scheduled: true,
                                                sent: false,
                                                scope: None,
                                                settings,
                                                proposal: Some(proposal),
                                                run_id: Some(pending.run_id),
                                                pending_id: Some(pending.id),
                                                old_root,
                                            },
                                        );
                                        day_close.active = Some(token);
                                        weekly.active = None;
                                    } else {
                                        day_close.active = None;
                                        weekly.active = None;
                                    }
                                }
                                _ => {
                                    day_close.active = None;
                                    weekly.active = None;
                                }
                            }
                            sheet
                        }
                    }
                    None => ai::sheet_closed(),
                };
                let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                    journal.as_mut().apply_ai_sheet(sheet);
                });
            }
            Job::AiRejectPending { id, queue } => {
                if let Some(store) = store.as_mut() {
                    let _ = store.discard_ai_pending_run(id);
                    if let Some(active) = day_close.active
                        && day_close
                            .runs
                            .get(&active)
                            .is_some_and(|run| run.pending_id == Some(id))
                    {
                        day_close.runs.remove(&active);
                        day_close.active = None;
                    }
                    if let Some(active) = weekly.active
                        && weekly
                            .runs
                            .get(&active)
                            .is_some_and(|run| run.pending_id == Some(id))
                    {
                        weekly.runs.remove(&active);
                        weekly.active = None;
                    }
                    if let Some(active) = project_digest.active
                        && project_digest
                            .runs
                            .get(&active)
                            .is_some_and(|run| run.pending_id == Some(id))
                    {
                        project_digest.runs.remove(&active);
                        project_digest.active = None;
                    }
                    let data = ai::store_state(store);
                    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_store_data(data);
                        journal.as_mut().apply_ai_sheet(ai::sheet_closed());
                    });
                }
            }
            Job::AiTick { queue } => {
                if let Some(store) = store.as_mut() {
                    let _ = store.expire_ai_pending(&ai::now_utc_string());
                    let _ = reconcile_opt_in_store(store);
                    let _ = sweep_scheduled_day_close(store, &mut day_close, &tx, &queue);
                    let _ = sweep_scheduled_weekly(store, &mut weekly, &tx, &queue);
                    let _ = sweep_scheduled_project_digest(store, &mut project_digest, &tx, &queue);
                    let data = ai::store_state(store);
                    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_store_data(data);
                    });
                }
            }
            Job::DayCloseStart {
                date,
                generation,
                queue,
            } => {
                if !day_close.can_start_manual() {
                    continue;
                }
                if let Some(store) = store.as_mut() {
                    start_day_close_manual(store, &mut day_close, generation, &date, &queue, &tx);
                }
            }
            Job::DayCloseSend { generation, queue } => {
                let Some(store) = store.as_mut() else {
                    continue;
                };
                if !day_close.can_send(generation) {
                    continue;
                }
                let Some(active) = day_close.active else {
                    continue;
                };
                if let Some(run) = day_close.runs.get_mut(&active) {
                    run.sent = true;
                }
                let spawned = day_close
                    .runs
                    .get(&active)
                    .is_some_and(|run| spawn_day_close_provider(store, run, &queue, &tx, true));
                if !spawned {
                    day_close.runs.remove(&active);
                    day_close.active = None;
                }
            }
            Job::DayCloseFinish {
                token,
                generation,
                call,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    finish_day_close(store, &mut day_close, token, generation, call, &queue);
                }
            }
            Job::DayCloseAccept {
                generation,
                accepted,
                queue,
            } => {
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let Some(active) = day_close.active else {
                    continue;
                };
                let Some(run) = day_close.runs.get(&active) else {
                    continue;
                };
                if run.generation != generation {
                    continue;
                }
                let date = run.date.clone();
                let pending_id = run.pending_id;
                let run_id = run.run_id;
                let Some(proposal) = run.proposal.clone() else {
                    continue;
                };
                let accepted_set = parse_accepted_indices(&accepted);
                let selected: Vec<&lognotes_core::ai::day_close::DayCloseLine> = proposal
                    .lines
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| accepted_set.contains(index))
                    .map(|(_, line)| line)
                    .collect();
                if selected.is_empty() {
                    continue;
                }
                let roots =
                    lognotes_core::ai::day_close::close_roots(store, &date).unwrap_or_default();
                if roots.len() > 1 {
                    let sentence = duplicate_close_sentence();
                    let _ = store.log_ai_refusal(
                        lognotes_core::ai::day_close::FEATURE_ID,
                        &date,
                        Some(&date),
                        None,
                        None,
                        sentence,
                        None,
                    );
                    let sheet = day_close_sheet(
                        generation,
                        &date,
                        "error",
                        "",
                        "",
                        sentence,
                        "",
                        true,
                        &[],
                        0,
                        0,
                        proposal.all_sections_enabled,
                        None,
                        true,
                        "day_close",
                        pending_id,
                    );
                    queue_sheet(&queue, sheet);
                    queue_store_state(&queue, ai::store_state(store));
                    continue;
                }
                let old_root = roots.first().copied();
                let written = match lognotes_core::ai::day_close::write_close(
                    store, &date, old_root, &selected,
                ) {
                    Ok(written) => written,
                    Err(_) => continue,
                };
                let complete = proposal.complete_when_accepting(selected.len());
                let accepted_at = ai::now_utc_string();
                if let Some(pending_id) = pending_id {
                    let _ = store.accept_ai_pending_run(
                        pending_id,
                        &accepted_at,
                        &written.output_hash,
                        complete,
                    );
                } else if let Some(run_id) = run_id {
                    let _ =
                        store.accept_ai_run(run_id, &accepted_at, &written.output_hash, complete);
                }
                day_close.runs.remove(&active);
                day_close.active = None;
                let outcome = snapshot(
                    store,
                    &current_dates,
                    &current_mode,
                    &mut diagrams,
                    current_remote_calendar_offset,
                );
                let data = ai::store_state(store);
                let closed = ai::sheet_closed();
                let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                    journal.as_mut().apply(outcome);
                    journal.as_mut().apply_ai_store_data(data);
                    journal.as_mut().apply_ai_sheet(closed);
                });
            }
            Job::DayCloseCopySheet {
                generation,
                accepted,
                queue,
            } => {
                let Some(store) = store.as_ref() else {
                    continue;
                };
                let Some(active) = day_close.active else {
                    continue;
                };
                let copied = {
                    let Some(run) = day_close.runs.get(&active) else {
                        continue;
                    };
                    if run.generation != generation {
                        continue;
                    }
                    let Some(proposal) = run.proposal.as_ref() else {
                        continue;
                    };
                    let indices = parse_accepted_indices(&accepted);
                    lognotes_core::ai::day_close::standup_from_proposal(
                        store, &run.date, proposal, &indices,
                    )
                    .ok()
                };
                if let Some(standup) = copied {
                    let nonce = day_close.next_copy_nonce();
                    let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_copy(
                            standup.text,
                            standup.sentence,
                            "sheet",
                            nonce,
                        );
                    });
                }
            }
            Job::DayCloseCopyRoot { block_id, queue } => {
                let Some(store) = store.as_ref() else {
                    continue;
                };
                let copied = lognotes_core::ai::day_close::standup_from_root(store, block_id)
                    .ok()
                    .flatten();
                if let Some(standup) = copied {
                    let nonce = day_close.next_copy_nonce();
                    let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_copy(
                            standup.text,
                            standup.sentence,
                            "root",
                            nonce,
                        );
                    });
                }
            }
            Job::DayCloseCancel { generation } => {
                if let Some(active) = day_close.active
                    && day_close
                        .runs
                        .get(&active)
                        .is_some_and(|run| run.generation == generation)
                {
                    day_close.runs.remove(&active);
                    day_close.active = None;
                }
            }
            Job::WeeklyStart { generation, queue } => {
                if !weekly.can_start_manual() {
                    continue;
                }
                if let Some(store) = store.as_mut() {
                    start_weekly_manual(store, &mut weekly, generation, &queue, &tx);
                }
            }
            Job::WeeklySelectWeek {
                generation,
                choice,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    weekly_select_week(store, &mut weekly, generation, &choice, &queue);
                }
            }
            Job::WeeklySend { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    weekly_send(store, &mut weekly, generation, &queue, &tx);
                }
            }
            Job::WeeklyFinish {
                token,
                generation,
                call,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    finish_weekly(store, &mut weekly, token, generation, call, &queue);
                }
            }
            Job::WeeklyAccept {
                generation,
                accepted,
                include_draft,
                queue,
            } => {
                let Some(store) = store.as_mut() else {
                    continue;
                };
                match weekly_accept_core(
                    store,
                    &mut weekly,
                    generation,
                    &accepted,
                    include_draft,
                    &queue,
                ) {
                    WeeklyAcceptResult::Written { data, closed } => {
                        let outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                            journal.as_mut().apply(outcome);
                            journal.as_mut().apply_ai_store_data(data);
                            journal.as_mut().apply_ai_sheet(closed);
                        });
                    }
                    WeeklyAcceptResult::Done => {}
                }
            }
            Job::WeeklyDraftStart {
                generation,
                accepted,
                queue,
            } => {
                if let Some(store) = store.as_ref() {
                    weekly_draft_start(store, &mut weekly, generation, &accepted, &queue, &tx);
                }
            }
            Job::WeeklyDraftSend { generation, queue } => {
                if let Some(store) = store.as_ref() {
                    weekly_draft_send(store, &mut weekly, generation, &queue, &tx);
                }
            }
            Job::WeeklyDraftCancel { generation, queue } => {
                weekly_draft_cancel(&mut weekly, generation, &queue);
            }
            Job::WeeklyDraftSelectionChanged { generation, queue } => {
                weekly_draft_selection_changed(&mut weekly, generation, &queue);
            }
            Job::WeeklyDraftFinish {
                call_id,
                generation,
                call,
                queue,
            } => {
                finish_weekly_draft(&mut weekly, generation, call_id, call, &queue);
            }
            Job::WeeklyCancel { generation } => {
                weekly_cancel(&mut weekly, generation);
            }
            Job::DigestStart {
                page,
                full,
                generation,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    start_digest_manual(
                        store,
                        &mut project_digest,
                        generation,
                        &page,
                        full,
                        &queue,
                        &tx,
                    );
                }
            }
            Job::DigestFull { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    digest_confirm_to_full(store, &mut project_digest, generation, &queue);
                }
            }
            Job::DigestSend { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    digest_send(store, &mut project_digest, generation, &queue, &tx);
                }
            }
            Job::DigestFinish { token, call, queue } => {
                if let Some(store) = store.as_mut() {
                    let in_batch = project_digest
                        .batch
                        .as_ref()
                        .is_some_and(|batch| batch.token == Some(token));
                    let needs_snapshot = if in_batch {
                        finish_digest_batch(store, &mut project_digest, token, call, &queue, &tx)
                    } else {
                        finish_digest_provider(store, &mut project_digest, token, call, &queue)
                    };
                    if needs_snapshot {
                        let outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        deliver(queue, outcome);
                    }
                }
            }
            Job::DigestAccept {
                generation,
                accepted,
                clear_brief,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    let needs_snapshot = digest_accept(
                        store,
                        &mut project_digest,
                        generation,
                        &accepted,
                        clear_brief,
                        &queue,
                    );
                    if needs_snapshot {
                        let outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        deliver(queue, outcome);
                    }
                }
            }
            Job::DigestConfirmBack { generation, queue } => {
                if let Some(store) = store.as_ref() {
                    digest_confirm_back(store, &mut project_digest, generation, &queue);
                }
            }
            Job::DigestStaleRefresh { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    digest_stale_refresh(store, &mut project_digest, generation, &queue, &tx);
                }
            }
            Job::DigestAdvance { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    let needs_snapshot =
                        digest_advance(store, &mut project_digest, generation, &queue);
                    if needs_snapshot {
                        let outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        deliver(queue, outcome);
                    }
                }
            }
            Job::DigestRefreshAll { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    start_digest_refresh_all(store, &mut project_digest, generation, &queue);
                }
            }
            Job::DigestBatchSend { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    digest_batch_send(store, &mut project_digest, generation, &queue, &tx);
                }
            }
            Job::DigestCancel { generation } => {
                if let Some(active) = project_digest.active
                    && project_digest
                        .runs
                        .get(&active)
                        .is_some_and(|run| run.generation == generation)
                {
                    project_digest.runs.remove(&active);
                    project_digest.active = None;
                }
                if project_digest
                    .batch
                    .as_ref()
                    .is_some_and(|batch| batch.generation == generation)
                {
                    project_digest.batch = None;
                }
            }
            Job::DigestOptIn { page, opted, queue } => {
                if let Some(store) = store.as_mut() {
                    if let Ok(Some(page)) = store.page_by_name(&page) {
                        if opted {
                            let _ = project_digest::add_opted_in(store, page.id);
                        } else {
                            let _ = project_digest::remove_opted_in(store, page.id);
                        }
                        let verb = if opted { "added to" } else { "removed from" };
                        let sentence = format!("{} {verb} scheduled refresh.", page.name);
                        queue_note_and_announce(&queue, None, Some(sentence));
                    }
                    let data = ai::store_state(store);
                    queue_store_state(&queue, data);
                }
            }
            Job::DigestRemoveOptIn { page_id, queue } => {
                if let Some(store) = store.as_mut() {
                    let name = store
                        .page(page_id)
                        .ok()
                        .map(|page| page.name)
                        .unwrap_or_default();
                    let _ = project_digest::remove_opted_in(store, page_id);
                    if !name.is_empty() {
                        queue_note_and_announce(
                            &queue,
                            None,
                            Some(format!("{name} removed from scheduled refresh.")),
                        );
                    }
                    let data = ai::store_state(store);
                    queue_store_state(&queue, data);
                }
            }
            Job::DigestDismissReconciliation { queue } => {
                if let Some(store) = store.as_mut() {
                    let _ = project_digest::dismiss_reconciliation(store);
                    let data = ai::store_state(store);
                    queue_store_state(&queue, data);
                }
            }
            Job::AiFixturePending { queue } => {
                if let Some(store) = store.as_mut() {
                    let now = ai::now_utc_string();
                    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                    if let Ok(run) = store.record_ai_run(&lognotes_core::NewRunLog {
                        feature: "day_close",
                        period: &today,
                        schedule_period: Some(&today),
                        subject_id: None,
                        started_at: Some(&now),
                        outcome: lognotes_core::RunOutcome::Success,
                        billed: true,
                        sentence: "Closed the day.",
                        dropped: 0,
                        capped_output: 0,
                        truncated_input_blocks: 0,
                        truncated_input_days: 0,
                        source_hash: Some("fixture-source"),
                        output_hash: Some("fixture-output"),
                    }) && store
                        .create_ai_pending_run(&lognotes_core::NewPendingRun {
                            run_id: run,
                            feature: "day_close",
                            period: &today,
                            subject_id: None,
                            payload: "{}",
                            created_at: Some(&now),
                            expires_at: None,
                        })
                        .is_ok()
                    {
                        let data = ai::store_state(store);
                        let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                            journal.as_mut().apply_ai_store_data(data);
                        });
                    }
                }
            }
            Job::Flush { command, done } => {
                current_remote_calendar_offset =
                    remote_calendar_offset_after(current_remote_calendar_offset, &command);
                if let Some(store) = store.as_mut() {
                    let _ = run_command(store, command);
                }
                let _ = done.send(());
            }
            Job::SaveDocument { name, document } => {
                if let Some(store) = store.as_mut()
                    && let Ok(Some(board)) = store.board_by_name(&name)
                {
                    if let Err(error) = store.save_board_document(board.page_id, &document) {
                        crate::diagnostics::warn(&format!(
                            "could not save the board document: {error}"
                        ));
                    }
                }
            }
            Job::Blocks { ids, queue } => {
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let json = block_map_json(store, &ids, &mut diagrams);
                let _ = queue.queue(move |journal: Pin<&mut Journal>| journal.apply_blocks(json));
            }
            Job::LoadMore { dates, mode, queue } => {
                if !matches!(&mode, Mode::Journal) {
                    continue;
                }
                current_dates = dates.clone();
                current_mode = mode.clone();
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let outcome = snapshot(
                    store,
                    &dates,
                    &mode,
                    &mut diagrams,
                    current_remote_calendar_offset,
                );
                let _ = queue.queue(move |journal: Pin<&mut Journal>| journal.apply_more(outcome));
            }
            Job::Run {
                command,
                dates,
                mode,
                queue,
            } => {
                current_dates = dates.clone();
                current_mode = mode.clone();
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let soft_command = matches!(
                    command.as_ref(),
                    Some(
                        Command::BoardCreate { .. }
                            | Command::SaveCustomTheme { .. }
                            | Command::DeleteCustomTheme { .. }
                    )
                );
                if let Some(command) = &command {
                    current_remote_calendar_offset =
                        remote_calendar_offset_after(current_remote_calendar_offset, command);
                }
                let run = match command {
                    Some(command) => run_command(store, command),
                    None => Ok(None),
                };
                // A named page can disappear under the view (undoing its rename). Fall back to the
                // journal rather than leaving an empty page you could type into and recreate.
                let mut mode = mode;
                if let Mode::Page(name) = &mode {
                    if !lognotes_core::is_date_name(name)
                        && store.page_by_name(name).ok().flatten().is_none()
                    {
                        mode = Mode::Journal;
                    }
                }
                let outcome = match run {
                    Ok(note) => {
                        let mut outcome = snapshot(
                            store,
                            &dates,
                            &mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        if note.is_some() {
                            outcome.note = note;
                        }
                        outcome
                    }
                    Err(error) if soft_command => {
                        // A refused gesture must not replace the canvas with the fatal error pane.
                        let mut outcome = snapshot(
                            store,
                            &dates,
                            &mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        outcome.note = Some(error);
                        outcome
                    }
                    Err(error) => Outcome {
                        error: Some(error),
                        days: Vec::new(),
                        agenda: Vec::new(),
                        diagrams: HashMap::new(),
                        images: HashMap::new(),
                        page: None,
                        sidebar: sidebar_json(store),
                        theme: theme::resolve_bundle(store).active.id,
                        themes: theme::resolve_bundle(store).to_json(),
                        font_family: theme::effective_font_family(
                            store,
                            &theme::resolve_bundle(store),
                        ),
                        note_size: note_size_value(store),
                        view: "journal",
                        board: None,
                        search_rows: Vec::new(),
                        page_favourite: false,
                        note: None,
                        backup_warning: String::new(),
                        page_names: page_names_json(store),
                        board_names: board_names_json(store),
                        dump_state: None,
                        focus_row: None,
                        mode: mode.clone(),
                        ready: true,
                        can_undo: store.can_undo(),
                        can_redo: store.can_redo(),
                        remote: RemoteSummary::default(),
                    },
                };
                deliver(queue, outcome);
            }
        }
    }
}
