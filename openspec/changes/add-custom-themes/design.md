# Design

## Context

Today the theme is two hardcoded tables: the 21 colour roles in `main.qml` (keyed by
`journal.theme === "dark"`), the `INK_LIGHT`/`INK_DARK` constants in the bridge for rendered HTML,
and a third copy inside `diagram.rs` for mermaid SVGs. The board picks card colours by a light/dark
bool in `web/src/scene.ts`. The store already keeps `theme` and `font_family` in the `setting`
table, and `Store::setting`/`set_setting` is the generic API. The font picker in APPEARANCE is the
pattern to reuse for theme picking.

See `proposal.md` for motivation and `specs/custom-themes/spec.md` for the behavior.

## Goals / Non-Goals

**Goals:**

- One resolved palette table, owned by the bridge, that every surface (QML, HTML, diagrams, board)
  derives from.
- Custom themes as data through the existing setting table — no schema migration in v1.
- Density and font inside the theme, with today's behaviour unchanged for the built-ins.
- The smallest QML and bridge change that satisfies the scenarios.

**Non-Goals:**

- Theme files (import/export), wallpapers, board density, a core `ThemeRecord`.
- Touching `markdown.rs`: sizes and colours stay out of core.

## Decisions

### A theme is a base plus overrides, resolved in the bridge

Built-ins `light` and `dark` are constant token tables in the bridge, pixel-identical to the roles
`main.qml` hardcodes today (plus the five new tokens seeded from today's HTML ink: `highlight` is
the current highlight, `codeKeyword`/`codeString`/`codeNumber` are today's ink colours, and
`codeComment` is today's comment colour). A custom theme stores only its overrides; resolution
starts from its base table and applies them, so an untouched token inherits — and if a built-in is
ever retuned, customs follow. `onMarker` (white in both built-ins) is part of the table.

Density presets map to factors: Compact 0.85, Comfortable 1.0, Spacious 1.15. Built-ins are
Comfortable, so they render pixel-identical. In QML every hardcoded `pixelSize`, padding, spacing,
and radius becomes the constant through the factor (`root.scaled(n)` rounds for `pixelSize`;
spacing/radius/padding multiply as reals). Multiplied constants only — never a width anchored from
its own `x`, which is the binding loop `lognotes-qt/SPEC.md` warns about. Row heights and widths
stay as they are; the editor's implicit height already follows its font size.

### Persistence: two setting keys, no migration

The active id stays in `theme` (`light`/`dark` still valid). Custom themes are one JSON array in a
new setting key, `custom_themes`. The bridge resolves on every snapshot and exposes one `themes`
JSON property: every theme (built-ins first) with its resolved tokens, `isDark`, density and
factor, font token, and whether it is built-in. QML finds the active theme by `journal.theme` in
that list. Switching writes the `theme` setting outside app undo, exactly like `apply_theme` today.

### Font routing stays in the worker

`journal.font_family` becomes the *effective* family: the active custom theme's `fontFamily` token
when present (including an explicit empty = app default), otherwise the legacy `font_family`
setting. The existing `apply_font_family` invokable keeps its name; the worker routes the write —
legacy setting for a built-in active theme, the theme's token for a custom one. Not-installed
fallback stays in QML (`fontInstalled`), untouched.

### One ink derivation, and diagrams keyed by palette

The bridge builds `markdown::Ink` from the resolved palette each time it renders: link and keyword
from `accent`/`codeKeyword`, string from `codeString`, comment from `codeComment` (today's values
made this equal to the old constants for built-ins), number from `codeNumber`, highlight from
`highlight`. For the built-ins this is byte-identical to `INK_LIGHT`/`INK_DARK`. Diagrams take
background/text/line from `page`/`text`/`textFaint`, and the cache key hashes the whole resolved
palette (the fingerprint) plus the fence code, so a theme switch can redraw and two themes never
share a file.

### `isDark` comes from the `page` token's luminance

Computed in the bridge from the resolved `page` colour. It feeds `apply_window_theme` (DWM) and the
board's Excalidraw enum. A light-based custom theme with a dark page is dark to the OS and the
canvas, which is what the user sees.

### Board: colour only, new cards only

`lognotesTheme` and `lognotesInit` take `{palette, isDark}`. The controller keeps the palette for
`createBlockElement`, which now takes stroke from `border` and background from `panel` instead of
bool-chosen hex. Nothing recolours elements already in a document. Density never reaches the web
view: card size stays 280×180.

### Picker and editor reuse the font picker's shape

The picker is an anchored panel above the sidebar footer (the quick picker `Ctrl+Shift+T` also
opens): filter field, list rows with a small preview swatch built from the row's own tokens, an
accent bar on the active row, and an Edit button on custom rows — the font picker's delegate
pattern. Settings APPEARANCE gets a Theme row (name + Change) and New theme. The editor is a
sub-view of the Settings page (main settings hidden while open), with grouped token rows:
swatch (opens `ColorDialog`), plain label, hex field, "inherited" marker, and per-token reset.
The preview is built from real QML components coloured by the draft tokens at the draft density.
Esc with changes opens a `ThemedDialog` confirmation; clean Esc just leaves.

Contrast: relative luminance ratios are computed live in QML for text on page and panel (blocking
below 2.0) and a short warning list for weaker pairs (textMuted/faint/ghost and code tokens on
page below 4.5). The bridge re-validates the blocking rule on save as a backstop.

### Fallback never writes

Unknown active id or unparseable `custom_themes` JSON resolves to Light in memory with a notice on
the notes line. Resolution is read-only: nothing is written back, so the stored value survives to
be fixed or to fail loudly later. The window still opens on the journal — this is not the
open-error pane, which is only for a store that cannot open at all.

## Risks / Trade-offs

- **Density multiplies many small constants** -> at Comfortable (1.0) every value is today's, so the
  built-ins and the live test at default density are unchanged; Compact/Spacious only need to stay
  legible, which the screenshots check.
- **The themes JSON rides on every snapshot** -> 26 tokens × a handful of themes is a few hundred
  bytes parsed once per model reset; the rows themselves dwarf it.
- **A light theme with a dark page flips DWM/Excalidraw dark** -> intended: `isDark` is the page's
  luminance, and the editor preview shows exactly that pairing.
- **Corrupt JSON is preserved, not repaired** -> the user keeps a broken value until they save a
  theme or pick a built-in; the notice says the theme fell back, and switching writes a valid id.

## Migration Plan

1. Bridge palette + resolution + `themes` property, ink/diagram derivation, fallback notice.
2. QML palette from data, density scaling, Theme row, picker, editor.
3. Web object theme and palette card colours; rebuild `web/dist`.
4. Living specs, `lognotes-qt/SPEC.md`, `architecture.md`, live-test scenarios.

Rollback: the old binary reads `theme`/`font_family` as before and ignores `custom_themes`.
