# whiteboard-canvas Specification

## Purpose
Turns a named page into a spatial canvas of cards, shapes, and directed edges, so a diagram can be built
and rearranged while block text stays the only text.

## Requirements

### Requirement: A named page can become a board

A named page SHALL be openable as a board. A journal day SHALL NOT become a board. Creating a board on a
free name SHALL create the page and its board together. Converting an existing page SHALL keep its blocks
as owned cards.

#### Scenario: Create a board

- **WHEN** the user creates a board named `Auth flow`
- **THEN** the page `Auth flow` exists with a board, and the board opens on an empty canvas

#### Scenario: Convert a page

- **WHEN** the user converts a named page with blocks into a board
- **THEN** the page's blocks appear on the canvas as owned cards

#### Scenario: Journal day refused

- **WHEN** the user tries to turn a journal day into a board
- **THEN** the action is refused with a message and the day stays a journal day

### Requirement: A board opens on its canvas

Opening a board SHALL show the canvas with the page's name, its nodes, its edges, and a control back to
the outline. The page's own blocks SHALL appear as owned cards. An owned card without an authored position
SHALL be placed by the board's layout.

#### Scenario: Open a board

- **WHEN** the user opens a board from the sidebar, the switcher, or a `[[link]]`
- **THEN** the canvas opens with the board's name and its nodes

#### Scenario: Owned cards

- **WHEN** a board page has blocks with no authored positions
- **THEN** those blocks appear as cards in the board's derived layout

#### Scenario: Back to the outline

- **WHEN** the user leaves the canvas for the outline
- **THEN** the page's blocks are shown in their tree order

### Requirement: Nodes have authored positions and a paint order

Every node SHALL have a position, a size, and a paint order stored with the board. Moving or resizing a
node SHALL persist when the gesture ends and SHALL NOT change the order of the page's blocks. The paint
order SHALL be unique within the board.

#### Scenario: Move a node

- **WHEN** the user drags a card and releases it
- **THEN** the new position is stored as one undoable action and the page's outline order is unchanged

#### Scenario: Resize a node

- **WHEN** the user resizes a card and releases it
- **THEN** the new size is stored as one undoable action

#### Scenario: Paint order

- **WHEN** two nodes overlap
- **THEN** the node with the higher paint order is drawn above the other and the order is stable across snapshots

### Requirement: Edges are directed and labelled

Two nodes on the same board SHALL be connectable with a directed edge that carries an optional label. A
self-edge or a duplicate ordered pair SHALL be refused with a message. Deleting either endpoint SHALL
delete the edge.

#### Scenario: Connect two cards

- **WHEN** the user connects card `Login` to card `Token`
- **THEN** a directed edge is stored from `Login` to `Token`

#### Scenario: Label an edge

- **WHEN** the user labels the edge `valid?`
- **THEN** the label is stored and drawn at the edge midpoint

#### Scenario: Self-edge refused

- **WHEN** the user tries to connect a card to itself
- **THEN** the edge is refused with a message and the canvas stays

#### Scenario: Duplicate edge refused

- **WHEN** the user tries to connect the same ordered pair twice
- **THEN** the second edge is refused with a message and the first remains

#### Scenario: Delete an endpoint

- **WHEN** a node is deleted
- **THEN** every edge attached to it is deleted in the same undo step

### Requirement: The canvas supports pan, zoom, selection, and marquee

The board SHALL support panning, zooming about the pointer, selecting one node, extending a selection, and
selecting nodes with a marquee. Zoom and pan SHALL be view state. They SHALL NOT be written to the store
and SHALL NOT enter undo.

#### Scenario: Pan and zoom

- **WHEN** the user pans or zooms the canvas
- **THEN** the view moves or scales and no board row changes

#### Scenario: Multi-select

- **WHEN** the user Shift-clicks a second node
- **THEN** both nodes are selected and a drag moves both together

#### Scenario: Marquee

- **WHEN** the user drags on empty canvas across several nodes
- **THEN** every node inside the rectangle is selected

### Requirement: Each gesture is one undo step

Creating, moving, resizing, connecting, labelling, and deleting SHALL each be one undo step, however many
rows the gesture writes. Undo of a deleted node SHALL restore its position and its edges.

#### Scenario: Multi-node drag

- **WHEN** the user drags three selected cards and releases them
- **THEN** one undo restores all three positions

#### Scenario: Delete and undo

- **WHEN** the user deletes a card with two edges and presses undo once
- **THEN** the card, its position, and both edges return

### Requirement: The board follows the window theme and keyboard

Every board colour SHALL come from the active light or dark theme. Every board action SHALL have a
keyboard path. Focus SHALL move through the board's nodes in reading order.

#### Scenario: Light and dark

- **WHEN** the theme switches while a board is open
- **THEN** the canvas, cards, edges, and selection chrome change with it and stay legible

#### Scenario: Keyboard reach

- **WHEN** the user presses Tab on the canvas
- **THEN** focus moves to the next node in reading order and the focused node is visible

#### Scenario: No pointer path

- **WHEN** the user works without a pointer
- **THEN** every board action named in the canvas's help is reachable by keyboard
