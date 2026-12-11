# Spec Delta

## MODIFIED Requirements

### Requirement: A board opens on its canvas

Opening a board SHALL show the shared page header above an embedded Excalidraw canvas with the stored
document: the header shows the page's name and an Outline/Board switch with the board side active,
and — while the board is open — the add-block command that opens the block picker. The canvas SHALL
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
