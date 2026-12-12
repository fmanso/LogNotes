# Proposal

## Why

The window has exactly two themes, hardcoded as hex in `main.qml`, and the note font and sizes are
separate one-off settings. A person who wants a calmer cream, a larger line height, or a serif they
can read all day has to ask the code instead of the app. Colour, font, and density belong together in
one thing a theme already is: the look of the window. Making a theme data lets the user duplicate a
base, change a few colours, and switch — without a schema migration, a settings file, or a second
palette hidden in the board.

## What Changes

- A theme is data: `id`, `name`, a light or dark base, optional token overrides, an optional
  `fontFamily`, and a density preset (`Compact`, `Comfortable`, `Spacious`). The built-ins `light`
  and `dark` stay pixel-identical to today, are not editable, and are not deletable. A custom theme
  duplicates a base and overrides tokens; untouched tokens inherit from the base.
- Persistence needs no schema change. The active id stays in the existing `theme` setting (so
  `light`/`dark` values keep working), and custom themes are stored as one JSON value in a new
  setting key through the generic setting API core already exposes. Switching theme stays outside
  app undo, like the font today.
- The resolved palette has a single source in the `lognotes-qt` bridge, exposed to QML as data.
  `main.qml` stops hardcoding the 21 roles. `isDark` is derived by luminance of `page` and feeds the
  Windows DWM bool and the Excalidraw light/dark enum. New tokens: `highlight`, `codeKeyword`,
  `codeString`, `codeComment`, `codeNumber`. HTML and diagram colours derive from the resolved
  palette, and the diagram cache key includes a palette fingerprint.
- Density scales main-window sizes in QML through the theme factor: every hardcoded `pixelSize`,
  padding, spacing, and radius becomes the current value through the factor. The board is out of
  density in v1 — its 280×180 cards persist inside the Excalidraw document and do not scale.
  `markdown.rs` is untouched: core returns style flags, sizes live in QML delegates.
- The note font can live inside a theme. A theme without a `fontFamily` token keeps today's legacy
  `font_family` setting. A family that is not installed falls back to the app font and the row says
  "not installed", as today. The APPEARANCE font picker keeps working and routes by the active
  theme kind.
- Settings APPEARANCE gains a Theme row: Change opens a filterable picker with a per-row preview in
  the font picker's style, plus New theme and Edit for custom themes. The editor is a sub-view of
  the Settings page with name, font, density, grouped tokens (Surfaces, Text, States, Code), hex
  fields, swatches with `ColorDialog`, an inherited marker with per-token reset, and a preview from
  real components. Esc with changes asks first. Contrast validation warns on weak pairs live and
  blocks saving only when text on page or panel falls below ratio 2.0.
- The sidebar footer shows the active theme name with an icon derived from `isDark` and opens an
  anchored picker (the button keeps `objectName` `themeButton`). `Ctrl+Shift+T` opens the quick
  picker, claimed in the block delegate like `Ctrl+K` and `Ctrl+B`.
- The board receives the theme as an object (palette plus `isDark`) instead of a string. New block
  cards take stroke and background from the palette; elements already saved keep their colour.
  Colour only in v1.
- An unknown active id or corrupt themes JSON falls back to Light in memory, with a notice on the
  notes line, without deleting what is stored and without an open-error screen.

## Capabilities

### New Capabilities

- `custom-themes`: themes as data (built-ins, custom overrides, font and density inside the theme),
  persistence through the setting table, the bridge-owned palette, the picker and editor UX,
  contrast validation, and the broken-setting fallback.

### Modified Capabilities

- `sidebar-navigation`: the foot control shows the active theme's name and opens the picker instead
  of toggling light/dark.
- `whiteboard-canvas`: the canvas receives a palette object plus `isDark`; new cards take colours
  from the palette, saved elements keep theirs.

## Impact

- `lognotes-qt/src/journal.rs` (bridge): theme resolution, the `themes` property, ink and diagram
  derivation through the palette, theme commands, and the fallback notice. No core schema change and
  no `markdown.rs` change.
- `lognotes-qt/qml/main.qml`: the palette object reads the resolved tokens, density scaling through
  the theme factor, the Theme row, the picker, and the editor sub-view.
- `lognotes-qt/web`: `lognotesTheme` takes an object; new cards use palette colours. The bundled
  `web/dist` is rebuilt.
- Docs: `openspec/specs/custom-themes`, the sidebar and canvas specs, `lognotes-qt/SPEC.md`, and
  `architecture.md`.

## Out of scope

Importing or exporting themes as files, density on the board, wallpapers, a `ThemeRecord` migration
in core, and touching `markdown.rs`.
