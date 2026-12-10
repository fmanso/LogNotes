# Spec Delta

## ADDED Requirements

### Requirement: Folding an owned card hides its children on the board

Folding a block that owns a card SHALL hide that card's owned child cards on the board, and unfolding SHALL
bring them back. Folding SHALL remain view state and SHALL NOT enter undo. Portal cards SHALL NOT be
affected by folding a block on the board page.

#### Scenario: Fold an owned card

- **WHEN** an owned card with children is folded on the board
- **THEN** its owned child cards disappear and the fold control shows the folded state

#### Scenario: Unfold

- **WHEN** the card is unfolded
- **THEN** its owned child cards return

#### Scenario: Fold is not an edit

- **WHEN** a card is folded
- **THEN** the undo history is unchanged

#### Scenario: Portal unaffected

- **WHEN** a portal card points at a block with children
- **THEN** the portal card stays visible regardless of the board page's fold state
