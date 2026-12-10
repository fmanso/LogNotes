# Spec Delta

## REMOVED Requirements

### Requirement: Folding an owned card hides its children on the board

**Reason**: The whiteboard no longer has owned cards. A board is an Excalidraw document and its block cards
are references, not blocks owned by the board page. Folding still applies to the outline and the page view.

**Migration**: No data migration. A board's blocks stay in the page outline; folding them no longer changes
the canvas.
