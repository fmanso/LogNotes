# Proposal

## Why

The window is built from hand-drawn controls: a star is an `Item` with a `MouseArea`, the marker is a
rectangle with a `MouseArea`, the sidebar rows are plain `Item`s, and several glyph buttons carry no
readable text. None of them expose an accessible name or role, so a screen reader announces nothing useful,
and the star, the page menu (the only way to rename or delete a page) and some shell controls cannot be
reached from the keyboard at all. The note font is configurable, but the note text is pinned to 16 DIP in
the editor, the rendered view, the agenda and the references, so a reader who needs larger text cannot get
it. Several custom hit targets are also smaller than 24 DIP.

## What Changes

- Every custom interactive control gets an accessible name and role: the fold control, the marker box, the
  favourite star, the page menu, the Outline/Board switch, the top-bar sidebar toggle, the Windows window
  controls, the pinned sidebar controls, the Favourites and Recent rows, the search field, the date-picker
  cells, the dump rows and selection icons, and the font list. Glyph-only controls get written names, and
  stateful controls report their state (folded, starred, marker, checked, selected).
- The star, the page menu, the Outline/Board switch, the top-bar sidebar toggle and the pinned sidebar
  controls join the Tab chain in visual order, activate with Enter and Space, and paint a focus ring in the
  theme's accent in both light and dark themes. Tab inside a block editor still indents and Backtab still
  outdents; the route to the shell is Ctrl+K (or leaving the editor) and then Tab.
- Favourites and Recent are one Tab station, not one per row: Up/Down move between rows and Enter opens
  the page. This keeps a long collection from flooding the traversal.
- Settings gains a note text size next to the font family: a visible value and minus/plus buttons, 12 to 24
  DIP in steps of 1, default 16. The value is stored in the `setting` table through the same path as
  `font_family`, applied at once to the editor, rendered notes, agenda, references and block results, read
  by the bridge at startup, and shown in the font dialog's preview. Chrome is not scaled.
- Every custom clickable control and interactive row keeps a hit target of at least 24 DIP by growing the
  mouse or tap area, not the drawn glyph: the marker box, the dump selection icon, and the unlinked-mentions
  toggle grow; fold, the star, the header buttons, the sidebar rows and the dialogs already comply.

## Capabilities

### New Capabilities

- `accessibility`: accessible names and roles for the custom controls, the keyboard route to and through
  the shell, the visible focus ring, the note text size, and the 24 DIP hit target.

### Modified Capabilities

- `keyboard-shortcuts`: Enter and Space activate the focused control, Tab and Backtab keep indenting and
  outdenting inside a block editor, and the help names the shell focus route.
- `sidebar-navigation`: the pinned controls and the collections are keyboard reachable, and the
  collections are one Tab station with Up/Down.
- `dialog-presentation`: a focused control inside a dialog paints the same theme-accent ring as the rest of
  the window.
- `window-chrome`: the sidebar toggle and the Windows window controls have written accessible names.
- `page-lifecycle`: the star and the page menu have accessible names and are reachable from the keyboard.

## Impact

- `lognotes-qt/qml/main.qml`: Accessible attached properties, focus and key handlers, the focus ring, the
  expanded hit areas, the Settings size control, and the size binding in the three note-text surfaces.
- `lognotes-core`: a bounded note-size parser and constants in the model, plus a setting round-trip test.
- `lognotes-qt/src/journal.rs`: a `note_size` property and `apply_note_size` invokable, a worker command,
  and the value read from the store in every snapshot so a restart starts at the stored size.
- `lognotes-qt/src/driver.rs`, `driver_shim.cpp`, and `driver_shim.h`: reading the focused item's property,
  an item's property, and an item's accessible name/role/disabled state.
- `lognotes-qt/src/livetest.rs`: a keyboard and accessible-name scenario, and a size scenario.
- `lognotes-qt/SPEC.md`, `README.md`, `goal-and-requirements.md`, and the specs above.

No real screen reader is available in this environment. Coverage is the Accessible properties, the keyboard
path, and CI; no NVDA or VoiceOver run is claimed.
