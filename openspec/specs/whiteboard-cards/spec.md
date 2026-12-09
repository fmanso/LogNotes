# whiteboard-cards Specification

## Purpose
Keeps card text canonical. A card either owns a block on the board page or portals a block from another
page, and it never stores a copy of the block's text.

## Requirements

### Requirement: A card's text comes from a block

A card SHALL show text from a block. It SHALL NOT store its own copy of the text. Editing a card SHALL write
the block, so links, tags, markers, schedules, search, and the Markdown export stay current.

#### Scenario: Edit on the canvas

- **WHEN** the user edits a card's text on the canvas
- **THEN** the block's text changes and every view of that block shows the new text

#### Scenario: Edit on the page

- **WHEN** the user edits the block on its page
- **THEN** the card shows the new text after the next snapshot

#### Scenario: Markdown and mermaid

- **WHEN** a card's block contains markdown or a mermaid fence
- **THEN** the card shows the rendered form, including the diagram

### Requirement: Owned cards are the board page's blocks

A card SHALL be owned when its block belongs to the board page. Deleting an owned block SHALL delete its
card. Undo SHALL restore the block, its card, its position, and its edges in one step.

#### Scenario: Add a block to the board page

- **WHEN** the user creates a card on the board
- **THEN** a block is created on the board page and its owned card appears at the chosen position

#### Scenario: Delete an owned block

- **WHEN** the user deletes an owned card and confirms the block delete
- **THEN** the block and its card are removed together

#### Scenario: Undo an owned delete

- **WHEN** the user undoes the delete
- **THEN** the block, its card, its position, and its edges return

### Requirement: A portal card reads a block from another page

A block from another page SHALL be addable as a portal card. The card SHALL read the block live. A block
SHALL appear at most once on a board and MAY appear on more than one board.

#### Scenario: Add a portal

- **WHEN** the user picks a block from another page for the board
- **THEN** a card appears at the chosen position and shows the block's current text

#### Scenario: Source changes

- **WHEN** the source block's text changes on its page
- **THEN** the portal card shows the new text

#### Scenario: Duplicate portal

- **WHEN** the user tries to add a block that is already on the board
- **THEN** the existing card is selected and no second card is created

#### Scenario: Two boards

- **WHEN** the same block is added to two different boards
- **THEN** each board has its own card with its own position

### Requirement: Deleting a portal's block detaches its card

Deleting a block that a portal card points at SHALL leave the card as a detached node with Relink and
Remove. The card's position and edges SHALL survive. Undo SHALL restore the block and the link in one step.

#### Scenario: Delete the source

- **WHEN** the source block of a portal card is deleted
- **THEN** the card stays at its position as a detached node marked `Missing block`

#### Scenario: Relink

- **WHEN** the user relinks a detached card to another block
- **THEN** the card reads the new block and keeps its position and edges

#### Scenario: Remove

- **WHEN** the user removes a detached card
- **THEN** the card and its edges are deleted and its source block is untouched

#### Scenario: Undo the source delete

- **WHEN** the user undoes the deletion that detached the card
- **THEN** the block returns and the card points at it again

### Requirement: Sticky notes are owned cards

A sticky note SHALL be an owned card with a note style. Its text SHALL be a block. It SHALL NOT create a
second text store or a second editor.

#### Scenario: Create a note

- **WHEN** the user creates a sticky note on the canvas
- **THEN** a block is created on the board page and its card uses the note style

#### Scenario: Note text

- **WHEN** the user edits the note's text
- **THEN** the block's text changes and the note exports as a normal bullet

### Requirement: Shape labels are short annotations

A shape SHALL be a rectangle, ellipse, or diamond. A shape label SHALL be one line of plain text capped at
120 characters. It SHALL NOT be scanned for links or tags and SHALL NOT create a page.

#### Scenario: Label a shape

- **WHEN** the user types `Decision` into a diamond
- **THEN** the label is stored as plain text and drawn inside the shape

#### Scenario: Label too long

- **WHEN** the user enters more than 120 characters
- **THEN** the label is refused with a message and the shape keeps its old label

#### Scenario: Brackets are text

- **WHEN** a shape label contains `[[Some Page]]`
- **THEN** the text stays literal and no page or backlink is created
