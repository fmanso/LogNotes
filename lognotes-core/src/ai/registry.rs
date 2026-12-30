//! The AI feature registry: one static descriptor per canonical feature id.
//!
//! Settings renders every feature row and its controls from this data, and `ai::settings` validates
//! stored values against the same schema. Child issues fill in prompts and feature-specific settings;
//! the ids, badge sources and schedule shape are fixed here.

use serde_json::{Value, json};

/// The single source a feature's badge count may come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeSource {
    PendingRun,
    Proposals,
    None,
}

impl BadgeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            BadgeSource::PendingRun => "pending_run",
            BadgeSource::Proposals => "proposals",
            BadgeSource::None => "none",
        }
    }
}

/// The cadence a schedulable feature uses for its schedule slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
    Daily,
    Weekly,
}

impl Cadence {
    pub fn as_str(self) -> &'static str {
        match self {
            Cadence::Daily => "daily",
            Cadence::Weekly => "weekly",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    Bool,
    Text,
    Number,
    Enum,
    Schedule,
    List,
}

impl SettingKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SettingKind::Bool => "bool",
            SettingKind::Text => "text",
            SettingKind::Number => "number",
            SettingKind::Enum => "enum",
            SettingKind::Schedule => "schedule",
            SettingKind::List => "list",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingSpec {
    /// The parameter suffix after `ai.feature.<id>.`; `schedule` stands for the three shared keys.
    pub key: String,
    pub kind: SettingKind,
    pub label: String,
    pub description: String,
    pub default: Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub options: Vec<EnumOption>,
    pub placeholder: String,
    pub unit: Option<String>,
}

impl SettingSpec {
    fn new(key: &str, kind: SettingKind, label: &str, default: Value) -> SettingSpec {
        SettingSpec {
            key: key.to_string(),
            kind,
            label: label.to_string(),
            description: String::new(),
            default,
            min: None,
            max: None,
            step: None,
            options: Vec::new(),
            placeholder: String::new(),
            unit: None,
        }
    }

    pub fn description(mut self, description: &str) -> Self {
        self.description = description.to_string();
        self
    }

    pub fn range(mut self, min: f64, max: f64, step: f64) -> Self {
        self.min = Some(min);
        self.max = Some(max);
        self.step = Some(step);
        self
    }

    pub fn unit(mut self, unit: &str) -> Self {
        self.unit = Some(unit.to_string());
        self
    }

    pub fn placeholder(mut self, placeholder: &str) -> Self {
        self.placeholder = placeholder.to_string();
        self
    }

    pub fn options(mut self, options: &[(&str, &str)]) -> Self {
        self.options = options
            .iter()
            .map(|(value, label)| EnumOption {
                value: (*value).to_string(),
                label: (*label).to_string(),
            })
            .collect();
        self
    }

    /// The `control` name the QML renderer dispatches on.
    pub fn control(&self) -> &'static str {
        match self.kind {
            SettingKind::Bool => "switch",
            SettingKind::Text => "field",
            SettingKind::Number => "stepper",
            SettingKind::Enum => "segmented",
            SettingKind::Schedule => "schedule",
            SettingKind::List => "list",
        }
    }

    pub fn to_json(&self, value: Value) -> Value {
        json!({
            "key": self.key,
            "type": self.kind.as_str(),
            "control": self.control(),
            "label": self.label,
            "description": self.description,
            "default": self.default,
            "value": value,
            "min": self.min,
            "max": self.max,
            "step": self.step,
            "unit": self.unit,
            "placeholder": self.placeholder,
            "options": self.options.iter().map(|option| json!({
                "value": option.value,
                "label": option.label,
            })).collect::<Vec<_>>(),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    pub id: &'static str,
    pub title: &'static str,
    pub blurb: &'static str,
    pub leaves_the_machine: &'static str,
    pub default_model_hint: &'static str,
    pub badge_source: BadgeSource,
    pub cadence: Option<Cadence>,
    pub prompt: &'static str,
    pub settings: Vec<SettingSpec>,
}

impl Feature {
    pub fn schedulable(&self) -> bool {
        self.cadence.is_some()
    }

    pub fn enabled_default(&self) -> bool {
        self.id == "dump"
    }
}

fn schedule_spec(cadence: Cadence) -> SettingSpec {
    let mut spec = SettingSpec::new(
        "schedule",
        SettingKind::Schedule,
        "Schedule",
        json!({"mode": "off", "day": "mon", "time": "08:00"}),
    )
    .description(match cadence {
        Cadence::Daily => "Runs daily at the chosen time and sends without asking.",
        Cadence::Weekly => "Runs weekly on the chosen day and sends without asking.",
    });
    spec.options = schedule_mode_options();
    spec
}

fn day_close_schedule_spec() -> SettingSpec {
    let mut spec = SettingSpec::new(
        "schedule",
        SettingKind::Schedule,
        "Schedule",
        json!({"mode": "manual", "day": "mon", "time": "18:30"}),
    )
    .description("Runs daily at the chosen time and sends without asking.");
    spec.options = vec![
        EnumOption {
            value: "manual".to_string(),
            label: "Manual".to_string(),
        },
        EnumOption {
            value: "daily".to_string(),
            label: "Daily".to_string(),
        },
    ];
    spec
}

fn weekly_review_schedule_spec() -> SettingSpec {
    let mut spec = SettingSpec::new(
        "schedule",
        SettingKind::Schedule,
        "Schedule",
        json!({"mode": "manual", "day": "fri", "time": "17:00"}),
    )
    .description("Runs weekly on the chosen day and sends without asking.");
    spec.options = vec![
        EnumOption {
            value: "manual".to_string(),
            label: "Manual".to_string(),
        },
        EnumOption {
            value: "weekly".to_string(),
            label: "Weekly".to_string(),
        },
    ];
    spec
}

fn project_digest_schedule_spec() -> SettingSpec {
    let mut spec = SettingSpec::new(
        "schedule",
        SettingKind::Schedule,
        "Schedule",
        json!({"mode": "manual", "day": "mon", "time": "08:00"}),
    )
    .description("Runs daily or weekly at the chosen time and sends without asking.");
    spec.options = vec![
        EnumOption {
            value: "manual".to_string(),
            label: "Manual".to_string(),
        },
        EnumOption {
            value: "daily".to_string(),
            label: "Daily".to_string(),
        },
        EnumOption {
            value: "weekly".to_string(),
            label: "Weekly".to_string(),
        },
    ];
    spec
}

pub fn schedule_mode_options() -> Vec<EnumOption> {
    vec![
        EnumOption {
            value: "off".to_string(),
            label: "Off".to_string(),
        },
        EnumOption {
            value: "daily".to_string(),
            label: "Daily".to_string(),
        },
        EnumOption {
            value: "weekly".to_string(),
            label: "Weekly".to_string(),
        },
    ]
}

pub fn weekday_options() -> Vec<EnumOption> {
    [
        ("mon", "Monday"),
        ("tue", "Tuesday"),
        ("wed", "Wednesday"),
        ("thu", "Thursday"),
        ("fri", "Friday"),
        ("sat", "Saturday"),
        ("sun", "Sunday"),
    ]
    .into_iter()
    .map(|(value, label)| EnumOption {
        value: value.to_string(),
        label: label.to_string(),
    })
    .collect()
}

pub const CANONICAL_IDS: [&str; 11] = [
    "dump",
    "day_close",
    "weekly_review",
    "project_digest",
    "ask_journal",
    "catch_up",
    "curation",
    "decisions",
    "open_threads",
    "meeting_minutes",
    "learnings",
];

const DUMP_PROMPT: &str = include_str!("../../prompts/dump.md");
const DAY_CLOSE_PROMPT: &str = include_str!("../../prompts/day_close.md");
const WEEKLY_REVIEW_PROMPT: &str = include_str!("../../prompts/weekly_review.md");
const PROJECT_DIGEST_PROMPT: &str = include_str!("../../prompts/project_digest.md");
const ASK_JOURNAL_PROMPT: &str = include_str!("../../prompts/ask_journal.md");
const CATCH_UP_PROMPT: &str = include_str!("../../prompts/catch_up.md");
const CURATION_PROMPT: &str = include_str!("../../prompts/curation.md");
const DECISIONS_PROMPT: &str = include_str!("../../prompts/decisions.md");
const OPEN_THREADS_PROMPT: &str = include_str!("../../prompts/open_threads.md");
const MEETING_MINUTES_PROMPT: &str = include_str!("../../prompts/meeting_minutes.md");
const LEARNINGS_PROMPT: &str = include_str!("../../prompts/learnings.md");

fn feature(
    id: &'static str,
    title: &'static str,
    blurb: &'static str,
    leaves_the_machine: &'static str,
    default_model_hint: &'static str,
    badge_source: BadgeSource,
    cadence: Option<Cadence>,
    prompt: &'static str,
    settings: Vec<SettingSpec>,
) -> Feature {
    Feature {
        id,
        title,
        blurb,
        leaves_the_machine,
        default_model_hint,
        badge_source,
        cadence,
        prompt,
        settings,
    }
}

/// All eleven canonical features, in registry order.
pub fn canonical_features() -> Vec<Feature> {
    vec![
        feature(
            "dump",
            "Dump and sort",
            "Turns one block into a clean tree of blocks.",
            "the focused block, today's date, and up to 300 page names.",
            "A quick model is enough for sorting one block.",
            BadgeSource::None,
            None,
            DUMP_PROMPT,
            Vec::new(),
        ),
        feature(
            "day_close",
            "Day close",
            "Closes a day into what moved, what is blocked, decisions and what tomorrow starts with.",
            "the day's blocks, plus its open scheduled tasks (due or overdue on that day).",
            "A quick model is enough for one day.",
            BadgeSource::PendingRun,
            Some(Cadence::Daily),
            DAY_CLOSE_PROMPT,
            vec![
                SettingSpec::new(
                    "budget_kib",
                    SettingKind::Number,
                    "Input budget",
                    json!(24),
                )
                .description(
                    "Largest scope sent to the model. Above it the close stops and sends nothing.",
                )
                .range(4.0, 128.0, 4.0)
                .unit("KiB"),
                SettingSpec::new("moved", SettingKind::Bool, "Moved", json!(true))
                    .description("Include this section in the close."),
                SettingSpec::new("blocked", SettingKind::Bool, "Blocked", json!(true))
                    .description("Include this section in the close."),
                SettingSpec::new("decisions", SettingKind::Bool, "Decisions", json!(true))
                    .description("Include this section in the close."),
                SettingSpec::new("tomorrow", SettingKind::Bool, "Tomorrow", json!(true))
                    .description("Include this section in the close."),
                SettingSpec::new(
                    "max_items",
                    SettingKind::Number,
                    "Items per section",
                    json!(5),
                )
                .description("Most lines the model may return in each section.")
                .range(1.0, 20.0, 1.0),
                SettingSpec::new(
                    "standup",
                    SettingKind::Bool,
                    "Copy standup button",
                    json!(true),
                )
                .description("Offer Copy standup in the sheet and on the written close."),
                day_close_schedule_spec(),
            ],
        ),
        feature(
            "weekly_review",
            "Weekly review",
            "Reviews a week of journal days by project: what moved, achievements, recurring blockers, open commitments and next week.",
            "the week's journal days (or their complete day closes), open agenda rows due by the week's Sunday, and up to 300 page names.",
            "This is the feature that benefits from a stronger model.",
            BadgeSource::PendingRun,
            Some(Cadence::Weekly),
            WEEKLY_REVIEW_PROMPT,
            vec![
                weekly_review_schedule_spec(),
                SettingSpec::new("week", SettingKind::Enum, "Week", json!("current"))
                    .description("Which week a manual review reads. On a Monday with nothing written yet this week, the sheet starts on Last complete week; you can change it before sending. With Confirm before sending off the run uses this setting.")
                    .options(&[("current", "This week"), ("last_complete", "Last complete week")]),
                SettingSpec::new("budget_kib", SettingKind::Number, "Input budget", json!(64))
                    .description("Largest scope sent: days, agenda and page names. Above it the oldest days are left out, or the review stops and sends nothing.")
                    .range(16.0, 256.0, 8.0)
                    .unit("KiB"),
                SettingSpec::new("max_pages", SettingKind::Number, "Page names sent", json!(300))
                    .description("Most known page names sent with the week, so the model can name projects.")
                    .range(10.0, 1000.0, 25.0),
                SettingSpec::new("progress", SettingKind::Bool, "Per-project progress", json!(true))
                    .description("Include this section in the review."),
                SettingSpec::new("achievements", SettingKind::Bool, "Achievements", json!(true))
                    .description("Include this section in the review."),
                SettingSpec::new(
                    "recurring_blockers",
                    SettingKind::Bool,
                    "Recurring blockers",
                    json!(true),
                )
                .description("Include this section in the review."),
                SettingSpec::new(
                    "open_commitments",
                    SettingKind::Bool,
                    "Open commitments",
                    json!(true),
                )
                .description("Include this section in the review."),
                SettingSpec::new("next_week", SettingKind::Bool, "Next week", json!(true))
                    .description("Include this section in the review."),
                SettingSpec::new(
                    "draft_button",
                    SettingKind::Bool,
                    "Manager update draft",
                    json!(false),
                )
                .description("Offer Draft update in the review sheet."),
                SettingSpec::new("draft_tone", SettingKind::Enum, "Update tone", json!("plain"))
                    .description("Tone of the manager update draft.")
                    .options(&[("plain", "Plain"), ("formal", "Formal"), ("brief", "Brief")]),
                SettingSpec::new("max_items", SettingKind::Number, "Items per section", json!(7))
                    .description("Most lines the model may return in each section.")
                    .range(1.0, 20.0, 1.0),
            ],
        ),
        feature(
            "project_digest",
            "Project digest",
            "Refreshes a project page's digest and tasks from the journal entries that link it.",
            "the project page's notes, its current digest, its open tasks (agent tasks included), and the journal blocks that link it since the last refresh (all linked history for full re-synthesis).",
            "A stronger model gives a better project digest.",
            BadgeSource::PendingRun,
            Some(Cadence::Weekly),
            PROJECT_DIGEST_PROMPT,
            vec![
                project_digest_schedule_spec(),
                SettingSpec::new("mode", SettingKind::Enum, "Mode", json!("review"))
                    .description("Review prepares a sheet and waits for Accept. Auto applies without a sheet in one undo step, still logs the result, and never clears the brief. Scheduled and auto runs send without the confirm prompt.")
                    .options(&[("review", "Review"), ("auto", "Auto")]),
                SettingSpec::new("budget_kib", SettingKind::Number, "Input budget", json!(64))
                    .description("Largest scope sent: the page notes, current digest, open tasks and complete source days. Above it the oldest days are deferred, or the refresh stops and sends nothing.")
                    .range(16.0, 256.0, 8.0)
                    .unit("KiB"),
                SettingSpec::new("brief", SettingKind::Bool, "Brief", json!(true))
                    .description("Include current state, decisions and open questions. Off keeps the existing brief; it is never cleared."),
                SettingSpec::new("timeline", SettingKind::Bool, "Timeline", json!(true))
                    .description("Include timeline entries."),
                SettingSpec::new("tasks", SettingKind::Bool, "Tasks created", json!(true))
                    .description("Include new [agent] tasks for today's journal."),
                SettingSpec::new("close_tasks", SettingKind::Bool, "Tasks to close", json!(true))
                    .description("Include closing finished agent tasks the model names."),
                SettingSpec::new("max_tasks", SettingKind::Number, "Tasks per refresh", json!(5))
                    .description("Most new tasks the model may return in one refresh.")
                    .range(1.0, 20.0, 1.0),
            ],
        ),
        feature(
            "ask_journal",
            "Ask the journal",
            "Answers a question from matching journal blocks with citations.",
            "the matching journal blocks for your question.",
            "A stronger model gives better answers.",
            BadgeSource::None,
            None,
            ASK_JOURNAL_PROMPT,
            Vec::new(),
        ),
        feature(
            "catch_up",
            "Catch-up brief",
            "Summarises what changed since you last looked.",
            "the journal blocks in the chosen lookback.",
            "A stronger model gives a better brief.",
            BadgeSource::None,
            None,
            CATCH_UP_PROMPT,
            Vec::new(),
        ),
        feature(
            "curation",
            "Curation inbox",
            "Suggests links and tidy-ups for the week's pages.",
            "the week's pages and blocks.",
            "A cheap model is enough for spotting links.",
            BadgeSource::Proposals,
            Some(Cadence::Weekly),
            CURATION_PROMPT,
            vec![schedule_spec(Cadence::Weekly)],
        ),
        feature(
            "decisions",
            "Decision extraction",
            "Finds decisions in the week's notes for you to confirm.",
            "the week's journal blocks.",
            "A cheap model is enough for extraction.",
            BadgeSource::PendingRun,
            Some(Cadence::Daily),
            DECISIONS_PROMPT,
            vec![schedule_spec(Cadence::Daily)],
        ),
        feature(
            "open_threads",
            "Open threads",
            "Collects unanswered questions and loose threads.",
            "the journal blocks in the chosen scope.",
            "A cheap model is enough for extraction.",
            BadgeSource::Proposals,
            Some(Cadence::Daily),
            OPEN_THREADS_PROMPT,
            vec![schedule_spec(Cadence::Daily)],
        ),
        feature(
            "meeting_minutes",
            "Meeting minutes",
            "Turns meeting notes into minutes with owners and dates.",
            "the meeting blocks you choose.",
            "A stronger model gives better minutes.",
            BadgeSource::None,
            None,
            MEETING_MINUTES_PROMPT,
            Vec::new(),
        ),
        feature(
            "learnings",
            "Reusable learnings",
            "Finds lessons worth keeping and proposes them as learnings.",
            "the journal blocks in the chosen scope.",
            "A cheap model is enough for extraction.",
            BadgeSource::PendingRun,
            Some(Cadence::Daily),
            LEARNINGS_PROMPT,
            vec![schedule_spec(Cadence::Daily)],
        ),
    ]
}

pub fn feature_by_id(id: &str) -> Option<Feature> {
    canonical_features()
        .into_iter()
        .find(|feature| feature.id == id)
}

pub fn bundled_prompt(id: &str) -> Option<&'static str> {
    feature_by_id(id).map(|feature| feature.prompt)
}

/// A fixture descriptor with every control type, for tests and the livetest only. It is not in the
/// canonical registry and never appears in a normal build's `ai_state`.
pub fn fixture_feature() -> Feature {
    feature(
        "dummy_preview",
        "Preview feature",
        "A fixture that exercises every settings control.",
        "nothing; this is a preview fixture.",
        "Any model works for the preview.",
        BadgeSource::None,
        Some(Cadence::Daily),
        DUMP_PROMPT,
        vec![
            SettingSpec::new("flag", SettingKind::Bool, "Include archived", json!(false))
                .description("Whether archived items are considered."),
            SettingSpec::new("label", SettingKind::Text, "Label", json!(""))
                .description("A short label for the preview.")
                .placeholder("Write a label"),
            SettingSpec::new("limit", SettingKind::Number, "Limit", json!(5))
                .description("How many items to include.")
                .range(1.0, 20.0, 1.0)
                .unit("items"),
            SettingSpec::new("style", SettingKind::Enum, "Style", json!("brief"))
                .description("How much detail to write.")
                .options(&[("brief", "Brief"), ("full", "Full")]),
            SettingSpec::new(
                "tags",
                SettingKind::List,
                "Tags",
                json!(["journal", "work"]),
            )
            .description("Tags to keep in view."),
            schedule_spec(Cadence::Daily),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_ids_and_badge_sources_are_fixed() {
        let features = canonical_features();
        let ids: Vec<&str> = features.iter().map(|feature| feature.id).collect();
        assert_eq!(ids, CANONICAL_IDS.to_vec());
        let source = |id: &str| {
            features
                .iter()
                .find(|feature| feature.id == id)
                .expect("a canonical feature")
                .badge_source
        };
        for id in [
            "day_close",
            "weekly_review",
            "project_digest",
            "decisions",
            "learnings",
        ] {
            assert_eq!(source(id), BadgeSource::PendingRun, "{id}");
        }
        for id in ["curation", "open_threads"] {
            assert_eq!(source(id), BadgeSource::Proposals, "{id}");
        }
        for id in ["dump", "ask_journal", "catch_up", "meeting_minutes"] {
            assert_eq!(source(id), BadgeSource::None, "{id}");
        }
        assert!(features[0].enabled_default(), "dump defaults on");
        assert!(
            features[1..]
                .iter()
                .all(|feature| !feature.enabled_default()),
            "every new feature defaults off"
        );
    }

    #[test]
    fn every_canonical_feature_has_a_bundled_prompt_file() {
        for feature in canonical_features() {
            assert!(
                !feature.prompt.trim().is_empty(),
                "{} has a prompt",
                feature.id
            );
        }
        assert!(
            bundled_prompt("dump")
                .expect("dump prompt")
                .to_lowercase()
                .contains("dump")
        );
        assert_eq!(bundled_prompt("missing"), None);
    }
}
