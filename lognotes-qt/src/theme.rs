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

/// Sepia, the fancy light built-in (Liberation Serif).
fn sepia_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#f6efe3"),
        panel: t("#efe5d0"),
        rule: t("#e6d9bd"),
        border: t("#d6c298"),
        hover: t("#eadfc6"),
        chip_bg: t("#eee2c8"),
        scrim: t("#4a3a24"),
        text: t("#2e2620"),
        text_muted: t("#63503a"),
        text_faint: t("#937f63"),
        text_ghost: t("#a79473"),
        accent: t("#9a5b2e"),
        accent_bg: t("#f1dfc9"),
        danger: t("#9d3b34"),
        danger_bg: t("#f5e0da"),
        danger_text: t("#7c2d28"),
        success: t("#5f7248"),
        success_bg: t("#e8ecd8"),
        warning: t("#a8792a"),
        warning_bg: t("#f5e8cd"),
        marker_idle: t("#dfd0b0"),
        on_marker: t("#ffffff"),
        highlight: t("#eed9a8"),
        code_keyword: t("#9a5b2e"),
        code_string: t("#68784a"),
        code_comment: t("#a08a68"),
        code_number: t("#b45a28"),
    }
}

/// Sakura, the fancy light built-in (iA Writer Duospace).
fn sakura_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#fdf3f5"),
        panel: t("#f9e7ed"),
        rule: t("#f1d7e1"),
        border: t("#e2b7c9"),
        hover: t("#f6dfea"),
        chip_bg: t("#fae8ef"),
        scrim: t("#59303f"),
        text: t("#392430"),
        text_muted: t("#714f60"),
        text_faint: t("#a27f91"),
        text_ghost: t("#b596a6"),
        accent: t("#ad3759"),
        accent_bg: t("#f8dbe5"),
        danger: t("#a83a3a"),
        danger_bg: t("#f8e1e1"),
        danger_text: t("#832e2e"),
        success: t("#5d7d4f"),
        success_bg: t("#e6efdc"),
        warning: t("#ac7a2e"),
        warning_bg: t("#f8ecd2"),
        marker_idle: t("#efd3dd"),
        on_marker: t("#ffffff"),
        highlight: t("#f6d9bd"),
        code_keyword: t("#ad3759"),
        code_string: t("#6d8a52"),
        code_comment: t("#ae8a9c"),
        code_number: t("#c06a2c"),
    }
}

/// Nord, the fancy dark built-in (Liberation Sans).
fn nord_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#2e3440"),
        panel: t("#3b4252"),
        rule: t("#434c5e"),
        border: t("#505a6e"),
        hover: t("#434c5e"),
        chip_bg: t("#40495c"),
        scrim: t("#1b1f28"),
        text: t("#d8dee9"),
        text_muted: t("#aeb8cc"),
        text_faint: t("#8d99b3"),
        text_ghost: t("#7d8aa3"),
        accent: t("#81a1c1"),
        accent_bg: t("#3d4a63"),
        danger: t("#bf616a"),
        danger_bg: t("#4b3238"),
        danger_text: t("#e2a3ab"),
        success: t("#a3be8c"),
        success_bg: t("#3a4633"),
        warning: t("#ebcb8b"),
        warning_bg: t("#4d4230"),
        marker_idle: t("#4c566a"),
        on_marker: t("#ffffff"),
        highlight: t("#4c566a"),
        code_keyword: t("#81a1c1"),
        code_string: t("#a3be8c"),
        code_comment: t("#7d8aa5"),
        code_number: t("#b48ead"),
    }
}

/// Forest, the fancy dark built-in (Noto Serif).
fn forest_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#141f19"),
        panel: t("#1c2a22"),
        rule: t("#25382e"),
        border: t("#324a3c"),
        hover: t("#22352a"),
        chip_bg: t("#213329"),
        scrim: t("#050807"),
        text: t("#dfead9"),
        text_muted: t("#a9bda6"),
        text_faint: t("#7f957f"),
        text_ghost: t("#6d8570"),
        accent: t("#9ccc8f"),
        accent_bg: t("#274434"),
        danger: t("#df8a76"),
        danger_bg: t("#3f2a24"),
        danger_text: t("#eeb0a2"),
        success: t("#a8d08d"),
        success_bg: t("#2c3d24"),
        warning: t("#d9b36c"),
        warning_bg: t("#40351f"),
        marker_idle: t("#2b4034"),
        on_marker: t("#ffffff"),
        highlight: t("#4d4423"),
        code_keyword: t("#9ccc8f"),
        code_string: t("#d8c98a"),
        code_comment: t("#7c9478"),
        code_number: t("#e0a370"),
    }
}

/// Tokyo Night, the fancy dark built-in (JetBrainsMono Nerd Font).
fn tokyo_night_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#1a1b26"),
        panel: t("#24283b"),
        rule: t("#292e42"),
        border: t("#414868"),
        hover: t("#292e42"),
        chip_bg: t("#24283b"),
        scrim: t("#0e0e14"),
        text: t("#c0caf5"),
        text_muted: t("#a9b1d6"),
        text_faint: t("#6f7aa8"),
        text_ghost: t("#565f89"),
        accent: t("#7aa2f7"),
        accent_bg: t("#27334f"),
        danger: t("#f7768e"),
        danger_bg: t("#3d2733"),
        danger_text: t("#ff9db0"),
        success: t("#9ece6a"),
        success_bg: t("#2f3d26"),
        warning: t("#e0af68"),
        warning_bg: t("#453622"),
        marker_idle: t("#292e42"),
        on_marker: t("#ffffff"),
        highlight: t("#3b4261"),
        code_keyword: t("#bb9af7"),
        code_string: t("#9ece6a"),
        code_comment: t("#565f89"),
        code_number: t("#ff9e64"),
    }
}

/// Catppuccin, the fancy dark built-in (iA Writer Mono S).
fn catppuccin_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#1e1e2e"),
        panel: t("#26263a"),
        rule: t("#313244"),
        border: t("#45475a"),
        hover: t("#313244"),
        chip_bg: t("#2b2b3f"),
        scrim: t("#11111b"),
        text: t("#cdd6f4"),
        text_muted: t("#bac2de"),
        text_faint: t("#a6adc8"),
        text_ghost: t("#7f849c"),
        accent: t("#89b4fa"),
        accent_bg: t("#37415f"),
        danger: t("#f38ba8"),
        danger_bg: t("#4a2e3c"),
        danger_text: t("#f5b3c8"),
        success: t("#a6e3a1"),
        success_bg: t("#2f4430"),
        warning: t("#f9e2af"),
        warning_bg: t("#4a3f2a"),
        marker_idle: t("#45475a"),
        on_marker: t("#1e1e2e"),
        highlight: t("#45475a"),
        code_keyword: t("#cba6f7"),
        code_string: t("#a6e3a1"),
        code_comment: t("#7f849c"),
        code_number: t("#fab387"),
    }
}

/// Rose Pine, the fancy light built-in (iA Writer Quattro S).
fn rose_pine_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#faf4ed"),
        panel: t("#f2e9e1"),
        rule: t("#e9e2d8"),
        border: t("#cecacd"),
        hover: t("#f0e8dd"),
        chip_bg: t("#efe8e0"),
        scrim: t("#575279"),
        text: t("#575279"),
        text_muted: t("#6e6a86"),
        text_faint: t("#9893a5"),
        text_ghost: t("#aaa3b5"),
        accent: t("#3a7381"),
        accent_bg: t("#dfe9e7"),
        danger: t("#b4637a"),
        danger_bg: t("#f3dde2"),
        danger_text: t("#96526a"),
        success: t("#68866a"),
        success_bg: t("#e3ebdd"),
        warning: t("#a8742a"),
        warning_bg: t("#f9ecd4"),
        marker_idle: t("#e7e0d8"),
        on_marker: t("#ffffff"),
        highlight: t("#e5d9c8"),
        code_keyword: t("#907aa9"),
        code_string: t("#286983"),
        code_comment: t("#9893a5"),
        code_number: t("#c26a45"),
    }
}

/// Leonida Sunset, the fancy dark built-in (Adwaita Sans): a neon sunset over midnight violet.
fn leonida_sunset_tokens() -> Tokens {
    let t = |v: &str| v.to_string();
    Tokens {
        page: t("#160a2b"),
        panel: t("#241045"),
        rule: t("#2e1657"),
        border: t("#4a2b66"),
        hover: t("#2c1452"),
        chip_bg: t("#2a1250"),
        scrim: t("#090314"),
        text: t("#f7ecf6"),
        text_muted: t("#d9c8e4"),
        text_faint: t("#9b86ba"),
        text_ghost: t("#8b7aa8"),
        accent: t("#ff5da2"),
        accent_bg: t("#451d66"),
        danger: t("#ff4d6d"),
        danger_bg: t("#4a1f33"),
        danger_text: t("#ffa3b8"),
        success: t("#3ddc97"),
        success_bg: t("#14402f"),
        warning: t("#ffd166"),
        warning_bg: t("#4a3a17"),
        marker_idle: t("#451d66"),
        on_marker: t("#2b0a33"),
        highlight: t("#571f73"),
        code_keyword: t("#d96bff"),
        code_string: t("#ffd166"),
        code_comment: t("#8b7aa8"),
        code_number: t("#ff8f4d"),
    }
}

/// The eight fancy built-in ids in picker order: alphabetical by display name.
pub const FANCY_BUILTIN_IDS: [&str; 8] = [
    "catppuccin",
    "forest",
    "leonida-sunset",
    "nord",
    "rose-pine",
    "sakura",
    "sepia",
    "tokyo-night",
];

/// Whether an id names one of the ten built-ins.
pub fn is_builtin_id(id: &str) -> bool {
    id == "light" || id == "dark" || FANCY_BUILTIN_IDS.contains(&id)
}

/// The display name of a built-in id; an unknown id reads as Light, the fallback theme.
pub fn builtin_name(id: &str) -> &'static str {
    match id {
        "dark" => "Dark",
        "sepia" => "Sepia",
        "sakura" => "Sakura",
        "nord" => "Nord",
        "forest" => "Forest",
        "tokyo-night" => "Tokyo Night",
        "catppuccin" => "Catppuccin",
        "rose-pine" => "Rose Pine",
        "leonida-sunset" => "Leonida Sunset",
        _ => "Light",
    }
}

/// The token table of a built-in id, with Light as the fallback for an unknown id. The one place
/// resolution and the GUI-side rebuild take a base's colours from.
pub fn builtin_tokens(id: &str) -> Tokens {
    match id {
        "dark" => dark_tokens(),
        "sepia" => sepia_tokens(),
        "sakura" => sakura_tokens(),
        "nord" => nord_tokens(),
        "forest" => forest_tokens(),
        "tokyo-night" => tokyo_night_tokens(),
        "catppuccin" => catppuccin_tokens(),
        "rose-pine" => rose_pine_tokens(),
        "leonida-sunset" => leonida_sunset_tokens(),
        _ => light_tokens(),
    }
}

/// The preset note-font family a fancy built-in writes to the legacy setting when it is activated.
/// Light and Dark carry none, and neither do custom themes.
pub fn preset_font_family(id: &str) -> Option<&'static str> {
    match id {
        "sepia" => Some("Liberation Serif"),
        "sakura" => Some("iA Writer Duospace"),
        "nord" => Some("Liberation Sans"),
        "forest" => Some("Noto Serif"),
        "tokyo-night" => Some("JetBrainsMono Nerd Font"),
        "catppuccin" => Some("iA Writer Mono S"),
        "rose-pine" => Some("iA Writer Quattro S"),
        "leonida-sunset" => Some("Adwaita Sans"),
        _ => None,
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
        ResolvedTheme {
            id: id.to_string(),
            name: builtin_name(id).to_string(),
            base: id.to_string(),
            builtin: true,
            tokens: builtin_tokens(id),
            // A fancy built-in's preset font is applied on activation to the legacy setting, not
            // carried as a token, so the font picker can still change it afterwards.
            font_family: None,
            density: "comfortable".to_string(),
            overrides: Vec::new(),
        }
    }

    fn resolve(def: &ThemeDef) -> ResolvedTheme {
        let mut tokens = builtin_tokens(&def.base);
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

/// The ten built-ins and every stored custom theme, in picker order, with the active one resolved
/// and any fallback named. Fallback is in-memory only: resolution never writes, so a broken stored
/// value survives.
#[derive(Clone, Debug)]
pub struct Bundle {
    pub themes: Vec<ResolvedTheme>,
    pub active: ResolvedTheme,
    pub notice: Option<String>,
}

/// Every built-in in picker order without any custom theme: Light, Dark, then the fancy eight
/// alphabetical by name.
fn builtin_themes() -> Vec<ResolvedTheme> {
    let mut themes = vec![
        ResolvedTheme::builtin("light"),
        ResolvedTheme::builtin("dark"),
    ];
    for id in FANCY_BUILTIN_IDS {
        themes.push(ResolvedTheme::builtin(id));
    }
    themes
}

impl Bundle {
    pub fn builtins_only() -> Bundle {
        let themes = builtin_themes();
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
        let mut tokens = builtin_tokens(&text("base"));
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
    // Picker order: Light, Dark, the custom themes, then the fancy built-ins alphabetical.
    let mut themes = vec![
        ResolvedTheme::builtin("light"),
        ResolvedTheme::builtin("dark"),
    ];
    for def in &customs {
        themes.push(ResolvedTheme::resolve(def));
    }
    for id in FANCY_BUILTIN_IDS {
        themes.push(ResolvedTheme::builtin(id));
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

/// Activate a theme by id: record it in `theme`, and for a fancy built-in also write its preset
/// font family to the legacy setting through [`apply_font`], the path the font picker writes.
/// Light and Dark carry no preset, so activating them never touches the legacy setting; a custom
/// theme's own font token keeps ruling over it.
pub fn activate_theme(store: &mut Store, name: &str) -> Result<(), String> {
    let name = name.trim().to_string();
    store
        .set_setting("theme", &name)
        .map_err(|error| error.to_string())?;
    if let Some(family) = preset_font_family(&name) {
        apply_font(store, family)?;
    }
    Ok(())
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
    if stored && (id.is_empty() || is_builtin_id(&id)) {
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
    if !is_builtin_id(&base) {
        return Err("a theme's base must be a built-in theme".to_string());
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
    if is_builtin_id(&def.id) {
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
    if is_builtin_id(id) {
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
        // Every other role is pinned too: one changed hex in Light or Dark fails here.
        let expected_light: [(&str, &str); 27] = [
            ("page", "#faf9f7"),
            ("panel", "#f2efe9"),
            ("rule", "#ece7de"),
            ("border", "#ddd8ce"),
            ("hover", "#ece7de"),
            ("chipBg", "#eeeae2"),
            ("scrim", "#3c3223"),
            ("text", "#242424"),
            ("textMuted", "#5b5b5b"),
            ("textFaint", "#8a857c"),
            ("textGhost", "#a39c90"),
            ("accent", "#3a6ea5"),
            ("accentBg", "#e8eff7"),
            ("danger", "#a4443c"),
            ("dangerBg", "#f7e6e4"),
            ("dangerText", "#7a3a3a"),
            ("success", "#4a7c59"),
            ("successBg", "#e4f0e7"),
            ("warning", "#b07d3a"),
            ("warningBg", "#f5ebd9"),
            ("markerIdle", "#e4e0d8"),
            ("onMarker", "#ffffff"),
            ("highlight", "#f3e6c8"),
            ("codeKeyword", "#3a6ea5"),
            ("codeString", "#4a7c59"),
            ("codeComment", "#a39c90"),
            ("codeNumber", "#a4443c"),
        ];
        for (key, hex) in expected_light {
            assert_eq!(light.tokens.get(key), hex, "Light {key}");
        }
        let expected_dark: [(&str, &str); 27] = [
            ("page", "#17181a"),
            ("panel", "#1f2124"),
            ("rule", "#2c2f33"),
            ("border", "#34383d"),
            ("hover", "#26292d"),
            ("chipBg", "#25282c"),
            ("scrim", "#000000"),
            ("text", "#e6e3dc"),
            ("textMuted", "#b8b2a6"),
            ("textFaint", "#a39c90"),
            ("textGhost", "#8f8a80"),
            ("accent", "#8fb6e8"),
            ("accentBg", "#253347"),
            ("danger", "#e0948a"),
            ("dangerBg", "#3d2624"),
            ("dangerText", "#e8b0a8"),
            ("success", "#8fc79c"),
            ("successBg", "#223829"),
            ("warning", "#d8b076"),
            ("warningBg", "#3b3020"),
            ("markerIdle", "#3a3f45"),
            ("onMarker", "#ffffff"),
            ("highlight", "#4a3f28"),
            ("codeKeyword", "#8fb6e8"),
            ("codeString", "#8fc79c"),
            ("codeComment", "#8f8a80"),
            ("codeNumber", "#e0948a"),
        ];
        for (key, hex) in expected_dark {
            assert_eq!(dark.tokens.get(key), hex, "Dark {key}");
        }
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
        let fancy_draft = r##"{"id":"nord","name":"Hijack","base":"nord","tokens":{}}"##;
        assert!(save_custom(&mut store, fancy_draft).is_err());
        assert!(delete_custom(&mut store, "dark").is_err());
        assert!(delete_custom(&mut store, "sepia").is_err());
        let bundle = resolve_bundle(&store);
        assert_eq!(
            bundle.themes.len(),
            10,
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
        assert_eq!(again.themes.len(), 10);
    }

    // Scenario: custom-themes / The palette has one source in the bridge / Fancy built-ins are complete and readable
    #[test]
    fn fancy_palettes_are_complete_and_readable() {
        let fancy: [(&str, bool); 8] = [
            ("sepia", false),
            ("sakura", false),
            ("nord", true),
            ("forest", true),
            ("tokyo-night", true),
            ("catppuccin", true),
            ("rose-pine", false),
            ("leonida-sunset", true),
        ];
        for (id, dark) in fancy {
            let theme = ResolvedTheme::builtin(id);
            assert_eq!(theme.is_dark(), dark, "{id} isDark");
            assert_eq!(theme.density, "comfortable", "{id} density");
            for key in TOKEN_KEYS {
                let hex = theme.tokens.get(key);
                assert_eq!(
                    normalize_hex(hex).as_deref(),
                    Some(hex),
                    "{id} {key} is a valid hex colour"
                );
            }
            let text_ratio = contrast_ratio(&theme.tokens.text, &theme.tokens.page);
            assert!(text_ratio >= 4.5, "{id} text on page is {text_ratio:.2}");
            let accent_ratio = contrast_ratio(&theme.tokens.accent, &theme.tokens.page);
            assert!(
                accent_ratio >= 4.5,
                "{id} accent on page is {accent_ratio:.2}"
            );
        }
        // The GUI-side rebuild takes the same table, with Light for an unknown id.
        let rebuilt = active_from_json(&builtins_json(), "nord");
        assert_eq!(rebuilt.tokens.page, "#2e3440");
        assert_eq!(builtin_tokens("no-such-builtin"), light_tokens());
        assert_eq!(builtin_tokens("nord"), nord_tokens());
    }

    // Scenario: custom-themes / The note font can live inside a theme / Activating Tokyo Night writes its preset font
    #[test]
    fn activating_a_fancy_theme_writes_only_its_preset_font() {
        let presets: [(&str, &str); 8] = [
            ("sepia", "Liberation Serif"),
            ("sakura", "iA Writer Duospace"),
            ("nord", "Liberation Sans"),
            ("forest", "Noto Serif"),
            ("tokyo-night", "JetBrainsMono Nerd Font"),
            ("catppuccin", "iA Writer Mono S"),
            ("rose-pine", "iA Writer Quattro S"),
            ("leonida-sunset", "Adwaita Sans"),
        ];
        let mut store = store_with(None, None);
        for (id, family) in presets {
            activate_theme(&mut store, id).expect("activate a fancy built-in");
            assert_eq!(
                setting_text(&store, "theme").as_deref(),
                Some(id),
                "{id} is the active id"
            );
            assert_eq!(
                setting_text(&store, "font_family").as_deref(),
                Some(family),
                "{id} writes its preset font"
            );
            let bundle = resolve_bundle(&store);
            assert_eq!(
                effective_font_family(&store, &bundle),
                family,
                "{id} notes take its preset family"
            );
        }
        // Light and Dark carry no preset: activating either leaves the legacy setting alone.
        for id in ["light", "dark"] {
            store
                .set_setting("font_family", "Sentinel Sans")
                .expect("the sentinel");
            activate_theme(&mut store, id).expect("activate a plain built-in");
            assert_eq!(
                setting_text(&store, "font_family").as_deref(),
                Some("Sentinel Sans"),
                "activating {id} never touches the legacy setting"
            );
        }
    }

    // Scenario: custom-themes / The note font can live inside a theme / Activating Tokyo Night writes its preset font
    // Scenario: custom-themes / The note font can live inside a theme / The font picker can change a fancy theme's font after activation
    // Scenario: custom-themes / The note font can live inside a theme / Activating Light does not erase the written font
    #[test]
    fn tokyo_night_activation_picker_change_and_light() {
        let mut store = store_with(None, None);
        store
            .set_setting("font_family", "Before Sans")
            .expect("the prior font");
        activate_theme(&mut store, "tokyo-night").expect("activate Tokyo Night");
        assert_eq!(
            setting_text(&store, "font_family").as_deref(),
            Some("JetBrainsMono Nerd Font")
        );
        let bundle = resolve_bundle(&store);
        assert_eq!(
            effective_font_family(&store, &bundle),
            "JetBrainsMono Nerd Font",
            "the notes change family on activation"
        );
        // The picker writes the legacy setting under any built-in, fancy included.
        apply_font(&mut store, "Picked Face").expect("pick a font under Tokyo Night");
        assert_eq!(
            setting_text(&store, "font_family").as_deref(),
            Some("Picked Face"),
            "the picked font sticks without reactivating"
        );
        let bundle = resolve_bundle(&store);
        assert_eq!(effective_font_family(&store, &bundle), "Picked Face");
        // Reactivating reapplies the preset.
        activate_theme(&mut store, "tokyo-night").expect("reactivate Tokyo Night");
        assert_eq!(
            setting_text(&store, "font_family").as_deref(),
            Some("JetBrainsMono Nerd Font")
        );
        // Light has no preset and does not erase what Tokyo Night wrote.
        activate_theme(&mut store, "light").expect("activate Light");
        assert_eq!(
            setting_text(&store, "font_family").as_deref(),
            Some("JetBrainsMono Nerd Font"),
            "activating Light keeps the written font"
        );
    }

    // Scenario: custom-themes / A theme is data with a base and inherited tokens / A custom theme inherits from a fancy built-in
    #[test]
    fn a_custom_theme_inherits_from_nord() {
        let mut store = store_with(None, None);
        save_custom(
            &mut store,
            r##"{"id":"mine","name":"Mine","base":"nord","tokens":{"accent":"#ff0000"}}"##,
        )
        .expect("a Nord-based draft saves");
        store.set_setting("theme", "mine").expect("activate");
        let bundle = resolve_bundle(&store);
        assert_eq!(bundle.active.id, "mine");
        assert_eq!(bundle.active.base, "nord");
        assert_eq!(bundle.active.tokens.accent, "#ff0000");
        assert_eq!(bundle.active.tokens.page, "#2e3440", "page inherits Nord");
        assert_eq!(bundle.active.tokens.text, "#d8dee9", "text inherits Nord");
        assert!(bundle.active.is_dark(), "a Nord-based custom is dark");
        assert!(bundle.notice.is_none());
    }

    // Scenario: custom-themes / Choosing and editing themes in the window / Picker lists custom themes before the fancy built-ins
    #[test]
    fn the_bundle_lists_customs_before_the_fancy_built_ins() {
        let store = store_with(
            Some("light"),
            Some(r##"[{"id":"mine","name":"Mine","base":"nord","tokens":{}}]"##),
        );
        let bundle = resolve_bundle(&store);
        let ids: Vec<&str> = bundle
            .themes
            .iter()
            .map(|theme| theme.id.as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "light",
                "dark",
                "mine",
                "catppuccin",
                "forest",
                "leonida-sunset",
                "nord",
                "rose-pine",
                "sakura",
                "sepia",
                "tokyo-night",
            ]
        );
    }
}
