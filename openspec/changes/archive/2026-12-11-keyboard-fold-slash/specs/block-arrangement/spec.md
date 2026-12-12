# block-arrangement Specification

## Purpose

Lets a block hide its children, and remembers that it is folded.

## MODIFIED Requirements

### Requirement: Folding hides a block's children and is remembered

A block with children SHALL be foldable — by its fold control, by `Ctrl+.` on the current block,
and by the `/fold` slash command on the block it is typed in. Folding SHALL hide its descendants
from the view and persist the folded state, so reopening the page or restarting the app keeps them
hidden. Folding SHALL NOT enter the undo history.

#### Scenario: Fold and unfold

- **WHEN** a block with children is folded
- **THEN** its descendants disappear and a control shows that it is folded; unfolding brings them back

#### Scenario: Fold survives

- **WHEN** a folded block's snapshot is rebuilt, or the app is restarted
- **THEN** the block is still folded

#### Scenario: Fold is not an edit

- **WHEN** a block is folded
- **THEN** the undo history is unchanged

#### Scenario: Folding a focused parent

- **WHEN** the caret is in a child of a block that is folded
- **THEN** the caret moves to the folded block

### Requirement: A folded block shows that it hides something

A block with children SHALL carry whether it is folded and how many direct children it has, so the
view can draw a fold control only where folding means something. The fold control's mouse target
SHALL be at least 24x24 DIP, centred on the chevron it belongs to.

#### Scenario: A leaf block

- **WHEN** a block has no children
- **THEN** no fold control is drawn

#### Scenario: A folded block with children

- **WHEN** a block has children and is folded
- **THEN** the control shows the folded state and the children remain out of the row list

#### Scenario: At least a 24 DIP target

- **WHEN** a block with children is on screen
- **THEN** its fold control's target is at least 24 DIP wide and 24 DIP high

## ADDED Requirements

### Requirement: Folding by keyboard and slash

`Ctrl+.` SHALL toggle the fold of the current block, flushing any pending text first the way the
structural keys do, with the caret left on that block. The `/fold` slash command SHALL do the same
to the block it was typed in, and the typed token SHALL NOT survive as text. Folding by either
path SHALL NOT enter the undo history: the token's removal is a text edit like any other, the fold
itself is not.

#### Scenario: Fold and unfold by keyboard

- **WHEN** the caret is in a block with children and the user presses `Ctrl+.`
- **THEN** its children disappear and the caret stays on the parent; pressing `Ctrl+.` again brings them back

#### Scenario: Fold and unfold by slash

- **WHEN** the user runs `/fold` in a block with children
- **THEN** the block folds and the token is gone; running `/unfold` in it unfolds it the same way

#### Scenario: Slash fold on a leaf

- **WHEN** the user runs `/fold` in a block with no children
- **THEN** nothing folds, the typed text is kept as ordinary text, and the note line says so

### Requirement: Slash delete removes a block and its subtree

`/delete` SHALL delete the block it was typed in through the same remove the Backspace key uses,
subtree included, as one undo step. It SHALL NOT run on the empty day placeholder: there the typed
text is kept as ordinary text and the note line says so. After a delete the caret SHALL land in the
previous or next editable block — headings, agenda rows and references skipped — when one exists.

#### Scenario: Delete a subtree in one undo step

- **WHEN** the user runs `/delete` in a block with children
- **THEN** the block and its children are gone, and one `Ctrl+Z` restores all of them with their text

#### Scenario: Placeholder delete keeps its text

- **WHEN** the user runs `/delete` in an untouched day's placeholder block
- **THEN** no block is deleted, the typed text stays as ordinary text, and the note line says so

#### Scenario: First block delete undoes cleanly

- **WHEN** the user runs `/delete` in the first block of a day
- **THEN** one `Ctrl+Z` brings the block back with its text intact, so no data is lost

#### Scenario: Caret lands on a neighbour

- **WHEN** the user runs `/delete` in a block with an editable block after it
- **THEN** the caret is in that next block, not in the day's first block

### Requirement: Slash indent and outdent are one undo step

`/indent` and `/outdent` SHALL strip the typed token and move the block one level, caret left in
the same block, as one user action and therefore one undo step: a single `Ctrl+Z` SHALL restore
both the previous text (token included) and the previous level.

#### Scenario: Slash indent

- **WHEN** the user runs `/indent` in a block with a previous sibling
- **THEN** the block is one level deeper, the token is gone, the caret is still in it, and one `Ctrl+Z` returns to the previous text and level

#### Scenario: Slash outdent

- **WHEN** the user runs `/outdent` in a nested block
- **THEN** the block is one level shallower, the token is gone, the caret is still in it, and one `Ctrl+Z` returns to the previous text and level
