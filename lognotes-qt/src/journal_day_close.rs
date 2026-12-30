//! Extracted from `journal.rs` (agent-efficiency split): same code, smaller file to read
//! and recompile around. Items are `pub(super)`; `super` re-exports them for existing call sites.

use super::digest::*;
use super::*;

#[derive(Default)]
pub(super) struct DayCloseWorker {
    pub(super) next_token: u64,
    pub(super) runs: HashMap<u64, DayCloseRun>,
    pub(super) active: Option<u64>,
    pub(super) copy_nonce: u64,
}

impl DayCloseWorker {
    pub(super) fn token(&mut self) -> u64 {
        self.next_token = self.next_token.wrapping_add(1).max(1);
        self.next_token
    }

    pub(super) fn next_copy_nonce(&mut self) -> u64 {
        self.copy_nonce = self.copy_nonce.wrapping_add(1);
        self.copy_nonce
    }

    pub(super) fn can_start_manual(&self) -> bool {
        self.active.is_none()
    }

    pub(super) fn can_send(&self, generation: u64) -> bool {
        let Some(active) = self.active else {
            return false;
        };
        self.runs.get(&active).is_some_and(|run| {
            run.generation == generation && !run.scheduled && !run.sent && run.proposal.is_none()
        })
    }
}

pub(super) struct DayCloseRun {
    pub(super) token: u64,
    pub(super) generation: u64,
    pub(super) date: String,
    pub(super) scheduled: bool,
    pub(super) sent: bool,
    pub(super) scope: Option<lognotes_core::ai::day_close::DayCloseScope>,
    pub(super) settings: lognotes_core::ai::day_close::DayCloseSettings,
    pub(super) proposal: Option<lognotes_core::ai::day_close::DayCloseProposal>,
    pub(super) run_id: Option<i64>,
    pub(super) pending_id: Option<i64>,
    pub(super) old_root: Option<i64>,
}

pub(super) fn queue_sheet(queue: &CxxQtThread<Journal>, sheet: String) {
    let queue = queue.clone();
    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
        journal.as_mut().apply_ai_sheet(sheet);
    });
}

pub(super) fn queue_store_state(queue: &CxxQtThread<Journal>, data: String) {
    let queue = queue.clone();
    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
        journal.as_mut().apply_ai_store_data(data);
    });
}

pub(super) fn day_close_confirm_line(
    store: &Store,
    scope: &lognotes_core::ai::day_close::DayCloseScope,
) -> String {
    let provider = ai::provider_view();
    let model_override = lognotes_core::ai::settings::load(store)
        .ok()
        .and_then(|settings| {
            settings
                .features
                .get(lognotes_core::ai::day_close::FEATURE_ID)
                .map(|feature| feature.model.clone())
        })
        .unwrap_or_default();
    let model = if model_override.trim().is_empty() {
        provider.model
    } else {
        model_override.trim().to_string()
    };
    scope.confirm_line(&provider.host, &model)
}

pub(super) fn empty_local_sentence(date: &str) -> String {
    format!("Nothing to close on {date}: no blocks and no scheduled tasks.")
}

pub(super) fn empty_billed_sentence(date: &str) -> String {
    format!("Nothing to close on {date}: none of the drafted lines could be kept.")
}

pub(super) fn success_sentence(date: &str) -> String {
    format!("Drafted the close for {date}.")
}

pub(super) fn duplicate_close_sentence() -> &'static str {
    "This day has more than one [ai] Day close. Delete the extra ones, then close the day again; nothing was written."
}

pub(super) fn log_day_close_row(
    store: &mut Store,
    date: &str,
    outcome: lognotes_core::RunOutcome,
    billed: bool,
    sentence: &str,
    source_hash: Option<&str>,
    dropped: usize,
    capped_output: usize,
) -> lognotes_core::Result<i64> {
    store.record_ai_run(&lognotes_core::NewRunLog {
        feature: lognotes_core::ai::day_close::FEATURE_ID,
        period: date,
        schedule_period: Some(date),
        subject_id: None,
        started_at: None,
        outcome,
        billed,
        sentence,
        dropped,
        capped_output,
        truncated_input_blocks: 0,
        truncated_input_days: 0,
        source_hash,
        output_hash: None,
    })
}

pub(super) fn day_close_sheet(
    generation: u64,
    date: &str,
    mode: &str,
    sentence: &str,
    confirm_line: &str,
    error: &str,
    raw: &str,
    hint: bool,
    lines: &[lognotes_core::ai::day_close::DayCloseLine],
    dropped: usize,
    capped_output: usize,
    all_sections_enabled: bool,
    warning: Option<lognotes_core::ai::day_close::ReplaceWarning>,
    standup: bool,
    kind: &str,
    pending_id: Option<i64>,
) -> String {
    ai::DayCloseSheetView {
        kind,
        generation,
        date,
        mode,
        sentence,
        confirm_line,
        error,
        raw,
        hint,
        lines,
        dropped,
        capped_output,
        all_sections_enabled,
        warning,
        standup,
        pending_id,
        pending_meta: None,
    }
    .to_json()
}

pub(super) fn spawn_day_close_provider(
    store: &Store,
    run: &DayCloseRun,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
    show_busy: bool,
) -> bool {
    let token = run.token;
    let generation = run.generation;
    let date = run.date.clone();
    let Some(scope) = run.scope.as_ref() else {
        return false;
    };
    if show_busy {
        let sheet = day_close_sheet(
            generation,
            &date,
            "busy",
            "",
            "",
            "",
            "",
            false,
            &[],
            0,
            0,
            run.settings.all_sections_enabled(),
            None,
            run.settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
    }
    let config = match ai::config_path() {
        Some(path) => match lognotes_core::ai::Config::load(&path) {
            Ok(config) => config,
            Err(error) => {
                if show_busy {
                    let message = error.to_string();
                    let sheet = day_close_sheet(
                        generation,
                        &date,
                        "error",
                        "",
                        "",
                        &message,
                        "",
                        false,
                        &[],
                        0,
                        0,
                        run.settings.all_sections_enabled(),
                        None,
                        run.settings.standup,
                        "day_close",
                        None,
                    );
                    queue_sheet(queue, sheet);
                }
                return false;
            }
        },
        None => {
            if show_busy {
                let sheet = day_close_sheet(
                    generation,
                    &date,
                    "error",
                    "",
                    "",
                    "no data folder is configured",
                    "",
                    false,
                    &[],
                    0,
                    0,
                    run.settings.all_sections_enabled(),
                    None,
                    run.settings.standup,
                    "day_close",
                    None,
                );
                queue_sheet(queue, sheet);
            }
            return false;
        }
    };
    let feature_settings =
        lognotes_core::ai::feature_by_id(lognotes_core::ai::day_close::FEATURE_ID)
            .and_then(|feature| lognotes_core::ai::settings::load_feature(store, &feature).ok());
    let config = config
        .with_model(
            feature_settings
                .as_ref()
                .map(|settings| settings.model.as_str()),
        )
        .with_feature_session(
            feature_settings
                .as_ref()
                .map(|settings| settings.session_id.as_str()),
        );
    let language = lognotes_core::ai::settings::load(store)
        .map(|settings| settings.language)
        .unwrap_or(lognotes_core::ai::Language::Auto);
    let scope_text = scope.scope_text();
    let Some(request) = lognotes_core::ai::feature_request(
        lognotes_core::ai::day_close::FEATURE_ID,
        &config,
        language,
        &date,
        &scope_text,
    ) else {
        return false;
    };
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
        let _ = tx.send(Job::DayCloseFinish {
            token,
            generation,
            call,
            queue,
        });
    });
    true
}

pub(super) fn start_day_close_manual(
    store: &mut Store,
    worker: &mut DayCloseWorker,
    generation: u64,
    date: &str,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(feature) = lognotes_core::ai::feature_by_id(lognotes_core::ai::day_close::FEATURE_ID)
    else {
        return;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return;
    }
    let settings =
        lognotes_core::ai::day_close::DayCloseSettings::from_store(store).unwrap_or_default();
    let roots = lognotes_core::ai::day_close::close_roots(store, date).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = duplicate_close_sentence();
        let _ = store.log_ai_refusal(
            lognotes_core::ai::day_close::FEATURE_ID,
            date,
            Some(date),
            None,
            None,
            sentence,
            None,
        );
        let sheet = day_close_sheet(
            generation,
            date,
            "error",
            "",
            "",
            sentence,
            "",
            true,
            &[],
            0,
            0,
            settings.all_sections_enabled(),
            None,
            settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let scope = match lognotes_core::ai::day_close::DayCloseScope::assemble(store, date) {
        Ok(scope) => scope,
        Err(error) => {
            let message = error.to_string();
            let sheet = day_close_sheet(
                generation,
                date,
                "error",
                "",
                "",
                &message,
                "",
                false,
                &[],
                0,
                0,
                settings.all_sections_enabled(),
                None,
                settings.standup,
                "day_close",
                None,
            );
            queue_sheet(queue, sheet);
            return;
        }
    };
    if scope.over_budget(settings.budget_kib) {
        let sentence = scope.budget_sentence(settings.budget_kib);
        let _ = store.log_ai_refusal(
            lognotes_core::ai::day_close::FEATURE_ID,
            date,
            Some(date),
            None,
            None,
            &sentence,
            Some(&scope.source_hash),
        );
        let sheet = day_close_sheet(
            generation,
            date,
            "error",
            "",
            "",
            &sentence,
            "",
            true,
            &[],
            0,
            0,
            settings.all_sections_enabled(),
            None,
            settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if scope.is_empty() {
        let sentence = empty_local_sentence(date);
        let _ = log_day_close_row(
            store,
            date,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
        );
        let sheet = day_close_sheet(
            generation,
            date,
            "result",
            &sentence,
            "",
            "",
            "",
            false,
            &[],
            0,
            0,
            settings.all_sections_enabled(),
            None,
            settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let token = worker.token();
    let run = DayCloseRun {
        token,
        generation,
        date: date.to_string(),
        scheduled: false,
        sent: false,
        scope: Some(scope),
        settings,
        proposal: None,
        run_id: None,
        pending_id: None,
        old_root: roots.first().copied(),
    };
    worker.runs.insert(token, run);
    let confirm_on = lognotes_core::ai::settings::read_bool(
        store,
        lognotes_core::ai::settings::CONFIRM_KEY,
        true,
    )
    .unwrap_or(true);
    worker.active = Some(token);
    if confirm_on {
        let confirm_line = worker
            .runs
            .get(&token)
            .and_then(|run| run.scope.as_ref())
            .map(|scope| day_close_confirm_line(store, scope))
            .unwrap_or_default();
        let sheet = day_close_sheet(
            generation,
            date,
            "confirm",
            "",
            &confirm_line,
            "",
            "",
            false,
            &[],
            0,
            0,
            settings.all_sections_enabled(),
            None,
            settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
    } else if let Some(run) = worker.runs.get_mut(&token) {
        run.sent = true;
        let spawned = worker
            .runs
            .get(&token)
            .is_some_and(|run| spawn_day_close_provider(store, run, queue, tx, true));
        if !spawned {
            worker.runs.remove(&token);
            worker.active = None;
        }
    }
}

pub(super) fn start_day_close_scheduled(
    store: &mut Store,
    worker: &mut DayCloseWorker,
    date: &str,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) -> bool {
    let settings =
        lognotes_core::ai::day_close::DayCloseSettings::from_store(store).unwrap_or_default();
    let roots = lognotes_core::ai::day_close::close_roots(store, date).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = duplicate_close_sentence();
        let _ = store.log_ai_refusal(
            lognotes_core::ai::day_close::FEATURE_ID,
            date,
            Some(date),
            None,
            None,
            sentence,
            None,
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    let scope = match lognotes_core::ai::day_close::DayCloseScope::assemble(store, date) {
        Ok(scope) => scope,
        Err(_) => return false,
    };
    if scope.over_budget(settings.budget_kib) {
        let sentence = scope.budget_sentence(settings.budget_kib);
        let _ = store.log_ai_refusal(
            lognotes_core::ai::day_close::FEATURE_ID,
            date,
            Some(date),
            None,
            None,
            &sentence,
            Some(&scope.source_hash),
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    if scope.is_empty() {
        let sentence = empty_local_sentence(date);
        let _ = log_day_close_row(
            store,
            date,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    let token = worker.token();
    let run = DayCloseRun {
        token,
        generation: 0,
        date: date.to_string(),
        scheduled: true,
        sent: false,
        scope: Some(scope),
        settings,
        proposal: None,
        run_id: None,
        pending_id: None,
        old_root: roots.first().copied(),
    };
    worker.runs.insert(token, run);
    if let Some(run) = worker.runs.get_mut(&token) {
        run.sent = true;
    }
    let spawned = worker
        .runs
        .get(&token)
        .is_some_and(|run| spawn_day_close_provider(store, run, queue, tx, false));
    if !spawned {
        worker.runs.remove(&token);
    }
    spawned
}

pub(super) fn sweep_scheduled_day_close(
    store: &mut Store,
    worker: &mut DayCloseWorker,
    tx: &Sender<Job>,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(feature) = lognotes_core::ai::feature_by_id(lognotes_core::ai::day_close::FEATURE_ID)
    else {
        return false;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return false;
    }
    let loaded = lognotes_core::ai::settings::load(store)
        .unwrap_or_else(|_| lognotes_core::ai::settings::defaults());
    let Some(feature_settings) = loaded
        .features
        .get(lognotes_core::ai::day_close::FEATURE_ID)
    else {
        return false;
    };
    let Some(schedule) = feature_settings.schedule.clone() else {
        return false;
    };
    if schedule.mode != lognotes_core::ai::ScheduleMode::Daily {
        return false;
    }
    if ai::provider_view().status != "valid" {
        return false;
    }
    let local_now = chrono::Local::now().naive_local();
    let Some(slot_date) = schedule.latest_slot_date(local_now) else {
        return false;
    };
    let date = slot_date.format("%Y-%m-%d").to_string();
    if worker
        .runs
        .values()
        .any(|run| run.date == date && run.proposal.is_none())
    {
        return false;
    }
    let source_hash = lognotes_core::ai::day_close::DayCloseScope::assemble(store, &date)
        .ok()
        .map(|scope| scope.source_hash);
    let rows = store.ai_run_log().unwrap_or_default();
    let now_utc = chrono::Local::now().with_timezone(&chrono::Utc);
    let now_text = ai::now_utc_string();
    let live_pending = store
        .ai_pending_runs_unexpired(&now_text)
        .unwrap_or_default()
        .iter()
        .any(|pending| {
            pending.feature == lognotes_core::ai::day_close::FEATURE_ID
                && pending.period == date
                && pending.subject_id.is_none()
        });
    let decision = lognotes_core::ai::schedule::due(&lognotes_core::ai::DueContext {
        feature_id: lognotes_core::ai::day_close::FEATURE_ID,
        cadence: lognotes_core::ai::Cadence::Daily,
        schedule: &schedule,
        local_now,
        utc_now: now_utc,
        subject_id: None,
        rows: &rows,
        current_source_hash: source_hash.as_deref(),
        live_pending_for_slot: live_pending,
    });
    if !decision.due {
        return false;
    }
    start_day_close_scheduled(store, worker, &date, queue, tx)
}

pub(super) fn finish_day_close(
    store: &mut Store,
    worker: &mut DayCloseWorker,
    token: u64,
    generation: u64,
    call: ProviderCall,
    queue: &CxxQtThread<Journal>,
) {
    let Some(mut run) = worker.runs.remove(&token) else {
        return;
    };
    if !run.scheduled && run.generation != generation {
        worker.runs.insert(token, run);
        return;
    }
    let Some(scope) = run.scope.take() else {
        return;
    };
    let date = run.date.clone();
    let scheduled = run.scheduled;
    if scheduled {
        let active = lognotes_core::ai::feature_by_id(lognotes_core::ai::day_close::FEATURE_ID)
            .is_some_and(|feature| {
                lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false)
            });
        if !active {
            return;
        }
    }
    match call {
        ProviderCall::Ok(reply) => {
            match lognotes_core::ai::day_close::validate_reply(&reply, &scope, &run.settings) {
                Err(error) => {
                    let raw = truncate_raw(&reply);
                    let failure = lognotes_core::ai::FetchError::Malformed {
                        detail: error.to_string(),
                        raw: raw.clone(),
                    };
                    let sentence = failure.note();
                    let _ = log_day_close_row(
                        store,
                        &date,
                        lognotes_core::RunOutcome::Failure,
                        true,
                        &sentence,
                        Some(&scope.source_hash),
                        0,
                        0,
                    );
                    if !scheduled {
                        let sheet = day_close_sheet(
                            generation,
                            &date,
                            "error",
                            "",
                            "",
                            &sentence,
                            &raw,
                            false,
                            &[],
                            0,
                            0,
                            run.settings.all_sections_enabled(),
                            None,
                            run.settings.standup,
                            "day_close",
                            None,
                        );
                        queue_sheet(queue, sheet);
                        worker.active = None;
                    }
                    queue_store_state(queue, ai::store_state(store));
                }
                Ok(proposal) => {
                    if proposal.lines.is_empty() {
                        let sentence = empty_billed_sentence(&date);
                        let _ = log_day_close_row(
                            store,
                            &date,
                            lognotes_core::RunOutcome::Empty,
                            true,
                            &sentence,
                            Some(&scope.source_hash),
                            proposal.dropped,
                            proposal.capped_output,
                        );
                        if !scheduled {
                            let sheet = day_close_sheet(
                                generation,
                                &date,
                                "result",
                                &sentence,
                                "",
                                "",
                                "",
                                false,
                                &[],
                                proposal.dropped,
                                proposal.capped_output,
                                proposal.all_sections_enabled,
                                None,
                                run.settings.standup,
                                "day_close",
                                None,
                            );
                            queue_sheet(queue, sheet);
                            worker.active = None;
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return;
                    }
                    let sentence = success_sentence(&date);
                    let run_id = match log_day_close_row(
                        store,
                        &date,
                        lognotes_core::RunOutcome::Success,
                        true,
                        &sentence,
                        Some(&scope.source_hash),
                        proposal.dropped,
                        proposal.capped_output,
                    ) {
                        Ok(id) => id,
                        Err(_) => return,
                    };
                    if scheduled {
                        let payload = proposal.pending_payload(&date);
                        let created_at = ai::now_utc_string();
                        let _ = store.create_ai_pending_run(&lognotes_core::NewPendingRun {
                            run_id,
                            feature: lognotes_core::ai::day_close::FEATURE_ID,
                            period: &date,
                            subject_id: None,
                            payload: &payload,
                            created_at: Some(&created_at),
                            expires_at: None,
                        });
                        queue_store_state(queue, ai::store_state(store));
                        return;
                    }
                    let roots =
                        lognotes_core::ai::day_close::close_roots(store, &date).unwrap_or_default();
                    let old_root = if roots.len() == 1 {
                        roots.first().copied()
                    } else {
                        run.old_root
                    };
                    let warning = old_root.and_then(|root_id| {
                        lognotes_core::ai::day_close::replacement_warning(store, &date, root_id)
                            .ok()
                            .flatten()
                    });
                    let all_sections_enabled = proposal.all_sections_enabled;
                    let dropped = proposal.dropped;
                    let capped_output = proposal.capped_output;
                    let lines = proposal.lines.clone();
                    run.proposal = Some(proposal);
                    run.run_id = Some(run_id);
                    run.old_root = old_root;
                    worker.runs.insert(token, run);
                    worker.active = Some(token);
                    let standup = worker
                        .runs
                        .get(&token)
                        .is_some_and(|run| run.settings.standup);
                    let sheet = day_close_sheet(
                        generation,
                        &date,
                        "result",
                        &sentence,
                        "",
                        "",
                        "",
                        false,
                        &lines,
                        dropped,
                        capped_output,
                        all_sections_enabled,
                        warning,
                        standup,
                        "day_close",
                        None,
                    );
                    queue_sheet(queue, sheet);
                    queue_store_state(queue, ai::store_state(store));
                }
            }
        }
        ProviderCall::Fetch { sentence, raw } => {
            let _ = log_day_close_row(
                store,
                &date,
                lognotes_core::RunOutcome::Failure,
                true,
                &sentence,
                Some(&scope.source_hash),
                0,
                0,
            );
            if !scheduled {
                let sheet = day_close_sheet(
                    generation,
                    &date,
                    "error",
                    "",
                    "",
                    &sentence,
                    &raw,
                    false,
                    &[],
                    0,
                    0,
                    run.settings.all_sections_enabled(),
                    None,
                    run.settings.standup,
                    "day_close",
                    None,
                );
                queue_sheet(queue, sheet);
                worker.active = None;
            }
            queue_store_state(queue, ai::store_state(store));
        }
    }
}
