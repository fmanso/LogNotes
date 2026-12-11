# Design

## Context

`main.qml` draws its own controls. `QuietButton` is the only real `Button`; the star, the marker box, the
fold control, the sidebar rows, the date cells and the dump rows are `Item` or `Rectangle` plus
`MouseArea`/`TapHandler`. Qt exposes accessibility to QML through the `Accessible` attached object, so an
`Item` can carry a name, a role and a state without becoming a `Button`. Qt Quick's `pixelSize` is already
in device-independent pixels; the note size problem is not DPI, it is that the reader cannot change the
number.

The reader cannot use a screen reader in this environment, so the verification is the properties themselves
(the driver can query `QAccessible`), the keyboard path through the real window, and CI. No NVDA or
VoiceOver run is claimed anywhere.

## Goals / Non-Goals

**Goals:**

- Every custom interactive control has a name and a role that says what it does.
- A person can reach the star, the page menu, the view switch and the pinned shell controls with Tab and
  operate them with Enter or Space, with a focus ring that is visible in both themes.
- Favourites and Recent do not turn into one Tab station per row.
- Note text can be set from 12 to 24 DIP, persists, and applies without a restart.
- Every custom target is at least 24 DIP without moving the glyph or the text.

**Non-Goals:**

- A real screen-reader run, and Qt's accessibility bridge on Windows beyond the properties.
- Scaling the chrome, the headings, the wordmark or the sidebar with the note size.
- Changing Tab inside a block editor: it stays indent, as the outliner contract says.
- A second theme table, a new dialog, or an X1/X2 mouse path.
- Accessible names for static text that a reader can already read.

## Decisions

### The Accessible attached object, not a control rewrite

The controls keep their drawing and gain `Accessible.role`, `Accessible.name`, and where it fits
`Accessible.checkable`/`checked`/`selected`/`description`. `Button` controls already carry `Button` and their
text as the name; only the glyph-only or dynamic ones set `Accessible.name` explicitly. A rewrite into
`Button` would change the drawing, the paddings and the window chrome, which is a different change.

The `model` exposes the strings the reader needs: `page_name`, `page_favourite`, `marker`, `collapsed`,
`remote` and the date. No new core data was needed. `Accessible.enabled` is not an attached property in Qt
6.12; the item's own `enabled` (and a `Button`'s `enabled`) is what `QAccessible` reports as the disabled
state, so the Back/Forward buttons keep their existing `enabled` binding and the driver checks the
interface's state.

### Focus is a shell concern

Only shell controls join the Tab chain: the star, the page menu, the Outline/Board buttons, the top-bar
toggle, the pinned sidebar controls, one station for the collections, and the theme toggle. The block editor
does not: inside it Tab is indent and Backtab is outdent, by contract, so the route to the shell is Ctrl+K
to search and then Tab, or any focus outside a block (Settings, a dialog, a sidebar control). This is stated
in the help and the spec rather than papered over.

`Item` controls take `activeFocusOnTab: true` and `focus: true`, handle Return/Enter/Space in
`Keys.onPressed`, and draw a ring. `QuietButton` gets the ring in its background: a 2 DIP `theme.accent`
border when `activeFocus`, replacing the hairline border, so hover and focus differ in both themes. The
collection rows use one Tab station (the first row of Favourites, or of Recent when Favourites is empty) and
Up/Down inside the collection; Tab then reaches the theme toggle and the page header.

The page menu closes on Escape from its own content, closes the popup, and returns focus to the button that
opened it. Closing it by clicking elsewhere does not steal focus back.

### The size is one settings key read by the bridge

`note_size` joins `theme` and `font_family` in the existing `setting` key/value table; no schema migration is
needed. `lognotes-core` owns the bounds (12, 24, 16) and a parser that clamps a stored value and falls back
to 16 for a missing or unreadable one. The worker reads it in every snapshot, so the first snapshot after a
restart carries the stored size; `apply_note_size` shows the new value at once and writes the setting
through the worker.

The three note-text surfaces use `journal.note_size`: the editor (`16`), the rendered view (`16`) and the
agenda/reference/result `Label` (`16`). Their containers already size from `implicitHeight` and wrap, so a
larger size makes them taller rather than clipping; the column keeps its own scroll. Chrome, headings and
the app font keep their sizes.

### Hit targets grow around the glyph

The drawn marker box stays 14x14 and the drawn dump check stays 16x16; their `MouseArea`/`TapHandler` grows
to 24x24 around the same centre. The marker's 5 DIP growth each way stays 3 DIP short of the editor's left
edge, so the click that starts a block is not swallowed. The fold control was already 24x24 from the earlier
slice; the star is 32x32; the header, sidebar and settings buttons are 28 high; the sidebar rows are 26; the
date cells are 32; the dialog buttons are 28. They comply and are reported as such.

## Risks

- Focus traversal order depends on the visual tree. The new tab stops follow it: top bar, sidebar, page
  header, Settings, dialogs. The livetest walks the chain by name rather than counting Tabs, so unrelated
  layout changes do not make the test lie.
- The star and the rows are not `Button`s, so keyboard activation is a `Keys.onPressed` handler calling the
  same function as the mouse; the two paths cannot drift because the mouse handler calls the same function.
- The board canvas can take the key before QML sees it. That documented limitation still governs the board;
  this change does not add a path inside the web content.

## Migration

None. `setting` already accepts new keys; an absent `note_size` means 16, and a value outside 12..24 is
clamped when read.
