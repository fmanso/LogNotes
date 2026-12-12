# whiteboard-canvas Specification — Delta

## MODIFIED Requirements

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
- **THEN** the canvas handles them, a block card is reachable, and the app's shortcut for leaving the canvas still works

#### Scenario: No pointer path

- **WHEN** the user works without a pointer
- **THEN** every canvas action named in the help is reachable by keyboard and a block card opens its block
