# Proposal

## Why

Folding a block takes the mouse: the chevron is the only fold control, and its target is 14x20 DIP.
The slash menu — the block's command list — has no fold, delete, indent, or outdent command, so
reorganising a block means leaving the keyboard for the pointer, or typing a command the menu
does not offer.

## What Changes

- `Ctrl+.` toggles the fold of the current block through the same `toggleFold()` and
  `claimShortcutAction()` mechanism as `Ctrl+Shift+S`: exactly one of the editor and the window
  acts, it never invents a row, it stands down behind a modal dialog, and it refuses in the note
  line where there is no valid current block or the block is a leaf. Pending text is flushed first,
  the way the structural keys flush it. Folding stays outside undo.
- The fold chevron's mouse target grows to at least 24x24 DIP, centred where the chevron already
  is, without moving the chevron or the text.
- The slash menu gains `Fold/Unfold block`, `Delete block`, `Indent block`, and `Outdent block`.
  The typed token never survives a successful command. Delete refuses on the day placeholder
  (keeping its typed text and answering in the note line) and lands the caret on a neighbouring
  editable block; deleting a block with children deletes the subtree as one undo step. Indent and
  outdent strip the token and move the block as one undo step, through new
  `indent_with_content` / `outdent_with_content` core commands composed like the marker and
  schedule slash commands — two commands would cost two undo presses for one thing the user did.
- The shortcuts help gains `Ctrl+.` in the Editor group and the four new slash commands in the
  Menus group.

## Capabilities

### Modified Capabilities

- `block-arrangement`: folding by `Ctrl+.` and by slash, the 24 DIP fold target, slash delete of a
  subtree (placeholder guard, caret neighbour, one undo step), and slash indent/outdent as one
  undo step.
- `keyboard-shortcuts`: `Ctrl+.` in the help's Editor group, the new slash commands in its Menus
  group, and the fold shortcut's current-block scope and refusals.

## Impact

- `lognotes-qt/qml/main.qml`: a `Ctrl+.` window shortcut and delegate claim calling a shared
  `foldCurrentBlock()`; the fold target grown to 24x24; four `blockCommands` entries and their
  `runSlash` cases (fold reusing `toggleFold()`, delete reusing `journal.remove(row)` with a
  placeholder guard and a computed caret neighbour, indent/outdent calling the new composed
  bridge commands); help entries.
- `lognotes-core/src/store.rs`: `indent_with_content` / `outdent_with_content`, composing the
  content write with the position write as one `Action::Composite`, sharing the position
  computation with `indent` / `outdent`.
- `lognotes-qt/src/journal.rs`: `indent_with_content` / `outdent_with_content` invokables and
  commands, one core call each.
- `lognotes-core/tests/journal.rs`, `lognotes-qt/src/livetest.rs`, `lognotes-qt/src/driver.rs`:
  one-undo-step proofs for slash indent/outdent, and livetest steps for keyboard fold/unfold, the
  leaf and modal refusals, slash fold/unfold, slash delete of a subtree with one undo restoring
  it, the placeholder and first-block cases, and slash indent/outdent with one undo restoring
  text and depth together.
- `lognotes-core/SPEC.md` and `lognotes-qt/SPEC.md`: the composed commands, the fold shortcut's
  scope, and the enlarged fold target.

Out of scope: moving a block up or down (there is no move or reorder primitive in core or the
bridge), dynamic `Fold`/`Unfold` labelling in the static slash list, and every other audit
finding.
