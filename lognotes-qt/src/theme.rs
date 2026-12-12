//! Themes as data: the built-in palettes, custom themes stored as JSON in the `setting` table, and
//! resolution of one into the token table every surface draws from.
//!
//! The bridge owns the palette. QML, rendered HTML, diagrams, and the board all derive their
//! colours from the [`ResolvedTheme`] this module produces, so a custom theme is one stored JSON
//! value plus the active id the app already kept in `theme` — no schema change, no second copy of
//! the colours in QML.

use lognotes_core::Store;
use lognotes_core::markdown;
use serde_json::{Value, json};

/// The setting key holding the custom themes as one JSON array.
pub const CUSTOM_THEMES_KEY: &str = "custom_themes";

/// Every palette role, in the order the editor groups them and the fingerprint hashes them.
pub const TOKEN_KEYS: [&str; 27] = [
    "page",
    "panel",
    "rule",
    "border",
    "hover",
    "chipBg",
    "scrim",
    "text",
    "textMuted",
    "textFaint",
    "textGhost",
    "accent",
    "accentBg",
    "danger",
    "dangerBg",
    "dangerText",
    "success",
    "successBg",
    "warning",
    "warningBg",
    "markerIdle",
    "onMarker",
    "highlight",
    "codeKeyword",
    "codeString",
    "codeComment",
    "codeNumber",
];

/// The density presets and the factor each one multiplies QML sizes by. Comfortable is today's app.
pub fn density_factor(density: &str) -> f64 {
    match density {
        "compact" => 0.85,
        "spacious" => 1.15,
        _ => 1.0,
    }
}

/// One colour role's value, or the empty string for a key outside the table.
fn token_value<'a>(tokens: &'a Tokens, key: &str) -> &'a str {
    match key {
        "page" => &tokens.page,
        "panel" => &tokens.panel,
        "rule" => &tokens.rule,
        "border" => &tokens.border,
        "hover" => &tokens.hover,
        "chipBg" => &tokens.chip_bg,
        "scrim" => &tokens.scrim,
        "text" => &tokens.text,
        "textMuted" => &tokens.text_muted,
        "textFaint" => &tokens.text_faint,
        "textGhost" => &tokens.text_ghost,
        "accent" => &tokens.accent,
        "accentBg" => &tokens.accent_bg,
        "danger" => &tokens.danger,
        "dangerBg" => &tokens.danger_bg,
        "dangerText" => &tokens.danger_text,
        "success" => &tokens.success,
        "successBg" => &tokens.success_bg,
        "warning" => &tokens.warning,
        "warningBg" => &tokens.warning_bg,
        "markerIdle" => &tokens.marker_idle,
        "onMarker" => &tokens.on_marker,
        "highlight" => &tokens.highlight,
        "codeKeyword" => &tokens.code_keyword,
        "codeString" => &tokens.code_string,
        "codeComment" => &tokens.code_comment,
        "codeNumber" => &tokens.code_number,
        _ => "",
    }
}

/// The 27 resolved colours of one theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub page: String,
    pub panel: String,
    pub rule: String,
    pub border: String,
    pub hover: String,
    pub chip_bg: String,
    pub scrim: String,
    pub text: String,
    pub text_muted: String,
    pub text_faint: String,
    pub text_ghost: String,
    pub accent: String,
    pub accent_bg: String,
    pub danger: String,
    pub danger_bg: String,
    pub danger_text: String,
    pub success: String,
    pub success_bg: String,
    pub warning: String,
    pub warning_bg: String,
    pub marker_idle: String,
    pub on_marker: String,
    pub highlight: String,
    pub code_keyword: String,
    pub code_string: String,
    pub code_comment: String,
    pub code_number: String,
}

impl Tokens {
    pub fn get(&self, key: &str) -> &str {
        token_value(self, key)
    }

    fn set(&mut self, key: &str, value: &str) -> bool {
        let slot = match key {
            "page" => &mut self.page,
            "panel" => &mut self.panel,
            "rule" => &mut self.rule,
            "border" => &mut self.border,
            "hover" => &mut self.hover,
            "chipBg" => &mut self.chip_bg,
            "scrim" => &mut self.scrim,
            "text" => &mut self.text,
            "textMuted" => &mut self.text_muted,
            "textFaint" => &mut self.text_faint,
            "textGhost" => &mut self.text_ghost,
            "accent" => &mut self.accent,
            "accentBg" => &mut self.accent_bg,
            "danger" => &mut self.danger,
            "dangerBg" => &mut self.danger_bg,
            "dangerText" => &mut self.danger_text,
            "success" => &mut self.success,
            "successBg" => &mut self.success_bg,
            "warning" => &mut self.warning,
            "warningBg" => &mut self.warning_bg,
            "markerIdle" => &mut self.marker_idle,
            "onMarker" => &mut self.on_marker,
            "highlight" => &mut self.highlight,
            "codeKeyword" => &mut self.code_keyword,
            "codeString" => &mut self.code_string,
            "codeComment" => &mut self.code_comment,
            "codeNumber" => &mut self.code_number,
            _ => return false,
        };
        *slot = value.to_string();
        true
    }

    pub fn to_json(&self) -> Value {
        let mut object = serde_json::Map::new();
        for key in TOKEN_KEYS {
            object.insert(key.to_string(), json!(self.get(key)));
        }
        Value::Object(object)
    }

    /// Every token in a fixed order: the palette fingerprint a diagram cache key hashes.
    pub fn fingerprint(&self) -> String {
        TOKEN_KEYS
            .iter()
            .map(|key| self.get(key))
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// The Light built-in: the colours `main.qml` hardcoded before custom themes, plus the code and
/// highlight tokens seeded from the HTML ink the bridge used then.
fn light_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#faf9f7"),
        panel: t("#f2efe9"),
        rule: t("#ece7de"),
        border: t("#ddd8ce"),
        hover: t("#ece7de"),
        chip_bg: t("#eeeae2"),
        scrim: t("#3c3223"),
        text: t("#242424"),
        text_muted: t("#5b5b5b"),
        text_faint: t("#8a857c"),
        text_ghost: t("#a39c90"),
        accent: t("#3a6ea5"),
        accent_bg: t("#e8eff7"),
        danger: t("#a4443c"),
        danger_bg: t("#f7e6e4"),
        danger_text: t("#7a3a3a"),
        success: t("#4a7c59"),
        success_bg: t("#e4f0e7"),
        warning: t("#b07d3a"),
        warning_bg: t("#f5ebd9"),
        marker_idle: t("#e4e0d8"),
        on_marker: t("#ffffff"),
        highlight: t("#f3e6c8"),
        code_keyword: t("#3a6ea5"),
        code_string: t("#4a7c59"),
        code_comment: t("#a39c90"),
        code_number: t("#a4443c"),
    }
}

/// The Dark built-in, the same seeding from the dark ink.
fn dark_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#17181a"),
        panel: t("#1f2124"),
        rule: t("#2c2f33"),
        border: t("#34383d"),
        hover: t("#26292d"),
        chip_bg: t("#25282c"),
        scrim: t("#000000"),
        text: t("#e6e3dc"),
        text_muted: t("#b8b2a6"),
        text_faint: t("#a39c90"),
        text_ghost: t("#8f8a80"),
        accent: t("#8fb6e8"),
        accent_bg: t("#253347"),
        danger: t("#e0948a"),
        danger_bg: t("#3d2624"),
        danger_text: t("#e8b0a8"),
        success: t("#8fc79c"),
        success_bg: t("#223829"),
        warning: t("#d8b076"),
        warning_bg: t("#3b3020"),
        marker_idle: t("#3a3f45"),
        on_marker: t("#ffffff"),
        highlight: t("#4a3f28"),
        code_keyword: t("#8fb6e8"),
        code_string: t("#8fc79c"),
        code_comment: t("#8f8a80"),
        code_number: t("#e0948a"),
    }
}

/// A stored custom theme: a base plus only the tokens the user overrode.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeDef {
    pub id: String,
    pub name: String,
    pub base: String,
    pub overrides: Vec<(String, String)>,
    /// `None` inherits the legacy `font_family` setting; `Some("")` is the app default, named.
    pub font_family: Option<String>,
    pub density: String,
}

/// One theme with every token resolved: what QML, HTML, diagrams, and the board draw from.
#[derive(Clone, Debug)]
pub struct ResolvedTheme {
    pub id: String,
    pub name: String,
    pub base: String,
    pub builtin: bool,
    pub tokens: Tokens,
    pub font_family: Option<String>,
    pub density: String,
    /// The stored overrides, for the editor; empty for a built-in.
    pub overrides: Vec<(String, String)>,
}

impl ResolvedTheme {
    fn builtin(id: &str) -> ResolvedTheme {
        let (name, tokens) = if id == "dark" {
            ("Dark", dark_tokens())
        } else {
            ("Light", light_tokens())
        };
        ResolvedTheme {
            id: id.to_string(),
            name: name.to_string(),
            base: id.to_string(),
            builtin: true,
            tokens,
            font_family: None,
            density: "comfortable".to_string(),
            overrides: Vec::new(),
        }
    }

    fn resolve(def: &ThemeDef) -> ResolvedTheme {
        let mut tokens = if def.base == "dark" {
            dark_tokens()
        } else {
            light_tokens()
        };
        for (key, value) in &def.overrides {
            tokens.set(key, value);
        }
        ResolvedTheme {
            id: def.id.clone(),
            name: def.name.clone(),
            base: def.base.clone(),
            builtin: false,
            tokens,
            font_family: def.font_family.clone(),
            density: def.density.clone(),
            overrides: def.overrides.clone(),
        }
    }

    /// Dark when the page colour itself is dark, whatever the base was.
    pub fn is_dark(&self) -> bool {
        luminance(&self.tokens.page) < 0.5
    }

    pub fn density_factor(&self) -> f64 {
        density_factor(&self.density)
    }

    /// The HTML ink this palette renders with: link and keyword take the accent side, the code
    /// tokens take their own roles, and highlight marks search hits.
    pub fn ink(&self) -> markdown::Ink<'_> {
        markdown::Ink {
            link: &self.tokens.accent,
            keyword: &self.tokens.code_keyword,
            string: &self.tokens.code_string,
            comment: &self.tokens.code_comment,
            number: &self.tokens.code_number,
            highlight: &self.tokens.highlight,
        }
    }

    fn to_json(&self) -> Value {
        let mut overrides = serde_json::Map::new();
        for (key, value) in &self.overrides {
            overrides.insert(key.clone(), json!(value));
        }
        json!({
            "id": self.id,
            "name": self.name,
            "base": self.base,
            "builtin": self.builtin,
            "isDark": self.is_dark(),
            "density": self.density,
            "densityFactor": self.density_factor(),
            "fontFamily": self.font_family,
            "tokens": self.tokens.to_json(),
            "overrides": Value::Object(overrides),
        })
    }
}

/// The two built-ins and every stored custom theme, with the active one resolved and any fallback
/// named. Fallback is in-memory only: resolution never writes, so a broken stored value survives.
#[derive(Clone, Debug)]
pub struct Bundle {
    pub themes: Vec<ResolvedTheme>,
    pub active: ResolvedTheme,
    pub notice: Option<String>,
}

impl Bundle {
    pub fn builtins_only() -> Bundle {
        let themes = vec![
            ResolvedTheme::builtin("light"),
            ResolvedTheme::builtin("dark"),
        ];
        Bundle {
            active: themes[0].clone(),
            themes,
            notice: None,
        }
    }

    pub fn to_json(&self) -> String {
        let items: Vec<Value> = self.themes.iter().map(ResolvedTheme::to_json).collect();
        Value::Array(items).to_string()
    }
}

/// The built-ins as the `themes` property carries them before any store has answered.
pub fn builtins_json() -> String {
    Bundle::builtins_only().to_json()
}

/// Rebuild one theme from the `themes` JSON the worker sent, for the GUI thread's row building.
/// A list that cannot be read (it cannot, unless the worker sent something else) is Light.
pub fn active_from_json(themes_json: &str, id: &str) -> ResolvedTheme {
    let builtin = |name: &str| ResolvedTheme::builtin(name);
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(themes_json) else {
        return builtin("light");
    };
    for item in items {
        if item.get("id").and_then(Value::as_str) != Some(id) {
            continue;
        }
        let text = |key: &str| {
            item.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let mut tokens = if text("base") == "dark" {
            dark_tokens()
        } else {
            light_tokens()
        };
        if let Some(object) = item.get("tokens").and_then(Value::as_object) {
            for (key, value) in object {
                if let Some(hex) = value.as_str() {
                    tokens.set(key, hex);
                }
            }
        }
        let font_family = match item.get("fontFamily") {
            Some(Value::String(family)) => Some(family.clone()),
            _ => None,
        };
        return ResolvedTheme {
            id: text("id"),
            name: text("name"),
            base: text("base"),
            builtin: item
                .get("builtin")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            tokens,
            font_family,
            density: text("density"),
            overrides: Vec::new(),
        };
    }
    builtin("light")
}

/// Resolve the active theme from the store's settings. An unknown id or unreadable custom-themes
/// JSON falls back to Light with a notice; nothing is written back.
pub fn resolve_bundle(store: &Store) -> Bundle {
    let active_id = setting_text(store, "theme");
    let customs = match parse_customs(setting_text(store, CUSTOM_THEMES_KEY).as_deref()) {
        Ok(customs) => customs,
        Err(_) => {
            let mut bundle = Bundle::builtins_only();
            bundle.notice = Some(
                "Your custom themes could not be read; showing Light. Nothing was changed."
                    .to_string(),
            );
            return bundle;
        }
    };
    let mut themes = vec![
        ResolvedTheme::builtin("light"),
        ResolvedTheme::builtin("dark"),
    ];
    for def in &customs {
        themes.push(ResolvedTheme::resolve(def));
    }
    let notice = match active_id.as_deref() {
        None | Some("light") => None,
        Some(id) => {
            if themes.iter().any(|theme| theme.id == id) {
                None
            } else {
                Some(format!(
                    "Theme \u{201c}{id}\u{201d} is not available; showing Light."
                ))
            }
        }
    };
    let active = match active_id.as_deref() {
        Some(id) => themes
            .iter()
            .find(|theme| theme.id == id)
            .cloned()
            .unwrap_or_else(|| themes[0].clone()),
        None => themes[0].clone(),
    };
    Bundle {
        themes,
        active,
        notice,
    }
}

fn setting_text(store: &Store, key: &str) -> Option<String> {
    store
        .setting(key)
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// The note font the window should use: the active theme's token when it has one (an explicit
/// empty string still counts), otherwise the legacy setting.
pub fn effective_font_family(store: &Store, bundle: &Bundle) -> String {
    match &bundle.active.font_family {
        Some(family) => family.clone(),
        None => setting_text(store, "font_family").unwrap_or_default(),
    }
}

/// Write a font choice where the active theme says it belongs: the legacy setting under a
/// built-in, the theme's own token under a custom theme.
pub fn apply_font(store: &mut Store, name: &str) -> Result<(), String> {
    let name = name.trim().to_string();
    let bundle = resolve_bundle(store);
    if bundle.active.builtin {
        return store
            .set_setting("font_family", &name)
            .map_err(|error| error.to_string());
    }
    let id = bundle.active.id.clone();
    let mut customs = parse_customs(setting_text(store, CUSTOM_THEMES_KEY).as_deref())?;
    for def in customs.iter_mut().filter(|def| def.id == id) {
        def.font_family = Some(name.clone());
    }
    persist_customs(store, &customs)
}

/// Parse the stored custom themes. `None` (no setting yet) is an empty list, not an error; any
/// malformed entry makes the whole value unreadable so the caller can fall back without
/// half-applying it.
pub fn parse_customs(raw: Option<&str>) -> Result<Vec<ThemeDef>, String> {
    let Some(raw) = raw.filter(|text| !text.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    let value: Value =
        serde_json::from_str(raw).map_err(|error| format!("custom themes: {error}"))?;
    let entries = value
        .as_array()
        .ok_or_else(|| "custom themes: not an array".to_string())?;
    let mut defs = Vec::new();
    for entry in entries {
        defs.push(def_from_json(entry, true)?);
    }
    Ok(defs)
}

/// One stored or incoming theme object. With `stored`, an id is required; an editor draft may
/// leave it for the caller to mint.
fn def_from_json(value: &Value, stored: bool) -> Result<ThemeDef, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "a theme is not an object".to_string())?;
    let text = |key: &str| -> String {
        object
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let id = text("id");
    if stored && (id.is_empty() || id == "light" || id == "dark") {
        return Err("a stored theme has a missing or built-in id".to_string());
    }
    if !id.is_empty() && !valid_id(&id) {
        return Err(format!("theme id \u{201c}{id}\u{201d} is not usable"));
    }
    let name = text("name");
    if name.is_empty() {
        return Err("a theme needs a name".to_string());
    }
    let base = text("base");
    if base != "light" && base != "dark" {
        return Err("a theme's base must be light or dark".to_string());
    }
    let density = match text("density").as_str() {
        "" => "comfortable".to_string(),
        value @ ("compact" | "comfortable" | "spacious") => value.to_string(),
        other => return Err(format!("unknown density \u{201c}{other}\u{201d}")),
    };
    let font_family = match object.get("fontFamily") {
        None | Some(Value::Null) => None,
        Some(Value::String(family)) if family.trim().len() <= 120 => {
            Some(family.trim().to_string())
        }
        _ => return Err("a theme's fontFamily must be text".to_string()),
    };
    let mut overrides = Vec::new();
    if let Some(tokens) = object.get("tokens") {
        let tokens = tokens
            .as_object()
            .ok_or_else(|| "a theme's tokens are not an object".to_string())?;
        for (key, value) in tokens {
            if !TOKEN_KEYS.contains(&key.as_str()) {
                continue;
            }
            let hex = value
                .as_str()
                .ok_or_else(|| format!("token {key} is not text"))?;
            let hex = normalize_hex(hex)
                .ok_or_else(|| format!("token {key} is not a six-digit hex colour"))?;
            overrides.push((key.clone(), hex));
        }
    }
    Ok(ThemeDef {
        id,
        name,
        base,
        overrides,
        font_family,
        density,
    })
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn persist_customs(store: &mut Store, customs: &[ThemeDef]) -> Result<(), String> {
    let items: Vec<Value> = customs
        .iter()
        .map(|def| {
            let mut tokens = serde_json::Map::new();
            for (key, value) in &def.overrides {
                tokens.insert(key.clone(), json!(value));
            }
            json!({
                "id": def.id,
                "name": def.name,
                "base": def.base,
                "tokens": Value::Object(tokens),
                "fontFamily": def.font_family,
                "density": def.density,
            })
        })
        .collect();
    store
        .set_setting(CUSTOM_THEMES_KEY, &Value::Array(items).to_string())
        .map_err(|error| error.to_string())
}

/// Save one editor draft: validate it, refuse unreadable text contrast as a backstop to the
/// editor's live check, and upsert it by id. Returns the saved theme's id.
pub fn save_custom(store: &mut Store, draft_json: &str) -> Result<String, String> {
    let value: Value =
        serde_json::from_str(draft_json).map_err(|error| format!("theme draft: {error}"))?;
    let mut def = def_from_json(&value, false)?;
    if def.id == "light" || def.id == "dark" {
        return Err("the built-in themes cannot be overwritten".to_string());
    }
    let resolved = ResolvedTheme::resolve(&def);
    for surface in ["page", "panel"] {
        let ratio = contrast_ratio(&resolved.tokens.text, resolved.tokens.get(surface));
        if ratio < 2.0 {
            return Err(format!(
                "text on {surface} is too weak to read (contrast {ratio:.2}); raise it above 2.0"
            ));
        }
    }
    // A corrupt stored list cannot be merged into; an explicit save replaces it, since the
    // fallback has already told the user it could not be read.
    let mut customs =
        parse_customs(setting_text(store, CUSTOM_THEMES_KEY).as_deref()).unwrap_or_default();
    if def.id.is_empty() {
        let mut counter = customs.len();
        loop {
            def.id = format!("custom-{}", counter + 1);
            if !customs.iter().any(|existing| existing.id == def.id) {
                break;
            }
            counter += 1;
        }
    }
    let id = def.id.clone();
    match customs.iter_mut().find(|existing| existing.id == id) {
        Some(existing) => *existing = def,
        None => customs.push(def),
    }
    persist_customs(store, &customs)?;
    Ok(id)
}

/// Delete one custom theme. Deleting the active theme falls back to Light by writing the well
/// understood `light` id; built-ins cannot be deleted.
pub fn delete_custom(store: &mut Store, id: &str) -> Result<(), String> {
    if id == "light" || id == "dark" {
        return Err("the built-in themes cannot be deleted".to_string());
    }
    let mut customs = parse_customs(setting_text(store, CUSTOM_THEMES_KEY).as_deref())?;
    let before = customs.len();
    customs.retain(|def| def.id != id);
    if customs.len() == before {
        return Err(format!("no custom theme \u{201c}{id}\u{201d}"));
    }
    persist_customs(store, &customs)?;
    if setting_text(store, "theme").as_deref() == Some(id) {
        store
            .set_setting("theme", "light")
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// `#rrggbb` or `rrggbb` to lowercase `#rrggbb`; anything else is not a colour the editor accepts.
pub fn normalize_hex(text: &str) -> Option<String> {
    let bare = text.trim().strip_prefix('#').unwrap_or_else(|| text.trim());
    if bare.len() != 6 || !bare.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", bare.to_lowercase()))
}

fn rgb(text: &str) -> Option<(u8, u8, u8)> {
    let hex = normalize_hex(text)?;
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some((byte(1)?, byte(3)?, byte(5)?))
}

/// Relative luminance in the WCAG sense, on 0 gamma-encoded sRGB values through the standard
/// linearisation. `isDark` is this on the `page` token, below the mid threshold.
pub fn luminance(text: &str) -> f64 {
    let Some((r, g, b)) = rgb(text) else {
        return 0.0;
    };
    let linear = |channel: u8| -> f64 {
        let c = f64::from(channel) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// The WCAG contrast ratio of two hex colours, 1.0 (identical) upward.
pub fn contrast_ratio(a: &str, b: &str) -> f64 {
    let (hi, lo) = (luminance(a), luminance(b));
    let (hi, lo) = if hi >= lo { (hi, lo) } else { (lo, hi) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with(theme: Option<&str>, customs: Option<&str>) -> Store {
        let mut store = Store::open_in_memory().expect("a store");
        if let Some(theme) = theme {
            store.set_setting("theme", theme).expect("the theme");
        }
        if let Some(customs) = customs {
            store
                .set_setting(CUSTOM_THEMES_KEY, customs)
                .expect("the customs");
        }
        store
    }

    // Scenario: custom-themes / The palette has one source in the bridge / Built-in colours unchanged
    #[test]
    fn the_built_ins_keep_the_colours_they_had() {
        let light = ResolvedTheme::builtin("light");
        assert_eq!(light.tokens.page, "#faf9f7");
        assert_eq!(light.tokens.panel, "#f2efe9");
        assert_eq!(light.tokens.text, "#242424");
        assert_eq!(light.tokens.accent, "#3a6ea5");
        assert_eq!(light.tokens.code_keyword, "#3a6ea5");
        assert_eq!(light.tokens.code_string, "#4a7c59");
        assert_eq!(light.tokens.code_comment, "#a39c90");
        assert_eq!(light.tokens.code_number, "#a4443c");
        assert_eq!(light.tokens.highlight, "#f3e6c8");
        let dark = ResolvedTheme::builtin("dark");
        assert_eq!(dark.tokens.page, "#17181a");
        assert_eq!(dark.tokens.text, "#e6e3dc");
        assert_eq!(dark.tokens.accent, "#8fb6e8");
        assert_eq!(dark.tokens.highlight, "#4a3f28");
        // The ink the built-ins render with is the ink they rendered with before.
        let ink = dark.ink();
        assert_eq!(ink.link, "#8fb6e8");
        assert_eq!(ink.keyword, "#8fb6e8");
        assert_eq!(ink.string, "#8fc79c");
        assert_eq!(ink.comment, "#8f8a80");
        assert_eq!(ink.number, "#e0948a");
        assert_eq!(ink.highlight, "#4a3f28");
    }

    // Scenario: custom-themes / A theme is data with a base and inherited tokens / A custom theme inherits untouched tokens
    #[test]
    fn untouched_tokens_inherit_from_the_base() {
        let store = store_with(
            Some("mine"),
            Some(r##"[{"id":"mine","name":"Mine","base":"dark","tokens":{"accent":"#ff0000"}}]"##),
        );
        let bundle = resolve_bundle(&store);
        assert_eq!(bundle.active.id, "mine");
        assert_eq!(bundle.active.tokens.accent, "#ff0000");
        assert_eq!(bundle.active.tokens.page, "#17181a", "page inherits Dark");
        assert_eq!(bundle.active.tokens.text, "#e6e3dc", "text inherits Dark");
        assert!(bundle.notice.is_none());
    }

    // Scenario: custom-themes / A theme is data with a base and inherited tokens / Built-ins are fixed
    #[test]
    fn the_built_ins_cannot_be_saved_over_or_deleted() {
        let mut store = store_with(None, None);
        let draft = r##"{"id":"light","name":"Hijack","base":"light","tokens":{}}"##;
        assert!(save_custom(&mut store, draft).is_err());
        assert!(delete_custom(&mut store, "dark").is_err());
        let bundle = resolve_bundle(&store);
        assert_eq!(
            bundle.themes.len(),
            2,
            "only the built-ins were ever stored"
        );
        assert!(bundle.themes.iter().all(|theme| theme.builtin));
    }

    // Scenario: custom-themes / Themes persist without a schema change / Active custom theme is remembered
    #[test]
    fn a_custom_active_id_resolves_on_reopen() {
        let mut store = store_with(
            None,
            Some(r##"[{"id":"mine","name":"Mine","base":"light","tokens":{"accent":"#123456"}}]"##),
        );
        save_custom(
            &mut store,
            r##"{"id":"mine","name":"Mine","base":"light","tokens":{"accent":"#123456"}}"##,
        )
        .expect("a save");
        store.set_setting("theme", "mine").expect("activate");
        let bundle = resolve_bundle(&store);
        assert_eq!(bundle.active.id, "mine");
        assert_eq!(bundle.active.tokens.accent, "#123456");
    }

    // Scenario: custom-themes / The palette has one source in the bridge / isDark follows the page
    #[test]
    fn is_dark_reads_the_page_luminance() {
        assert!(!ResolvedTheme::builtin("light").is_dark());
        assert!(ResolvedTheme::builtin("dark").is_dark());
        let store = store_with(
            Some("night-page"),
            Some(
                r##"[{"id":"night-page","name":"Night page","base":"light","tokens":{"page":"#101418"}}]"##,
            ),
        );
        let bundle = resolve_bundle(&store);
        assert_eq!(bundle.active.base, "light");
        assert!(
            bundle.active.is_dark(),
            "a dark page is dark whatever the base"
        );
    }

    // Scenario: custom-themes / Density is part of a theme / Changing density
    #[test]
    fn density_presets_have_factors_and_comfortable_is_today() {
        assert_eq!(density_factor("compact"), 0.85);
        assert_eq!(density_factor("comfortable"), 1.0);
        assert_eq!(density_factor("spacious"), 1.15);
        assert_eq!(density_factor("anything-else"), 1.0);
        assert_eq!(ResolvedTheme::builtin("light").density_factor(), 1.0);
    }

    // Scenario: custom-themes / The note font can live inside a theme / Theme font wins over legacy
    // Scenario: custom-themes / The note font can live inside a theme / No theme font uses legacy
    #[test]
    fn the_theme_token_wins_and_absence_uses_legacy() {
        let mut store = store_with(
            Some("mine"),
            Some(r##"[{"id":"mine","name":"Mine","base":"light","fontFamily":"Serif One"}]"##),
        );
        store
            .set_setting("font_family", "Legacy Sans")
            .expect("legacy");
        let bundle = resolve_bundle(&store);
        assert_eq!(
            effective_font_family(&store, &bundle),
            "Serif One",
            "the theme token wins over the legacy setting"
        );
        store.set_setting("theme", "light").expect("builtin");
        let bundle = resolve_bundle(&store);
        assert_eq!(
            effective_font_family(&store, &bundle),
            "Legacy Sans",
            "no token means the legacy setting rules"
        );
    }

    // Scenario: custom-themes / The note font can live inside a theme / Font picker follows the active kind
    #[test]
    fn a_font_choice_writes_where_the_active_theme_says() {
        let mut store = store_with(
            Some("mine"),
            Some(r##"[{"id":"mine","name":"Mine","base":"light"}]"##),
        );
        store.set_setting("font_family", "Legacy").expect("legacy");
        apply_font(&mut store, "Theme Face").expect("apply under a custom theme");
        assert_eq!(
            setting_text(&store, "font_family").as_deref(),
            Some("Legacy"),
            "the legacy setting is untouched under a custom theme"
        );
        let bundle = resolve_bundle(&store);
        assert_eq!(bundle.active.font_family.as_deref(), Some("Theme Face"));

        store.set_setting("theme", "dark").expect("builtin");
        apply_font(&mut store, "Built-in Face").expect("apply under a built-in");
        assert_eq!(
            setting_text(&store, "font_family").as_deref(),
            Some("Built-in Face"),
            "a built-in active theme writes the legacy setting"
        );
    }

    // Scenario: custom-themes / Weak contrast warns and very weak contrast blocks saving / Contrast blocking a save
    #[test]
    fn saving_refuses_text_that_disappears_on_its_surfaces() {
        let mut store = store_with(None, None);
        // Light text on the light page is near ratio 1: blocked.
        let washed =
            r##"{"id":"washed","name":"Washed","base":"light","tokens":{"text":"#faf9f7"}}"##;
        assert!(
            save_custom(&mut store, washed).is_err(),
            "text equal to the page cannot be saved"
        );
        assert!(
            setting_text(&store, CUSTOM_THEMES_KEY).is_none(),
            "a refused save stores nothing"
        );
        // A merely weak colour (ratio above 2.0) is the editor's warning, not this refusal.
        let weak = r##"{"id":"weak","name":"Weak","base":"light","tokens":{"text":"#8a857c"}}"##;
        assert!(contrast_ratio("#8a857c", "#faf9f7") >= 2.0);
        save_custom(&mut store, weak).expect("a weak but readable theme saves");
    }

    // Scenario: custom-themes / A broken theme setting falls back to Light / Unknown active id
    #[test]
    fn an_unknown_active_id_falls_back_to_light_and_keeps_the_stored_id() {
        let store = store_with(Some("no-such-theme"), None);
        let bundle = resolve_bundle(&store);
        assert_eq!(bundle.active.id, "light");
        assert!(
            bundle.notice.is_some(),
            "the fallback is named: {:?}",
            bundle.notice
        );
        assert_eq!(
            setting_text(&store, "theme").as_deref(),
            Some("no-such-theme"),
            "resolution never writes the fallback back"
        );
    }

    // Scenario: custom-themes / A broken theme setting falls back to Light / Corrupt JSON fallback
    #[test]
    fn corrupt_custom_json_falls_back_to_light_and_keeps_what_is_stored() {
        let store = store_with(Some("mine"), Some("{not json"));
        let bundle = resolve_bundle(&store);
        assert_eq!(bundle.active.id, "light");
        assert!(bundle.notice.is_some());
        assert_eq!(
            setting_text(&store, CUSTOM_THEMES_KEY).as_deref(),
            Some("{not json"),
            "the corrupt value is left exactly as stored"
        );
        // Resolving again gives the same fallback: no error, no half-applied list.
        let again = resolve_bundle(&store);
        assert_eq!(again.active.id, "light");
        assert_eq!(again.themes.len(), 2);
    }
}
