# Spec Delta

## MODIFIED Requirements

### Requirement: A board is its own page

A board SHALL be created only from the New board dialog. Creating a board over a name that is not a page
SHALL create the page and its board row together. A page SHALL never become a board and a board SHALL
never become a page: asking for a board name that is already a plain page SHALL be refused, and a journal
day SHALL NOT become a board. Asking for the name of an existing board SHALL return that board without
creating a second row. The dialog SHALL refuse an empty name, a name with brackets or a line break, a
date, and a name that is already a page, each with a short message under the field and without closing;
its copy SHALL read "A board is a canvas. Its cards point at blocks that live on pages and days."

#### Scenario: Create a board

- **WHEN** the user creates a board named `Auth flow`
- **THEN** the page `Auth flow` exists with a board and the canvas opens empty

#### Scenario: Dialog copy

- **WHEN** the New board dialog opens
- **THEN** it says a board is a canvas whose cards point at blocks on pages and days

#### Scenario: Empty name refused

- **WHEN** the user submits the New board dialog with an empty name
- **THEN** a message says a board needs a name and the dialog stays open

#### Scenario: Invalid name refused

- **WHEN** the submitted name contains brackets or a line break
- **THEN** a message names what is not allowed and the dialog stays open

#### Scenario: Date refused

- **WHEN** the submitted name is a `YYYY-MM-DD` date
- **THEN** a message says a date is a journal day, not a board, and the dialog stays open

#### Scenario: Existing page refused

- **WHEN** the submitted name is already a page
- **THEN** a message says it is already a page, the dialog stays open, and no page is created

#### Scenario: Existing board opens

- **WHEN** the submitted name is already a board
- **THEN** that board's canvas opens, the dialog closes, and no second board is created

#### Scenario: A page is refused

- **WHEN** the user asks for a board named like an existing page that is not a board
- **THEN** the request is refused and the page keeps its blocks and has no board

#### Scenario: An existing board

- **WHEN** the user asks for a board name that already is a board
- **THEN** the same board opens and no second board row is created

#### Scenario: A page stays a page

- **WHEN** the user opens a page from a link, the sidebar, or the switcher
- **THEN** its blocks show in its outline, it gains no board, and the header offers no view switch

#### Scenario: Journal day refused

- **WHEN** the user tries to create a board named like a journal day
- **THEN** the action is refused with a message and the day stays a journal day

### Requirement: A board opens on its canvas

Opening a board SHALL show the shared page header above an embedded Excalidraw canvas with the stored
document: the header shows the page's name, star, page menu and, on a board, the add-block command. It
SHALL NOT offer a view switch. A board page SHALL hold no blocks: a block insert SHALL be refused with a
message, and a block that legacy data left behind SHALL still be readable and deletable. The canvas SHALL
load offline from a local bundle. Blocks appear on the canvas only as block cards.

#### Scenario: Open a board

- **WHEN** the user opens a board from the sidebar, the switcher, or a `[[link]]`
- **THEN** the canvas opens under a header showing the board's name, with its stored document

#### Scenario: No view switch

- **WHEN** a board is open
- **THEN** its header shows the name, star and page menu beside Block + and shows no Outline or Board
  button

#### Scenario: A board cannot hold blocks

- **WHEN** a block insert names a page that has a board row
- **THEN** the insert is refused with a message and no block is written

#### Scenario: Legacy block delete

- **WHEN** an older graph has a block on a board page and the user deletes it
- **THEN** the delete succeeds, and one undo restores the block

#### Scenario: Add a block from the header

- **WHEN** a board is open and the user activates the header's add-block command
- **THEN** the block picker opens and picking a block adds its card to the canvas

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
- **THEN** the shape and the arrow are stored in the document and the arrow stays attached when the target
  moves

### Requirement: The board follows the window theme and keyboard

The canvas SHALL receive the active theme as a palette object plus `isDark`, with the Excalidraw
light/dark enum derived from `isDark`. New block cards SHALL take their stroke and background from
the palette; elements already saved in a document SHALL keep their colour. While the canvas has
focus its own keyboard SHALL apply; the app SHALL keep a way to leave the canvas and return to the
journal or another destination. A block card SHALL be reachable and SHALL open its block.

#### Scenario: Light and dark

- **WHEN** the theme switches while a board is open
- **THEN** the canvas and its block cards change with it and stay legible

#### Scenario: Custom palette colours new cards

- **WHEN** a custom theme is active and the user adds a block card to a board
- **THEN** the new card's stroke and background come from the theme's palette, and cards already in
  the document keep the colours they were saved with

#### Scenario: Keyboard reach

- **WHEN** the user presses the canvas keys
- **THEN** the canvas handles them, a block card is reachable, and the app's shortcut for leaving the canvas
  still works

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
