# custom-themes Specification

## Purpose

A theme is data the user can duplicate, recolour, resize, and set a font for — built-ins stay fixed,
customs inherit everything they do not override, and the resolved palette has one source in the
bridge that the window, rendered HTML, diagrams, and the board all draw from.

## Requirements


### Requirement: A theme is data with a base and inherited tokens

A theme SHALL carry an id, a name, a light or dark base, and partial token overrides. The built-ins
`light` and `dark` SHALL be pixel-identical to the themes before custom themes, SHALL NOT be
editable, and SHALL NOT be deletable. A custom theme SHALL be a duplicate of a base with overrides;
a token with no override SHALL inherit the base's value.

#### Scenario: Built-ins are fixed

- **WHEN** the user looks for a way to edit or delete the built-in Light or Dark theme
- **THEN** no edit or delete is offered for them, and their colours are the ones the app had before

#### Scenario: A custom theme inherits untouched tokens

- **WHEN** a custom theme based on Dark overrides only its accent
- **THEN** every other colour is the Dark built-in's, and changing the accent changes nothing else

### Requirement: Themes persist without a schema change

The active theme id SHALL stay in the existing `theme` setting, so `light` and `dark` keep working.
Custom themes SHALL be stored as JSON under one new setting key through the generic setting API.
Switching or saving a theme SHALL stay outside app undo.

#### Scenario: Active custom theme is remembered

- **WHEN** the user applies a custom theme and restarts the app
- **THEN** that theme is active, read from the `theme` setting, with its JSON beside it

#### Scenario: Switching stays outside undo

- **WHEN** the user switches theme and presses undo
- **THEN** the notes step back and the theme stays as chosen

### Requirement: The note font can live inside a theme

A theme MAY carry a `fontFamily` token. When the active theme has one it SHALL be the note font;
when it has none the legacy `font_family` setting SHALL rule, as today. A family not installed on
the machine SHALL fall back to the app font and the row SHALL say it is not installed. The
APPEARANCE font picker SHALL write the legacy setting with a built-in active and the theme's token
with a custom theme active.

#### Scenario: Theme font wins over legacy

- **WHEN** the active custom theme carries a font family and the legacy setting names another
- **THEN** the notes are set in the theme's family

#### Scenario: No theme font uses legacy

- **WHEN** the active theme has no font token
- **THEN** the note font is whatever the legacy `font_family` setting says, as today

#### Scenario: Missing family falls back

- **WHEN** the active theme names a family this machine does not have
- **THEN** the notes fall back to the app font and the font row says "not installed"

#### Scenario: Font picker follows the active kind

- **WHEN** the user applies a font from the picker with a custom theme active
- **THEN** that theme's `fontFamily` token changes and the legacy setting is untouched

### Requirement: Density is part of a theme

Each theme SHALL carry one of Compact, Comfortable, or Spacious. In `main.qml` every hardcoded
`pixelSize`, padding, spacing, and radius SHALL take its value through the theme's density factor,
headings and editors included. A density change SHALL NOT change board card size: board cards stay
280×180 in v1.

#### Scenario: Changing density

- **WHEN** the active theme's density changes from Comfortable to Spacious
- **THEN** note text, headings, chrome, and spacing grow through the factor, and Comfortable
  restores today's sizes exactly

#### Scenario: Board cards do not scale

- **WHEN** a dense or spacious theme is active and a block card is added to a board
- **THEN** the card is still 280×180

### Requirement: The palette has one source in the bridge

The resolved token table SHALL be computed in the `lognotes-qt` bridge and exposed to QML; `main.qml`
SHALL NOT hardcode palette hex. The table SHALL include the existing roles plus `highlight` and the
four `code*` tokens. HTML ink and diagrams SHALL derive from it, and the diagram cache key SHALL
include a palette fingerprint.

#### Scenario: Built-in colours unchanged

- **WHEN** the built-in Light or Dark theme is active
- **THEN** every window, HTML, and diagram colour is the colour it was before custom themes

#### Scenario: isDark follows the page

- **WHEN** a light-based custom theme sets a dark `page` colour
- **THEN** `isDark` is true, and the Windows frame and the canvas take the dark treatment

#### Scenario: HTML and diagrams follow the palette

- **WHEN** the active theme's accent, code, or page colours change
- **THEN** rendered links and code fences use the new colours, and a mermaid diagram is redrawn
  under the new palette rather than served from the old theme's cache entry

### Requirement: Choosing and editing themes in the window

Settings APPEARANCE SHALL gain a Theme row naming the active theme. Change SHALL open a filterable
picker with per-row previews; New theme and Edit (custom only) SHALL be offered. The editor SHALL be
a sub-view of the Settings page. The sidebar footer SHALL show the active theme name and open the
anchored picker. `Ctrl+Shift+T` SHALL open the quick picker from the block delegate.

#### Scenario: Apply a custom theme

- **WHEN** the user creates a custom theme in the editor, saves it, and picks it in the picker
- **THEN** the window takes its colours, its name shows in Settings and at the sidebar foot, and
  the choice is remembered

#### Scenario: Quick picker from the keyboard

- **WHEN** the caret is in a block editor and the user presses `Ctrl+Shift+T`
- **THEN** the theme picker opens with its filter focused instead of the editor acting on the key

#### Scenario: Editor preview and reset

- **WHEN** the user edits a token in the editor, then resets it
- **THEN** the preview follows the draft while editing, and reset returns the token to its
  inherited base value

#### Scenario: Escape asks before discarding

- **WHEN** the user presses Esc in the editor after changing something
- **THEN** a confirmation asks first, and confirming discards the draft without saving

### Requirement: Weak contrast warns and very weak contrast blocks saving

The editor SHALL validate contrast live: weak pairs SHALL warn, and saving SHALL be blocked only
when the text colour on `page` or on `panel` falls below a contrast ratio of 2.0.

#### Scenario: Warning on a weak pair

- **WHEN** a draft colour pair is weak but at or above 2.0
- **THEN** the editor warns about it and Save stays available

#### Scenario: Contrast blocking a save

- **WHEN** the draft text colour is within ratio 2.0 of the page or panel colour
- **THEN** Save is blocked and the theme is not stored

### Requirement: A broken theme setting falls back to Light

An unknown active theme id or corrupt custom-themes JSON SHALL fall back to Light in memory, with a
notice on the notes line, without deleting what is stored and without the open-error screen.

#### Scenario: Unknown active id

- **WHEN** the `theme` setting names an id that is neither built-in nor a stored custom theme
- **THEN** the window shows Light, a notice says the theme fell back, and the stored id is kept

#### Scenario: Corrupt JSON fallback

- **WHEN** the custom themes JSON cannot be parsed and the app opens
- **THEN** the window shows Light with the notice, the stored JSON is untouched, and the journal
  still opens

#### Scenario: Journal still opens

- **WHEN** either fallback above happens
- **THEN** the notes load normally and no error pane appears
