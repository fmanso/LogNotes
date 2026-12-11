# Tasks

## 1. OpenSpec

- [x] 1.1 Create the `add-accessibility` change with a proposal that chooses a new accessibility capability
  over extending a single existing spec, a design covering Accessible properties, the Tab route, the
  collection station, the settings key and the hit-target growth, and the tasks below.
- [x] 1.2 Write the `accessibility` delta and the `keyboard-shortcuts`, `sidebar-navigation`,
  `dialog-presentation`, `window-chrome` and `page-lifecycle` deltas, each requirement with scenarios.
- [x] 1.3 Run `openspec validate add-accessibility --strict` and fix every finding before code.

## 2. Core setting

- [x] 2.1 Add `NOTE_SIZE_MIN`, `NOTE_SIZE_MAX`, `NOTE_SIZE_DEFAULT` and a clamping parser for the stored
  `note_size` value in the core model, and export them.
- [x] 2.2 Add a core test that writes `note_size` through `set_setting`, reads it back, parses it, and proves
  the default and the bounds. Verify with `cargo test -p lognotes-core`.

## 3. Bridge

- [x] 3.1 Add the `note_size` property, the `apply_note_size` invokable and the `SetNoteSize` worker
  command, clamping through the core parser and writing the `note_size` setting.
- [x] 3.2 Read the stored size in every snapshot so a restart starts at the stored value, and add a bridge
  test proving the snapshot carries a value written before the bridge loads it.

## 4. Accessible names and roles

- [x] 4.1 Name and role the fold control (Fold/Unfold by state, Button) and the marker box (current marker
  and action, CheckBox for the agenda, Button for a block).
- [x] 4.2 Name and role the star (Star/Unstar with the page name), the page menu, the Outline/Board switch,
  the top-bar toggle and the Windows window controls.
- [x] 4.3 Name and role the Favourites and Recent rows, the search field, the date cells (formatted date,
  selected and today states), the dump rows and selection icons, and the font list.
- [x] 4.4 Confirm the pinned sidebar controls, the QuietButtons in Settings and the remote control already
  announce Button and their text; give the theme toggle and the glyph controls written names.

## 5. Keyboard reach and focus ring

- [x] 5.1 Make the star, the page menu, the Outline/Board switch, the top-bar toggle and the pinned sidebar
  controls focusable in visual order, and activate each with Enter and Space through the same action as the
  click.
- [x] 5.2 Paint a theme-accent focus ring on focused controls in both themes, distinguishable from hover,
  without moving the glyph or the text.
- [x] 5.3 Make Favourites and Recent one Tab station with Up/Down navigation, and keep Tab and Backtab
  indenting and outdenting inside a block editor.
- [x] 5.4 Make Escape from the page menu close it with no action and return focus to its button; count the
  pinned controls' activation as a navigation that flushes pending editing.

## 6. Hit targets

- [x] 6.1 Grow the marker box target to 24x24 around the drawn box without swallowing the click that starts
  the block text.
- [x] 6.2 Grow the dump selection icon to 24x24 and the unlinked-mentions toggle to at least 24 DIP, and
  audit every other custom target and row, reporting which already comply.

## 7. Note size

- [x] 7.1 Add the size row to Settings beside the font family: the value, a minus and a plus button, bounds
  at 12 and 24, and accessible names.
- [x] 7.2 Bind the editor, rendered text, agenda/reference/result label and the font dialog preview to the
  stored size; leave chrome and headings alone.
- [x] 7.3 Prove the size reaches the delegates, restores when lowered, and persists in the store.

## 8. Tests and docs

- [x] 8.1 Extend the driver with the focused item's property, a named item's property, and an accessible
  name/role/disabled read, adding the Space key.
- [x] 8.2 Extend the livetest with: Tab to the star, Enter star and Space unstar; the page menu from the
  keyboard and Escape; the view switch in both directions; the focus ring's colour in both themes; the size
  from Settings, up and down, with the delegate pixel size and the store read; accessible names of the star,
  fold and sidebar Back; and Tab still indenting with Ctrl+. still folding.
- [x] 8.3 Update `lognotes-qt/SPEC.md`, `lognotes-core/SPEC.md` where the setting is listed, `README.md`
  and `goal-and-requirements.md`.

## 9. Verification and archive

- [x] 9.1 Run `make lint`, `make test`, `make livetest` (offscreen), and `openspec validate --specs` plus
  the change validation; report exact counts and any environment limit.
- [x] 9.2 Archive the change, sync the main specs, add the `// Scenario:` citations, and run `make lint`
  again on the final head.
- [x] 9.3 Open the pull request against main and answer QA; do not merge it.
