# Spec Delta

## MODIFIED Requirements

### Requirement: A named page can become a board

A named page SHALL be openable as a board. A journal day SHALL NOT become a board. Creating a board on a
free name SHALL create the page and its board together. Converting an existing page SHALL keep its blocks
in the outline and SHALL NOT place them on the canvas automatically.

#### Scenario: Create a board

- **WHEN** the user creates a board named `Auth flow`
- **THEN** the page `Auth flow` exists with a board and the canvas opens empty

#### Scenario: Convert a page

- **WHEN** the user converts a named page with blocks into a board
- **THEN** the page's blocks stay in its outline and the canvas opens empty

#### Scenario: Journal day refused

- **WHEN** the user tries to turn a journal day into a board
- **THEN** the action is refused with a message and the day stays a journal day

### Requirement: A board opens on its canvas

Opening a board SHALL show an embedded Excalidraw canvas with the page's name, the stored document, and a
control back to the outline. The canvas SHALL load offline from a local bundle. The page's blocks SHALL
remain in the outline and SHALL NOT be placed on the canvas unless added as block cards.

#### Scenario: Open a board

- **WHEN** the user opens a board from the sidebar, the switcher, or a `[[link]]`
- **THEN** the canvas opens with the board's name and its stored document

#### Scenario: Owned cards

- **WHEN** a board page has blocks
- **THEN** those blocks stay in the page outline and are not placed on the canvas automatically

#### Scenario: Back to the outline

- **WHEN** the user leaves the canvas for the outline
- **THEN** the page's blocks are shown in their tree order

#### Scenario: Offline canvas

- **WHEN** a board opens on a machine with no network
- **THEN** the canvas loads and the stored document renders

### Requirement: The canvas supports pan, zoom, selection, and marquee

The embedded canvas SHALL provide pan, zoom, selection, marquee selection, freehand drawing, rectangles,
ellipses, diamonds, arrows, text, frames, and sticky notes. Pan, zoom, and selection SHALL be canvas view
state and SHALL NOT be written to the store.

#### Scenario: Pan and zoom

- **WHEN** the user pans or zooms the canvas
- **THEN** the view moves or scales and no board row changes

#### Scenario: Multi-select

- **WHEN** the user Shift-clicks a second shape
- **THEN** both shapes are selected and a drag moves both together

#### Scenario: Marquee

- **WHEN** the user drags on empty canvas across several shapes
- **THEN** every shape inside the rectangle is selected

#### Scenario: Draw and connect

- **WHEN** the user draws a rectangle and an arrow to another shape
- **THEN** the shape and the arrow are stored in the document and the arrow stays attached when the target moves

### Requirement: The board follows the window theme and keyboard

The canvas SHALL receive the active light or dark theme. While the canvas has focus its own keyboard SHALL
apply; the app SHALL keep a way to leave the canvas and return to the outline or journal. A block card SHALL
be reachable and SHALL open its block.

#### Scenario: Light and dark

- **WHEN** the theme switches while a board is open
- **THEN** the canvas and its block cards change with it and stay legible

#### Scenario: Keyboard reach

- **WHEN** the user presses the canvas keys
- **THEN** the canvas handles them, a block card is reachable, and the app's shortcut for leaving the canvas still works

#### Scenario: No pointer path

- **WHEN** the user works without a pointer
- **THEN** every canvas action named in the help is reachable by keyboard and a block card opens its block

## ADDED Requirements

### Requirement: The board is one Excalidraw document

A board SHALL store exactly one Excalidraw document as JSON in SQLite. The document SHALL be saved after
canvas changes, outside the app's undo history. Deleting the page SHALL capture the document so one undo
restores it.

#### Scenario: Save and reopen

- **WHEN** the user draws on a board and reopens it
- **THEN** the shapes, arrows, and cards are back as they were

#### Scenario: Page delete and undo

- **WHEN** the user deletes a board page and presses undo once
- **THEN** the page and its document return

#### Scenario: App undo does not cross the canvas

- **WHEN** the user presses undo while the canvas has focus
- **THEN** the canvas undoes its own last action and the app's note history is unchanged

### Requirement: The canvas is embedded offline

The app SHALL load the canvas from a bundled local build in QtWebEngine. It SHALL NOT use the network. The
app-to-canvas channel SHALL carry only the block map, document saves, block opens, add-block requests, and
the theme.

#### Scenario: No network

- **WHEN** the app has no network connection
- **THEN** the canvas still opens and all drawing tools work

#### Scenario: Bridge

- **WHEN** the canvas needs a block or wants to open one
- **THEN** the request goes through the app's local channel and no remote endpoint is involved

## REMOVED Requirements

### Requirement: Nodes have authored positions and a paint order

**Reason**: Excalidraw owns shape geometry and paint order. The app no longer has nodes, edges, or authored
frames.

**Migration**: An existing version 4 board opens with an empty document. The old node and edge layout is not
migrated; it can be redrawn in the canvas.

### Requirement: Edges are directed and labelled

**Reason**: Excalidraw arrows and bindings replace the app's edge table and routing.

**Migration**: Existing version 4 edges are not migrated. Draw them again in the canvas; the arrows stay
attached to their targets.

### Requirement: Each gesture is one undo step

**Reason**: Excalidraw owns the canvas history. The app's undo stack does not cross into the canvas, and the
board document is saved outside it.

**Migration**: `Ctrl+Z` with the canvas focused is Excalidraw's undo. The app's undo still covers notes,
pages, and other non-canvas edits.
