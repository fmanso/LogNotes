# Tasks

## 1. Schema and model

- [x] 1.1 Add `SCHEMA_V4` with `board`, `node`, `edge`, their indexes, and the `board_named_page` trigger; bump `SCHEMA_VERSION` to 4; add `tests/fixtures/v3.sql` and extend `tests/migrations.rs` to upgrade v1, v2, and v3 to v4 and to prove a failed step rolls back. Verify with `cargo test -p lognotes-core --test migrations`.
- [x] 1.2 Add the board types in `lognotes-core/src/board.rs` and `model.rs`: `Board`, `Node`, `NodeKind`, `ShapeKind`, `NodeStyle`, `Edge`, `EdgeStyle`, `NodeRow`, `EdgeRow`, `BoardSnapshot`, `Point`, `Rect`. Verify with `cargo test -p lognotes-core` and a unit test for each parse and default.
- [x] 1.3 Add `lognotes-core/tests/boards.rs` covering the schema rules: a card cannot hold text, a card cannot own and portal at once, a shape cannot hold a block, a block appears once per board, a cross-board edge is refused, a self-edge is refused, a journal day cannot become a board, an owned block delete cascades, and a portal block delete sets null. Verify with `cargo test -p lognotes-core --test boards`.
- [x] 1.4 Update the schema section of `lognotes-core/SPEC.md` with the v4 tables and the three invariants that the CHECKs and trigger encode. Verify the SQL in the document matches `store.rs` by reading both side by side.

## 2. Geometry and layout

- [x] 2.1 Add the pure geometry functions to `board.rs`: `route`, `hit_test`, `nodes_within`, `fit`, and the SVG path helpers. Verify with unit tests for a horizontal, vertical, and diagonal route; a point inside and outside a rotated rect; a marquee that touches a node; and a fit at an extreme aspect ratio.
- [x] 2.2 Add `layout(owned_blocks, authored_frames)` for owned cards. Verify with unit tests for one column per depth, pre-order rows, an authored frame that pushes an unplaced card down, and a resized card that widens its column.
- [x] 2.3 Add `board::svg` using the same `route` and shape path helpers as the canvas. Verify with a test that the exported `d` for a route equals the path the screen would draw for the same nodes.
- [x] 2.4 Add a `board` section to `lognotes-core/SPEC.md` describing the layout, geometry, and SVG rules. Verify the section names the functions that exist in `board.rs`.

## 3. Store commands and undo

- [x] 3.1 Add the board lifecycle queries and commands: `create_board`, `board_by_name`, `board_of_page`, `board_snapshot`. Verify with tests for a free name, an empty page conversion, a page with blocks, a journal day refusal, and a missing board.
- [x] 3.2 Add node commands: `add_owned_card`, `add_card_with_block`, `add_portal`, `add_shape`, `move_nodes`, `resize_node`, `set_node_text`, `set_node_style`, `repoint_card`, `remove_nodes`, and `materialize_derived_nodes`. Verify each is one undo entry with `tests/boards.rs`, and that the first materialization gives every owned card a stable id and a derived frame.
- [x] 3.3 Add edge commands: `add_edge`, `set_edge_label`, `set_edge_style`, `remove_edges`. Verify self-edge and duplicate refusals, label cap, and one undo per gesture.
- [x] 3.4 Add `Action::Board(BoardOp)` and apply arms; extend `Delete`, `DeletePage`, and `RestorePage` to capture owned nodes, portal nodes including portals on other boards, and edges before deleting. Verify a delete of an owned card, a delete of a portal source, a cross-board portal capture, and a page delete each restore in one undo with `tests/boards.rs`.
- [x] 3.5 Add `arrange_board` to clear only owned-card frames and leave portal cards and shapes in place. Verify one undo restores the previous frames.
- [x] 3.6 Update the commands and queries tables in `lognotes-core/SPEC.md`. Verify every command in the table exists on `Store` and every new error variant is documented.

## 4. Export and import

- [x] 4.1 Write the `whiteboard:: true` marker for a board page in `export.rs`, before the page's bullets. Verify with a test that the board file has the marker, its owned blocks, and no portal cards, shapes, edges, or positions.
- [x] 4.2 Add the raw pre-scan in `read_folder` for the marker, before `parse`. Verify with tests for a marked page with blocks, a marked page with no blocks, an unmarked page, a marker in a journal file, and a re-import that keeps existing portal cards and shapes.
- [x] 4.3 Update the export and import section of `lognotes-core/SPEC.md` with the marker rule and the loss warning. Verify the documented behavior matches the tests in `tests/export_import.rs`.

## 5. Bridge and snapshot

- [x] 5.1 Add `Mode::Board(String)` and the board snapshot builder in `journal.rs`: materialize missing derived rows, one node join read, markdown and mermaid rendering, route per edge, and the missing-card branch. Verify with unit tests for an owned card, a portal card, a detached card, and an edge, and that a second snapshot writes nothing.
- [x] 5.2 Add the one `board` JSON payload with `nodes` and `edges` arrays and the roles named in the design. Verify with a unit test that reads a node and an edge and that the node order follows `z_key`.
- [x] 5.3 Add the board invokables and `Command` variants, including typed refusals that answer with a note rather than `Outcome::error`. Verify with a test that a duplicate edge leaves the board on screen and sets `note`.
- [x] 5.4 Add the board view rules to `lognotes-qt/SPEC.md`: `Mode::Board`, the one board payload, the view modes, and the snapshot rules. The document describes the one board payload, the view modes, and the snapshot rules, and names every invokable in `journal.rs`.

## 6. The QML canvas

- [x] 6.1 Add `BoardView.qml` with the viewport, scaled world, grid, pan, zoom, and fit. Verify by opening a board in the live test and taking a screenshot.
- [x] 6.2 Render cards: rich `html`, mermaid `diagram`, marker, schedule, source page, and the `Missing block` state. Verify a card with a mermaid fence draws the diagram and a detached card shows `Missing block`.
- [x] 6.3 Render shapes: rectangle, ellipse, and diamond delegates with labels and theme-role styles. Verify each shape draws in light and dark.
- [x] 6.4 Render edges: routes, arrowheads, labels, and edge hit testing. Verify a click within the tolerance selects an edge and a click outside does not.
- [x] 6.5 Implement selection, marquee, drag, resize, connect, delete, new card, new portal, new note, and shape tools with a commit on release. Verify one undo per gesture in the live test.
- [x] 6.6 Add the keyboard paths and the focus and selection rings from the design. Verify Tab reaches every node and `Delete` removes the selection.
- [x] 6.7 Add the board header, outline toggle, new-board dialog, and block picker; wire the main window's `view === "board"` branch. Verify the board opens from the sidebar, the switcher, and a `[[link]]`.
- [x] 6.8 Verify the existing window still passes the live test with no board open, so the board branch did not disturb the column, search, settings, or dialogs.

## 7. Project records

- [x] 7.1 Update `architecture.md`: remove whiteboards from the out-of-scope list, add the board decision and its invariants, and name the schema and the owned and portal card rules. Verify the document does not contradict `design.md` or the new specs.
- [x] 7.2 Update `goal-and-requirements.md`: remove whiteboards from the out-of-scope list and add the board capability. Verify the capability matches `proposal.md`.
- [x] 7.3 Update `README.md` with boards in the feature list and the export caveat. Verify the README's claims match the implemented commands.

## 8. Integration

- [x] 8.1 Extend `lognotes-qt/src/livetest.rs` with the board scenario: create a board from a page, drag cards, undo once, connect and label, edit a card and see the block change on its page, add a portal from another page, delete the source and see the card detach, undo and see it reattach, export, and re-import. Verify with `make livetest` and screenshots in light and dark.
- [x] 8.2 Assert the SQLite side effects of the scenario: `board`, `node`, and `edge` rows after each gesture and after undo. Verify with the livetest's database checks.
- [x] 8.3 Run `make test`, `make lint`, and `make livetest`. Verify all three pass and attach the screenshot paths to the change.
- [x] 8.4 Run `openspec validate add-whiteboard --strict`. Verify the change has no validation errors or warnings.

## Workflow follow-up

- Archive the change after the project's review requirements are satisfied.
- Verify the archived result against the main specs.
