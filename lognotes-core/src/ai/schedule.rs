//! Pure scheduling rules: due calculation, schedule periods, backoff, caps and freshness.

use chrono::{
    DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc, Weekday,
};

use super::persistence::{RunLogRow, RunOutcome};
use super::registry::Cadence;

pub const MAX_BILLED_ATTEMPTS: usize = 5;
pub const BACKOFF_BASE_MINUTES: i64 = 15;
pub const BACKOFF_CAP_MINUTES: i64 = 6 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleMode {
    Off,
    Manual,
    Daily,
    Weekly,
}

impl ScheduleMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ScheduleMode::Off => "off",
            ScheduleMode::Manual => "manual",
            ScheduleMode::Daily => "daily",
            ScheduleMode::Weekly => "weekly",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayOfWeek {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl DayOfWeek {
    pub fn as_str(self) -> &'static str {
        match self {
            DayOfWeek::Monday => "mon",
            DayOfWeek::Tuesday => "tue",
            DayOfWeek::Wednesday => "wed",
            DayOfWeek::Thursday => "thu",
            DayOfWeek::Friday => "fri",
            DayOfWeek::Saturday => "sat",
            DayOfWeek::Sunday => "sun",
        }
    }

    pub fn from_chrono(day: Weekday) -> DayOfWeek {
        match day {
            Weekday::Mon => DayOfWeek::Monday,
            Weekday::Tue => DayOfWeek::Tuesday,
            Weekday::Wed => DayOfWeek::Wednesday,
            Weekday::Thu => DayOfWeek::Thursday,
            Weekday::Fri => DayOfWeek::Friday,
            Weekday::Sat => DayOfWeek::Saturday,
            Weekday::Sun => DayOfWeek::Sunday,
        }
    }

    /// How many days back from `date` to reach this weekday, 0 when `date` is that weekday.
    fn days_since(self, date: NaiveDate) -> i64 {
        let current = date.weekday().num_days_from_monday() as i64;
        let wanted = match self {
            DayOfWeek::Monday => 0,
            DayOfWeek::Tuesday => 1,
            DayOfWeek::Wednesday => 2,
            DayOfWeek::Thursday => 3,
            DayOfWeek::Friday => 4,
            DayOfWeek::Saturday => 5,
            DayOfWeek::Sunday => 6,
        };
        (current - wanted).rem_euclid(7)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleConfig {
    pub mode: ScheduleMode,
    pub day: DayOfWeek,
    pub time: String,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        ScheduleConfig {
            mode: ScheduleMode::Off,
            day: DayOfWeek::Monday,
            time: super::settings::DEFAULT_TIME.to_string(),
        }
    }
}

impl ScheduleConfig {
    fn time_of_day(&self) -> NaiveTime {
        let mut parts = self.time.split(':');
        let hours = parts
            .next()
            .and_then(|part| part.parse::<u32>().ok())
            .unwrap_or(8);
        let minutes = parts
            .next()
            .and_then(|part| part.parse::<u32>().ok())
            .unwrap_or(0);
        NaiveTime::from_hms_opt(hours.min(23), minutes.min(59), 0)
            .unwrap_or_else(|| NaiveTime::from_hms_opt(8, 0, 0).expect("a valid default time"))
    }

    /// The latest scheduled date whose time has arrived at `now`, never a future occurrence.
    pub fn latest_slot_date(&self, now: NaiveDateTime) -> Option<NaiveDate> {
        let time = self.time_of_day();
        match self.mode {
            ScheduleMode::Off | ScheduleMode::Manual => None,
            ScheduleMode::Daily => {
                let today = now.date();
                if now.time() >= time {
                    Some(today)
                } else {
                    today.pred_opt()
                }
            }
            ScheduleMode::Weekly => {
                let today = now.date();
                let back = self.day.days_since(today);
                let mut candidate = today
                    .checked_sub_signed(Duration::days(back))
                    .unwrap_or(today);
                if candidate == today && now.time() < time {
                    candidate = candidate
                        .checked_sub_signed(Duration::days(7))
                        .unwrap_or(candidate);
                }
                Some(candidate)
            }
        }
    }
}

/// The schedule slot string for a cadence and date: `YYYY-MM-DD` daily, `YYYY-Www` weekly.
pub fn schedule_period(cadence: Cadence, date: NaiveDate) -> String {
    match cadence {
        Cadence::Daily => date.format("%Y-%m-%d").to_string(),
        Cadence::Weekly => iso_week(date),
    }
}

pub fn iso_week(date: NaiveDate) -> String {
    let week = date.iso_week();
    format!("{}-W{:02}", week.year(), week.week())
}

pub fn schedule_period_for_feature(cadence: Option<Cadence>, date: NaiveDate) -> Option<String> {
    cadence.map(|cadence| schedule_period(cadence, date))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunHistory {
    pub last_attempt: Option<String>,
    pub last_success: Option<String>,
}

fn parse_utc(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|parsed| parsed.with_timezone(&Utc))
}

fn is_former_success(outcome: RunOutcome) -> bool {
    matches!(
        outcome,
        RunOutcome::Success | RunOutcome::Empty | RunOutcome::Expired | RunOutcome::Purged
    )
}

/// `last_attempt` is every run row; `last_success` includes expired/purged rows because they were
/// successes whose pending result was never reviewed.
pub fn run_history(rows: &[RunLogRow], feature: &str, subject_id: Option<i64>) -> RunHistory {
    let mut last_attempt: Option<(DateTime<Utc>, String)> = None;
    let mut last_success: Option<(DateTime<Utc>, String)> = None;
    for row in rows
        .iter()
        .filter(|row| row.feature == feature && row.subject_id == subject_id)
    {
        let Some(when) = parse_utc(&row.started_at) else {
            continue;
        };
        if last_attempt
            .as_ref()
            .is_none_or(|(latest, _)| when > *latest)
        {
            last_attempt = Some((when, row.started_at.clone()));
        }
        if is_former_success(row.outcome)
            && last_success
                .as_ref()
                .is_none_or(|(latest, _)| when > *latest)
        {
            last_success = Some((when, row.started_at.clone()));
        }
    }
    RunHistory {
        last_attempt: last_attempt.map(|(_, text)| text),
        last_success: last_success.map(|(_, text)| text),
    }
}

pub fn backoff_delay(consecutive: u32) -> Duration {
    let exponent = consecutive.saturating_sub(1).min(10);
    let minutes = (BACKOFF_BASE_MINUTES * (1i64 << exponent)).min(BACKOFF_CAP_MINUTES);
    Duration::minutes(minutes)
}

/// How many trailing failure/refused rows exist for this feature and subject, ending at the latest
/// row. A success or empty resets the count to zero.
pub fn trailing_backoff_count(rows: &[RunLogRow], feature: &str, subject_id: Option<i64>) -> u32 {
    let mut matching: Vec<&RunLogRow> = rows
        .iter()
        .filter(|row| row.feature == feature && row.subject_id == subject_id)
        .collect();
    matching.sort_by(|left, right| {
        parse_utc(&left.started_at)
            .cmp(&parse_utc(&right.started_at))
            .then_with(|| left.id.cmp(&right.id))
    });
    let mut count = 0;
    for row in matching.iter().rev() {
        if matches!(row.outcome, RunOutcome::Failure | RunOutcome::Refused) {
            count += 1;
        } else {
            break;
        }
    }
    count
}

/// Whether the slot has a success row, or an empty row whose recorded chunk hash still matches.
pub fn slot_consumed(
    rows: &[RunLogRow],
    feature: &str,
    schedule_period: &str,
    subject_id: Option<i64>,
    current_source_hash: Option<&str>,
) -> bool {
    rows.iter().any(|row| {
        row.feature == feature
            && row.subject_id == subject_id
            && row.schedule_period.as_deref() == Some(schedule_period)
            && match row.outcome {
                RunOutcome::Success => true,
                RunOutcome::Empty => row
                    .source_hash
                    .as_deref()
                    .zip(current_source_hash)
                    .is_some_and(|(recorded, current)| recorded == current),
                RunOutcome::Failure
                | RunOutcome::Refused
                | RunOutcome::Expired
                | RunOutcome::Purged => false,
            }
    })
}

/// A semantic period is satisfied by a success, or by an empty row for the same chunk hash.
pub fn period_satisfied(
    rows: &[RunLogRow],
    feature: &str,
    period: &str,
    subject_id: Option<i64>,
    current_source_hash: Option<&str>,
) -> bool {
    rows.iter().any(|row| {
        row.feature == feature
            && row.subject_id == subject_id
            && row.period == period
            && match row.outcome {
                RunOutcome::Success => true,
                RunOutcome::Empty => row
                    .source_hash
                    .as_deref()
                    .zip(current_source_hash)
                    .is_some_and(|(recorded, current)| recorded == current),
                RunOutcome::Failure
                | RunOutcome::Refused
                | RunOutcome::Expired
                | RunOutcome::Purged => false,
            }
    })
}

pub fn billed_attempts(
    rows: &[RunLogRow],
    feature: &str,
    schedule_period: &str,
    subject_id: Option<i64>,
) -> usize {
    rows.iter()
        .filter(|row| {
            row.feature == feature
                && row.subject_id == subject_id
                && row.schedule_period.as_deref() == Some(schedule_period)
                && row.billed
        })
        .count()
}

/// The latest accepted row for `(feature, period, subject_id)`, by greatest `accepted_at`.
pub fn latest_accepted<'a>(
    rows: &'a [RunLogRow],
    feature: &str,
    period: &str,
    subject_id: Option<i64>,
) -> Option<&'a RunLogRow> {
    rows.iter()
        .filter(|row| {
            row.feature == feature
                && row.period == period
                && row.subject_id == subject_id
                && row.accepted_at.is_some()
        })
        .max_by_key(|row| {
            row.accepted_at
                .as_deref()
                .and_then(parse_utc)
                .unwrap_or(DateTime::<Utc>::MIN_UTC)
        })
}

/// An accepted output may stand in for its source only when the acceptance was complete and the
/// current source still hashes to the accepted row's recorded source hash.
pub fn accepted_output_stands_in(
    rows: &[RunLogRow],
    feature: &str,
    period: &str,
    subject_id: Option<i64>,
    current_source_hash: &str,
) -> bool {
    latest_accepted(rows, feature, period, subject_id).is_some_and(|row| {
        row.complete == Some(true) && row.source_hash.as_deref() == Some(current_source_hash)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotDueReason {
    Off,
    SlotConsumed,
    Pending,
    Backoff,
    Cap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueDecision {
    pub due: bool,
    pub slot: Option<String>,
    pub billed_attempts: usize,
    pub reason: OtherReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OtherReason {
    None,
    NotDue(NotDueReason),
}

impl DueDecision {
    pub fn is_due(&self) -> bool {
        self.due
    }
}

pub struct DueContext<'a> {
    pub feature_id: &'a str,
    pub cadence: Cadence,
    pub schedule: &'a ScheduleConfig,
    pub local_now: NaiveDateTime,
    pub utc_now: DateTime<Utc>,
    pub subject_id: Option<i64>,
    pub rows: &'a [RunLogRow],
    pub current_source_hash: Option<&'a str>,
    pub live_pending_for_slot: bool,
}

/// Pure due calculation over an injected local/UTC now and the run-log rows.
pub fn due(ctx: &DueContext<'_>) -> DueDecision {
    let Some(slot_date) = ctx.schedule.latest_slot_date(ctx.local_now) else {
        return DueDecision {
            due: false,
            slot: None,
            billed_attempts: 0,
            reason: OtherReason::NotDue(NotDueReason::Off),
        };
    };
    let slot = schedule_period(ctx.cadence, slot_date);
    let attempts = billed_attempts(ctx.rows, ctx.feature_id, &slot, ctx.subject_id);
    if slot_consumed(
        ctx.rows,
        ctx.feature_id,
        &slot,
        ctx.subject_id,
        ctx.current_source_hash,
    ) {
        return DueDecision {
            due: false,
            slot: Some(slot),
            billed_attempts: attempts,
            reason: OtherReason::NotDue(NotDueReason::SlotConsumed),
        };
    }
    if ctx.live_pending_for_slot {
        return DueDecision {
            due: false,
            slot: Some(slot),
            billed_attempts: attempts,
            reason: OtherReason::NotDue(NotDueReason::Pending),
        };
    }
    if attempts >= MAX_BILLED_ATTEMPTS {
        return DueDecision {
            due: false,
            slot: Some(slot),
            billed_attempts: attempts,
            reason: OtherReason::NotDue(NotDueReason::Cap),
        };
    }
    let consecutive = trailing_backoff_count(ctx.rows, ctx.feature_id, ctx.subject_id);
    if consecutive > 0 {
        let history = run_history(ctx.rows, ctx.feature_id, ctx.subject_id);
        if let Some(last) = history.last_attempt.as_deref().and_then(parse_utc) {
            let ready_at = last + backoff_delay(consecutive);
            if ctx.utc_now < ready_at {
                return DueDecision {
                    due: false,
                    slot: Some(slot),
                    billed_attempts: attempts,
                    reason: OtherReason::NotDue(NotDueReason::Backoff),
                };
            }
        }
    }
    DueDecision {
        due: true,
        slot: Some(slot),
        billed_attempts: attempts,
        reason: OtherReason::None,
    }
}

/// A later re-run never mutates an accepted row; this helper finds whether a proposed period already
/// has an accepted output for the same tuple.
pub fn has_accepted(
    rows: &[RunLogRow],
    feature: &str,
    period: &str,
    subject_id: Option<i64>,
) -> bool {
    latest_accepted(rows, feature, period, subject_id).is_some()
}

pub fn hour_minute(hours: u32, minutes: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(hours, minutes, 0).expect("a valid hour and minute")
}

pub fn with_hour(time: NaiveTime) -> u32 {
    time.hour()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        id: i64,
        started_at: &str,
        outcome: RunOutcome,
        billed: bool,
        schedule_period: Option<&str>,
    ) -> RunLogRow {
        RunLogRow {
            id,
            feature: "day_close".to_string(),
            period: "2026-12-29".to_string(),
            schedule_period: schedule_period.map(str::to_string),
            subject_id: None,
            started_at: started_at.to_string(),
            outcome,
            billed,
            complete: None,
            sentence: String::new(),
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash: Some("chunk".to_string()),
            output_hash: None,
            accepted_at: None,
        }
    }

    fn datetime(date: NaiveDate, hour: u32, minute: u32) -> NaiveDateTime {
        date.and_time(hour_minute(hour, minute))
    }

    fn date(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("a date")
    }

    fn context<'a>(
        schedule: &'a ScheduleConfig,
        now: NaiveDateTime,
        rows: &'a [RunLogRow],
        source: Option<&'a str>,
    ) -> DueContext<'a> {
        DueContext {
            feature_id: "day_close",
            cadence: Cadence::Daily,
            schedule,
            local_now: now,
            utc_now: now.and_utc(),
            subject_id: None,
            rows,
            current_source_hash: source,
            live_pending_for_slot: false,
        }
    }

    #[test]
    fn due_slot_is_latest_missed_or_current_period() {
        let daily = ScheduleConfig {
            mode: ScheduleMode::Daily,
            day: DayOfWeek::Monday,
            time: "08:00".to_string(),
        };
        assert_eq!(
            daily.latest_slot_date(datetime(date("2026-12-29"), 9, 0)),
            Some(date("2026-12-29"))
        );
        assert_eq!(
            daily.latest_slot_date(datetime(date("2026-12-29"), 7, 0)),
            Some(date("2026-12-28"))
        );
        let weekly = ScheduleConfig {
            mode: ScheduleMode::Weekly,
            day: DayOfWeek::Monday,
            time: "08:00".to_string(),
        };
        // 2026-12-29 is a Tuesday.
        assert_eq!(
            weekly.latest_slot_date(datetime(date("2026-12-29"), 9, 0)),
            Some(date("2026-12-28"))
        );
        assert_eq!(iso_week(date("2026-12-29")), "2026-W53");
    }

    #[test]
    fn schedule_period_is_slot_not_semantic_period() {
        assert_eq!(
            schedule_period(Cadence::Daily, date("2026-12-29")),
            "2026-12-29"
        );
        assert_eq!(
            schedule_period(Cadence::Weekly, date("2026-12-29")),
            "2026-W53"
        );
        assert_eq!(schedule_period_for_feature(None, date("2026-12-29")), None);
    }

    #[test]
    fn success_and_empty_satisfy_the_slot_but_refused_and_failure_do_not() {
        let schedule = ScheduleConfig {
            mode: ScheduleMode::Daily,
            day: DayOfWeek::Monday,
            time: "08:00".to_string(),
        };
        let now = datetime(date("2026-12-29"), 9, 0);
        let rows = vec![row(
            1,
            "2026-12-29T08:55:00Z",
            RunOutcome::Refused,
            false,
            Some("2026-12-29"),
        )];
        let decision = due(&context(&schedule, now, &rows, Some("chunk")));
        assert!(!decision.due);
        assert_eq!(
            decision.reason,
            OtherReason::NotDue(NotDueReason::Backoff),
            "a refused row moves backoff"
        );

        let refused_once = vec![
            row(
                1,
                "2026-12-29T08:50:00Z",
                RunOutcome::Refused,
                false,
                Some("2026-12-29"),
            ),
            row(
                2,
                "2026-12-29T08:55:00Z",
                RunOutcome::Failure,
                true,
                Some("2026-12-29"),
            ),
        ];
        let decision = due(&context(
            &schedule,
            datetime(date("2026-12-29"), 9, 0),
            &refused_once,
            Some("chunk"),
        ));
        assert_eq!(
            decision.reason,
            OtherReason::NotDue(NotDueReason::Backoff),
            "two refusals double the backoff to 30 minutes"
        );

        let rows = vec![row(
            1,
            "2026-12-29T08:05:00Z",
            RunOutcome::Empty,
            false,
            Some("2026-12-29"),
        )];
        assert!(!due(&context(&schedule, now, &rows, Some("chunk"))).due);
        assert!(
            due(&context(&schedule, now, &rows, Some("changed"))).due,
            "a changed chunk reopens the empty slot"
        );
        let mut no_hash = rows.clone();
        no_hash[0].source_hash = None;
        assert!(
            due(&context(&schedule, now, &no_hash, None)).due,
            "an empty row with no recorded hash never matches an absent hash"
        );
        assert!(!slot_consumed(
            &no_hash,
            "day_close",
            "2026-12-29",
            None,
            None
        ));

        let rows = vec![row(
            1,
            "2026-12-29T08:05:00Z",
            RunOutcome::Success,
            true,
            Some("2026-12-29"),
        )];
        assert!(!due(&context(&schedule, now, &rows, Some("changed"))).due);
    }

    #[test]
    fn backoff_doubles_to_six_hours_and_a_success_resets_it() {
        assert_eq!(backoff_delay(1), Duration::minutes(15));
        assert_eq!(backoff_delay(2), Duration::minutes(30));
        assert_eq!(backoff_delay(5), Duration::minutes(240));
        assert_eq!(backoff_delay(6), Duration::minutes(360));
        assert_eq!(backoff_delay(20), Duration::minutes(360));

        let schedule = ScheduleConfig {
            mode: ScheduleMode::Daily,
            day: DayOfWeek::Monday,
            time: "08:00".to_string(),
        };
        let single = vec![row(
            1,
            "2026-12-29T08:05:00Z",
            RunOutcome::Failure,
            true,
            Some("2026-12-29"),
        )];
        assert!(
            !due(&context(
                &schedule,
                datetime(date("2026-12-29"), 8, 15),
                &single,
                Some("chunk"),
            ))
            .due,
            "one failure backs off for 15 minutes"
        );
        assert!(
            due(&context(
                &schedule,
                datetime(date("2026-12-29"), 8, 21),
                &single,
                Some("chunk"),
            ))
            .due,
            "after 15 minutes a single failure retries"
        );
        let doubled = vec![
            row(
                1,
                "2026-12-29T08:05:00Z",
                RunOutcome::Failure,
                true,
                Some("2026-12-29"),
            ),
            row(
                2,
                "2026-12-29T08:20:00Z",
                RunOutcome::Failure,
                true,
                Some("2026-12-29"),
            ),
        ];
        assert!(
            !due(&context(
                &schedule,
                datetime(date("2026-12-29"), 8, 45),
                &doubled,
                Some("chunk"),
            ))
            .due,
            "two failures back off for 30 minutes, not 15"
        );
        assert!(
            due(&context(
                &schedule,
                datetime(date("2026-12-29"), 8, 50),
                &doubled,
                Some("chunk"),
            ))
            .due,
            "after 30 minutes the doubled backoff has elapsed"
        );
        let reset = vec![
            row(
                1,
                "2026-12-29T08:05:00Z",
                RunOutcome::Failure,
                true,
                Some("2026-12-29"),
            ),
            row(
                2,
                "2026-12-29T08:21:00Z",
                RunOutcome::Success,
                true,
                Some("2026-12-29"),
            ),
        ];
        assert!(
            !due(&context(
                &schedule,
                datetime(date("2026-12-29"), 9, 0),
                &reset,
                Some("chunk"),
            ))
            .due,
            "a success satisfies the slot and resets backoff"
        );
    }

    #[test]
    fn cap_counts_only_billed_rows_per_slot() {
        let schedule = ScheduleConfig {
            mode: ScheduleMode::Daily,
            day: DayOfWeek::Monday,
            time: "08:00".to_string(),
        };
        let mut rows = Vec::new();
        for index in 0..5 {
            rows.push(row(
                index + 1,
                &format!("2026-12-29T08:0{index}:00Z"),
                if index == 4 {
                    RunOutcome::Failure
                } else {
                    RunOutcome::Refused
                },
                index == 0,
                Some("2026-12-29"),
            ));
        }
        // Only one billed row: the cap does not block.
        let decision = due(&context(
            &schedule,
            datetime(date("2026-12-29"), 23, 0),
            &rows,
            Some("chunk"),
        ));
        assert!(
            decision.due,
            "refused/local rows do not count toward the cap"
        );
        assert_eq!(decision.billed_attempts, 1);

        let mut billed = Vec::new();
        for index in 0..5 {
            billed.push(row(
                index + 1,
                &format!("2026-12-29T08:0{index}:00Z"),
                RunOutcome::Failure,
                true,
                Some("2026-12-29"),
            ));
        }
        let decision = due(&context(
            &schedule,
            datetime(date("2026-12-29"), 23, 0),
            &billed,
            Some("chunk"),
        ));
        assert!(!decision.due);
        assert_eq!(decision.reason, OtherReason::NotDue(NotDueReason::Cap));
    }

    #[test]
    fn expired_and_purged_rows_are_former_successes_but_reopen_the_slot() {
        let schedule = ScheduleConfig {
            mode: ScheduleMode::Daily,
            day: DayOfWeek::Monday,
            time: "08:00".to_string(),
        };
        let rows = vec![row(
            1,
            "2026-12-29T08:05:00Z",
            RunOutcome::Expired,
            true,
            Some("2026-12-29"),
        )];
        assert!(
            due(&context(
                &schedule,
                datetime(date("2026-12-29"), 9, 0),
                &rows,
                Some("chunk"),
            ))
            .due
        );
        let history = run_history(&rows, "day_close", None);
        assert_eq!(
            history.last_success.as_deref(),
            Some("2026-12-29T08:05:00Z")
        );
        assert_eq!(
            history.last_attempt.as_deref(),
            Some("2026-12-29T08:05:00Z")
        );
        assert_eq!(
            run_history(&rows, "day_close", Some(7)).last_attempt,
            None,
            "subject buckets are separate"
        );
    }

    #[test]
    fn freshness_uses_latest_accepted_and_completeness_for_substitution() {
        let mut rows = vec![row(
            1,
            "2026-12-29T08:05:00Z",
            RunOutcome::Success,
            true,
            Some("2026-12-29"),
        )];
        rows[0].accepted_at = Some("2026-12-29T09:00:00Z".to_string());
        rows[0].source_hash = Some("source".to_string());
        rows[0].output_hash = Some("out1".to_string());
        rows[0].complete = Some(false);
        assert!(!accepted_output_stands_in(
            &rows,
            "day_close",
            "2026-12-29",
            None,
            "source"
        ));
        rows[0].complete = Some(true);
        assert!(accepted_output_stands_in(
            &rows,
            "day_close",
            "2026-12-29",
            None,
            "source"
        ));
        assert_eq!(
            latest_accepted(&rows, "day_close", "2026-12-29", None)
                .and_then(|row| row.accepted_at.as_deref()),
            Some("2026-12-29T09:00:00Z")
        );
    }
}
