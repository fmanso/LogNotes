# whiteboard-canvas Specification

## Purpose

Turns a named page into a spatial canvas of cards, shapes, and directed edges, so a diagram can be built
and rearranged while block text stays the only text.

## Requirements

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

Opening a board SHALL show the shared page header above an embedded Excalidraw canvas with the stored
document: the header shows the page's name and an Outline/Board switch with the board side active,
and - while the board is open - the add-block command that opens the block picker. The canvas SHALL
load offline from a local bundle. The page's blocks SHALL remain in the outline and SHALL NOT be
placed on the canvas unless added as block cards.

#### Scenario: Open a board

- **WHEN** the user opens a board from the sidebar, the switcher, or a `[[link]]`
- **THEN** the canvas opens under a header showing the board's name, with its stored document

#### Scenario: Owned cards

- **WHEN** a board page has blocks
- **THEN** those blocks stay in the page outline and are not placed on the canvas automatically

#### Scenario: Back to the outline

- **WHEN** the user switches from the board side of the header's switch
- **THEN** the page's blocks are shown in their tree order under the same header

#### Scenario: Add a block from the header

- **WHEN** a board is open and the user activates the header's add-block command
- **THEN** the block picker opens and picking a block adds its card to the canvas

#### Scenario: Offline canvas

- **WHEN** a board opens on a machine with no network
- **THEN** the canvas loads and the stored document renders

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
outline or journal. A block card SHALL be reachable and SHALL open its block.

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
