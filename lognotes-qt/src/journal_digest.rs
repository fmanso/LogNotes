//! Extracted from `journal.rs` (agent-efficiency split): same code, smaller file to read
//! and recompile around. Items are `pub(super)`; `super` re-exports them for existing call sites.

use super::day_close::*;
use super::*;

#[derive(Default)]
pub(super) struct ProjectDigestWorker {
    pub(super) next_token: u64,
    pub(super) runs: HashMap<u64, DigestRun>,
    pub(super) active: Option<u64>,
    pub(super) batch: Option<DigestBatch>,
}

impl ProjectDigestWorker {
    pub(super) fn token(&mut self) -> u64 {
        self.next_token = self.next_token.wrapping_add(1).max(1);
        self.next_token
    }
}

#[derive(Clone)]
pub(super) struct DigestRun {
    pub(super) token: u64,
    pub(super) generation: u64,
    pub(super) page_id: i64,
    pub(super) page_name: String,
    pub(super) full: bool,
    pub(super) scheduled: bool,
    pub(super) sent: bool,
    pub(super) kind: &'static str,
    pub(super) settings: project_digest::ProjectDigestSettings,
    pub(super) host: String,
    pub(super) model: String,
    pub(super) schedule_period: Option<String>,
    pub(super) scope: Option<project_digest::ProjectDigestScope>,
    pub(super) payload: Option<project_digest::DigestPayload>,
    pub(super) proposal: Option<project_digest::ProjectDigestProposal>,
    pub(super) run_id: Option<i64>,
    pub(super) pending_id: Option<i64>,
    pub(super) sentence: String,
    pub(super) warning: Option<project_digest::DigestReplaceWarning>,
    pub(super) stale: bool,
    pub(super) empty_reply: bool,
    pub(super) hint_error: Option<String>,
    pub(super) confirm_line: String,
    pub(super) confirm_back: bool,
    pub(super) saved: Option<Box<DigestRun>>,
}

impl DigestRun {
    pub(super) fn title(&self) -> String {
        format!("Project digest · {}", self.page_name)
    }

    pub(super) fn proposal_ref(&self) -> Option<project_digest::ProjectDigestProposal> {
        if let Some(proposal) = &self.proposal {
            return Some(proposal.clone());
        }
        self.payload.as_ref().map(|payload| payload.proposal())
    }

    pub(super) fn lines(&self) -> Vec<project_digest::DigestSheetLine> {
        if self.stale || self.empty_reply || self.hint_error.is_some() {
            return Vec::new();
        }
        self.proposal_ref()
            .map(|proposal| proposal.sheet_lines())
            .unwrap_or_default()
    }

    pub(super) fn brief_line_indices(&self) -> Vec<usize> {
        self.lines()
            .into_iter()
            .filter(|line| {
                matches!(
                    line.target,
                    project_digest::DigestTarget::BriefCurrent(_)
                        | project_digest::DigestTarget::BriefDecisions(_)
                        | project_digest::DigestTarget::BriefOpen(_)
                )
            })
            .map(|line| line.index)
            .collect()
    }

    pub(super) fn effective_deferred_notice(&self) -> String {
        if let Some(payload) = &self.payload {
            return payload.deferred_sentence().unwrap_or_default();
        }
        self.scope
            .as_ref()
            .and_then(|scope| scope.deferred_sentence())
            .unwrap_or_default()
    }

    pub(super) fn effective_has_existing_brief(&self) -> bool {
        if let Some(payload) = &self.payload {
            return payload.existing_brief;
        }
        self.scope
            .as_ref()
            .is_some_and(|scope| scope.existing_brief)
    }

    pub(super) fn effective_total_days(&self) -> usize {
        if let Some(payload) = &self.payload {
            return payload.total_days;
        }
        self.scope
            .as_ref()
            .map(|scope| scope.total_source_days)
            .unwrap_or(0)
    }

    pub(super) fn effective_through(&self) -> String {
        if let Some(payload) = &self.payload {
            return payload.through.clone();
        }
        self.scope
            .as_ref()
            .map(|scope| scope.through.clone())
            .unwrap_or_default()
    }
}

pub(super) fn digest_sheet_json(
    store: &Store,
    run: &DigestRun,
    generation: u64,
    mode: &str,
    error: &str,
    raw: &str,
    hint: bool,
    pending_meta: Option<ai::PendingSheetMeta>,
    extra_action_text: &str,
    close_enabled: bool,
    close_disabled_reason: &str,
    batch: Option<serde_json::Value>,
) -> String {
    let lines = run.lines();
    let brief_line_indices = run.brief_line_indices();
    let proposal = run.proposal_ref();
    let dropped = proposal.as_ref().map(|p| p.dropped).unwrap_or(0);
    let capped_output = proposal.as_ref().map(|p| p.capped_output).unwrap_or(0);
    let truncated_input = proposal
        .as_ref()
        .map(|p| p.truncated_input)
        .unwrap_or_default();
    let warning_text = run
        .warning
        .as_ref()
        .filter(|_| !run.stale && !run.empty_reply)
        .map(|warning| warning.sentence(&run.page_name))
        .unwrap_or_default();
    let accept_confirm_label = if run.warning.is_some() && !run.stale && !run.empty_reply {
        project_digest::REPLACE_CONFIRM_LABEL
    } else {
        ""
    };
    let stale_sentence =
        "The digest or its sources changed since this sheet was prepared; re-run the refresh.";
    let sentence = if run.stale && mode == "result" {
        stale_sentence
    } else if run.hint_error.is_some() && mode == "error" {
        ""
    } else {
        run.sentence.as_str()
    };
    let confirm_send_label = if run.full {
        "Send full re-synthesis"
    } else {
        "Send"
    };
    let deferred_notice = run.effective_deferred_notice();
    let title = run.title();
    let full_warning = if run.full && !run.stale && !run.empty_reply && mode == "confirm" {
        run.scope
            .as_ref()
            .map(|scope| scope.full_confirm_warning())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let _ = store;
    ai::ProjectDigestSheetView {
        kind: run.kind,
        generation,
        title: title.as_str(),
        page_name: run.page_name.as_str(),
        full_warning: full_warning.as_str(),
        mode,
        sentence,
        confirm_line: &run.confirm_line,
        confirm_send_label,
        confirm_back: run.confirm_back,
        error: if mode == "error" { error } else { "" },
        raw: if mode == "error" { raw } else { "" },
        hint,
        full: run.full,
        lines: &lines,
        dropped,
        capped_output,
        truncated_input,
        warning_text: &warning_text,
        accept_confirm_label,
        stale: run.stale,
        stale_sentence,
        empty_reply: run.empty_reply,
        deferred_notice: &deferred_notice,
        has_existing_brief: run.effective_has_existing_brief(),
        brief_off: !run.settings.brief,
        brief_line_indices: &brief_line_indices,
        total_days: run.effective_total_days(),
        pending_id: run.pending_id,
        pending_meta: pending_meta.as_ref(),
        extra_action_text,
        extra_action_enabled: true,
        close_enabled,
        close_disabled_reason,
        host: &run.host,
        model: &run.model,
        batch,
        batch_confirm: false,
    }
    .to_json()
}

pub(super) fn digest_hint_sheet(
    store: &Store,
    generation: u64,
    page_name: &str,
    sentence: &str,
    host: &str,
    model: &str,
) -> String {
    let run = DigestRun {
        token: 0,
        generation,
        page_id: 0,
        page_name: page_name.to_string(),
        full: false,
        scheduled: false,
        sent: false,
        kind: "",
        settings: project_digest::ProjectDigestSettings::default(),
        host: host.to_string(),
        model: model.to_string(),
        schedule_period: None,
        scope: None,
        payload: None,
        proposal: None,
        run_id: None,
        pending_id: None,
        sentence: String::new(),
        warning: None,
        stale: false,
        empty_reply: false,
        hint_error: Some(sentence.to_string()),
        confirm_line: String::new(),
        confirm_back: false,
        saved: None,
    };
    let mut value: serde_json::Value = serde_json::from_str(&digest_sheet_json(
        store, &run, generation, "error", sentence, "", true, None, "", true, "", None,
    ))
    .unwrap_or_else(|_| serde_json::json!({"active": false}));
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "title".to_string(),
            serde_json::json!(format!("Project digest · {page_name}")),
        );
    }
    value.to_string()
}

pub(super) fn digest_provider_config(store: &Store) -> Result<lognotes_core::Config, String> {
    let Some(path) = ai::config_path() else {
        return Err("no data folder is configured".to_string());
    };
    let config = lognotes_core::Config::load(&path).map_err(|error| error.to_string())?;
    let feature_settings = lognotes_core::ai::feature_by_id(project_digest::FEATURE_ID)
        .and_then(|feature| lognotes_core::ai::settings::load_feature(store, &feature).ok());
    Ok(config
        .with_model(
            feature_settings
                .as_ref()
                .map(|settings| settings.model.as_str()),
        )
        .with_feature_session(
            feature_settings
                .as_ref()
                .map(|settings| settings.session_id.as_str()),
        ))
}

pub(super) fn digest_current_slot(store: &Store) -> Option<String> {
    let feature = lognotes_core::ai::feature_by_id(project_digest::FEATURE_ID)?;
    let settings = lognotes_core::ai::settings::load_feature(store, &feature).ok()?;
    let mode = settings
        .schedule
        .as_ref()
        .map(|schedule| schedule.mode)
        .unwrap_or(lognotes_core::ai::ScheduleMode::Manual);
    let cadence = if mode == lognotes_core::ai::ScheduleMode::Daily {
        lognotes_core::ai::Cadence::Daily
    } else {
        lognotes_core::ai::Cadence::Weekly
    };
    let local_now = chrono::Local::now().naive_local();
    let slot_date = settings
        .schedule
        .as_ref()
        .and_then(|schedule| schedule.latest_slot_date(local_now))
        .unwrap_or_else(|| local_now.date());
    Some(lognotes_core::ai::schedule_period(cadence, slot_date))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn record_digest_row(
    store: &mut Store,
    page_id: i64,
    period: &str,
    schedule_period: Option<&str>,
    outcome: lognotes_core::RunOutcome,
    billed: bool,
    sentence: &str,
    dropped: usize,
    capped_output: usize,
    truncated: lognotes_core::TruncatedInput,
    source_hash: Option<&str>,
    output_hash: Option<&str>,
) -> lognotes_core::Result<i64> {
    store.record_ai_run(&lognotes_core::NewRunLog {
        feature: project_digest::FEATURE_ID,
        period,
        schedule_period,
        subject_id: Some(page_id),
        started_at: None,
        outcome,
        billed,
        sentence,
        dropped,
        capped_output,
        truncated_input_blocks: truncated.blocks,
        truncated_input_days: truncated.days,
        source_hash,
        output_hash,
    })
}

pub(super) fn log_digest_refusal(
    store: &mut Store,
    page_id: Option<i64>,
    period: &str,
    schedule_period: Option<&str>,
    detail: &str,
    source_hash: Option<&str>,
) {
    let _ = store.record_ai_run(&lognotes_core::NewRunLog {
        feature: project_digest::FEATURE_ID,
        period,
        schedule_period,
        subject_id: page_id,
        started_at: None,
        outcome: lognotes_core::RunOutcome::Refused,
        billed: false,
        sentence: detail,
        dropped: 0,
        capped_output: 0,
        truncated_input_blocks: 0,
        truncated_input_days: 0,
        source_hash,
        output_hash: None,
    });
}

pub(super) fn log_digest_local_empty(
    store: &mut Store,
    page_id: i64,
    period: &str,
    schedule_period: Option<&str>,
    detail: &str,
    source_hash: &str,
) {
    let _ = record_digest_row(
        store,
        page_id,
        period,
        schedule_period,
        lognotes_core::RunOutcome::Empty,
        false,
        detail,
        0,
        0,
        Default::default(),
        Some(source_hash),
        None,
    );
}

pub(super) fn digest_refusal_detail(sentence: &str, budget_kib: u32) -> String {
    if sentence.contains("more than one") {
        "refused, duplicate digest sections".to_string()
    } else if sentence.contains("budget") {
        format!("refused, over the {budget_kib} KiB budget")
    } else {
        "refused".to_string()
    }
}

pub(super) fn duplicate_digest_hint(page_name: &str) -> String {
    format!(
        "There is more than one “Agent digest (auto-generated)” section on {page_name}. Delete the extra ones, then refresh again; nothing was written."
    )
}

pub(super) fn project_digest_error_hint(page_name: &str, error: &str) -> Option<String> {
    if error.contains("Agent digest (auto-generated)") || error.contains("agent digest") {
        return Some(duplicate_digest_hint(page_name));
    }
    None
}

pub(super) fn digest_provider_available(store: &Store) -> bool {
    let Some(feature) = lognotes_core::ai::feature_by_id(project_digest::FEATURE_ID) else {
        return false;
    };
    lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false)
        && ai::provider_view().status == "valid"
}

pub(super) fn spawn_digest_provider(
    store: &Store,
    run: &DigestRun,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) -> bool {
    let Some(scope) = run.scope.as_ref() else {
        return false;
    };
    let config = match digest_provider_config(store) {
        Ok(config) => config,
        Err(_) => return false,
    };
    let language = lognotes_core::ai::settings::load(store)
        .map(|settings| settings.language)
        .unwrap_or(lognotes_core::ai::Language::Auto);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let Some(request) = lognotes_core::ai::feature_request(
        project_digest::FEATURE_ID,
        &config,
        language,
        &today,
        &scope.text,
    ) else {
        return false;
    };
    let token = run.token;
    let tx = tx.clone();
    let queue = queue.clone();
    std::thread::spawn(move || {
        let call = match lognotes_core::ai::complete(&config, &request) {
            Ok(reply) => ProviderCall::Ok(reply),
            Err(error) => ProviderCall::Fetch {
                sentence: error.note(),
                raw: error.raw().to_string(),
            },
        };
        let _ = tx.send(Job::DigestFinish { token, call, queue });
    });
    true
}

pub(super) fn digest_settings_for(store: &Store) -> project_digest::ProjectDigestSettings {
    project_digest::ProjectDigestSettings::from_store(store).unwrap_or_default()
}

pub(super) fn make_digest_run(
    worker: &mut ProjectDigestWorker,
    generation: u64,
    page_id: i64,
    page_name: &str,
    full: bool,
    scheduled: bool,
    settings: project_digest::ProjectDigestSettings,
    host: &str,
    model: &str,
    scope: project_digest::ProjectDigestScope,
    schedule_period: Option<String>,
) -> DigestRun {
    let token = worker.token();
    let confirm_line = scope.confirm_line(host, model);
    DigestRun {
        token,
        generation,
        page_id,
        page_name: page_name.to_string(),
        full,
        scheduled,
        sent: false,
        kind: "manual",
        settings,
        host: host.to_string(),
        model: model.to_string(),
        schedule_period,
        scope: Some(scope),
        payload: None,
        proposal: None,
        run_id: None,
        pending_id: None,
        sentence: String::new(),
        warning: None,
        stale: false,
        empty_reply: false,
        hint_error: None,
        confirm_line,
        confirm_back: false,
        saved: None,
    }
}

pub(super) fn queue_note_and_announce(
    queue: &CxxQtThread<Journal>,
    note: Option<String>,
    announce: Option<String>,
) {
    if note.is_none() && announce.is_none() {
        return;
    }
    let queue = queue.clone();
    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
        if let Some(text) = note {
            journal.as_mut().set_note(QString::from(text.as_str()));
        }
        if let Some(text) = announce {
            journal.as_mut().apply_ai_announce(text);
        }
    });
}

pub(super) fn start_digest_manual(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    page_name: &str,
    full: bool,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    if !digest_provider_available(store) {
        return;
    }
    let settings = digest_settings_for(store);
    let auto_incremental = settings.mode == project_digest::DigestMode::Auto && !full;
    let slot = digest_current_slot(store);
    let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
    let Some(page) = store.page_by_name(page_name).ok().flatten() else {
        let sentence = format!("{page_name} no longer exists.");
        log_digest_refusal(
            store,
            None,
            slot.as_deref().unwrap_or(""),
            slot.as_deref(),
            "refused, missing page",
            None,
        );
        if auto_incremental {
            queue_note_and_announce(queue, Some(sentence.clone()), Some(sentence));
        } else {
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, page_name, &sentence, &host, &model),
            );
        }
        queue_store_state(queue, ai::store_state(store));
        return;
    };
    if page.kind != lognotes_core::PageKind::Page {
        let sentence = "A journal day has no project digest; refresh a named project page instead.";
        log_digest_refusal(
            store,
            Some(page.id),
            slot.as_deref().unwrap_or(""),
            slot.as_deref(),
            "refused, journal day target",
            None,
        );
        if auto_incremental {
            queue_note_and_announce(
                queue,
                Some(sentence.to_string()),
                Some(sentence.to_string()),
            );
        } else {
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page.name, sentence, &host, &model),
            );
        }
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if store.board_by_name(&page.name).ok().flatten().is_some() {
        let sentence = "A board has no project digest; refresh a named project page instead.";
        log_digest_refusal(
            store,
            Some(page.id),
            slot.as_deref().unwrap_or(""),
            slot.as_deref(),
            "refused, board target",
            None,
        );
        if auto_incremental {
            queue_note_and_announce(
                queue,
                Some(sentence.to_string()),
                Some(sentence.to_string()),
            );
        } else {
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page.name, sentence, &host, &model),
            );
        }
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if let Err(error) = store.check_generated_section_headings(page.id) {
        let message = error.to_string();
        let sentence =
            project_digest_error_hint(&page.name, &message).unwrap_or_else(|| message.clone());
        let detail = if sentence.contains("more than one") {
            "refused, duplicate digest sections".to_string()
        } else {
            format!("refused, {message}")
        };
        log_digest_refusal(
            store,
            Some(page.id),
            slot.as_deref().unwrap_or(""),
            slot.as_deref(),
            &detail,
            None,
        );
        if auto_incremental {
            queue_note_and_announce(queue, Some(sentence.clone()), Some(sentence));
        } else {
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page.name, &sentence, &host, &model),
            );
        }
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let assembly =
        match project_digest::ProjectDigestScope::assemble(store, &page.name, full, &settings) {
            Ok(assembly) => assembly,
            Err(error) => {
                let message = error.to_string();
                let sentence = project_digest_error_hint(&page.name, &message)
                    .unwrap_or_else(|| message.clone());
                let detail = if sentence.contains("more than one") {
                    "refused, duplicate digest sections".to_string()
                } else {
                    format!("refused, {message}")
                };
                log_digest_refusal(
                    store,
                    Some(page.id),
                    slot.as_deref().unwrap_or(""),
                    slot.as_deref(),
                    &detail,
                    None,
                );
                if auto_incremental {
                    queue_note_and_announce(queue, Some(sentence.clone()), Some(sentence));
                } else {
                    queue_sheet(
                        queue,
                        digest_hint_sheet(store, generation, &page.name, &sentence, &host, &model),
                    );
                }
                queue_store_state(queue, ai::store_state(store));
                return;
            }
        };
    match assembly {
        project_digest::ProjectDigestAssembly::Refused(stop) => {
            let detail = digest_refusal_detail(&stop.sentence, stop.budget_kib);
            let period = slot.as_deref().unwrap_or("");
            log_digest_refusal(
                store,
                Some(page.id),
                period,
                slot.as_deref(),
                &detail,
                stop.source_hash.as_deref(),
            );
            if auto_incremental {
                queue_note_and_announce(queue, Some(stop.sentence.clone()), Some(stop.sentence));
            } else {
                queue_sheet(
                    queue,
                    digest_hint_sheet(store, generation, &page.name, &stop.sentence, &host, &model),
                );
            }
            queue_store_state(queue, ai::store_state(store));
        }
        project_digest::ProjectDigestAssembly::NothingNew(nothing) => {
            let detail = project_digest::nothing_new_detail(
                nothing.last_consolidated.as_deref(),
                &page.name,
            );
            let period = nothing
                .last_consolidated
                .clone()
                .unwrap_or_else(|| slot.clone().unwrap_or_default());
            log_digest_local_empty(
                store,
                page.id,
                &period,
                slot.as_deref(),
                &detail,
                &nothing.source_hash,
            );
            if auto_incremental {
                let note = match nothing.last_consolidated.as_deref() {
                    Some(last) => format!("Nothing new for {} since {last}.", page.name),
                    None => format!("Nothing new for {}.", page.name),
                };
                queue_note_and_announce(queue, Some(note.clone()), Some(note));
                queue_store_state(queue, ai::store_state(store));
                return;
            }
            let mut run = DigestRun {
                token: 0,
                generation,
                page_id: page.id,
                page_name: page.name.clone(),
                full,
                scheduled: false,
                sent: false,
                kind: "",
                settings,
                host,
                model,
                schedule_period: slot,
                scope: None,
                payload: None,
                proposal: None,
                run_id: None,
                pending_id: None,
                sentence: nothing.sentence,
                warning: None,
                stale: false,
                empty_reply: false,
                hint_error: None,
                confirm_line: String::new(),
                confirm_back: false,
                saved: None,
            };
            run.kind = "";
            queue_sheet(
                queue,
                digest_sheet_json(
                    store, &run, generation, "result", "", "", false, None, "", true, "", None,
                ),
            );
            queue_store_state(queue, ai::store_state(store));
        }
        project_digest::ProjectDigestAssembly::Ready(scope) => {
            if full
                && let Some(current) = scope.last_consolidated.as_deref()
                && scope.through.as_str() < current
            {
                let sentence = format!(
                    "Full re-synthesis would move Last consolidated back from {current} to {}; nothing was sent.",
                    scope.through
                );
                log_digest_refusal(
                    store,
                    Some(page.id),
                    &scope.through,
                    slot.as_deref(),
                    "refused, marker would move backwards",
                    Some(&scope.source_hash),
                );
                queue_sheet(
                    queue,
                    digest_hint_sheet(store, generation, &page.name, &sentence, &host, &model),
                );
                queue_store_state(queue, ai::store_state(store));
                return;
            }
            let run = make_digest_run(
                worker,
                generation,
                page.id,
                &page.name,
                full,
                false,
                settings.clone(),
                &host,
                &model,
                scope,
                slot,
            );
            let token = run.token;
            worker.runs.insert(token, run);
            let confirm_on = lognotes_core::ai::settings::read_bool(
                store,
                lognotes_core::ai::settings::CONFIRM_KEY,
                true,
            )
            .unwrap_or(true);
            let auto_mode = settings.mode == project_digest::DigestMode::Auto;
            let needs_confirm = full || (!auto_mode && confirm_on);
            if !needs_confirm && auto_mode && !full {
                if let Some(run) = worker.runs.get_mut(&token) {
                    run.sent = true;
                }
                let note = format!("Refreshing {}…", page.name);
                queue_note_and_announce(queue, Some(note.clone()), Some(note));
                let spawned = worker
                    .runs
                    .get(&token)
                    .is_some_and(|run| spawn_digest_provider(store, run, queue, tx));
                if !spawned {
                    worker.runs.remove(&token);
                }
            } else if needs_confirm {
                worker.active = Some(token);
                if let Some(run) = worker.runs.get(&token) {
                    queue_sheet(
                        queue,
                        digest_sheet_json(
                            store, run, generation, "confirm", "", "", false, None, "", true, "",
                            None,
                        ),
                    );
                }
            } else {
                worker.active = Some(token);
                if let Some(run) = worker.runs.get_mut(&token) {
                    run.sent = true;
                    queue_sheet(
                        queue,
                        digest_sheet_json(
                            store, run, generation, "busy", "", "", false, None, "", true, "", None,
                        ),
                    );
                }
                let spawned = worker
                    .runs
                    .get(&token)
                    .is_some_and(|run| spawn_digest_provider(store, run, queue, tx));
                if !spawned {
                    worker.runs.remove(&token);
                    worker.active = None;
                }
            }
        }
    }
}

pub(super) fn digest_confirm_to_full(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get(&active) else {
        return;
    };
    if run.generation != generation {
        return;
    }
    if run.sent && run.payload.is_none() {
        return;
    }
    let page_id = run.page_id;
    let page_name = run.page_name.clone();
    let settings = digest_settings_for(store);
    let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
    let slot = run.schedule_period.clone();
    match project_digest::ProjectDigestScope::assemble(store, &page_name, true, &settings) {
        Ok(project_digest::ProjectDigestAssembly::Ready(scope)) => {
            if let Some(current) = scope.last_consolidated.as_deref()
                && scope.through.as_str() < current
            {
                let sentence = format!(
                    "Full re-synthesis would move Last consolidated back from {current} to {}; nothing was sent.",
                    scope.through
                );
                log_digest_refusal(
                    store,
                    Some(page_id),
                    &scope.through,
                    slot.as_deref(),
                    "refused, marker would move backwards",
                    Some(&scope.source_hash),
                );
                worker.runs.remove(&active);
                worker.active = None;
                queue_sheet(
                    queue,
                    digest_hint_sheet(store, generation, &page_name, &sentence, &host, &model),
                );
                queue_store_state(queue, ai::store_state(store));
                return;
            }
            let confirm_line = scope.confirm_line(&host, &model);
            if let Some(run) = worker.runs.get_mut(&active) {
                let previous = run.clone();
                run.full = true;
                run.settings = settings;
                run.scope = Some(scope);
                run.confirm_line = confirm_line;
                if run.payload.is_some() {
                    run.saved = Some(Box::new(previous));
                    run.payload = None;
                    run.proposal = None;
                    run.pending_id = None;
                    run.run_id = None;
                    run.kind = "manual";
                    run.scheduled = false;
                    run.sentence = String::new();
                    run.warning = None;
                    run.stale = false;
                    run.empty_reply = false;
                    run.sent = false;
                    run.confirm_back = true;
                }
                queue_sheet(
                    queue,
                    digest_sheet_json(
                        store, run, generation, "confirm", "", "", false, None, "", true, "", None,
                    ),
                );
            }
        }
        Ok(project_digest::ProjectDigestAssembly::Refused(stop)) => {
            log_digest_refusal(
                store,
                Some(page_id),
                slot.as_deref().unwrap_or(""),
                slot.as_deref(),
                &digest_refusal_detail(&stop.sentence, stop.budget_kib),
                stop.source_hash.as_deref(),
            );
            worker.runs.remove(&active);
            worker.active = None;
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page_name, &stop.sentence, &host, &model),
            );
            queue_store_state(queue, ai::store_state(store));
        }
        Ok(project_digest::ProjectDigestAssembly::NothingNew(nothing)) => {
            let detail = project_digest::nothing_new_detail(
                nothing.last_consolidated.as_deref(),
                &page_name,
            );
            log_digest_local_empty(
                store,
                page_id,
                &slot.clone().unwrap_or_default(),
                slot.as_deref(),
                &detail,
                &nothing.source_hash,
            );
            if let Some(run) = worker.runs.get_mut(&active) {
                run.full = false;
                run.scope = None;
                run.sentence = nothing.sentence;
            }
            if let Some(run) = worker.runs.get(&active) {
                queue_sheet(
                    queue,
                    digest_sheet_json(
                        store, run, generation, "result", "", "", false, None, "", true, "", None,
                    ),
                );
            }
            queue_store_state(queue, ai::store_state(store));
            worker.runs.remove(&active);
            worker.active = None;
        }
        Err(error) => {
            let message = error.to_string();
            let sentence = project_digest_error_hint(&page_name, &message).unwrap_or(message);
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page_name, &sentence, &host, &model),
            );
        }
    }
}

pub(super) fn digest_send(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let ready = worker
        .runs
        .get(&active)
        .is_some_and(|run| run.generation == generation && !run.sent && run.scope.is_some());
    if !ready {
        return;
    }
    let saved_pending = worker
        .runs
        .get(&active)
        .and_then(|run| run.saved.as_ref())
        .and_then(|saved| saved.pending_id);
    if let Some(pending_id) = saved_pending {
        let _ = store.discard_ai_pending_run(pending_id);
    }
    if let Some(run) = worker.runs.get_mut(&active) {
        run.sent = true;
        queue_sheet(
            queue,
            digest_sheet_json(
                store, run, generation, "busy", "", "", false, None, "", true, "", None,
            ),
        );
    }
    let page_name = worker
        .runs
        .get(&active)
        .map(|run| run.page_name.clone())
        .unwrap_or_default();
    let spawned = worker
        .runs
        .get(&active)
        .is_some_and(|run| spawn_digest_provider(store, run, queue, tx));
    if !spawned {
        worker.runs.remove(&active);
        worker.active = None;
        queue_sheet(
            queue,
            digest_hint_sheet(
                store,
                generation,
                &page_name,
                "No provider configured.",
                "",
                "",
            ),
        );
    }
}

pub(super) fn finish_digest_provider(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    token: u64,
    call: ProviderCall,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(mut run) = worker.runs.remove(&token) else {
        return false;
    };
    let scheduled = run.scheduled;
    let sheet_active = worker.active == Some(token);
    if scheduled && !digest_provider_available(store) {
        return false;
    }
    let Some(scope) = run.scope.take() else {
        return false;
    };
    let page_id = run.page_id;
    let page_name = run.page_name.clone();
    let auto_mode = run.settings.mode == project_digest::DigestMode::Auto;
    let through = scope.through.clone();
    let slot = run.schedule_period.clone();
    let source_hash = scope.source_hash.clone();
    let mut needs_snapshot = false;

    match call {
        ProviderCall::Ok(reply) => {
            match project_digest::validate_reply(&reply, &scope, &run.settings) {
                Err(error) => {
                    let raw = truncate_raw(&reply);
                    let failure = lognotes_core::ai::FetchError::Malformed {
                        detail: error.to_string(),
                        raw: raw.clone(),
                    };
                    let sentence = failure.note();
                    let _ = record_digest_row(
                        store,
                        page_id,
                        &through,
                        slot.as_deref(),
                        lognotes_core::RunOutcome::Failure,
                        true,
                        &sentence,
                        0,
                        0,
                        scope.truncated_input,
                        Some(&source_hash),
                        None,
                    );
                    if sheet_active {
                        run.sentence = sentence.clone();
                        run.hint_error = Some(sentence.clone());
                        worker.runs.insert(token, run);
                        worker.active = Some(token);
                        if let Some(run) = worker.runs.get(&token) {
                            queue_sheet(
                                queue,
                                digest_sheet_json(
                                    store,
                                    run,
                                    run.generation,
                                    "error",
                                    &sentence,
                                    &raw,
                                    false,
                                    None,
                                    "",
                                    true,
                                    "",
                                    None,
                                ),
                            );
                        }
                    } else if scheduled {
                        queue_store_state(queue, ai::store_state(store));
                    } else {
                        let note = sentence.clone();
                        queue_note_and_announce(queue, Some(note.clone()), Some(note));
                    }
                    if sheet_active {
                        worker.runs.remove(&token);
                        worker.active = None;
                    }
                    queue_store_state(queue, ai::store_state(store));
                    return needs_snapshot;
                }
                Ok(proposal) => {
                    if proposal.is_empty() {
                        let sentence = scope.empty_sentence();
                        let payload = project_digest::DigestPayload::from_result(
                            &scope, &proposal, &sentence,
                        );
                        let detail = project_digest::empty_detail(scope.source_days_count());
                        if let Ok(run_id) = record_digest_row(
                            store,
                            page_id,
                            &through,
                            slot.as_deref(),
                            lognotes_core::RunOutcome::Empty,
                            true,
                            &detail,
                            proposal.dropped,
                            proposal.capped_output,
                            proposal.truncated_input,
                            Some(&source_hash),
                            None,
                        ) {
                            run.run_id = Some(run_id);
                            if scheduled || auto_mode {
                                let encoded = payload.encode();
                                let created_at = ai::now_utc_string();
                                if let Ok(pending_id) =
                                    store.create_ai_pending_run(&lognotes_core::NewPendingRun {
                                        run_id,
                                        feature: project_digest::FEATURE_ID,
                                        period: &through,
                                        subject_id: Some(page_id),
                                        payload: &encoded,
                                        created_at: Some(&created_at),
                                        expires_at: None,
                                    })
                                {
                                    run.pending_id = Some(pending_id);
                                }
                            }
                        }
                        run.payload = Some(payload);
                        run.proposal = Some(proposal);
                        run.sentence = sentence;
                        run.stale = false;
                        run.empty_reply = true;
                        run.scope = None;
                        if sheet_active {
                            worker.runs.insert(token, run);
                            worker.active = Some(token);
                            if let Some(run) = worker.runs.get(&token) {
                                queue_sheet(
                                    queue,
                                    digest_sheet_json(
                                        store,
                                        run,
                                        run.generation,
                                        "result",
                                        "",
                                        "",
                                        false,
                                        None,
                                        &run_advance_label(run),
                                        true,
                                        "",
                                        None,
                                    ),
                                );
                            }
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return needs_snapshot;
                    }

                    let payload_sentence = scope.result_sentence();
                    let payload = project_digest::DigestPayload::from_result(
                        &scope,
                        &proposal,
                        &payload_sentence,
                    );
                    let stale = project_digest::payload_is_stale(store, &payload);
                    let warnings = if !stale
                        && (proposal.has_brief()
                            || !proposal.timeline.is_empty()
                            || scope.existing_brief)
                    {
                        project_digest::replacement_warning(
                            store,
                            page_id,
                            &page_name,
                            true,
                            scope.existing_brief,
                            &scope.existing_timeline,
                        )
                        .ok()
                        .flatten()
                    } else {
                        None
                    };
                    if auto_mode {
                        if stale {
                            let sentence = "Nothing was written: the digest or its sources changed; run the refresh again.".to_string();
                            let _ = record_digest_row(
                                store,
                                page_id,
                                &through,
                                slot.as_deref(),
                                lognotes_core::RunOutcome::Failure,
                                true,
                                &sentence,
                                proposal.dropped,
                                proposal.capped_output,
                                proposal.truncated_input,
                                Some(&source_hash),
                                None,
                            );
                            if sheet_active {
                                worker.runs.insert(token, run);
                                worker.active = Some(token);
                                if let Some(run) = worker.runs.get_mut(&token) {
                                    run.stale = true;
                                    run.payload = Some(payload);
                                    run.sentence = sentence.clone();
                                    queue_sheet(
                                        queue,
                                        digest_sheet_json(
                                            store,
                                            run,
                                            run.generation,
                                            "result",
                                            "",
                                            "",
                                            false,
                                            None,
                                            "Refresh again",
                                            true,
                                            "",
                                            None,
                                        ),
                                    );
                                }
                            } else if !scheduled {
                                queue_note_and_announce(
                                    queue,
                                    Some(sentence.clone()),
                                    Some(sentence),
                                );
                            }
                            queue_store_state(queue, ai::store_state(store));
                            return false;
                        }
                        match apply_digest_auto(
                            store,
                            &page_id,
                            &page_name,
                            &proposal,
                            &payload,
                            slot.as_deref(),
                            queue,
                            !scheduled,
                        ) {
                            Ok(applied_snapshot) => {
                                needs_snapshot |= applied_snapshot;
                                if sheet_active {
                                    worker.active = None;
                                    queue_sheet(queue, ai::sheet_closed());
                                }
                            }
                            Err(sentence) => {
                                if sheet_active {
                                    run.sentence = sentence.clone();
                                    run.hint_error = Some(sentence.clone());
                                    worker.runs.insert(token, run);
                                    worker.active = Some(token);
                                    if let Some(run) = worker.runs.get(&token) {
                                        queue_sheet(
                                            queue,
                                            digest_sheet_json(
                                                store,
                                                run,
                                                run.generation,
                                                "error",
                                                &sentence,
                                                "",
                                                false,
                                                None,
                                                "",
                                                true,
                                                "",
                                                None,
                                            ),
                                        );
                                    }
                                    worker.runs.remove(&token);
                                    worker.active = None;
                                }
                            }
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return needs_snapshot;
                    }

                    if stale {
                        let sentence = "Nothing was written: the digest or its sources changed; run the refresh again.";
                        let _ = record_digest_row(
                            store,
                            page_id,
                            &through,
                            slot.as_deref(),
                            lognotes_core::RunOutcome::Failure,
                            true,
                            sentence,
                            proposal.dropped,
                            proposal.capped_output,
                            proposal.truncated_input,
                            Some(&source_hash),
                            None,
                        );
                        run.run_id = None;
                        run.pending_id = None;
                        run.payload = Some(payload);
                        run.proposal = Some(proposal);
                        run.sentence = sentence.to_string();
                        run.warning = None;
                        run.stale = true;
                        run.empty_reply = false;
                        run.scope = None;
                        if sheet_active {
                            worker.runs.insert(token, run);
                            worker.active = Some(token);
                            if let Some(run) = worker.runs.get(&token) {
                                queue_sheet(
                                    queue,
                                    digest_sheet_json(
                                        store,
                                        run,
                                        run.generation,
                                        "result",
                                        "",
                                        "",
                                        false,
                                        None,
                                        "Refresh again",
                                        true,
                                        "",
                                        None,
                                    ),
                                );
                            }
                        } else if !scheduled {
                            queue_note_and_announce(
                                queue,
                                Some(sentence.to_string()),
                                Some(sentence.to_string()),
                            );
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return false;
                    }

                    let applied_deferred = payload.deferred_days;
                    let applied_sentence = project_digest::applied_detail(
                        &through,
                        proposal.tasks.len(),
                        proposal.closes.len(),
                        applied_deferred,
                    );
                    let run_id = match record_digest_row(
                        store,
                        page_id,
                        &through,
                        slot.as_deref(),
                        lognotes_core::RunOutcome::Success,
                        true,
                        &applied_sentence,
                        proposal.dropped,
                        proposal.capped_output,
                        proposal.truncated_input,
                        Some(&source_hash),
                        None,
                    ) {
                        Ok(id) => id,
                        Err(_) => return false,
                    };
                    run.run_id = Some(run_id);
                    run.payload = Some(payload.clone());
                    run.proposal = Some(proposal.clone());
                    run.sentence = payload_sentence;
                    run.warning = warnings;
                    run.stale = stale;
                    run.empty_reply = false;
                    run.scope = None;
                    if scheduled {
                        let encoded = payload.encode();
                        let created_at = ai::now_utc_string();
                        if let Ok(pending_id) =
                            store.create_ai_pending_run(&lognotes_core::NewPendingRun {
                                run_id,
                                feature: project_digest::FEATURE_ID,
                                period: &through,
                                subject_id: Some(page_id),
                                payload: &encoded,
                                created_at: Some(&created_at),
                                expires_at: None,
                            })
                        {
                            run.pending_id = Some(pending_id);
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return false;
                    }
                    if sheet_active {
                        worker.runs.insert(token, run);
                        worker.active = Some(token);
                        if let Some(run) = worker.runs.get(&token) {
                            let extra = if run.stale {
                                "Refresh again".to_string()
                            } else if !run.full {
                                "Full re-synthesis…".to_string()
                            } else {
                                String::new()
                            };
                            queue_sheet(
                                queue,
                                digest_sheet_json(
                                    store,
                                    run,
                                    run.generation,
                                    "result",
                                    "",
                                    "",
                                    false,
                                    None,
                                    &extra,
                                    true,
                                    "",
                                    None,
                                ),
                            );
                        }
                    }
                    queue_store_state(queue, ai::store_state(store));
                }
            }
        }
        ProviderCall::Fetch { sentence, raw } => {
            let _ = record_digest_row(
                store,
                page_id,
                &through,
                slot.as_deref(),
                lognotes_core::RunOutcome::Failure,
                true,
                &sentence,
                0,
                0,
                scope.truncated_input,
                Some(&source_hash),
                None,
            );
            if sheet_active {
                run.sentence = sentence.clone();
                worker.runs.insert(token, run);
                worker.active = Some(token);
                if let Some(run) = worker.runs.get(&token) {
                    queue_sheet(
                        queue,
                        digest_sheet_json(
                            store,
                            run,
                            run.generation,
                            "error",
                            &sentence,
                            &raw,
                            false,
                            None,
                            "",
                            true,
                            "",
                            None,
                        ),
                    );
                }
                worker.runs.remove(&token);
                worker.active = None;
            } else if !scheduled {
                let note = sentence.clone();
                queue_note_and_announce(queue, Some(note.clone()), Some(note));
            }
            queue_store_state(queue, ai::store_state(store));
        }
    }
    let _ = needs_snapshot;
    false
}

pub(super) fn run_advance_label(run: &DigestRun) -> String {
    format!(
        "Mark consolidated through {} anyway",
        run.effective_through()
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn digest_auto_failure(
    store: &mut Store,
    page_id: i64,
    page_name: &str,
    proposal: &project_digest::ProjectDigestProposal,
    payload: &project_digest::DigestPayload,
    slot: Option<&str>,
    queue: &CxxQtThread<Journal>,
    announce: bool,
    sentence: String,
) -> String {
    let _ = record_digest_row(
        store,
        page_id,
        &payload.through,
        slot,
        lognotes_core::RunOutcome::Failure,
        true,
        &sentence,
        proposal.dropped,
        proposal.capped_output,
        proposal.truncated_input,
        Some(&payload.source_hash),
        None,
    );
    if announce {
        queue_note_and_announce(queue, Some(sentence.clone()), Some(sentence.clone()));
    }
    let _ = page_name;
    queue_store_state(queue, ai::store_state(store));
    sentence
}

pub(super) fn apply_digest_auto(
    store: &mut Store,
    page_id: &i64,
    page_name: &str,
    proposal: &project_digest::ProjectDigestProposal,
    payload: &project_digest::DigestPayload,
    slot: Option<&str>,
    queue: &CxxQtThread<Journal>,
    announce: bool,
) -> std::result::Result<bool, String> {
    let accepted: BTreeSet<usize> = proposal
        .sheet_lines()
        .into_iter()
        .map(|line| line.index)
        .collect();
    let written = match project_digest::apply_accepted(
        store,
        *page_id,
        page_name,
        &payload.through,
        proposal,
        &accepted,
        false,
        Some(lognotes_core::project::ExpectedBase {
            last_consolidated: payload.last_consolidated.clone(),
            digest_hash: payload.digest_hash.clone(),
        }),
    ) {
        Ok(written) if written.result.applied => written,
        Ok(_) => {
            return Err(digest_auto_failure(
                store,
                *page_id,
                page_name,
                proposal,
                payload,
                slot,
                queue,
                announce,
                "Nothing was written: the reply had no new changes to apply.".to_string(),
            ));
        }
        Err(error) => {
            let message = error.to_string();
            let sentence = project_digest_error_hint(page_name, &message)
                .unwrap_or_else(|| format!("Nothing was written: {message}."));
            return Err(digest_auto_failure(
                store, *page_id, page_name, proposal, payload, slot, queue, announce, sentence,
            ));
        }
    };
    let complete = project_digest::is_complete(proposal, accepted.len(), payload.deferred_days);
    let accepted_at = ai::now_utc_string();
    let detail = project_digest::applied_detail(
        &payload.through,
        written.result.tasks_created,
        written.result.tasks_closed,
        payload.deferred_days,
    );
    let run_id = match record_digest_row(
        store,
        *page_id,
        &payload.through,
        slot,
        lognotes_core::RunOutcome::Success,
        true,
        &detail,
        proposal.dropped,
        proposal.capped_output,
        proposal.truncated_input,
        Some(&payload.source_hash),
        written.output_hash.as_deref(),
    ) {
        Ok(id) => id,
        Err(error) => {
            let sentence =
                format!("Nothing was written: the success row could not be recorded ({error}).");
            return Err(digest_auto_failure(
                store, *page_id, page_name, proposal, payload, slot, queue, announce, sentence,
            ));
        }
    };
    let _ = store.accept_ai_run(
        run_id,
        &accepted_at,
        written.output_hash.as_deref().unwrap_or(""),
        complete,
    );
    let clauses = applied_note_clauses(written.result.tasks_created, written.result.tasks_closed);
    let mut note = if payload.full {
        let count = payload.kept_dates.len();
        let range = match (payload.kept_dates.first(), payload.kept_dates.last()) {
            (Some(first), Some(last)) if first == last => first.clone(),
            (Some(first), Some(last)) => format!("{first}…{last}"),
            _ => String::new(),
        };
        format!(
            "Drafted a full re-synthesis of {page_name} from {count} {} ({range})",
            if count == 1 {
                "source day"
            } else {
                "source days"
            }
        )
    } else {
        let mut text = format!("Refreshed {page_name} through {}", payload.through);
        if !clauses.is_empty() {
            text.push_str(": ");
            text.push_str(&clauses);
        }
        text
    };
    if payload.deferred_days > 0 {
        let day_word = if payload.deferred_days == 1 {
            "source day"
        } else {
            "source days"
        };
        note.push_str(&format!(
            "; {} {day_word} deferred to the next refresh",
            payload.deferred_days
        ));
    }
    note.push_str(". Ctrl+Z undoes it.");
    if announce {
        queue_note_and_announce(queue, Some(note.clone()), Some(note));
    }
    queue_store_state(queue, ai::store_state(store));
    Ok(true)
}

pub(super) fn applied_note_clauses(created: usize, closed: usize) -> String {
    let mut parts = Vec::new();
    if created > 0 {
        parts.push(format!(
            "{created} task{} created",
            if created == 1 { "" } else { "s" }
        ));
    }
    if closed > 0 {
        parts.push(format!(
            "{closed} task{} closed",
            if closed == 1 { "" } else { "s" }
        ));
    }
    parts.join(", ")
}

pub(super) fn digest_accept(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    accepted: &str,
    clear_brief: bool,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(active) = worker.active else {
        return false;
    };
    let Some(run) = worker.runs.get(&active) else {
        return false;
    };
    if run.generation != generation {
        return false;
    }
    let Some(payload) = run.payload.clone() else {
        return false;
    };
    let proposal = payload.proposal();
    if project_digest::payload_is_stale(store, &payload) {
        if let Some(run) = worker.runs.get_mut(&active) {
            run.stale = true;
            run.sentence = "The digest or its sources changed since this sheet was prepared; re-run the refresh.".to_string();
            queue_sheet(
                queue,
                digest_sheet_json(
                    store,
                    run,
                    generation,
                    "result",
                    "",
                    "",
                    false,
                    None,
                    "Refresh again",
                    true,
                    "",
                    None,
                ),
            );
        }
        return false;
    }
    let accepted_set: BTreeSet<usize> = parse_accepted_indices(accepted);
    if accepted_set.is_empty() && !clear_brief {
        return false;
    }
    let page_id = payload.page_id;
    let page_name = run.page_name.clone();
    let expected = Some(lognotes_core::project::ExpectedBase {
        last_consolidated: payload.last_consolidated.clone(),
        digest_hash: payload.digest_hash.clone(),
    });
    let written = match project_digest::apply_accepted(
        store,
        page_id,
        &page_name,
        &payload.through,
        &proposal,
        &accepted_set,
        clear_brief,
        expected,
    ) {
        Ok(written) => written,
        Err(error) => {
            let message = error.to_string();
            let sentence = project_digest_error_hint(&page_name, &message).unwrap_or(message);
            if let Some(run) = worker.runs.get_mut(&active) {
                run.hint_error = Some(sentence.clone());
                run.stale = false;
                queue_sheet(
                    queue,
                    digest_sheet_json(
                        store, run, generation, "error", &sentence, "", true, None, "", true, "",
                        None,
                    ),
                );
            }
            return false;
        }
    };
    if !written.result.applied {
        return false;
    }
    let complete =
        project_digest::is_complete(&proposal, accepted_set.len(), payload.deferred_days);
    let accepted_at = ai::now_utc_string();
    let output_hash = written.output_hash.clone().unwrap_or_default();
    let pending_id = worker.runs.get(&active).and_then(|run| run.pending_id);
    let row_id = if let Some(pending_id) = pending_id {
        let run_id = store
            .ai_pending_run(pending_id)
            .ok()
            .flatten()
            .map(|pending| pending.run_id);
        let _ = store.accept_ai_pending_run(pending_id, &accepted_at, &output_hash, complete);
        run_id
    } else {
        let run_id = worker.runs.get(&active).and_then(|run| run.run_id);
        if let Some(run_id) = run_id {
            let _ = store.accept_ai_run(run_id, &accepted_at, &output_hash, complete);
        }
        run_id
    };
    if let Some(row_id) = row_id {
        let detail = project_digest::applied_detail(
            &payload.through,
            written.result.tasks_created,
            written.result.tasks_closed,
            payload.deferred_days,
        );
        let _ = store.update_ai_run_sentence(row_id, &detail);
    }
    worker.runs.remove(&active);
    worker.active = None;
    queue_sheet(queue, ai::sheet_closed());
    queue_store_state(queue, ai::store_state(store));
    true
}

pub(super) fn digest_advance(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(active) = worker.active else {
        return false;
    };
    let Some(run) = worker.runs.get(&active) else {
        return false;
    };
    if run.generation != generation {
        return false;
    }
    let Some(payload) = run.payload.clone() else {
        return false;
    };
    let page_id = payload.page_id;
    let page_name = run.page_name.clone();
    let slot = run.schedule_period.clone();
    if project_digest::payload_is_stale(store, &payload) {
        if let Some(run) = worker.runs.get_mut(&active) {
            run.stale = true;
            run.sentence = "The digest or its sources changed since this sheet was prepared; re-run the refresh.".to_string();
            queue_sheet(
                queue,
                digest_sheet_json(
                    store,
                    run,
                    generation,
                    "result",
                    "",
                    "",
                    false,
                    None,
                    "Refresh again",
                    true,
                    "",
                    None,
                ),
            );
        }
        return false;
    }
    let current_marker = store.digest_base(page_id).ok().and_then(|(last, _)| last);
    if let Some(current) = current_marker.as_deref()
        && payload.through.as_str() <= current
    {
        let sentence = format!("Last consolidated is already {current} or later; nothing changed.");
        if let Some(run) = worker.runs.get_mut(&active) {
            run.hint_error = Some(sentence.clone());
            queue_sheet(
                queue,
                digest_sheet_json(
                    store, run, generation, "error", &sentence, "", true, None, "", true, "", None,
                ),
            );
        }
        return false;
    }
    let expected = lognotes_core::project::ExpectedBase {
        last_consolidated: payload.last_consolidated.clone(),
        digest_hash: payload.digest_hash.clone(),
    };
    match store.advance_consolidation(&page_name, &payload.through, Some(&expected)) {
        Ok(result) => {
            if let Some(pending_id) = worker.runs.get(&active).and_then(|run| run.pending_id) {
                let _ = store.discard_ai_pending_run(pending_id);
            }
            let output_hash = store.digest_output_hash(page_id).ok().flatten();
            let sentence = project_digest::advance_detail(&payload.through);
            if let Ok(run_id) = record_digest_row(
                store,
                page_id,
                &payload.through,
                slot.as_deref(),
                lognotes_core::RunOutcome::Success,
                false,
                &sentence,
                0,
                0,
                Default::default(),
                Some(&payload.source_hash),
                output_hash.as_deref(),
            ) {
                let accepted_at = ai::now_utc_string();
                let _ = store.accept_ai_run(
                    run_id,
                    &accepted_at,
                    output_hash.as_deref().unwrap_or(""),
                    payload.deferred_days == 0,
                );
            }
            worker.runs.remove(&active);
            worker.active = None;
            queue_sheet(queue, ai::sheet_closed());
            queue_note_and_announce(
                queue,
                None,
                Some(format!("Marked consolidated through {}.", payload.through)),
            );
            queue_store_state(queue, ai::store_state(store));
            result.applied
        }
        Err(error) => {
            let message = error.to_string();
            let sentence = if message.contains("more than one Last consolidated") {
                format!(
                    "The digest on {page_name} has more than one Last consolidated line; nothing was changed."
                )
            } else if message.contains("more than one") {
                duplicate_digest_hint(&page_name)
            } else if message.contains("already") {
                let current = current_marker.unwrap_or_default();
                format!("Last consolidated is already {current} or later; nothing changed.")
            } else {
                message
            };
            if let Some(run) = worker.runs.get_mut(&active) {
                run.hint_error = Some(sentence.clone());
                queue_sheet(
                    queue,
                    digest_sheet_json(
                        store, run, generation, "error", &sentence, "", true, None, "", true, "",
                        None,
                    ),
                );
            }
            false
        }
    }
}

#[derive(Clone)]
pub(super) struct DigestBatchRow {
    pub(super) page_id: i64,
    pub(super) name: String,
    pub(super) state: String,
    pub(super) scope: Option<project_digest::ProjectDigestScope>,
    pub(super) sentence: String,
    pub(super) log_detail: String,
    pub(super) budget_kib: u32,
    pub(super) last_consolidated: Option<String>,
    pub(super) source_hash: Option<String>,
    pub(super) through: Option<String>,
    pub(super) tasks_created: usize,
    pub(super) tasks_closed: usize,
    pub(super) deferred_days: usize,
    pub(super) lines: usize,
    pub(super) pending_id: Option<i64>,
    pub(super) source_days: usize,
    pub(super) date_range: String,
}

impl DigestBatchRow {
    pub(super) fn confirm_text(&self) -> String {
        match self.state.as_str() {
            "nothing_new" => {
                if let Some(last) = &self.last_consolidated {
                    format!("{} — nothing new since {last}; no call", self.name)
                } else {
                    format!("{} — nothing new; no call", self.name)
                }
            }
            "refused" => {
                if self.sentence.contains("more than one") {
                    format!("{} — duplicate digest sections; no call", self.name)
                } else {
                    format!(
                        "{} — over the {} KiB budget; no call",
                        self.name, self.budget_kib
                    )
                }
            }
            _ => {
                let mut text = format!(
                    "{} — {} source days ({})",
                    self.name, self.source_days, self.date_range
                );
                if self.deferred_days > 0 {
                    text.push_str(&format!(
                        "; {} {} deferred",
                        self.deferred_days,
                        if self.deferred_days == 1 {
                            "source day"
                        } else {
                            "source days"
                        }
                    ));
                }
                text
            }
        }
    }

    pub(super) fn result_text(&self) -> String {
        match self.state.as_str() {
            "waiting" => "Waiting".to_string(),
            "inflight" => "Sending…".to_string(),
            "ready" => format!(
                "Ready to review · {} {}",
                self.lines,
                if self.lines == 1 { "line" } else { "lines" }
            ),
            "empty" => format!(
                "Nothing to consolidate from {} source days",
                self.source_days
            ),
            "applied" => {
                let mut text = format!(
                    "Applied · through {} · {} {} created",
                    self.through.clone().unwrap_or_default(),
                    self.tasks_created,
                    if self.tasks_created == 1 {
                        "task"
                    } else {
                        "tasks"
                    }
                );
                if self.tasks_closed > 0 {
                    text.push_str(&format!(
                        ", {} {} closed",
                        self.tasks_closed,
                        if self.tasks_closed == 1 {
                            "task"
                        } else {
                            "tasks"
                        }
                    ));
                }
                if self.deferred_days > 0 {
                    text.push_str(&format!(
                        "; {} {} deferred",
                        self.deferred_days,
                        if self.deferred_days == 1 {
                            "source day"
                        } else {
                            "source days"
                        }
                    ));
                }
                text
            }
            "nothing_new" => {
                if let Some(last) = &self.last_consolidated {
                    format!("Nothing new since {last}; no call.")
                } else {
                    format!(
                        "Nothing new: no journal blocks link {} yet; no call.",
                        self.name
                    )
                }
            }
            "refused" => format!("Refused · {}", self.sentence),
            "failed" => format!("Failed · {}", self.sentence),
            _ => self.sentence.clone(),
        }
    }

    pub(super) fn review_enabled(&self, settled: bool) -> bool {
        settled && (self.state == "ready" || self.state == "empty") && self.pending_id.is_some()
    }
}

pub(super) struct DigestBatch {
    pub(super) generation: u64,
    pub(super) phase: String,
    pub(super) rows: Vec<DigestBatchRow>,
    pub(super) call_indices: Vec<usize>,
    pub(super) current_call: usize,
    pub(super) token: Option<u64>,
    pub(super) settings: project_digest::ProjectDigestSettings,
    pub(super) host: String,
    pub(super) model: String,
    pub(super) slot: Option<String>,
}

pub(super) fn batch_value(batch: &DigestBatch) -> serde_json::Value {
    let settled = batch.phase == "result";
    let rows: Vec<serde_json::Value> = batch
        .rows
        .iter()
        .map(|row| {
            let confirming = batch.phase == "confirm";
            serde_json::json!({
                "page_id": row.page_id,
                "name": row.name,
                "state": row.state,
                "text": if confirming { row.confirm_text() } else { row.result_text() },
                "confirm_text": row.confirm_text(),
                "result_text": row.result_text(),
                "pending_id": row.pending_id,
                "review_enabled": row.review_enabled(settled),
                "review_name": format!("Review {}", row.name),
            })
        })
        .collect();
    serde_json::json!({
        "rows": rows,
        "confirming": batch.phase == "confirm",
        "settled": settled,
        "total": batch.rows.len(),
    })
}

pub(super) fn digest_batch_sheet_json(
    batch: &DigestBatch,
    mode: &str,
    sentence: &str,
    confirm_line: &str,
    confirm_send_label: &str,
    close_enabled: bool,
) -> String {
    let body = "";
    let _ = body;
    let mut value = serde_json::json!({
        "active": true,
        "kind": "",
        "feature": project_digest::FEATURE_ID,
        "generation": batch.generation,
        "mode": mode,
        "title": "Refresh all opted-in projects",
        "sentence": sentence,
        "confirm_line": confirm_line,
        "confirm_send_label": confirm_send_label,
        "confirm_back": false,
        "error": "",
        "raw": "",
        "hint": false,
        "full": false,
    });
    let tail = serde_json::json!({
        "counters": {"dropped": 0, "capped_output": 0, "truncated_blocks": 0, "truncated_days": 0},
        "body": "",
        "body_kind": "",
        "fixture_text": "",
        "lines": [],
        "selected_count": 0,
        "total_count": 0,
        "accept_label": "Accept",
        "cancel_label": "Cancel",
        "pending_id": null,
        "warning_text": "",
        "accept_confirm_label": "",
        "stale": false,
        "stale_sentence": "",
        "empty_reply": false,
        "deferred_notice": "",
        "has_existing_brief": false,
        "brief_off": false,
        "brief_line_indices": [],
        "total_days": 0,
        "extra_action_text": "",
        "extra_action_enabled": true,
        "close_enabled": close_enabled,
        "close_disabled_reason": if close_enabled { "" } else { "Wait for the current project to finish." },
        "batch": batch_value(batch),
        "batch_confirm": batch.phase == "confirm",
        "host": batch.host,
        "model": batch.model,
    });
    if let (Some(object), Some(tail_object)) = (value.as_object_mut(), tail.as_object()) {
        for (key, item) in tail_object {
            object.insert(key.clone(), item.clone());
        }
    }
    value.to_string()
}

pub(super) fn batch_summary_sentence(batch: &DigestBatch) -> String {
    let count = |states: &[&str]| -> usize {
        batch
            .rows
            .iter()
            .filter(|row| states.contains(&row.state.as_str()))
            .count()
    };
    let ready = count(&["ready"]) + count(&["empty"]);
    let applied = count(&["applied"]);
    let nothing_new = count(&["nothing_new"]);
    let refused = count(&["refused"]);
    let failed = count(&["failed"]);
    let mut parts = Vec::new();
    if ready > 0 {
        parts.push(format!("{ready} ready to review"));
    }
    if applied > 0 {
        parts.push(format!("{applied} applied"));
    }
    if nothing_new > 0 {
        parts.push(format!("{nothing_new} nothing new"));
    }
    if refused > 0 {
        parts.push(format!("{refused} refused"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    let project = if batch.rows.len() == 1 {
        "project"
    } else {
        "projects"
    };
    format!(
        "Checked {} {}: {}.",
        batch.rows.len(),
        project,
        if parts.is_empty() {
            "nothing to do".to_string()
        } else {
            parts.join(", ")
        }
    )
}

pub(super) fn prepare_digest_batch(store: &mut Store, generation: u64) -> DigestBatch {
    let _ = reconcile_opt_in_store(store);
    let settings = digest_settings_for(store);
    let slot = digest_current_slot(store);
    let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
    let mut rows = Vec::new();
    for id in project_digest::opt_in_ids(store).unwrap_or_default() {
        let Ok(page) = store.page(id) else {
            continue;
        };
        let mut row = DigestBatchRow {
            page_id: page.id,
            name: page.name.clone(),
            state: "waiting".to_string(),
            scope: None,
            sentence: String::new(),
            log_detail: String::new(),
            budget_kib: settings.budget_kib,
            last_consolidated: None,
            source_hash: None,
            through: None,
            tasks_created: 0,
            tasks_closed: 0,
            deferred_days: 0,
            lines: 0,
            pending_id: None,
            source_days: 0,
            date_range: String::new(),
        };
        if page.kind != lognotes_core::PageKind::Page
            || store.board_by_name(&page.name).ok().flatten().is_some()
        {
            row.state = "refused".to_string();
            row.sentence =
                "A project must be a named page, not a journal day or board.".to_string();
            row.log_detail = "refused, invalid target".to_string();
            rows.push(row);
            continue;
        }
        if let Err(error) = store.check_generated_section_headings(page.id) {
            let message = error.to_string();
            row.state = "refused".to_string();
            row.sentence =
                project_digest_error_hint(&page.name, &message).unwrap_or_else(|| message.clone());
            row.log_detail = if row.sentence.contains("more than one") {
                "refused, duplicate digest sections".to_string()
            } else {
                format!("refused, {message}")
            };
            rows.push(row);
            continue;
        }
        match project_digest::ProjectDigestScope::assemble(store, &page.name, false, &settings) {
            Ok(project_digest::ProjectDigestAssembly::NothingNew(nothing)) => {
                row.state = "nothing_new".to_string();
                row.sentence = nothing.sentence;
                row.log_detail = project_digest::nothing_new_detail(
                    nothing.last_consolidated.as_deref(),
                    &page.name,
                );
                row.last_consolidated = nothing.last_consolidated;
                row.source_hash = Some(nothing.source_hash);
                row.through = row.last_consolidated.clone();
            }
            Ok(project_digest::ProjectDigestAssembly::Refused(stop)) => {
                row.state = "refused".to_string();
                row.sentence = stop.sentence;
                row.log_detail = digest_refusal_detail(&row.sentence, stop.budget_kib);
                row.source_hash = stop.source_hash;
            }
            Ok(project_digest::ProjectDigestAssembly::Ready(scope)) => {
                row.state = "waiting".to_string();
                row.source_days = scope.source_days_count();
                row.date_range = scope.date_range();
                row.deferred_days = scope.deferred_dates.len();
                row.through = Some(scope.through.clone());
                row.source_hash = Some(scope.source_hash.clone());
                row.deferred_days = scope.deferred_dates.len();
                row.scope = Some(scope);
            }
            Err(error) => {
                let message = error.to_string();
                row.state = "refused".to_string();
                row.sentence = project_digest_error_hint(&page.name, &message)
                    .unwrap_or_else(|| message.clone());
                row.log_detail = if row.sentence.contains("more than one") {
                    "refused, duplicate digest sections".to_string()
                } else {
                    format!("refused, {message}")
                };
            }
        }
        rows.push(row);
    }
    let call_indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.state == "waiting")
        .map(|(index, _)| index)
        .collect();
    DigestBatch {
        generation,
        phase: if call_indices.is_empty() {
            "result".to_string()
        } else {
            "confirm".to_string()
        },
        rows,
        call_indices,
        current_call: 0,
        token: None,
        settings,
        host,
        model,
        slot,
    }
}

pub(super) fn reconcile_opt_in_store(store: &mut Store) -> usize {
    project_digest::reconcile_opt_in(store)
        .map(|removed| removed.len())
        .unwrap_or(0)
}

pub(super) fn execute_batch_no_call_rows(store: &mut Store, batch: &mut DigestBatch) -> bool {
    let mut needed = false;
    for row in &mut batch.rows {
        if row.state == "nothing_new" {
            let sentence = row.log_detail.clone();
            let source_hash = row.source_hash.clone().unwrap_or_default();
            let period = row
                .last_consolidated
                .clone()
                .unwrap_or_else(|| batch.slot.clone().unwrap_or_default());
            log_digest_local_empty(
                store,
                row.page_id,
                &period,
                batch.slot.as_deref(),
                &sentence,
                &source_hash,
            );
            needed = true;
        } else if row.state == "refused" {
            log_digest_refusal(
                store,
                Some(row.page_id),
                batch.slot.as_deref().unwrap_or(""),
                batch.slot.as_deref(),
                &row.log_detail,
                row.source_hash.as_deref(),
            );
            needed = true;
        }
    }
    needed
}

pub(super) fn start_next_batch_call(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let token = worker.token();
    let Some(batch) = worker.batch.as_mut() else {
        return;
    };
    if batch.current_call >= batch.call_indices.len() {
        batch.phase = "result".to_string();
        let sentence = batch_summary_sentence(batch);
        let sheet = digest_batch_sheet_json(batch, "result", &sentence, "", "", true);
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let row_index = batch.call_indices[batch.current_call];
    let row = &batch.rows[row_index];
    let Some(scope) = row.scope.clone() else {
        batch.current_call += 1;
        return;
    };
    let run = DigestRun {
        token,
        generation: batch.generation,
        page_id: row.page_id,
        page_name: row.name.clone(),
        full: false,
        scheduled: true,
        sent: true,
        kind: "",
        settings: batch.settings.clone(),
        host: batch.host.clone(),
        model: batch.model.clone(),
        schedule_period: batch.slot.clone(),
        scope: Some(scope),
        payload: None,
        proposal: None,
        run_id: None,
        pending_id: None,
        sentence: String::new(),
        warning: None,
        stale: false,
        empty_reply: false,
        hint_error: None,
        confirm_line: String::new(),
        confirm_back: false,
        saved: None,
    };
    let spawned = spawn_digest_provider(store, &run, queue, tx);
    if !spawned {
        batch.rows[row_index].state = "failed".to_string();
        batch.rows[row_index].sentence = "no provider configured".to_string();
        batch.current_call += 1;
        if batch.current_call >= batch.call_indices.len() {
            batch.phase = "result".to_string();
            let sentence = batch_summary_sentence(batch);
            let sheet = digest_batch_sheet_json(batch, "result", &sentence, "", "", true);
            queue_sheet(queue, sheet);
        }
        return;
    }
    batch.token = Some(token);
    batch.rows[row_index].state = "inflight".to_string();
    let progress = format!(
        "Sending project {} of {}: {}…",
        batch.current_call + 1,
        batch.call_indices.len(),
        batch.rows[row_index].name
    );
    let sheet = digest_batch_sheet_json(batch, "result", &progress, "", "", false);
    queue_sheet(queue, sheet);
}

pub(super) fn start_digest_refresh_all(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) {
    if !digest_provider_available(store) {
        return;
    }
    let mut batch = prepare_digest_batch(store, generation);
    if batch.phase == "result" {
        execute_batch_no_call_rows(store, &mut batch);
        let sentence = batch_summary_sentence(&batch);
        let sheet = digest_batch_sheet_json(&batch, "result", &sentence, "", "", true);
        worker.batch = Some(batch);
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let count = batch.call_indices.len();
    let confirm_line = format!(
        "Sending {count} {} to {} · {}; each sends the project's page notes, current digest, open tasks and linked journal sources since its last refresh.",
        if count == 1 { "request" } else { "requests" },
        batch.host,
        batch.model
    );
    let send_label = format!(
        "Send {count} {}",
        if count == 1 { "request" } else { "requests" }
    );
    let sheet = digest_batch_sheet_json(&batch, "confirm", "", &confirm_line, &send_label, true);
    worker.batch = Some(batch);
    worker.active = None;
    queue_sheet(queue, sheet);
}

pub(super) fn digest_batch_send(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let _ = tx;
    let Some(batch) = worker.batch.as_mut() else {
        return;
    };
    if batch.generation != generation || batch.phase != "confirm" {
        return;
    }
    batch.phase = "running".to_string();
    execute_batch_no_call_rows(store, batch);
    start_next_batch_call(store, worker, queue, tx);
    queue_store_state(queue, ai::store_state(store));
}

pub(super) fn finish_digest_batch(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    token: u64,
    call: ProviderCall,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) -> bool {
    let Some(batch) = worker.batch.as_ref() else {
        return false;
    };
    if batch.token != Some(token) {
        return false;
    }
    let Some(row_index) = batch.call_indices.get(batch.current_call).copied() else {
        return false;
    };
    let Some(scope) = batch.rows[row_index].scope.clone() else {
        return false;
    };
    let page_id = batch.rows[row_index].page_id;
    let page_name = batch.rows[row_index].name.clone();
    let settings = batch.settings.clone();
    let slot = batch.slot.clone();
    let auto_mode = settings.mode == project_digest::DigestMode::Auto;
    let through = scope.through.clone();
    let source_hash = scope.source_hash.clone();
    let mut needs_snapshot = false;
    match call {
        ProviderCall::Ok(reply) => {
            match project_digest::validate_reply(&reply, &scope, &settings) {
                Err(error) => {
                    let failure = lognotes_core::ai::FetchError::Malformed {
                        detail: error.to_string(),
                        raw: truncate_raw(&reply),
                    };
                    let sentence = failure.note();
                    let _ = record_digest_row(
                        store,
                        page_id,
                        &through,
                        slot.as_deref(),
                        lognotes_core::RunOutcome::Failure,
                        true,
                        &sentence,
                        0,
                        0,
                        scope.truncated_input,
                        Some(&source_hash),
                        None,
                    );
                    if let Some(batch) = worker.batch.as_mut() {
                        batch.token = None;
                        batch.rows[row_index].state = "failed".to_string();
                        batch.rows[row_index].sentence = sentence;
                    }
                }
                Ok(proposal) => {
                    if proposal.is_empty() {
                        let sentence = scope.empty_sentence();
                        let payload = project_digest::DigestPayload::from_result(
                            &scope, &proposal, &sentence,
                        );
                        let detail = project_digest::empty_detail(scope.source_days_count());
                        if let Ok(run_id) = record_digest_row(
                            store,
                            page_id,
                            &through,
                            slot.as_deref(),
                            lognotes_core::RunOutcome::Empty,
                            true,
                            &detail,
                            proposal.dropped,
                            proposal.capped_output,
                            proposal.truncated_input,
                            Some(&source_hash),
                            None,
                        ) {
                            let encoded = payload.encode();
                            let created_at = ai::now_utc_string();
                            let pending_id = store
                                .create_ai_pending_run(&lognotes_core::NewPendingRun {
                                    run_id,
                                    feature: project_digest::FEATURE_ID,
                                    period: &through,
                                    subject_id: Some(page_id),
                                    payload: &encoded,
                                    created_at: Some(&created_at),
                                    expires_at: None,
                                })
                                .ok();
                            if let Some(batch) = worker.batch.as_mut() {
                                batch.token = None;
                                batch.rows[row_index].state = "empty".to_string();
                                batch.rows[row_index].sentence = sentence;
                                batch.rows[row_index].pending_id = pending_id;
                                batch.rows[row_index].source_days = scope.source_days_count();
                            }
                        }
                    } else {
                        let payload_sentence = scope.result_sentence();
                        let payload = project_digest::DigestPayload::from_result(
                            &scope,
                            &proposal,
                            &payload_sentence,
                        );
                        let stale = project_digest::payload_is_stale(store, &payload);
                        if auto_mode {
                            if stale {
                                let sentence = "Nothing was written: the digest or its sources changed; run the refresh again.".to_string();
                                let _ = record_digest_row(
                                    store,
                                    page_id,
                                    &through,
                                    slot.as_deref(),
                                    lognotes_core::RunOutcome::Failure,
                                    true,
                                    &sentence,
                                    proposal.dropped,
                                    proposal.capped_output,
                                    proposal.truncated_input,
                                    Some(&source_hash),
                                    None,
                                );
                                if let Some(batch) = worker.batch.as_mut() {
                                    batch.token = None;
                                    batch.rows[row_index].state = "failed".to_string();
                                    batch.rows[row_index].sentence = sentence;
                                }
                            } else {
                                let accepted: BTreeSet<usize> = proposal
                                    .sheet_lines()
                                    .into_iter()
                                    .map(|line| line.index)
                                    .collect();
                                match project_digest::apply_accepted(
                                    store,
                                    page_id,
                                    &page_name,
                                    &through,
                                    &proposal,
                                    &accepted,
                                    false,
                                    Some(lognotes_core::project::ExpectedBase {
                                        last_consolidated: payload.last_consolidated.clone(),
                                        digest_hash: payload.digest_hash.clone(),
                                    }),
                                ) {
                                    Ok(written) if written.result.applied => {
                                        let complete = project_digest::is_complete(
                                            &proposal,
                                            accepted.len(),
                                            payload.deferred_days,
                                        );
                                        let accepted_at = ai::now_utc_string();
                                        let detail = project_digest::applied_detail(
                                            &through,
                                            written.result.tasks_created,
                                            written.result.tasks_closed,
                                            payload.deferred_days,
                                        );
                                        if let Ok(run_id) = record_digest_row(
                                            store,
                                            page_id,
                                            &through,
                                            slot.as_deref(),
                                            lognotes_core::RunOutcome::Success,
                                            true,
                                            &detail,
                                            proposal.dropped,
                                            proposal.capped_output,
                                            proposal.truncated_input,
                                            Some(&source_hash),
                                            written.output_hash.as_deref(),
                                        ) {
                                            let _ = store.accept_ai_run(
                                                run_id,
                                                &accepted_at,
                                                written.output_hash.as_deref().unwrap_or(""),
                                                complete,
                                            );
                                        }
                                        needs_snapshot = true;
                                        if let Some(batch) = worker.batch.as_mut() {
                                            batch.token = None;
                                            batch.rows[row_index].state = "applied".to_string();
                                            batch.rows[row_index].through = Some(through.clone());
                                            batch.rows[row_index].tasks_created =
                                                written.result.tasks_created;
                                            batch.rows[row_index].tasks_closed =
                                                written.result.tasks_closed;
                                            batch.rows[row_index].deferred_days =
                                                payload.deferred_days;
                                        }
                                    }
                                    Ok(_) => {
                                        let sentence = "Nothing was written: the reply had no new changes to apply.".to_string();
                                        let _ = record_digest_row(
                                            store,
                                            page_id,
                                            &through,
                                            slot.as_deref(),
                                            lognotes_core::RunOutcome::Failure,
                                            true,
                                            &sentence,
                                            proposal.dropped,
                                            proposal.capped_output,
                                            proposal.truncated_input,
                                            Some(&source_hash),
                                            None,
                                        );
                                        if let Some(batch) = worker.batch.as_mut() {
                                            batch.token = None;
                                            batch.rows[row_index].state = "failed".to_string();
                                            batch.rows[row_index].sentence = sentence;
                                        }
                                    }
                                    Err(error) => {
                                        let message = error.to_string();
                                        let sentence =
                                            project_digest_error_hint(&page_name, &message)
                                                .unwrap_or_else(|| {
                                                    format!("Nothing was written: {message}.")
                                                });
                                        let _ = record_digest_row(
                                            store,
                                            page_id,
                                            &through,
                                            slot.as_deref(),
                                            lognotes_core::RunOutcome::Failure,
                                            true,
                                            &sentence,
                                            proposal.dropped,
                                            proposal.capped_output,
                                            proposal.truncated_input,
                                            Some(&source_hash),
                                            None,
                                        );
                                        if let Some(batch) = worker.batch.as_mut() {
                                            batch.token = None;
                                            batch.rows[row_index].state = "failed".to_string();
                                            batch.rows[row_index].sentence = sentence;
                                        }
                                    }
                                }
                            }
                        } else if stale {
                            let sentence = "Nothing was written: the digest or its sources changed; run the refresh again.".to_string();
                            let _ = record_digest_row(
                                store,
                                page_id,
                                &through,
                                slot.as_deref(),
                                lognotes_core::RunOutcome::Failure,
                                true,
                                &sentence,
                                proposal.dropped,
                                proposal.capped_output,
                                proposal.truncated_input,
                                Some(&source_hash),
                                None,
                            );
                            if let Some(batch) = worker.batch.as_mut() {
                                batch.token = None;
                                batch.rows[row_index].state = "failed".to_string();
                                batch.rows[row_index].sentence = sentence;
                            }
                        } else {
                            let detail = project_digest::applied_detail(
                                &through,
                                proposal.tasks.len(),
                                proposal.closes.len(),
                                payload.deferred_days,
                            );
                            let run_id = record_digest_row(
                                store,
                                page_id,
                                &through,
                                slot.as_deref(),
                                lognotes_core::RunOutcome::Success,
                                true,
                                &detail,
                                proposal.dropped,
                                proposal.capped_output,
                                proposal.truncated_input,
                                Some(&source_hash),
                                None,
                            )
                            .ok();
                            let pending_id = run_id.and_then(|run_id| {
                                store
                                    .create_ai_pending_run(&lognotes_core::NewPendingRun {
                                        run_id,
                                        feature: project_digest::FEATURE_ID,
                                        period: &through,
                                        subject_id: Some(page_id),
                                        payload: &payload.encode(),
                                        created_at: Some(&ai::now_utc_string()),
                                        expires_at: None,
                                    })
                                    .ok()
                            });
                            if let Some(batch) = worker.batch.as_mut() {
                                batch.token = None;
                                batch.rows[row_index].state = "ready".to_string();
                                batch.rows[row_index].lines = proposal.sheet_lines().len();
                                batch.rows[row_index].pending_id = pending_id;
                                batch.rows[row_index].through = Some(through.clone());
                                batch.rows[row_index].source_days = scope.source_days_count();
                                batch.rows[row_index].sentence = payload_sentence;
                            }
                        }
                    }
                }
            }
        }
        ProviderCall::Fetch { sentence, raw: _ } => {
            let _ = record_digest_row(
                store,
                page_id,
                &through,
                slot.as_deref(),
                lognotes_core::RunOutcome::Failure,
                true,
                &sentence,
                0,
                0,
                scope.truncated_input,
                Some(&source_hash),
                None,
            );
            if let Some(batch) = worker.batch.as_mut() {
                batch.token = None;
                batch.rows[row_index].state = "failed".to_string();
                batch.rows[row_index].sentence = sentence;
            }
        }
    }
    if let Some(batch) = worker.batch.as_mut() {
        batch.current_call += 1;
    }
    start_next_batch_call(store, worker, queue, tx);
    queue_store_state(queue, ai::store_state(store));
    needs_snapshot
}

pub(super) fn digest_confirm_back(
    store: &Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || !run.confirm_back {
        return;
    }
    let Some(saved) = run.saved.take() else {
        return;
    };
    let mut restored = *saved;
    restored.token = active;
    restored.generation = generation;
    restored.saved = None;
    restored.confirm_back = false;
    let extra = if restored.stale {
        "Refresh again".to_string()
    } else if restored.empty_reply {
        run_advance_label(&restored)
    } else if !restored.full {
        "Full re-synthesis…".to_string()
    } else {
        String::new()
    };
    *run = restored;
    let run = worker.runs.get(&active).expect("restored run");
    queue_sheet(
        queue,
        digest_sheet_json(
            store, run, generation, "result", "", "", false, None, &extra, true, "", None,
        ),
    );
}

pub(super) fn digest_stale_refresh(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get(&active) else {
        return;
    };
    if run.generation != generation {
        return;
    }
    let page_name = run.page_name.clone();
    if let Some(pending_id) = run.pending_id {
        let _ = store.discard_ai_pending_run(pending_id);
    }
    worker.runs.remove(&active);
    worker.active = None;
    let next = if generation == 0 {
        1
    } else {
        generation.wrapping_add(1)
    };
    start_digest_manual(store, worker, next, &page_name, false, queue, tx);
}

pub(super) fn open_digest_pending(
    store: &Store,
    worker: &mut ProjectDigestWorker,
    pending: lognotes_core::PendingRunRow,
    generation: u64,
) -> String {
    let Some(payload) = project_digest::DigestPayload::decode(&pending.payload) else {
        return ai::sheet_closed();
    };
    let stale = project_digest::payload_is_stale(store, &payload);
    let proposal = payload.proposal();
    let page_name = store
        .page(payload.page_id)
        .map(|page| page.name)
        .unwrap_or(payload.page_name.clone());
    let warning = if !stale
        && (proposal.has_brief() || !proposal.timeline.is_empty() || payload.existing_brief)
    {
        project_digest::replacement_warning(
            store,
            payload.page_id,
            &page_name,
            true,
            payload.existing_brief,
            &[],
        )
        .ok()
        .flatten()
    } else {
        None
    };
    let runs = store.ai_run_log().unwrap_or_default();
    let slot = runs
        .iter()
        .find(|row| row.id == pending.run_id)
        .and_then(|row| row.schedule_period.clone())
        .or_else(|| digest_current_slot(store));
    let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
    let token = worker.token();
    let empty_reply = payload.kind == "empty";
    let run = DigestRun {
        token,
        generation,
        page_id: payload.page_id,
        page_name,
        full: payload.full,
        scheduled: true,
        sent: true,
        kind: "pending",
        settings: payload.settings.clone(),
        host,
        model,
        schedule_period: slot,
        scope: None,
        payload: Some(payload.clone()),
        proposal: Some(proposal),
        run_id: Some(pending.run_id),
        pending_id: Some(pending.id),
        sentence: payload.sentence.clone(),
        warning,
        stale,
        empty_reply,
        hint_error: None,
        confirm_line: String::new(),
        confirm_back: false,
        saved: None,
    };
    worker.batch = None;
    worker.runs.insert(token, run);
    worker.active = Some(token);
    let now = chrono::Local::now();
    let meta = ai::pending_sheet_meta(&pending.created_at, &pending.expires_at, now);
    let run = worker.runs.get(&token).expect("pending run");
    let extra = if run.stale {
        "Refresh again".to_string()
    } else if run.empty_reply {
        run_advance_label(run)
    } else if !run.full {
        "Full re-synthesis…".to_string()
    } else {
        String::new()
    };
    digest_sheet_json(
        store,
        run,
        generation,
        "result",
        "",
        "",
        false,
        Some(meta),
        &extra,
        true,
        "",
        None,
    )
}

pub(super) fn sweep_scheduled_project_digest(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    tx: &Sender<Job>,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(feature) = lognotes_core::ai::feature_by_id(project_digest::FEATURE_ID) else {
        return false;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return false;
    }
    let loaded = lognotes_core::ai::settings::load(store)
        .unwrap_or_else(|_| lognotes_core::ai::settings::defaults());
    let Some(feature_settings) = loaded.features.get(project_digest::FEATURE_ID) else {
        return false;
    };
    let Some(schedule) = feature_settings.schedule.clone() else {
        return false;
    };
    let cadence = match schedule.mode {
        lognotes_core::ai::ScheduleMode::Daily => lognotes_core::ai::Cadence::Daily,
        lognotes_core::ai::ScheduleMode::Weekly => lognotes_core::ai::Cadence::Weekly,
        _ => return false,
    };
    if ai::provider_view().status != "valid" {
        return false;
    }
    let local_now = chrono::Local::now().naive_local();
    let Some(slot_date) = schedule.latest_slot_date(local_now) else {
        return false;
    };
    let slot = lognotes_core::ai::schedule_period(cadence, slot_date);
    let rows = store.ai_run_log().unwrap_or_default();
    let now_utc = chrono::Local::now().with_timezone(&chrono::Utc);
    let now_text = ai::now_utc_string();
    let pendings = store
        .ai_pending_runs_unexpired(&now_text)
        .unwrap_or_default();
    let _ = reconcile_opt_in_store(store);
    let ids = project_digest::opt_in_ids(store).unwrap_or_default();
    let mut handled = false;
    for id in ids {
        let Ok(page) = store.page(id) else {
            continue;
        };
        if page.kind != lognotes_core::PageKind::Page {
            continue;
        }
        if store.board_by_name(&page.name).ok().flatten().is_some() {
            continue;
        }
        if worker
            .runs
            .values()
            .any(|run| run.page_id == id && run.scheduled)
        {
            continue;
        }
        if worker.batch.as_ref().is_some_and(|batch| {
            batch.phase != "result" && batch.rows.iter().any(|row| row.page_id == id)
        }) {
            continue;
        }
        let settings = digest_settings_for(store);
        let live_pending = pendings.iter().any(|pending| {
            pending.feature == project_digest::FEATURE_ID
                && pending.subject_id == Some(id)
                && rows
                    .iter()
                    .find(|row| row.id == pending.run_id)
                    .is_some_and(|row| row.schedule_period.as_deref() == Some(slot.as_str()))
        });
        let mut refusal_error: Option<String> = None;
        let mut assembly = None;
        match store.check_generated_section_headings(page.id) {
            Err(error) => refusal_error = Some(error.to_string()),
            Ok(()) => match project_digest::ProjectDigestScope::assemble(
                store, &page.name, false, &settings,
            ) {
                Ok(value) => assembly = Some(value),
                Err(error) => refusal_error = Some(error.to_string()),
            },
        }
        let source_hash = match &assembly {
            Some(project_digest::ProjectDigestAssembly::NothingNew(nothing)) => {
                Some(nothing.source_hash.clone())
            }
            Some(project_digest::ProjectDigestAssembly::Ready(scope)) => {
                Some(scope.source_hash.clone())
            }
            Some(project_digest::ProjectDigestAssembly::Refused(stop)) => stop.source_hash.clone(),
            None => None,
        };
        let decision = lognotes_core::ai::schedule::due(&lognotes_core::ai::DueContext {
            feature_id: project_digest::FEATURE_ID,
            cadence,
            schedule: &schedule,
            local_now,
            utc_now: now_utc,
            subject_id: Some(id),
            rows: &rows,
            current_source_hash: source_hash.as_deref(),
            live_pending_for_slot: live_pending,
        });
        if !decision.due {
            continue;
        }
        if let Some(message) = refusal_error {
            let sentence = project_digest_error_hint(&page.name, &message).unwrap_or(message);
            let detail = if sentence.contains("more than one") {
                "refused, duplicate digest sections".to_string()
            } else {
                format!("refused, {sentence}")
            };
            log_digest_refusal(store, Some(id), slot.as_str(), Some(&slot), &detail, None);
            handled = true;
            continue;
        }
        match assembly {
            Some(project_digest::ProjectDigestAssembly::NothingNew(nothing)) => {
                let detail = project_digest::nothing_new_detail(
                    nothing.last_consolidated.as_deref(),
                    &page.name,
                );
                let period = nothing
                    .last_consolidated
                    .clone()
                    .unwrap_or_else(|| slot.clone());
                log_digest_local_empty(
                    store,
                    id,
                    &period,
                    Some(&slot),
                    &detail,
                    &nothing.source_hash,
                );
                handled = true;
            }
            Some(project_digest::ProjectDigestAssembly::Refused(stop)) => {
                let detail = digest_refusal_detail(&stop.sentence, stop.budget_kib);
                let period = slot.clone();
                log_digest_refusal(
                    store,
                    Some(id),
                    &period,
                    Some(&slot),
                    &detail,
                    stop.source_hash.as_deref(),
                );
                handled = true;
            }
            Some(project_digest::ProjectDigestAssembly::Ready(scope)) => {
                let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
                let token = worker.token();
                let run = DigestRun {
                    token,
                    generation: 0,
                    page_id: id,
                    page_name: page.name.clone(),
                    full: false,
                    scheduled: true,
                    sent: true,
                    kind: "",
                    settings,
                    host,
                    model,
                    schedule_period: Some(slot.clone()),
                    scope: Some(scope),
                    payload: None,
                    proposal: None,
                    run_id: None,
                    pending_id: None,
                    sentence: String::new(),
                    warning: None,
                    stale: false,
                    empty_reply: false,
                    hint_error: None,
                    confirm_line: String::new(),
                    confirm_back: false,
                    saved: None,
                };
                worker.runs.insert(token, run);
                let spawned = worker
                    .runs
                    .get(&token)
                    .is_some_and(|run| spawn_digest_provider(store, run, queue, tx));
                if !spawned {
                    worker.runs.remove(&token);
                } else {
                    handled = true;
                }
            }
            None => {}
        }
    }
    handled
}

pub(super) fn truncate_raw(text: &str) -> String {
    const LIMIT: usize = 8 * 1024;
    if text.len() <= LIMIT {
        return text.to_string();
    }
    let mut end = LIMIT;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

pub(super) fn parse_accepted_indices(raw: &str) -> std::collections::BTreeSet<usize> {
    serde_json::from_str::<Vec<usize>>(raw)
        .unwrap_or_default()
        .into_iter()
        .collect()
}
