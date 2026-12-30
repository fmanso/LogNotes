//! Typed access to the AI settings stored in the ordinary `setting` table.
//!
//! Stored values are plain text. Reading a missing or malformed value falls back to the feature's
//! declared default; writing validates against the registry schema and never replaces a stored value
//! with an invalid one.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::registry::{Feature, SettingKind, SettingSpec, canonical_features};
use super::schedule::{DayOfWeek, ScheduleConfig, ScheduleMode};
use crate::error::Result;
use crate::store::Store;

pub const ENABLED_KEY: &str = "ai.enabled";
pub const LANGUAGE_KEY: &str = "ai.language";
pub const CONFIRM_KEY: &str = "ai.confirm_before_send";

pub const DEFAULT_TIME: &str = "08:00";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Auto,
    Spanish,
    English,
}

impl Language {
    pub fn parse(raw: Option<&str>) -> Language {
        match raw {
            Some("es") => Language::Spanish,
            Some("en") => Language::English,
            _ => Language::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Language::Auto => "auto",
            Language::Spanish => "es",
            Language::English => "en",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FeatureSettings {
    pub enabled: bool,
    pub model: String,
    pub session_id: String,
    pub values: HashMap<String, Value>,
    pub schedule: Option<ScheduleConfig>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AiSettings {
    pub enabled: bool,
    pub language: Language,
    pub confirm_before_send: bool,
    pub features: HashMap<String, FeatureSettings>,
}

pub fn feature_key(id: &str, suffix: &str) -> String {
    format!("ai.feature.{id}.{suffix}")
}

pub fn schedule_key(id: &str, part: &str) -> String {
    format!("ai.feature.{id}.schedule.{part}")
}

pub fn read_bool(store: &Store, key: &str, default: bool) -> Result<bool> {
    Ok(match store.setting(key)?.as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => default,
    })
}

pub fn read_text(store: &Store, key: &str, default: &str) -> Result<String> {
    Ok(store
        .setting(key)?
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_string()))
}

/// Read one schema value with its declared default when missing, malformed or out of range.
pub fn read_spec_value(store: &Store, feature: &Feature, spec: &SettingSpec) -> Result<Value> {
    if spec.kind == SettingKind::Schedule {
        let schedule = read_schedule_for(store, feature.id, Some(feature))?;
        return Ok(schedule_to_json(schedule));
    }
    let key = feature_key(feature.id, &spec.key);
    let raw = store.setting(&key)?;
    Ok(raw
        .as_deref()
        .and_then(|raw| validate_value(spec, raw).ok())
        .unwrap_or_else(|| spec.default.clone()))
}

/// The declared schedule default for a feature: the registry's schedule spec default, or off at
/// 08:00 for an id outside the canonical registry (the fixture).
pub fn schedule_default(feature: Option<&Feature>) -> ScheduleConfig {
    let mut schedule = ScheduleConfig::default();
    let Some(spec) = feature.and_then(|feature| {
        feature
            .settings
            .iter()
            .find(|spec| spec.kind == SettingKind::Schedule)
    }) else {
        return schedule;
    };
    if let Some(mode) = spec.default.get("mode").and_then(Value::as_str) {
        schedule.mode = parse_schedule_mode(mode, schedule.mode);
    }
    if let Some(day) = spec.default.get("day").and_then(Value::as_str) {
        schedule.day = parse_schedule_day(day, schedule.day);
    }
    if let Some(time) = spec.default.get("time").and_then(Value::as_str)
        && valid_time(time)
    {
        schedule.time = time.to_string();
    }
    schedule
}

fn parse_schedule_mode(raw: &str, fallback: ScheduleMode) -> ScheduleMode {
    match raw {
        "off" => ScheduleMode::Off,
        "manual" => ScheduleMode::Manual,
        "daily" => ScheduleMode::Daily,
        "weekly" => ScheduleMode::Weekly,
        _ => fallback,
    }
}

fn parse_schedule_day(raw: &str, fallback: DayOfWeek) -> DayOfWeek {
    match raw {
        "mon" => DayOfWeek::Monday,
        "tue" => DayOfWeek::Tuesday,
        "wed" => DayOfWeek::Wednesday,
        "thu" => DayOfWeek::Thursday,
        "fri" => DayOfWeek::Friday,
        "sat" => DayOfWeek::Saturday,
        "sun" => DayOfWeek::Sunday,
        _ => fallback,
    }
}

pub fn read_schedule(store: &Store, feature_id: &str) -> Result<ScheduleConfig> {
    let feature = super::registry::feature_by_id(feature_id);
    read_schedule_for(store, feature_id, feature.as_ref())
}

fn read_schedule_for(
    store: &Store,
    feature_id: &str,
    feature: Option<&Feature>,
) -> Result<ScheduleConfig> {
    let defaults = schedule_default(feature);
    let mode = store
        .setting(&schedule_key(feature_id, "mode"))?
        .as_deref()
        .map(|raw| parse_schedule_mode(raw, defaults.mode))
        .unwrap_or(defaults.mode);
    let day = store
        .setting(&schedule_key(feature_id, "day"))?
        .as_deref()
        .map(|raw| parse_schedule_day(raw, defaults.day))
        .unwrap_or(defaults.day);
    let time = store
        .setting(&schedule_key(feature_id, "time"))?
        .filter(|value| valid_time(value))
        .unwrap_or_else(|| defaults.time.clone());
    Ok(ScheduleConfig { mode, day, time })
}

fn schedule_to_json(schedule: ScheduleConfig) -> Value {
    json!({
        "mode": schedule.mode.as_str(),
        "day": schedule.day.as_str(),
        "time": schedule.time,
    })
}

pub fn load(store: &Store) -> Result<AiSettings> {
    let enabled = read_bool(store, ENABLED_KEY, true)?;
    let language = Language::parse(store.setting(LANGUAGE_KEY)?.as_deref());
    let confirm_before_send = read_bool(store, CONFIRM_KEY, true)?;
    let mut features = HashMap::new();
    for feature in canonical_features() {
        features.insert(feature.id.to_string(), load_feature(store, &feature)?);
    }
    Ok(AiSettings {
        enabled,
        language,
        confirm_before_send,
        features,
    })
}

pub fn default_feature_settings(feature: &Feature) -> FeatureSettings {
    let mut values = HashMap::new();
    for spec in &feature.settings {
        values.insert(spec.key.clone(), spec.default.clone());
    }
    FeatureSettings {
        enabled: feature.enabled_default(),
        model: String::new(),
        session_id: String::new(),
        values,
        schedule: feature
            .schedulable()
            .then(|| schedule_default(Some(feature))),
    }
}

/// Defaults used only if reading the settings table itself fails; never panics.
pub fn defaults() -> AiSettings {
    let mut features = HashMap::new();
    for feature in canonical_features() {
        features.insert(feature.id.to_string(), default_feature_settings(&feature));
    }
    AiSettings {
        enabled: true,
        language: Language::Auto,
        confirm_before_send: true,
        features,
    }
}

pub fn load_feature(store: &Store, feature: &Feature) -> Result<FeatureSettings> {
    let enabled = read_bool(
        store,
        &feature_key(feature.id, "enabled"),
        feature.enabled_default(),
    )?;
    let model = store
        .setting(&feature_key(feature.id, "model"))?
        .unwrap_or_default();
    let session_id = store
        .setting(&feature_key(feature.id, "session_id"))?
        .unwrap_or_default();
    let mut values = HashMap::new();
    for spec in &feature.settings {
        values.insert(spec.key.clone(), read_spec_value(store, feature, spec)?);
    }
    let schedule = feature
        .schedulable()
        .then(|| read_schedule_for(store, feature.id, Some(feature)))
        .transpose()?;
    Ok(FeatureSettings {
        enabled,
        model,
        session_id,
        values,
        schedule,
    })
}

pub fn feature_enabled(store: &Store, feature: &Feature) -> Result<bool> {
    read_bool(
        store,
        &feature_key(feature.id, "enabled"),
        feature.enabled_default(),
    )
}

/// True only when the master switch and this feature's switch are both on.
pub fn feature_active(store: &Store, feature: &Feature) -> Result<bool> {
    Ok(read_bool(store, ENABLED_KEY, true)? && feature_enabled(store, feature)?)
}

pub fn parse_value(spec: &SettingSpec, raw: Value) -> std::result::Result<Value, String> {
    match spec.kind {
        SettingKind::Bool => match raw {
            Value::Bool(value) => Ok(Value::Bool(value)),
            Value::String(text) if text == "true" => Ok(Value::Bool(true)),
            Value::String(text) if text == "false" => Ok(Value::Bool(false)),
            _ => Err("Choose on or off.".to_string()),
        },
        SettingKind::Text => match raw {
            Value::String(text) => Ok(Value::String(text)),
            _ => Err("Write some text.".to_string()),
        },
        SettingKind::Number => {
            let number = match raw {
                Value::Number(number) => number
                    .as_f64()
                    .ok_or_else(|| "Write a number.".to_string())?,
                Value::String(text) => text
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| "Write a number.".to_string())?,
                _ => return Err("Write a number.".to_string()),
            };
            if !number.is_finite() {
                return Err("Write a number.".to_string());
            }
            if let Some(min) = spec.min
                && number < min
            {
                return Err(format!("The smallest value is {}.", number_text(min)));
            }
            if let Some(max) = spec.max
                && number > max
            {
                return Err(format!("The largest value is {}.", number_text(max)));
            }
            if let Some(step) = spec.step
                && step > 0.0
                && spec.min.is_some_and(|min| {
                    ((number - min) / step - ((number - min) / step).round()).abs() > 1e-9
                })
            {
                return Err(format!("The value must step by {}.", number_text(step)));
            }
            if number.fract() == 0.0 && number.abs() <= i64::MAX as f64 {
                Ok(json!(number as i64))
            } else {
                Ok(json!(number))
            }
        }
        SettingKind::Enum => {
            let text = raw
                .as_str()
                .ok_or_else(|| "Choose one of the options.".to_string())?;
            if spec.options.iter().any(|option| option.value == text) {
                Ok(json!(text))
            } else {
                Err("Choose one of the options.".to_string())
            }
        }
        SettingKind::List => match raw {
            Value::Array(items) => {
                let mut out = Vec::new();
                for item in items {
                    let Some(text) = item.as_str() else {
                        return Err("Every item must be text.".to_string());
                    };
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        out.push(Value::String(trimmed.to_string()));
                    }
                }
                Ok(Value::Array(out))
            }
            Value::String(text) => {
                let parsed: Value = serde_json::from_str(&text)
                    .map_err(|_| "The list is not valid JSON.".to_string())?;
                parse_value(spec, parsed)
            }
            _ => Err("The list is not valid.".to_string()),
        },
        SettingKind::Schedule => Err("Set schedule keys one at a time.".to_string()),
    }
}

fn number_text(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

pub fn validate_value(spec: &SettingSpec, raw: &str) -> std::result::Result<Value, String> {
    let raw_value = match spec.kind {
        SettingKind::Number => Value::String(raw.to_string()),
        SettingKind::List => Value::String(raw.to_string()),
        SettingKind::Bool | SettingKind::Text | SettingKind::Enum | SettingKind::Schedule => {
            if spec.kind == SettingKind::Bool && raw != "true" && raw != "false" {
                return Err("Choose on or off.".to_string());
            }
            Value::String(raw.to_string())
        }
    };
    parse_value(spec, raw_value)
}

pub fn value_to_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => number.to_string(),
        Value::Array(_) | Value::Object(_) => value.to_string(),
        Value::Null => String::new(),
    }
}

/// Write one `setting` key after validating it against the registry schema. Returns the sentence a
/// field shows when the value is refused.
pub fn set_setting(store: &mut Store, key: &str, raw: &str) -> std::result::Result<(), String> {
    match key {
        ENABLED_KEY | CONFIRM_KEY => {
            if raw != "true" && raw != "false" {
                return Err("Choose on or off.".to_string());
            }
            store
                .set_setting(key, raw)
                .map_err(|error| error.to_string())?;
            if key == ENABLED_KEY && raw == "false" {
                store
                    .purge_ai_pending(None)
                    .map_err(|error| error.to_string())?;
            }
            Ok(())
        }
        LANGUAGE_KEY => {
            if !matches!(raw, "auto" | "es" | "en") {
                return Err("Choose a language.".to_string());
            }
            store
                .set_setting(key, raw)
                .map_err(|error| error.to_string())
        }
        _ => {
            let Some(rest) = key.strip_prefix("ai.feature.") else {
                return Err("Unknown AI setting.".to_string());
            };
            let Some((feature_id, suffix)) = rest.split_once('.') else {
                return Err("Unknown AI setting.".to_string());
            };
            let features = canonical_features();
            let fixture = super::registry::fixture_feature();
            let Some(feature) = features
                .iter()
                .find(|feature| feature.id == feature_id)
                .or_else(|| (fixture.id == feature_id).then_some(&fixture))
            else {
                return Err("Unknown AI setting.".to_string());
            };
            if suffix == "enabled" {
                if raw != "true" && raw != "false" {
                    return Err("Choose on or off.".to_string());
                }
                store
                    .set_setting(key, raw)
                    .map_err(|error| error.to_string())?;
                if raw == "false" {
                    store
                        .purge_ai_pending(Some(feature_id))
                        .map_err(|error| error.to_string())?;
                }
                return Ok(());
            }
            if suffix == "model" || suffix == "session_id" {
                let normalized = raw.trim();
                return store
                    .set_setting(key, normalized)
                    .map_err(|error| error.to_string());
            }
            if feature_id == "project_digest" && suffix == "projects" {
                let parsed: Value = serde_json::from_str(raw)
                    .map_err(|_| "The project list is not valid JSON.".to_string())?;
                let Value::Array(items) = parsed else {
                    return Err("The project list must be an array of page ids.".to_string());
                };
                let mut ids = Vec::new();
                for item in items {
                    let id = match item {
                        Value::Number(number) => number
                            .as_i64()
                            .ok_or_else(|| "Every project id must be an integer.".to_string())?,
                        Value::String(text) => text
                            .trim()
                            .parse::<i64>()
                            .map_err(|_| "Every project id must be an integer.".to_string())?,
                        _ => return Err("Every project id must be an integer.".to_string()),
                    };
                    if id <= 0 {
                        return Err("Every project id must be positive.".to_string());
                    }
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                return store
                    .set_setting(
                        key,
                        &serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string()),
                    )
                    .map_err(|error| error.to_string());
            }
            if feature_id == "project_digest" && suffix == "reconciliation_removed" {
                let count = raw
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| "Write a number.".to_string())?;
                return store
                    .set_setting(key, &count.to_string())
                    .map_err(|error| error.to_string());
            }
            if let Some(part) = suffix.strip_prefix("schedule.") {
                if !feature.schedulable() {
                    return Err("This feature has no schedule.".to_string());
                }
                return set_schedule_part(store, feature, key, part, raw);
            }
            let Some(spec) = feature.settings.iter().find(|spec| spec.key == suffix) else {
                return Err("Unknown AI setting.".to_string());
            };
            if spec.kind == SettingKind::Schedule {
                return Err("Set schedule keys one at a time.".to_string());
            }
            let value = validate_value(spec, raw)?;
            store
                .set_setting(key, &value_to_text(&value))
                .map_err(|error| error.to_string())
        }
    }
}

fn set_schedule_part(
    store: &mut Store,
    feature: &Feature,
    key: &str,
    part: &str,
    raw: &str,
) -> std::result::Result<(), String> {
    match part {
        "mode" => {
            let allowed = feature
                .settings
                .iter()
                .find(|spec| spec.kind == SettingKind::Schedule)
                .is_some_and(|spec| spec.options.iter().any(|option| option.value == raw));
            if !allowed {
                return Err("Choose a schedule.".to_string());
            }
            store
                .set_setting(key, raw)
                .map_err(|error| error.to_string())
        }
        "day" => {
            if !matches!(raw, "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun") {
                return Err("Choose a day of the week.".to_string());
            }
            store
                .set_setting(key, raw)
                .map_err(|error| error.to_string())
        }
        "time" => {
            if !valid_time(raw) {
                return Err("Write the time as 24 hours, like 07:30.".to_string());
            }
            store
                .set_setting(key, raw)
                .map_err(|error| error.to_string())
        }
        _ => Err("Unknown schedule setting.".to_string()),
    }
}

pub fn valid_time(raw: &str) -> bool {
    let mut parts = raw.split(':');
    let (Some(hours), Some(minutes), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if hours.len() != 2 || minutes.len() != 2 {
        return false;
    }
    if !hours.bytes().all(|byte| byte.is_ascii_digit())
        || !minutes.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let (Ok(hours), Ok(minutes)) = (hours.parse::<u32>(), minutes.parse::<u32>()) else {
        return false;
    };
    hours < 24 && minutes < 60
}

/// The purge warning applies only to features whose declared badge source can hold pending payloads.
pub fn shows_purge_warning(feature: &Feature) -> bool {
    !matches!(feature.badge_source, super::registry::BadgeSource::None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::registry::{BadgeSource, fixture_feature};

    #[test]
    fn settings_round_trip_and_malformed_values_fall_back() {
        let mut store = Store::open_in_memory().expect("a store");
        let loaded = load(&store).expect("defaults");
        assert!(loaded.enabled);
        assert_eq!(loaded.language, Language::Auto);
        assert!(loaded.confirm_before_send);
        let dump = &loaded.features["dump"];
        assert!(dump.enabled, "dump defaults on");
        assert!(
            !loaded.features["day_close"].enabled,
            "new features default off"
        );

        set_setting(&mut store, ENABLED_KEY, "false").expect("master");
        set_setting(&mut store, LANGUAGE_KEY, "es").expect("language");
        set_setting(&mut store, CONFIRM_KEY, "false").expect("confirm");
        set_setting(&mut store, &feature_key("day_close", "enabled"), "true").expect("feature");
        set_setting(
            &mut store,
            &feature_key("day_close", "model"),
            "  cheap-model ",
        )
        .expect("model");
        set_setting(
            &mut store,
            &feature_key("day_close", "session_id"),
            "sess-9",
        )
        .expect("session");
        set_setting(&mut store, &schedule_key("day_close", "mode"), "daily").expect("schedule");
        set_setting(&mut store, &schedule_key("day_close", "time"), "07:30").expect("time");

        let loaded = load(&store).expect("loaded");
        assert!(!loaded.enabled);
        assert_eq!(loaded.language, Language::Spanish);
        assert!(!loaded.confirm_before_send);
        let day_close = &loaded.features["day_close"];
        assert!(day_close.enabled);
        assert_eq!(day_close.model, "cheap-model");
        assert_eq!(day_close.session_id, "sess-9");
        let schedule = day_close.schedule.as_ref().expect("schedule");
        assert_eq!(schedule.mode, ScheduleMode::Daily);
        assert_eq!(schedule.time, "07:30");

        // Garbage written straight to the table never panics and falls back to defaults.
        store.set_setting(ENABLED_KEY, "not-a-bool").expect("raw");
        store.set_setting(LANGUAGE_KEY, "fr").expect("raw");
        store
            .set_setting(&schedule_key("day_close", "time"), "99:99")
            .expect("raw");
        let loaded = load(&store).expect("loaded after garbage");
        assert!(loaded.enabled);
        assert_eq!(loaded.language, Language::Auto);
        assert_eq!(
            loaded.features["day_close"]
                .schedule
                .as_ref()
                .expect("schedule")
                .time,
            "18:30"
        );

        assert!(set_setting(&mut store, &schedule_key("day_close", "time"), "7:3").is_err());
        assert!(set_setting(&mut store, &schedule_key("day_close", "time"), "+1:+3").is_err());
        assert_eq!(
            store
                .setting(&schedule_key("day_close", "time"))
                .expect("read")
                .as_deref(),
            Some("99:99"),
            "a refused write leaves the stored value alone"
        );
    }

    #[test]
    fn fixture_controls_validate_every_schema_kind() {
        let mut store = Store::open_in_memory().expect("a store");
        let fixture = fixture_feature();
        for spec in &fixture.settings {
            assert_eq!(
                read_spec_value(&store, &fixture, spec).expect("read"),
                spec.default,
                "{} starts at its default",
                spec.key
            );
        }
        let spec = |key: &str| {
            fixture
                .settings
                .iter()
                .find(|spec| spec.key == key)
                .expect("a fixture spec")
        };
        set_setting(&mut store, &feature_key(fixture.id, "flag"), "true").expect("bool");
        set_setting(&mut store, &feature_key(fixture.id, "label"), "hello").expect("text");
        set_setting(&mut store, &feature_key(fixture.id, "limit"), "7").expect("number");
        set_setting(&mut store, &feature_key(fixture.id, "style"), "full").expect("enum");
        set_setting(
            &mut store,
            &feature_key(fixture.id, "tags"),
            r#"["a",""," b "]"#,
        )
        .expect("list");
        assert!(set_setting(&mut store, &feature_key(fixture.id, "limit"), "99").is_err());
        assert!(set_setting(&mut store, &feature_key(fixture.id, "style"), "x").is_err());
        assert_eq!(
            read_spec_value(&store, &fixture, spec("flag")).expect("read"),
            json!(true)
        );
        assert_eq!(
            read_spec_value(&store, &fixture, spec("label")).expect("read"),
            json!("hello")
        );
        assert_eq!(
            read_spec_value(&store, &fixture, spec("limit")).expect("read"),
            json!(7)
        );
        assert_eq!(
            read_spec_value(&store, &fixture, spec("style")).expect("read"),
            json!("full")
        );
        assert_eq!(
            read_spec_value(&store, &fixture, spec("tags")).expect("read"),
            json!(["a", "b"])
        );
        assert_eq!(
            read_spec_value(&store, &fixture, spec("schedule")).expect("read"),
            json!({"mode": "off", "day": "mon", "time": "08:00"})
        );

        assert!(shows_purge_warning(&fixture) == (fixture.badge_source != BadgeSource::None));
    }
}
