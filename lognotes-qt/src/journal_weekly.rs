//! Extracted from `journal.rs` (agent-efficiency split): same code, smaller file to read
//! and recompile around. Items are `pub(super)`; `super` re-exports them for existing call sites.

use super::day_close::*;
use super::digest::*;
use super::*;

#[derive(Default)]
pub(super) struct WeeklyWorker {
    pub(super) next_token: u64,
    pub(super) runs: HashMap<u64, WeeklyRun>,
    pub(super) active: Option<u64>,
}

impl WeeklyWorker {
    pub(super) fn token(&mut self) -> u64 {
        self.next_token = self.next_token.wrapping_add(1).max(1);
        self.next_token
    }

    pub(super) fn can_start_manual(&self) -> bool {
        self.active.is_none()
    }
}

pub(super) struct WeeklyDraftState {
    pub(super) text: String,
    pub(super) stale: bool,
}

pub(super) struct WeeklyRun {
    pub(super) token: u64,
    pub(super) generation: u64,
    pub(super) kind: &'static str,
    pub(super) week: weekly_review::WeekRange,
    pub(super) week_choice: String,
    pub(super) scheduled: bool,
    pub(super) sent: bool,
    pub(super) scope: Option<weekly_review::WeeklyScope>,
    pub(super) settings: weekly_review::WeeklyReviewSettings,
    pub(super) proposal: Option<weekly_review::WeeklyProposal>,
    pub(super) run_id: Option<i64>,
    pub(super) pending_id: Option<i64>,
    pub(super) old_root: Option<i64>,
    pub(super) warning: Option<weekly_review::WeeklyReplaceWarning>,
    pub(super) sentence: String,
    pub(super) partial_notice: String,
    pub(super) partial_always: bool,
    pub(super) draft: Option<WeeklyDraftState>,
    pub(super) draft_error: Option<(String, String)>,
    pub(super) draft_revision: u64,
    pub(super) draft_selection: Option<BTreeSet<usize>>,
    pub(super) draft_call: Option<u64>,
    pub(super) host: String,
    pub(super) model: String,
}

impl WeeklyRun {
    pub(super) fn draft_view(&self) -> Option<ai::WeeklyDraftView> {
        if let Some((sentence, raw)) = &self.draft_error {
            return Some(ai::WeeklyDraftView {
                text: self
                    .draft
                    .as_ref()
                    .map(|draft| draft.text.clone())
                    .unwrap_or_default(),
                stale: self.draft.as_ref().is_some_and(|draft| draft.stale),
                error: sentence.clone(),
                raw: raw.clone(),
                revision: self.draft_revision,
            });
        }
        self.draft.as_ref().map(|draft| ai::WeeklyDraftView {
            text: draft.text.clone(),
            stale: draft.stale,
            error: String::new(),
            raw: String::new(),
            revision: self.draft_revision,
        })
    }

    pub(super) fn sheet(
        &self,
        mode: &str,
        confirm_line: &str,
        error: &str,
        raw: &str,
        hint: bool,
        confirm_send_label: &str,
        confirm_back: bool,
    ) -> String {
        let lines = self
            .proposal
            .as_ref()
            .map(|proposal| proposal.sheet_lines())
            .unwrap_or_default();
        let truncated = self
            .proposal
            .as_ref()
            .map(|proposal| proposal.truncated_input)
            .unwrap_or_default();
        let dropped = self
            .proposal
            .as_ref()
            .map(|proposal| proposal.dropped)
            .unwrap_or(0);
        let capped = self
            .proposal
            .as_ref()
            .map(|proposal| proposal.capped_output)
            .unwrap_or(0);
        let sentence = if mode == "result" {
            self.sentence.as_str()
        } else {
            ""
        };
        ai::WeeklySheetView {
            kind: self.kind,
            generation: self.generation,
            mode,
            week: &self.week.label,
            week_choice: &self.week_choice,
            sentence,
            confirm_line,
            confirm_send_label,
            confirm_back,
            error,
            raw,
            hint,
            week_switch: false,
            lines: &lines,
            dropped,
            capped_output: capped,
            truncated_input: truncated,
            warning: self.warning,
            partial_notice: &self.partial_notice,
            partial_always: self.partial_always,
            draft: self.draft_view(),
            pending_id: self.pending_id,
            pending_meta: None,
            host: &self.host,
            model: &self.model,
        }
        .to_json()
    }
}

pub(super) fn weekly_hint_sheet(
    generation: u64,
    week: &str,
    week_choice: &str,
    sentence: &str,
    host: &str,
    model: &str,
    week_switch: bool,
) -> String {
    let lines: &[weekly_review::WeeklySheetLine] = &[];
    ai::WeeklySheetView {
        kind: "",
        generation,
        mode: "error",
        week,
        week_choice,
        sentence: "",
        confirm_line: "",
        confirm_send_label: "",
        confirm_back: false,
        error: sentence,
        raw: "",
        hint: true,
        week_switch,
        lines,
        dropped: 0,
        capped_output: 0,
        truncated_input: Default::default(),
        warning: None,
        partial_notice: "",
        partial_always: false,
        draft: None,
        pending_id: None,
        pending_meta: None,
        host,
        model,
    }
    .to_json()
}

pub(super) fn log_weekly_row(
    store: &mut Store,
    week: &str,
    outcome: lognotes_core::RunOutcome,
    billed: bool,
    sentence: &str,
    source_hash: Option<&str>,
    dropped: usize,
    capped_output: usize,
    truncated: lognotes_core::ai::TruncatedInput,
) -> lognotes_core::Result<i64> {
    store.record_ai_run(&lognotes_core::NewRunLog {
        feature: weekly_review::FEATURE_ID,
        period: week,
        schedule_period: Some(week),
        subject_id: None,
        started_at: None,
        outcome,
        billed,
        sentence,
        dropped,
        capped_output,
        truncated_input_blocks: truncated.blocks,
        truncated_input_days: truncated.days,
        source_hash,
        output_hash: None,
    })
}

pub(super) fn weekly_provider_config(store: &Store) -> Result<lognotes_core::Config, String> {
    let Some(path) = ai::config_path() else {
        return Err("no data folder is configured".to_string());
    };
    let config = lognotes_core::Config::load(&path).map_err(|error| error.to_string())?;
    let feature_settings = lognotes_core::ai::feature_by_id(weekly_review::FEATURE_ID)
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

pub(super) fn spawn_weekly_provider(
    store: &Store,
    run: &WeeklyRun,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
    show_busy: bool,
) -> bool {
    let token = run.token;
    let generation = run.generation;
    let Some(scope) = run.scope.as_ref() else {
        return false;
    };
    let config = match weekly_provider_config(store) {
        Ok(config) => config,
        Err(message) => {
            if show_busy {
                queue_sheet(
                    queue,
                    run.sheet("error", "", &message, "", false, "", false),
                );
            }
            return false;
        }
    };
    if show_busy {
        queue_sheet(queue, run.sheet("busy", "", "", "", false, "", false));
    }
    let language = lognotes_core::ai::settings::load(store)
        .map(|settings| settings.language)
        .unwrap_or(lognotes_core::ai::Language::Auto);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let Some(request) = lognotes_core::ai::feature_request(
        weekly_review::FEATURE_ID,
        &config,
        language,
        &today,
        &scope.scope_text(),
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
        let _ = tx.send(Job::WeeklyFinish {
            token,
            generation,
            call,
            queue,
        });
    });
    true
}

pub(super) fn start_weekly_manual(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(feature) = lognotes_core::ai::feature_by_id(weekly_review::FEATURE_ID) else {
        return;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return;
    }
    let settings = weekly_review::WeeklyReviewSettings::from_store(store).unwrap_or_default();
    let confirm_on = lognotes_core::ai::settings::read_bool(
        store,
        lognotes_core::ai::settings::CONFIRM_KEY,
        true,
    )
    .unwrap_or(true);
    let today = chrono::Local::now().date_naive();
    let (week, week_choice) = if confirm_on {
        let week = weekly_review::default_manual_week(store, today, settings.week)
            .unwrap_or_else(|_| weekly_review::week_for_setting(today, settings.week));
        let setting_week = weekly_review::week_for_setting(today, settings.week);
        let choice = if week.label == setting_week.label {
            settings.week.as_str()
        } else {
            weekly_review::WeekSetting::LastComplete.as_str()
        };
        (week, choice.to_string())
    } else {
        (
            weekly_review::week_for_setting(today, settings.week),
            settings.week.as_str().to_string(),
        )
    };
    let (host, model) = ai::feature_destination(store, weekly_review::FEATURE_ID);
    let roots = weekly_review::week_roots(store, &week.label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            None,
            0,
            0,
            Default::default(),
        );
        let sheet = weekly_hint_sheet(
            generation,
            &week.label,
            &week_choice,
            &sentence,
            &host,
            &model,
            false,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let assembly = match weekly_review::WeeklyScope::assemble(store, &week, today, &settings) {
        Ok(assembly) => assembly,
        Err(error) => {
            let message = error.to_string();
            let sheet = weekly_hint_sheet(
                generation,
                &week.label,
                &week_choice,
                &message,
                &host,
                &model,
                false,
            );
            queue_sheet(queue, sheet);
            return;
        }
    };
    let scope = match assembly {
        weekly_review::WeeklyAssembly::OverBudget(stop) => {
            let _ = log_weekly_row(
                store,
                &week.label,
                lognotes_core::RunOutcome::Refused,
                false,
                &stop.sentence,
                Some(&stop.source_hash),
                0,
                0,
                Default::default(),
            );
            let sheet = weekly_hint_sheet(
                generation,
                &week.label,
                &week_choice,
                &stop.sentence,
                &host,
                &model,
                false,
            );
            queue_sheet(queue, sheet);
            queue_store_state(queue, ai::store_state(store));
            return;
        }
        weekly_review::WeeklyAssembly::Ready(scope) => scope,
    };
    if scope.is_empty() {
        let sentence = weekly_review::empty_local_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        let run = WeeklyRun {
            token: 0,
            generation,
            kind: "",
            week,
            week_choice,
            scheduled: false,
            sent: false,
            scope: None,
            settings,
            proposal: None,
            run_id: None,
            pending_id: None,
            old_root: None,
            warning: None,
            sentence,
            partial_notice: String::new(),
            partial_always: false,
            draft: None,
            draft_error: None,
            draft_revision: 0,
            draft_selection: None,
            draft_call: None,
            host,
            model,
        };
        queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let token = worker.token();
    let run = WeeklyRun {
        token,
        generation,
        kind: "",
        week,
        week_choice,
        scheduled: false,
        sent: false,
        scope: Some(scope),
        settings,
        proposal: None,
        run_id: None,
        pending_id: None,
        old_root: roots.first().copied(),
        warning: None,
        sentence: String::new(),
        partial_notice: String::new(),
        partial_always: false,
        draft: None,
        draft_error: None,
        draft_revision: 0,
        draft_selection: None,
        draft_call: None,
        host,
        model,
    };
    let confirm_line = if confirm_on {
        run.scope
            .as_ref()
            .map(|scope| scope.confirm_line(&run.host, &run.model))
            .unwrap_or_default()
    } else {
        String::new()
    };
    worker.runs.insert(token, run);
    worker.active = Some(token);
    if confirm_on {
        if let Some(run) = worker.runs.get(&token) {
            queue_sheet(
                queue,
                run.sheet("confirm", &confirm_line, "", "", false, "Send", false),
            );
        }
    } else if let Some(run) = worker.runs.get_mut(&token) {
        run.sent = true;
    }
    if !confirm_on {
        let spawned = worker
            .runs
            .get(&token)
            .is_some_and(|run| spawn_weekly_provider(store, run, queue, tx, true));
        if !spawned {
            worker.runs.remove(&token);
            worker.active = None;
        }
    }
}

pub(super) fn spawn_weekly_draft(
    store: &Store,
    run: &mut WeeklyRun,
    call_id: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) -> bool {
    let Some(selection) = run.draft_selection.clone() else {
        return false;
    };
    let Some(proposal) = run.proposal.as_ref() else {
        return false;
    };
    let lines = weekly_review::draft_lines_from_selection(proposal, &selection);
    let config = match weekly_provider_config(store) {
        Ok(config) => config,
        Err(message) => {
            run.draft_call = None;
            run.draft_error = Some((message, String::new()));
            run.draft_revision = run.draft_revision.wrapping_add(1);
            queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
            return true;
        }
    };
    let language = lognotes_core::ai::settings::load(store)
        .map(|settings| settings.language)
        .unwrap_or(lognotes_core::ai::Language::Auto);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let request = weekly_review::draft_request(
        language,
        &run.week.label,
        run.settings.draft_tone,
        &lines,
        &today,
    );
    let generation = run.generation;
    run.draft_call = Some(call_id);
    queue_sheet(queue, run.sheet("draft_busy", "", "", "", false, "", false));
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
        let _ = tx.send(Job::WeeklyDraftFinish {
            call_id,
            generation,
            call,
            queue,
        });
    });
    true
}

pub(super) fn finish_weekly_draft(
    worker: &mut WeeklyWorker,
    generation: u64,
    call_id: u64,
    call: ProviderCall,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || run.draft_call != Some(call_id) {
        return;
    }
    run.draft_call = None;
    match call {
        ProviderCall::Ok(reply) => {
            let text = reply.trim().to_string();
            if text.is_empty() {
                let failure = lognotes_core::ai::FetchError::Malformed {
                    detail: "the update was empty".to_string(),
                    raw: truncate_raw(&reply),
                };
                run.draft_error = Some((failure.note(), failure.raw().to_string()));
            } else {
                run.draft_error = None;
                run.draft = Some(WeeklyDraftState { text, stale: false });
            }
            run.draft_revision = run.draft_revision.wrapping_add(1);
        }
        ProviderCall::Fetch { sentence, raw } => {
            run.draft_error = Some((sentence, raw));
            run.draft_revision = run.draft_revision.wrapping_add(1);
        }
    }
    queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
}

pub(super) fn finish_weekly(
    store: &mut Store,
    worker: &mut WeeklyWorker,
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
    let scheduled = run.scheduled;
    if scheduled {
        let active =
            lognotes_core::ai::feature_by_id(weekly_review::FEATURE_ID).is_some_and(|feature| {
                lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false)
            });
        if !active {
            return;
        }
    }
    match call {
        ProviderCall::Ok(reply) => {
            match weekly_review::validate_reply(&reply, &scope, &run.settings) {
                Err(error) => {
                    let raw = truncate_raw(&reply);
                    let failure = lognotes_core::ai::FetchError::Malformed {
                        detail: error.to_string(),
                        raw: raw.clone(),
                    };
                    let sentence = failure.note();
                    let _ = log_weekly_row(
                        store,
                        &run.week.label,
                        lognotes_core::RunOutcome::Failure,
                        true,
                        &sentence,
                        Some(&scope.source_hash),
                        0,
                        0,
                        Default::default(),
                    );
                    if !scheduled {
                        queue_sheet(
                            queue,
                            run.sheet("error", "", &sentence, &raw, false, "", false),
                        );
                        worker.active = None;
                    }
                    queue_store_state(queue, ai::store_state(store));
                }
                Ok(proposal) => {
                    if proposal.is_empty() {
                        let sentence = weekly_review::empty_billed_sentence(&run.week.label);
                        let _ = log_weekly_row(
                            store,
                            &run.week.label,
                            lognotes_core::RunOutcome::Empty,
                            true,
                            &sentence,
                            Some(&scope.source_hash),
                            proposal.dropped,
                            proposal.capped_output,
                            proposal.truncated_input,
                        );
                        if !scheduled {
                            run.proposal = Some(proposal);
                            run.sentence = sentence;
                            run.partial_notice = scope.partial_notice();
                            run.partial_always = scope.partial_always();
                            queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
                            worker.active = None;
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return;
                    }
                    let sheet_sentence = scope.success_sentence();
                    let log_sentence = scope.run_log_sentence();
                    let run_id = match log_weekly_row(
                        store,
                        &run.week.label,
                        lognotes_core::RunOutcome::Success,
                        true,
                        &log_sentence,
                        Some(&scope.source_hash),
                        proposal.dropped,
                        proposal.capped_output,
                        proposal.truncated_input,
                    ) {
                        Ok(id) => id,
                        Err(_) => return,
                    };
                    if scheduled {
                        let partial_notice = scope.partial_notice();
                        let partial_always = scope.partial_always();
                        let payload = proposal.pending_payload(
                            &run.week.label,
                            &sheet_sentence,
                            &partial_notice,
                            partial_always,
                        );
                        let created_at = ai::now_utc_string();
                        let _ = store.create_ai_pending_run(&lognotes_core::NewPendingRun {
                            run_id,
                            feature: weekly_review::FEATURE_ID,
                            period: &run.week.label,
                            subject_id: None,
                            payload: &payload,
                            created_at: Some(&created_at),
                            expires_at: None,
                        });
                        queue_store_state(queue, ai::store_state(store));
                        return;
                    }
                    let roots =
                        weekly_review::week_roots(store, &run.week.label).unwrap_or_default();
                    let old_root = if roots.len() == 1 {
                        roots.first().copied()
                    } else {
                        run.old_root
                    };
                    let warning = old_root.and_then(|root_id| {
                        weekly_review::replacement_warning(store, &run.week.label, root_id)
                            .ok()
                            .flatten()
                    });
                    run.proposal = Some(proposal);
                    run.run_id = Some(run_id);
                    run.old_root = old_root;
                    run.warning = warning;
                    run.sentence = sheet_sentence;
                    run.partial_notice = scope.partial_notice();
                    run.partial_always = scope.partial_always();
                    worker.runs.insert(token, run);
                    worker.active = Some(token);
                    if let Some(run) = worker.runs.get(&token) {
                        queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
                    }
                    queue_store_state(queue, ai::store_state(store));
                }
            }
        }
        ProviderCall::Fetch { sentence, raw } => {
            let _ = log_weekly_row(
                store,
                &run.week.label,
                lognotes_core::RunOutcome::Failure,
                true,
                &sentence,
                Some(&scope.source_hash),
                0,
                0,
                Default::default(),
            );
            if !scheduled {
                queue_sheet(
                    queue,
                    run.sheet("error", "", &sentence, &raw, false, "", false),
                );
                worker.active = None;
            }
            queue_store_state(queue, ai::store_state(store));
        }
    }
}

pub(super) fn sweep_scheduled_weekly(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    tx: &Sender<Job>,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(feature) = lognotes_core::ai::feature_by_id(weekly_review::FEATURE_ID) else {
        return false;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return false;
    }
    let loaded = lognotes_core::ai::settings::load(store)
        .unwrap_or_else(|_| lognotes_core::ai::settings::defaults());
    let Some(feature_settings) = loaded.features.get(weekly_review::FEATURE_ID) else {
        return false;
    };
    let Some(schedule) = feature_settings.schedule.clone() else {
        return false;
    };
    if schedule.mode != lognotes_core::ai::ScheduleMode::Weekly {
        return false;
    }
    if ai::provider_view().status != "valid" {
        return false;
    }
    let local_now = chrono::Local::now().naive_local();
    let Some(slot_date) = schedule.latest_slot_date(local_now) else {
        return false;
    };
    let week = weekly_review::WeekRange::from_date(slot_date);
    if worker
        .runs
        .values()
        .any(|run| run.week.label == week.label && run.proposal.is_none())
    {
        return false;
    }
    let rows = store.ai_run_log().unwrap_or_default();
    let now_utc = chrono::Local::now().with_timezone(&chrono::Utc);
    let now_text = ai::now_utc_string();
    let live_pending = store
        .ai_pending_runs_unexpired(&now_text)
        .unwrap_or_default()
        .iter()
        .any(|pending| {
            pending.feature == weekly_review::FEATURE_ID
                && pending.period == week.label
                && pending.subject_id.is_none()
        });
    let probe = lognotes_core::ai::schedule::due(&lognotes_core::ai::DueContext {
        feature_id: weekly_review::FEATURE_ID,
        cadence: lognotes_core::ai::Cadence::Weekly,
        schedule: &schedule,
        local_now,
        utc_now: now_utc,
        subject_id: None,
        rows: &rows,
        current_source_hash: None,
        live_pending_for_slot: live_pending,
    });
    if !probe.due {
        return false;
    }
    let (host, model) = ai::feature_destination(store, weekly_review::FEATURE_ID);
    let settings = weekly_review::WeeklyReviewSettings::from_store(store).unwrap_or_default();
    let today = local_now.date();
    let assembly = match weekly_review::WeeklyScope::assemble(store, &week, today, &settings) {
        Ok(assembly) => assembly,
        Err(_) => return false,
    };
    let scope = match assembly {
        weekly_review::WeeklyAssembly::OverBudget(stop) => {
            let _ = log_weekly_row(
                store,
                &week.label,
                lognotes_core::RunOutcome::Refused,
                false,
                &stop.sentence,
                Some(&stop.source_hash),
                0,
                0,
                Default::default(),
            );
            queue_store_state(queue, ai::store_state(store));
            return true;
        }
        weekly_review::WeeklyAssembly::Ready(scope) => scope,
    };
    let decision = lognotes_core::ai::schedule::due(&lognotes_core::ai::DueContext {
        feature_id: weekly_review::FEATURE_ID,
        cadence: lognotes_core::ai::Cadence::Weekly,
        schedule: &schedule,
        local_now,
        utc_now: chrono::Local::now().with_timezone(&chrono::Utc),
        subject_id: None,
        rows: &rows,
        current_source_hash: Some(&scope.source_hash),
        live_pending_for_slot: live_pending,
    });
    if !decision.due {
        return false;
    }
    let roots = weekly_review::week_roots(store, &week.label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    if scope.is_empty() {
        let sentence = weekly_review::empty_local_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    let token = worker.token();
    let run = WeeklyRun {
        token,
        generation: 0,
        kind: "",
        week,
        week_choice: String::new(),
        scheduled: true,
        sent: true,
        scope: Some(scope),
        settings,
        proposal: None,
        run_id: None,
        pending_id: None,
        old_root: roots.first().copied(),
        warning: None,
        sentence: String::new(),
        partial_notice: String::new(),
        partial_always: false,
        draft: None,
        draft_error: None,
        draft_revision: 0,
        draft_selection: None,
        draft_call: None,
        host,
        model,
    };
    worker.runs.insert(token, run);
    let spawned = worker
        .runs
        .get(&token)
        .is_some_and(|run| spawn_weekly_provider(store, run, queue, tx, false));
    if !spawned {
        worker.runs.remove(&token);
    }
    spawned
}

pub(super) enum WeeklyAcceptResult {
    Written { data: String, closed: String },
    Done,
}

pub(super) fn weekly_accept_core(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    accepted: &str,
    include_draft: bool,
    queue: &CxxQtThread<Journal>,
) -> WeeklyAcceptResult {
    let Some(active) = worker.active else {
        return WeeklyAcceptResult::Done;
    };
    let Some(run) = worker.runs.get(&active) else {
        return WeeklyAcceptResult::Done;
    };
    if run.generation != generation {
        return WeeklyAcceptResult::Done;
    }
    let Some(proposal) = run.proposal.clone() else {
        return WeeklyAcceptResult::Done;
    };
    let accepted_set: BTreeSet<usize> = parse_accepted_indices(accepted).into_iter().collect();
    if accepted_set.is_empty() {
        return WeeklyAcceptResult::Done;
    }
    let week_label = run.week.label.clone();
    let host = run.host.clone();
    let model = run.model.clone();
    let pending_id = run.pending_id;
    let run_id = run.run_id;
    let source_hash = run.scope.as_ref().map(|scope| scope.source_hash.clone());
    let draft_text = if include_draft {
        run.draft
            .as_ref()
            .filter(|draft| !draft.stale)
            .map(|draft| draft.text.clone())
    } else {
        None
    };
    let roots = weekly_review::week_roots(store, &week_label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week_label);
        let _ = log_weekly_row(
            store,
            &week_label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            source_hash.as_deref(),
            0,
            0,
            Default::default(),
        );
        let sheet = weekly_hint_sheet(generation, &week_label, "", &sentence, &host, &model, false);
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return WeeklyAcceptResult::Done;
    }
    let old_root = roots.first().copied();
    let written = match weekly_review::write_review(
        store,
        &week_label,
        old_root,
        &proposal,
        &accepted_set,
        draft_text.as_deref(),
    ) {
        Ok(written) => written,
        Err(_) => return WeeklyAcceptResult::Done,
    };
    let complete = proposal.complete_with(accepted_set.len());
    let accepted_at = ai::now_utc_string();
    if let Some(pending_id) = pending_id {
        let _ =
            store.accept_ai_pending_run(pending_id, &accepted_at, &written.output_hash, complete);
    } else if let Some(run_id) = run_id {
        let _ = store.accept_ai_run(run_id, &accepted_at, &written.output_hash, complete);
    }
    // A manual acceptance replaces any waiting scheduled sheet for the same week rather than
    // leaving a second pending copy behind.
    if let Ok(pending_rows) = store.ai_pending_runs() {
        for pending in pending_rows {
            if pending.feature == weekly_review::FEATURE_ID
                && pending.period == week_label
                && Some(pending.id) != pending_id
            {
                let _ = store.discard_ai_pending_run(pending.id);
            }
        }
    }
    worker.runs.remove(&active);
    worker.active = None;
    let data = ai::store_state(store);
    let closed = ai::sheet_closed();
    WeeklyAcceptResult::Written { data, closed }
}

pub(super) fn weekly_select_week(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    choice: &str,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || run.sent || run.proposal.is_some() {
        return;
    }
    let setting = match choice {
        "current" => weekly_review::WeekSetting::Current,
        "last_complete" => weekly_review::WeekSetting::LastComplete,
        _ => return,
    };
    let today = chrono::Local::now().date_naive();
    let week = weekly_review::week_for_setting(today, setting);
    let host = run.host.clone();
    let model = run.model.clone();
    let roots = weekly_review::week_roots(store, &week.label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            None,
            0,
            0,
            Default::default(),
        );
        run.week = week.clone();
        run.week_choice = choice.to_string();
        run.scope = None;
        run.old_root = roots.first().copied();
        let sheet = weekly_hint_sheet(
            generation,
            &week.label,
            choice,
            &sentence,
            &host,
            &model,
            true,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let settings = run.settings.clone();
    let assembly = match weekly_review::WeeklyScope::assemble(store, &week, today, &settings) {
        Ok(assembly) => assembly,
        Err(error) => {
            let message = error.to_string();
            let _ = log_weekly_row(
                store,
                &week.label,
                lognotes_core::RunOutcome::Refused,
                false,
                &message,
                None,
                0,
                0,
                Default::default(),
            );
            run.week = week.clone();
            run.week_choice = choice.to_string();
            run.scope = None;
            run.old_root = roots.first().copied();
            let sheet = weekly_hint_sheet(
                generation,
                &week.label,
                choice,
                &message,
                &host,
                &model,
                true,
            );
            queue_sheet(queue, sheet);
            queue_store_state(queue, ai::store_state(store));
            return;
        }
    };
    let scope = match assembly {
        weekly_review::WeeklyAssembly::OverBudget(stop) => {
            let _ = log_weekly_row(
                store,
                &week.label,
                lognotes_core::RunOutcome::Refused,
                false,
                &stop.sentence,
                Some(&stop.source_hash),
                0,
                0,
                Default::default(),
            );
            run.week = week.clone();
            run.week_choice = choice.to_string();
            run.scope = None;
            run.old_root = roots.first().copied();
            let sheet = weekly_hint_sheet(
                generation,
                &week.label,
                choice,
                &stop.sentence,
                &host,
                &model,
                true,
            );
            queue_sheet(queue, sheet);
            queue_store_state(queue, ai::store_state(store));
            return;
        }
        weekly_review::WeeklyAssembly::Ready(scope) => scope,
    };
    if scope.is_empty() {
        let sentence = weekly_review::empty_local_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        run.week = week;
        run.week_choice = choice.to_string();
        run.scope = Some(scope);
        run.old_root = roots.first().copied();
        run.sentence = sentence;
        run.partial_notice = String::new();
        run.partial_always = false;
        run.proposal = None;
        run.warning = None;
        let sheet = run.sheet("result", "", "", "", false, "", false);
        queue_sheet(queue, sheet);
        worker.runs.remove(&active);
        worker.active = None;
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let confirm_line = scope.confirm_line(&host, &model);
    run.week = week;
    run.week_choice = choice.to_string();
    run.scope = Some(scope);
    run.old_root = roots.first().copied();
    let sheet = run.sheet("confirm", &confirm_line, "", "", false, "Send", false);
    queue_sheet(queue, sheet);
}

pub(super) fn weekly_send(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let state = worker.runs.get(&active).and_then(|run| {
        (run.generation == generation && !run.sent && run.proposal.is_none()).then(|| {
            (
                run.week.label.clone(),
                run.host.clone(),
                run.model.clone(),
                run.scope.clone(),
            )
        })
    });
    let Some((week_label, host, model, scope_opt)) = state else {
        return;
    };
    let roots = weekly_review::week_roots(store, &week_label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week_label);
        let source_hash = scope_opt.as_ref().map(|scope| scope.source_hash.clone());
        let _ = log_weekly_row(
            store,
            &week_label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            source_hash.as_deref(),
            0,
            0,
            Default::default(),
        );
        let sheet = weekly_hint_sheet(generation, &week_label, "", &sentence, &host, &model, false);
        queue_sheet(queue, sheet);
        worker.runs.remove(&active);
        worker.active = None;
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if let Some(run) = worker.runs.get_mut(&active) {
        run.old_root = roots.first().copied();
    }
    let Some(scope) = scope_opt else {
        return;
    };
    if scope.is_empty() {
        let sentence = weekly_review::empty_local_sentence(&week_label);
        let _ = log_weekly_row(
            store,
            &week_label,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        let sheet = if let Some(run) = worker.runs.get_mut(&active) {
            run.sentence = sentence;
            run.partial_notice = String::new();
            run.partial_always = false;
            run.sheet("result", "", "", "", false, "", false)
        } else {
            ai::sheet_closed()
        };
        queue_sheet(queue, sheet);
        worker.runs.remove(&active);
        worker.active = None;
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if let Some(run) = worker.runs.get_mut(&active) {
        run.sent = true;
    }
    let spawned = worker
        .runs
        .get(&active)
        .is_some_and(|run| spawn_weekly_provider(store, run, queue, tx, true));
    if !spawned {
        worker.runs.remove(&active);
        worker.active = None;
    }
}

pub(super) fn weekly_draft_start(
    store: &Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    accepted: &str,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let call_id = worker.token();
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || run.proposal.is_none() || run.draft_call.is_some() {
        return;
    }
    let selection: BTreeSet<usize> = parse_accepted_indices(accepted);
    if selection.is_empty() {
        return;
    }
    run.draft_selection = Some(selection.clone());
    let confirm_on = lognotes_core::ai::settings::read_bool(
        store,
        lognotes_core::ai::settings::CONFIRM_KEY,
        true,
    )
    .unwrap_or(true);
    if confirm_on {
        let line = weekly_review::draft_confirm_line(
            &run.week.label,
            selection.len(),
            &run.host,
            &run.model,
        );
        let sheet = run.sheet("draft_confirm", &line, "", "", false, "Send draft", true);
        queue_sheet(queue, sheet);
        return;
    }
    run.draft_call = Some(call_id);
    if !spawn_weekly_draft(store, run, call_id, queue, tx) {
        run.draft_call = None;
    }
}

pub(super) fn weekly_draft_send(
    store: &Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let call_id = worker.token();
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation
        || run.proposal.is_none()
        || run.draft_selection.is_none()
        || run.draft_call.is_some()
    {
        return;
    }
    run.draft_call = Some(call_id);
    if !spawn_weekly_draft(store, run, call_id, queue, tx) {
        run.draft_call = None;
    }
}

pub(super) fn weekly_draft_cancel(
    worker: &mut WeeklyWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || run.draft_call.is_some() {
        return;
    }
    run.draft_selection = None;
    let sheet = run.sheet("result", "", "", "", false, "", false);
    queue_sheet(queue, sheet);
}

pub(super) fn weekly_draft_selection_changed(
    worker: &mut WeeklyWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation {
        return;
    }
    if let Some(draft) = run.draft.as_mut()
        && !draft.stale
    {
        draft.stale = true;
        run.draft_revision = run.draft_revision.wrapping_add(1);
        let sheet = run.sheet("result", "", "", "", false, "", false);
        queue_sheet(queue, sheet);
    }
}

pub(super) fn weekly_cancel(worker: &mut WeeklyWorker, generation: u64) {
    if let Some(active) = worker.active
        && worker
            .runs
            .get(&active)
            .is_some_and(|run| run.generation == generation)
    {
        worker.runs.remove(&active);
        worker.active = None;
    }
}

// ----- Project digest (#104) ---------------------------------------------------------------
