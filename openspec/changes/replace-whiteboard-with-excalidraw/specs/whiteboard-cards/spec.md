# Spec Delta

## MODIFIED Requirements

### Requirement: A card's text comes from a block

A card SHALL show text from a block. It SHALL NOT store its own copy of the text. A card SHALL be read-only on
the canvas; editing the block on its page SHALL update every card that references it. Links, tags, markers,
schedules, search, and the Markdown export stay current because the text is the block.

#### Scenario: Edit on the canvas

- **WHEN** the user tries to type into a block card on the canvas
- **THEN** the card does not enter a text editor and the block is unchanged

#### Scenario: Edit on the page

- **WHEN** the user edits the block on its page
- **THEN** every card that references it shows the new text after the next block map update

#### Scenario: Markdown and mermaid

- **WHEN** a card's block contains markdown or a mermaid fence
- **THEN** the card shows the rendered form, including the diagram

## ADDED Requirements

### Requirement: A block card is a read-only canvas reference

A block card SHALL reference a block by id and SHALL NOT store its text. The card SHALL be a canvas element
that can be selected, moved, resized, and used as an arrow target. A block MAY appear any number of times on
any number of boards.

#### Scenario: Add a block from the picker

- **WHEN** the user picks a block from the board's block picker
- **THEN** a card for that block appears at the canvas viewport

#### Scenario: Duplicate cards

- **WHEN** the user adds the same block twice
- **THEN** two independent cards appear and moving one does not move the other

#### Scenario: Arrow target

- **WHEN** the user draws an arrow to a block card
- **THEN** the arrow stays attached when the card moves

### Requirement: A block card opens its block

Activating a block card SHALL open the page where its block lives, with the caret in that block. For a block
on a journal day the day SHALL open; for a block on a named page the page SHALL open. Links inside the card
SHALL NOT navigate on their own; the whole card SHALL open the block.

#### Scenario: Named page

- **WHEN** the user clicks a card for a block on `Project Alpha`
- **THEN** `Project Alpha` opens with the caret in that block

#### Scenario: Journal day

- **WHEN** the user clicks a card for a block on `2026-12-09`
- **THEN** that day opens with the caret in that block

#### Scenario: Inner link

- **WHEN** the user clicks a `[[link]]` rendered inside a card
- **THEN** the card's block page opens, not the inner link's target

### Requirement: A block card updates without a document save

The app SHALL push the current block map to the canvas after a block changes. The card SHALL update its text,
marker, schedule, source label, and diagram without saving the board document. A block that no longer exists
SHALL render as `Missing block`.

#### Scenario: Text and marker

- **WHEN** the user changes a block's text or marker on its page
- **THEN** every card that references it updates and the board document is unchanged

#### Scenario: Missing block

- **WHEN** the referenced block is deleted
- **THEN** the card stays where it is and shows `Missing block`

#### Scenario: Relink

- **WHEN** the user chooses Relink on a missing card
- **THEN** the card points at the chosen block and keeps its position and arrows

#### Scenario: Remove

- **WHEN** the user chooses Remove on a missing card
- **THEN** the card and its arrows are removed from the document

#### Scenario: Undo the block delete

- **WHEN** the user undoes the block deletion that left a missing card
- **THEN** the block returns and the card reads it again

### Requirement: Canvas content that is not a block stays on the canvas

Sticky notes, text, rectangles, ellipses, diamonds, freehand strokes, frames, and arrows SHALL be canvas
content. They SHALL NOT create blocks, SHALL NOT be searchable in the graph, SHALL NOT create backlinks, and
SHALL NOT be exported as note blocks. The board document SHALL carry them.

#### Scenario: Sticky note

- **WHEN** the user creates a sticky note on the canvas
- **THEN** it is stored in the board document and no block is created

#### Scenario: Shape label

- **WHEN** the user labels a shape `Decision`
- **THEN** the label is canvas content and no page or backlink is created

## REMOVED Requirements

### Requirement: Owned cards are the board page's blocks

**Reason**: There are no owned cards. A card references a block on any page; the board page's own blocks are
not placed on the canvas automatically.

**Migration**: Existing version 4 owned cards are not migrated. Add the blocks from the picker as block
cards.

### Requirement: A portal card reads a block from another page

**Reason**: Every card is a reference to a block, which may be on any page. The owned and portal split is
gone.

**Migration**: Existing version 4 portal cards are not migrated. Add the blocks again from the picker.

### Requirement: Deleting a portal's block detaches its card

**Reason**: A card is a reference and a missing block is a card state, not a separate detach path. The new
`A block card updates without a document save` requirement owns this behavior.

**Migration**: A deleted block leaves a `Missing block` card, exactly as the new requirement describes.

### Requirement: Sticky notes are owned cards

**Reason**: A sticky note is Excalidraw canvas content, not a block. The new `Canvas content that is not a
block stays on the canvas` requirement owns its behavior.

**Migration**: Existing version 4 notes are not migrated. Create sticky notes on the canvas.

### Requirement: Shape labels are short annotations

**Reason**: Shapes and their labels are Excalidraw canvas content, not app-authored note text. The cap and
the link-scan rule no longer apply.

**Migration**: Existing version 4 shapes and labels are not migrated. Draw them again on the canvas.
