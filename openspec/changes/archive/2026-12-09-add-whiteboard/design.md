# Design

## Context

See `proposal.md` for the motivation. The current state that shapes this design:

- Schema v3 holds `page`, `block`, `block_link`, `block_fts`, and `setting`. A page owns an ordered tree of
  blocks. Block text is canonical for markdown, links, tags, search, and the export.
- `Store::exec` is the only write point. It applies an `Action` and records the inverse, so undo and redo
  stay symmetric without a second write path.
- One worker thread owns the SQLite connection. Commands cross a channel, and the GUI receives a flat-row
  snapshot that replaces the model wholesale.
- `journal.view` is `"journal"`, `"page"`, or `"search"`. A page snapshot carries the page's blocks and its
  linked references.
- A block at rest is escaped HTML from `markdown::to_html_block`. A mermaid fence is rendered to SVG on the
  worker thread and cached by content hash.
- The theme lives in the database. Every QML colour comes from one `theme` object with role names.
- Whiteboards are listed as out of scope in `goal-and-requirements.md` and `architecture.md`.

Three designs were compared before this one: a block canvas that treats a page's tree as the diagram, a
freehand vector document in the Excalidraw style, and a portal canvas of cards that reference blocks. The
comparison is below. This design takes the portal canvas as the base because it is the only shape that
keeps block text canonical while allowing a diagram that spans pages. It adds the block canvas's owned
cards and derived layout, and the freehand document's exported picture, without taking its second text
store.

## Goals / Non-Goals

**Goals:**

- A named page can be a board with a real canvas: cards, shapes, directed edges, labels, pan, zoom,
  selection, drag, resize, and one undo per gesture.
- A card's text is a block. A board can own blocks, portal blocks from other pages, or both, and never
  stores a copy of the text.
- Opening a page as a board draws its own blocks as a diagram with no setup. New diagrams can be built
  from scratch on the same canvas.
- Deleting a source block never destroys authored layout silently. An owned card goes with its block; a
  portal card detaches and can be relinked.
- The Markdown export keeps the board's own notes and names what it loses.
- Light and dark work from the existing theme. Every action has a keyboard path.

**Non-Goals:**

- Freehand ink, images, SVG import, groups, frames, and presentation mode. Freehand is phase 2.
- Elbow routing and automatic edge layout. Edges are straight lines in v1.
- Collaboration, sync, accounts, plugins, web embeds, LaTeX, and PDF.
- A second editor or a second text store. Shape labels and edge labels are short annotations; notes are
  blocks.
- Agent reads or writes of boards. The MCP bridge keeps its current surface.
- More than one canvas per page. A page has one board or none.

## Why this shape

The arena compared three directions against the app's constraints. The table records the trade-offs that
decided the base.

| | **A. block canvas** | **B. freehand document** | **C. portal canvas** |
| --- | --- | --- | --- |
| Card is | a block of this page | a shape or text box | a reference to a block on any page |
| Text truth | the block | the shape | the block |
| Cross-page cards | no | not applicable | yes |
| Shapes and ink | none | full | simple shapes |
| New text outside blocks | edge labels | shape labels and text | notes and shape labels |
| Reuse of links, search, backlinks, mermaid | total | low | high |
| Opening cost | free derived tree | empty page | empty board |
| Export | notes, layout lost | a picture | board name and notes, layout lost |
| Ship size | smallest | largest | middle |
| Fatal weakness | cannot span pages or draw a shape | second text surface the graph cannot see | new nodes want a home |

This design keeps C's schema and identity model, takes A's owned blocks and derived layout, and takes B's
single geometry law for screen and SVG export. It rejects A's "no card table" because that forecloses
cross-page cards, and it rejects B's shape labels as note text because that creates a second text surface.

## Decisions

### A board is a named page with a canvas, and its own blocks are owned cards

A board is a `page` row with a `board` row. The page gives it a name, `name_key`, favourite, visit order,
rename, delete, links, backlinks, and search for free. The board row gives it a canvas. A journal day cannot
become a board, because a board needs a stable name and a day already has a date.

A page's own blocks are the board's **owned cards**. This is the block canvas idea, and it fixes the
portal canvas's worst usability problem: a new node does not have to be created on today's journal. The
user creates `Auth flow`, presses `N`, and the new block lands on `Auth flow`. The page outline and the
board are two views of the same blocks. Editing either edits the block.

A card that points at a block on another page is a **portal card**. A board can mix owned and portal
cards. The two relationships are different on purpose:

| | owned card | portal card |
| --- | --- | --- |
| Block lives on the board page | yes | no |
| Delete the block | card goes with it | card detaches |
| Delete the card | asks to delete the block | never deletes the block |
| Editing the card | edits the block | edits the block |
| Auto-layout | yes, until moved | no, always placed by hand |

**Alternatives considered.** A separate board namespace would need its own `name_key` and a merged
switcher, and `[[Board]]` would create a page that shadows the board. Extending `page.kind` to `'board'`
needs a table rebuild because SQLite cannot alter a `CHECK`, and it still needs a rule for a page that is
also an outline. A standalone document with its own name, as in B, loses `[[links]]`, backlinks, rename,
delete, the sidebar, and search. The page row already does all of it.

### Three tables, and a card never stores text

Schema v4 is additive.

```sql
CREATE TABLE board (
  page_id    INTEGER PRIMARY KEY REFERENCES page (id) ON DELETE CASCADE,
  background TEXT NOT NULL DEFAULT 'grid' CHECK (background IN ('grid','dots','plain')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE node (
  id              INTEGER PRIMARY KEY,
  board_id        INTEGER NOT NULL REFERENCES board (page_id) ON DELETE CASCADE,
  kind            TEXT NOT NULL CHECK (kind IN ('card','shape')),

  -- A card is owned by this board or portals a block elsewhere. At most one.
  own_block_id    INTEGER REFERENCES block (id) ON DELETE CASCADE,
  portal_block_id INTEGER REFERENCES block (id) ON DELETE SET NULL,

  -- Shapes only. A card has no shape, and a shape has no block.
  shape           TEXT CHECK (shape IN ('rect','ellipse','diamond','path')),
  text            TEXT NOT NULL DEFAULT '',
  points          TEXT,  -- JSON [[x,y],...] for a path; phase 2 writes it

  x               REAL NOT NULL,
  y               REAL NOT NULL,
  w               REAL NOT NULL CHECK (w >= 48),
  h               REAL NOT NULL CHECK (h >= 32),
  z_key           TEXT NOT NULL,
  frame_source    TEXT NOT NULL DEFAULT 'derived'
                    CHECK (frame_source IN ('derived','authored')),

  stroke          TEXT NOT NULL DEFAULT 'border'
                    CHECK (stroke IN ('border','text','textMuted','accent','danger','success','warning','none')),
  fill            TEXT NOT NULL DEFAULT 'none'
                    CHECK (fill IN ('none','page','panel','rule','hover','accentBg','dangerBg','successBg','warningBg')),
  stroke_width    REAL NOT NULL DEFAULT 2 CHECK (stroke_width >= 0),
  dash            TEXT NOT NULL DEFAULT 'solid' CHECK (dash IN ('solid','dashed','dotted')),
  opacity         REAL NOT NULL DEFAULT 1 CHECK (opacity > 0 AND opacity <= 1),

  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL,

  CHECK ((kind = 'shape') = (shape IS NOT NULL)),
  CHECK (kind <> 'shape' OR (own_block_id IS NULL AND portal_block_id IS NULL)),
  CHECK (own_block_id IS NULL OR portal_block_id IS NULL),
  CHECK (kind <> 'card' OR text = ''),
  CHECK (length(text) <= 120),
  CHECK (instr(text, char(10)) = 0),
  CHECK (shape IS NOT 'path' OR points IS NOT NULL),
  CHECK (points IS NULL OR shape IS 'path'),
  CHECK (frame_source = 'authored' OR (kind = 'card' AND own_block_id IS NOT NULL)),
  UNIQUE (id, board_id)
);
CREATE UNIQUE INDEX node_z ON node (board_id, z_key);
CREATE UNIQUE INDEX node_own ON node (board_id, own_block_id) WHERE own_block_id IS NOT NULL;
CREATE UNIQUE INDEX node_portal ON node (board_id, portal_block_id) WHERE portal_block_id IS NOT NULL;
CREATE INDEX node_own_block ON node (own_block_id);
CREATE INDEX node_portal_block ON node (portal_block_id);

-- The two partial unique indexes do not see each other, so a block could be owned
-- and portaled onto the same board. These triggers close that gap.
CREATE TRIGGER node_block_once_insert BEFORE INSERT ON node
WHEN (NEW.own_block_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM node WHERE board_id = NEW.board_id AND portal_block_id = NEW.own_block_id))
  OR (NEW.portal_block_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM node WHERE board_id = NEW.board_id AND own_block_id = NEW.portal_block_id))
BEGIN SELECT RAISE(ABORT, 'a block appears once per board'); END;

CREATE TRIGGER node_block_once_update BEFORE UPDATE OF own_block_id, portal_block_id ON node
WHEN (NEW.own_block_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM node WHERE board_id = NEW.board_id AND id <> NEW.id
          AND portal_block_id = NEW.own_block_id))
  OR (NEW.portal_block_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM node WHERE board_id = NEW.board_id AND id <> NEW.id
          AND own_block_id = NEW.portal_block_id))
BEGIN SELECT RAISE(ABORT, 'a block appears once per board'); END;

-- Owned and portal are different relations, not a label on one relation.
CREATE TRIGGER node_card_owner_insert BEFORE INSERT ON node
WHEN (NEW.own_block_id IS NOT NULL
      AND (SELECT page_id FROM block WHERE id = NEW.own_block_id)
          IS NOT (SELECT page_id FROM board WHERE page_id = NEW.board_id))
  OR (NEW.portal_block_id IS NOT NULL
      AND (SELECT page_id FROM block WHERE id = NEW.portal_block_id)
          IS (SELECT page_id FROM board WHERE page_id = NEW.board_id))
BEGIN SELECT RAISE(ABORT, 'owned and portal cards point at different pages'); END;

CREATE TRIGGER node_card_owner_update BEFORE UPDATE OF own_block_id, portal_block_id ON node
WHEN (NEW.own_block_id IS NOT NULL
      AND (SELECT page_id FROM block WHERE id = NEW.own_block_id)
          IS NOT (SELECT page_id FROM board WHERE page_id = NEW.board_id))
  OR (NEW.portal_block_id IS NOT NULL
      AND (SELECT page_id FROM block WHERE id = NEW.portal_block_id)
          IS (SELECT page_id FROM board WHERE page_id = NEW.board_id))
BEGIN SELECT RAISE(ABORT, 'owned and portal cards point at different pages'); END;

CREATE TABLE edge (
  id         INTEGER PRIMARY KEY,
  board_id   INTEGER NOT NULL,
  from_node  INTEGER NOT NULL,
  to_node    INTEGER NOT NULL,
  label      TEXT NOT NULL DEFAULT '',
  style      TEXT NOT NULL DEFAULT 'solid' CHECK (style IN ('solid','dashed')),
  arrow      TEXT NOT NULL DEFAULT 'end' CHECK (arrow IN ('none','end','both')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  FOREIGN KEY (from_node, board_id) REFERENCES node (id, board_id) ON DELETE CASCADE,
  FOREIGN KEY (to_node, board_id) REFERENCES node (id, board_id) ON DELETE CASCADE,
  CHECK (from_node <> to_node),
  CHECK (length(label) <= 120),
  CHECK (instr(label, char(10)) = 0),
  UNIQUE (board_id, from_node, to_node)
);

CREATE TRIGGER board_named_page BEFORE INSERT ON board
WHEN (SELECT kind FROM page WHERE id = NEW.page_id) <> 'page'
BEGIN SELECT RAISE(ABORT, 'a board must be a named page'); END;
```

The CHECKs carry the domain rules:

- A board cannot be attached to a journal day. The trigger is the only guard that does not depend on the
  caller remembering.
- A shape has a shape kind and no block. A card has a block reference or is detached, and no text.
- A card cannot own and portal at once. A detached card has both references null, which is the state that
  renders as `Missing block`.
- A block appears at most once per board. Each reference has a partial unique index, and the two
  `node_block_once` triggers catch a block that is owned on one node and portaled on another. The same
  block can appear on two different boards.
- An owned card's block lives on the board page, and a portal card's block lives elsewhere. The two
  `node_card_owner` triggers refuse the other combination.
- An edge cannot cross boards, because the board id is part of the composite key on both endpoints.
- A paint-order collision is impossible, because `(board_id, z_key)` is unique. `z_key` reuses
  `order::key_between`, the fractional key that already orders sibling blocks.

`path` is reserved for phase 2 and no v1 command writes it. The `points` column is the one phase-2
scaffold, and the CHECKs keep a path without points out of the database.

**Alternatives considered.** One JSON document per board fails per-gesture undo, hit testing, partial
unique indexes, and cross-board integrity. A separate `board_edge` shape table, as in B, duplicates
selection, style, and delete rules for a second row type. Storing a card's text on the node, even as a
cache, is the second truth the app exists to avoid.

### Owned cards derive a layout; portal cards and shapes are placed by hand

`board::layout(owned_blocks, current_frames) -> BoardLayout` is a pure function in core. Every card and
shape has a node row, so every card has a stable id for selection and edges. An owned card's row starts
with `frame_source = 'derived'`, and the layout recomputes that frame. A moved or resized owned card flips
to `frame_source = 'authored'`, keeps its frame, and becomes an obstacle for the rest. Portal cards, shapes,
and detached cards are always authored.

The first board snapshot materializes a derived row for every owned block that lacks one, in one
idempotent transaction outside undo. Opening a page already records a visit, so the board does not add a
new read-write surprise. A block added to the board page from the outline gets its derived row on the next
snapshot.

The board reads the same fold-aware block list as the column. A folded owned card's children are absent
from the layout, and unfolding brings them back without a write. This is the rule in the
`block-arrangement` delta.

The layout is the on-ramp, not a graph algorithm:

- One column per tree depth. Column width is the widest card in that column plus a gap.
- Pre-order visits cards. An unplaced card takes the next free slot in its column.
- An authored frame, inflated by a 16-point gap, pushes the cursor down until the slot is free.
- Height comes from the block's line count and a mermaid fence grows it. A resize overrides the estimate.
- Parent-to-child guide lines are drawn only when neither endpoint has an authored frame.

`arrange` clears authored frames for owned cards and re-derives the tree. It leaves portal cards and shapes
where they are, because they have no tree relation to arrange. One undo entry.

**Alternatives considered.** Deriving positions for portal cards would invent a relation the person did
not draw. Persisting a derived frame as authored would freeze an algorithm that should improve; the
`frame_source` column lets a derived row be recomputed. A packed grid for all nodes would ignore the tree
that is already there.

### Card text is live, notes are owned cards, and shapes are short annotations

A card has no text column. The worker reads the block that the card owns or portals and fills the snapshot
with the same `html` and `diagram` roles a block row uses. Editing a card sends the ordinary block update.
Links, tags, markers, schedules, search, and the export follow because the text is the block.

A sticky note is an owned card with a note style. It is a block on the board page, so it exports as a
bullet and appears in the outline. This deletes the portal design's separate `note` text kind and keeps
one editor.

A shape label and an edge label are the only board-authored text. Both are trimmed to one line, capped at
120 characters, and never scanned for `[[links]]` or `#tags`. A label that looks like a link stays literal
and creates no page. The cap is the containment: a board cannot become a shadow notebook with no owner and
no backlinks.

**Alternatives considered.** A `note` table with its own markdown is a second text surface the graph cannot
search or export. A card title override, as draw.io allows, gives a block two titles with no provenance
rule. Freehand text is the same problem at a larger scale, and it waits for phase 2.

### Delete detaches a portal and takes an owned card with its block

The two relationships need different deletion rules.

| Event | Owned card | Portal card |
| --- | --- | --- |
| Block text edited | unchanged, reads live | unchanged, reads live |
| Block deleted | card goes with it | card detaches, keeps position and edges |
| Page deleted | cards of that page's blocks go | cards to those blocks detach |
| Card deleted | asks to delete the block | never deletes the block |
| Board deleted | page, nodes, and edges go | page, nodes, and edges go |
| Undo | block, card, frame, and edges return | block returns and the card reattaches |

The foreign keys encode the steady state: `own_block_id` cascades, `portal_block_id` sets null. Undo needs
more than the steady state, so every delete command captures the affected nodes and edges before it
deletes. The capture crosses boards: deleting a block or a page also captures every portal node on any
other board that points at the deleted blocks, because the foreign key would otherwise null them with no
way back. `Delete` and `DeletePage` compose the restore in the right order: page, then blocks, then owned
nodes, then reattached portals, then edges. A test asserts the order and the cross-board capture, not only
the final state.

A detached card is a deliberate state, not a broken one. It renders with `Missing block`, offers Relink and
Remove, and keeps its geometry and edges. Relink picks another block in one undo step. If the source block
comes back through undo, the captured reattach restores the same card.

**Alternatives considered.** Always cascade destroys authored layout when an unrelated note is deleted.
Always detach leaves owned cards behind with no block and makes a board page's own delete feel broken. A
foreign key from a portal that cascades and one that sets null cannot be chosen per row in SQLite, so the
schema uses two nullable references and a CHECK.

### Undo is a board operation inside the existing history

`Action` grows one variant that wraps a board operation.

```rust
enum Action {
    // Existing variants stay.
    Board(BoardOp),
}

enum BoardOp {
    AddNode { record: NodeRecord },
    RemoveNodes { nodes: Vec<NodeRecord>, edges: Vec<EdgeRecord> },
    MoveNodes { moves: Vec<(i64, Point)> },
    ResizeNode { id: i64, w: f64, h: f64, rotation: f64 },
    SetNodeText { id: i64, text: String },
    SetNodeStyle { id: i64, style: NodeStyle },
    SetCardBlock { id: i64, own: Option<i64>, portal: Option<i64> },
    AddEdge { record: EdgeRecord },
    RemoveEdges { records: Vec<EdgeRecord> },
    SetEdgeLabel { id: i64, label: String },
    SetEdgeStyle { id: i64, style: EdgeStyle },
    AddBoard { record: BoardRecord },
    RemoveBoard { record: BoardRecord },
}
```

Every board command validates, applies in one transaction, and returns its inverse through
`Store::exec`. The gesture table is the contract.

| Gesture | Command | One undo entry |
| --- | --- | --- |
| Draw a shape | `add_shape` | yes |
| Create a card | `add_card` or `add_card_with_block` | yes |
| Add a portal | `add_portal` | yes |
| Drag one or many nodes | `move_nodes` | yes, committed on release |
| Resize | `resize_node` | yes, committed on release |
| Type a shape label | `set_node_text` | yes, committed on blur |
| Change node style | `set_node_style` | yes |
| Connect two nodes | `add_edge` | yes |
| Label an edge | `set_edge_label` | yes |
| Delete a selection | `remove_nodes` | yes, nodes and edges together |
| Relink a detached card | `repoint_card` | yes |
| Arrange owned cards | `arrange_board` | yes, a composite of frame removals |
| Select, pan, zoom, fold, open a picker | none | no |

`add_portal` refuses a block that lives on the board page. That block is already an owned card, so the
command uses `add_owned_card`, and the schema trigger is the backstop.

Moving or resizing an owned card flips `frame_source` to `authored`. The inverse restores the old frame
and the old source, so undo of a first drag returns the card to the derived layout. `arrange_board` flips
owned cards back to `derived` and recomputes.

A nudge burst from a held arrow key coalesces into one move when the selection and the direction are
unchanged and the keys stop within 500 ms. A second selection or a blur flushes it.

### Snapshot delivery uses one board payload and one mode

`Mode` grows `Board(String)` and `Outline(String)`. `Outcome` grows a `board` payload, and `Journal` exposes
one `board` JSON value: page id, name, background, world size, a `nodes` array, and an `edges` array.

A node carries `nodeId`, `blockId` (-1 for a shape), `kind`, `x`, `y`, `w`, `h`, `text`, `raw`, `html`,
`diagram`, `diagramError`, `marker`, `scheduled`, `source`, `missing`, `shape`, `stroke`, `fill`,
`strokeWidth`, `dash`, and `opacity`. An edge carries `edgeId`, `fromNode`, `toNode`, `label`, `style`,
`arrow`, `ax`, `ay`, `bx`, `by`, `labelX`, and `labelY`.

Why one payload instead of more row kinds on the column model or a second `QAbstractListModel`:

- A journal row is a line with a depth. A canvas item has absolute geometry, a paint order, and a second
  entity type. The role vocabularies do not overlap, so folding them into the column model would add a guard
  to every delegate branch.
- `ListView` and its delegates branch on `kind`, `firstBlockRow`, the agenda splice, and the caret restore.
  A `board-shape` kind would need a guard in each.
- A canvas needs item identity through a drag. A `Repeater` over a reset-per-snapshot array is the right
  shape, and one JSON property is how the bridge already ships `sidebar`, `hits`, and `page_names`.
- A second `QAbstractListModel` would add a model class, a second reset path, and its own role enum for the
  same data. The payload is a few hundred nodes at personal scale; parsing it once per snapshot is cheaper
  than the bridge surface a second model costs.

The worker builds the payload only in board mode: one `node LEFT JOIN block LEFT JOIN page` read, the same
markdown and mermaid rendering as a block at rest, and `board::route` for each edge. A detached portal has
no block row and takes the missing branch. When the view is not a board, the worker does not build the
payload at all.

Selection, marquee, zoom, pan, the open editor, and the hovered handle live in `BoardView`. They are not
stored and not undoable. Selection is restored by node id after a snapshot, because indices do not survive
a rebuild.

### The canvas is a scaled Item with two Repeaters and a Canvas

No web engine and no scene-graph library. The board is one clipped `Item` beside the sidebar, with a
header strip and a `Flickable`.

```text
BoardView.qml [1] ← required theme, journal, model
├── header [1a] ← name · outline toggle · star · arrange · counts
└── viewport [1b] ← clip, pan and zoom
    └── world [1b1] ← scale: zoom, transform origin top-left
        ├── Canvas grid [1b1a] ← theme.rule at low opacity
        ├── Canvas edges [1b1b] ← labels, arrowheads, routes
        ├── Repeater shapes [1b1c] ← Canvas delegates, z: node.z
        ├── Repeater cards [1b1d] ← text, diagram, marker, editor
        └── MouseArea surface [1b1e] ← marquee, empty click, edge hit
```

Rendering rules:

- The world stays unscaled. Only its `scale` changes, and `contentWidth` and `contentHeight` are the world
  size times the zoom. Input inside the world maps to board coordinates, so stored coordinates are the
  coordinates the user drags.
- Cards are `Rectangle`s with a rich `Text` over `html` and an `Image` over `diagram`. Links are inert on a
  plain click and follow on `Ctrl`+click, the same rule as the block editor.
- Shapes are `Canvas` delegates. Edges and the grid are two `Canvas` items behind the nodes. Arrowheads are
  drawn, not glyphs.
- Drag moves selected delegates locally with `dragDX` and `dragDY`. The store sees one command on release.
- Hit testing is a pure core function over the cached node rows, called on the GUI thread. A point tests
  cards and shapes, then edges by segment distance, with a tolerance of `max(6 / zoom, 2)` board units.
  Marquee uses the same cached rows.
- Zoom is 0.25 to 2.0. `Ctrl`+wheel keeps the pointer's board point fixed, `Ctrl+0` fits, and `Ctrl+1`
  is 100%. Pan is wheel, `Shift`+wheel for horizontal, and `Space`+drag or middle-drag.
- The card editor is the same plain `TextEdit` and the same debounce, IME hold, `rebuilding` suppression,
  and delegate-claimed `Ctrl+Z` as the column. The editor commits through the ordinary block update.

**Alternatives considered.** A `ListView` imposes a linear layout and destroys absolute geometry. A
`QtQuick.Shapes` graph would be crisp but adds a deployment module; one `Canvas` for the drawing layer and
`Rectangle` cards need nothing beyond Qt Quick. Virtualising the canvas waits for phase 2. A 3D or
scene-graph view is outside this app's scope.

### Keyboard and accessibility

The canvas is one focus scope.

| Key | Action |
| --- | --- |
| `V` / `R` / `O` / `D` | select, rectangle, ellipse, diamond |
| `C` then two nodes | connect; `Enter` finishes, `Esc` cancels |
| `N` / `A` | new card on the board page / add a portal from the block picker |
| `S` or double-click empty canvas | new sticky note |
| `Tab` / `Shift+Tab` | next or previous node in reading order |
| arrows / `Shift`+arrows | nudge 1 or 10 board units |
| `Enter` | edit the selected block or shape label |
| `Delete` / `Backspace` | remove the selection |
| `Ctrl+Z` / `Ctrl+Shift+Z` | undo and redo |
| `Ctrl+A` | select all |
| `Ctrl+0` / `Ctrl+1` | fit / 100% |
| `Esc` | clear selection, then cancel the tool, then leave the board |

A canvas is not a natural screen-reader surface. The honest answer is a keyboard path to every node, a
visible focus ring, an `Accessible.name` on each node that names its kind and first line, and the page
outline as the complete linear reading of the same blocks. Colour is never the only cue: markers keep
their letters, a missing card says `Missing block`, and an arrowhead shows direction.

### Export, import, and backup

Export writes a board page as its own blocks plus a marker.

```markdown
whiteboard:: true

- Login
- Token
- API
```

The marker is a page property Logseq 0.x ignores. The board's owned blocks are ordinary bullets, so the
notes survive and the board can be rebuilt. Portal cards, shapes, edges, edge labels, and positions are not
in the folder. The export confirmation says so.

Import must read the raw file, not only the parsed bullets. `export.rs::parse` drops every non-bullet line
when no bullet is open, so `read_folder` scans the raw text for the marker first. A marked page creates a
board and imports its bullets as owned blocks. The derived layout places them. Existing portal cards,
shapes, and the positions of nodes that survive are left untouched. An edge attached to an owned block
that the import replaces is removed with that block and returns with one undo. A portal whose source is
absent from the imported graph detaches. A marker in a `journals/` file is ignored, because a journal day
cannot be a board.

**Alternatives considered.** A `lognotes-board` fence in the page file is a second document format hidden
inside the note export, and the parser drops it. A `boards/<name>.json` sidecar is the phase-2 option for
carrying layout explicitly; it is not in v1 because the export's promise is a folder Logseq reads.
Rasterising the canvas into the Markdown is not a data format.

Backup and restore already copy the whole SQLite file. Boards are inside it. There is no new backup kind
and no second artifact.

### Theming and packaging

Every colour comes from the existing `theme` object. The canvas surface is `panel`, the grid is `rule` at
low opacity, cards are `page` with a `border`, selection is `accent`, and missing cards use `danger`. Shape
styles store role names, not hex values, so a board drawn in light mode reopens in dark mode and a third
theme is only another table of roles.

The only new modules are the Qt Quick `Canvas` item, which is already part of Qt Quick, and the existing
SVG image plugin for mermaid diagrams. No web engine, no new crate, no new runtime.

## Phasing

**v1, one person can ship:**

- Schema v4 with `board`, `node`, `edge`, the indexes, and the named-page trigger.
- `lognotes-core::board` with `Point`, `Rect`, `layout`, `route`, `hit_test`, `nodes_within`, `fit`, and
  SVG `d` helpers. Pure functions with `cargo test` coverage.
- Store commands and `Action::Board`, including capture-before-delete for `Delete`, `DeletePage`, and
  `RestorePage`.
- `Mode::Board`, the two models, the invokables, and the board snapshot.
- `BoardView.qml` with the canvas, cards, shapes, edges, pan, zoom, selection, drag, resize, connect,
  label, delete, undo, fold, and keyboard.
- Owned cards, portal cards, sticky notes, rect, ellipse, and diamond shapes, straight labelled edges.
- SVG export from the same geometry the canvas draws. PNG export can wait.
- The marker in export and the raw pre-scan in import.
- Docs and the live test.

**Phase 2:**

- Freehand `path` nodes and a pen tool.
- Images stored by content hash, served through the diagram-cache pattern.
- Elbow routing, edge label placement, and port anchors.
- PNG export and clipboard copy.
- Groups and frames.
- Label search and an `Appears on N boards` query for a block.
- A `boards/<name>.json` sidecar as an explicit, separate export.

**Non-goals, restated:** collaboration, sync, accounts, plugins, web embeds, LaTeX, PDF, presentation
mode, templates, multiple canvases per page, and agent writes to boards.

## Risks / Trade-offs

- **A card has two parents: the page owns the text, the board owns the place.** The schema refuses a card
  that stores text, and the snapshot reads the block. The remaining cost is conceptual, and the card header
  names its source page while the editor is open.
- **A detached card is a new state.** It is visible, labelled, and recoverable. A `missing` count in the
  header is cheap if the state becomes noisy.
- **The first board snapshot writes derived node rows.** It is idempotent, outside undo, and one row per
  owned block. A second snapshot writes nothing, and opening a page already writes its visit counter.
- **The Markdown export loses the canvas.** The board's own notes survive as blocks and the marker keeps
  the board's name. The confirmation names the loss. A sidecar is phase 2.
- **The undo capture changes existing actions.** `Delete`, `DeletePage`, and `RestorePage` grow payloads.
  Every construction site is inside `store.rs`, and a test deletes an owned card and a portal card and
  checks both inverses.
- **Geometry is a bug surface.** Hit testing, edge clipping, marquee intersection, and fit live in pure
  core functions with tests. The live test drags, resizes, connects, zooms, and clicks a node at a corner.
- **A board page with hundreds of blocks is crowded.** The derived layout is a starting point, not a graph
  layout engine. The comfort ceiling is about 200 nodes, and culling waits for phase 2.
- **Paint order is a fractional text key.** It is the same mechanism as block order, with the same key
  growth on repeated mid-inserts. At board scale the growth is invisible.
- **The marker is a Logseq property.** A graph imported by a build that does not know boards keeps the
  bullets and drops the marker. That is the intended degradation.
- **The board view leaves the agent surface unspecified.** The MCP bridge keeps its current tools and does
  not read or write boards in v1. The page outline still exposes the board's own blocks.

## Migration Plan

1. **Core first.** Add `board.rs`, bump `SCHEMA_VERSION` to 4, append the v4 step, extend `Action`, add the
   commands and the capture rules. Add `tests/fixtures/v3.sql` and extend the migration tests.
   `cargo test` proves layout, geometry, undo symmetry, and the schema CHECKs without Qt.
2. **Bridge.** Add `Mode::Board`, `Outcome.board`, the two models, the board properties, and the
   invokables. Keep the row model untouched apart from the empty reset in board mode.
3. **QML.** Add `BoardView.qml` and the main window's board branch, the outline toggle, the new-board
   dialog, the block picker, and the shape toolbar. Keep existing object names and add new ones.
4. **Export and import.** Add the marker writer and the raw pre-scan. Add tests for a board file, a marker
   with no blocks, a marker in a journal file, and a re-import that keeps portal cards and shapes.
5. **Docs.** Remove whiteboards from the out-of-scope lists. Add the board capability and the invariants
   to `architecture.md` and `goal-and-requirements.md`. Add the schema, commands, and queries to
   `lognotes-core/SPEC.md`, and the mode and canvas rules to `lognotes-qt/SPEC.md`. Add boards to the
   README.
6. **Live test.** Create a board on a page with two branches, drag cards, undo once, connect and label,
   edit a card and see the block change on its page, add a portal from another page, delete the source and
   see the card detach, undo and see it reattach, export and re-import, and screenshot light and dark.
7. **Rollback.** The v4 step is additive, but an older binary refuses a v4 file by design. The way back is
   the pre-migration copy. Reverting the code without restoring that copy is not supported.

## Open Questions

- Should a portal card show a short source header (`on Project Alpha`)? The design says yes; the exact
  placement can wait.
- Should a block's page show `Appears on 2 boards`? It is a cheap reverse query, not in v1.
- Should note and shape text be searchable? They are board content, not blocks. A separate index is a
  later decision.
- Should the same block appear twice on one board for fan-out? The unique index says no in v1.
- Should zoom and pan persist per board? Folding persists outside undo, so a viewport setting would be
  consistent, but v1 keeps it session-only.
- Should the agent bridge read a board? The page outline is the v1 answer.
