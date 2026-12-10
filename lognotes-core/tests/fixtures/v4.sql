-- A version 4 graph: v3 plus the node/edge whiteboard, with a board page and a card on a block.
PRAGMA user_version = 4;

CREATE TABLE page (
  id           INTEGER PRIMARY KEY,
  name         TEXT NOT NULL,
  name_key     TEXT NOT NULL UNIQUE,
  kind         TEXT NOT NULL CHECK (kind IN ('page', 'journal')),
  journal_date TEXT,
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL,
  favourite    INTEGER NOT NULL DEFAULT 0,
  visit_order   INTEGER,
  CHECK ((kind = 'journal') = (journal_date IS NOT NULL))
);
CREATE UNIQUE INDEX page_journal_date ON page (journal_date) WHERE journal_date IS NOT NULL;
CREATE INDEX page_recent ON page (visit_order DESC) WHERE visit_order IS NOT NULL;
CREATE INDEX page_favourite ON page (name_key) WHERE favourite = 1;

CREATE TABLE block (
  id             INTEGER PRIMARY KEY,
  page_id        INTEGER NOT NULL REFERENCES page (id) ON DELETE CASCADE,
  parent_id      INTEGER REFERENCES block (id) ON DELETE CASCADE,
  order_key      TEXT NOT NULL,
  content        TEXT NOT NULL DEFAULT '',
  marker         TEXT CHECK (marker IN ('TODO', 'DOING', 'DONE')),
  scheduled_date TEXT,
  collapsed      INTEGER NOT NULL DEFAULT 0,
  created_at     TEXT NOT NULL,
  updated_at     TEXT NOT NULL
);
CREATE UNIQUE INDEX block_sibling_order ON block (page_id, IFNULL(parent_id, 0), order_key);
CREATE INDEX block_page ON block (page_id);
CREATE INDEX block_agenda ON block (scheduled_date)
  WHERE scheduled_date IS NOT NULL AND marker IS NOT NULL;

CREATE TABLE block_link (
  block_id INTEGER NOT NULL REFERENCES block (id) ON DELETE CASCADE,
  page_id  INTEGER NOT NULL REFERENCES page (id) ON DELETE CASCADE,
  kind     TEXT NOT NULL CHECK (kind IN ('link', 'tag')),
  PRIMARY KEY (block_id, page_id)
);
CREATE INDEX block_link_page ON block_link (page_id);

CREATE VIRTUAL TABLE block_fts USING fts5 (content, content = 'block', content_rowid = 'id');

CREATE TRIGGER block_fts_insert AFTER INSERT ON block BEGIN
  INSERT INTO block_fts (rowid, content) VALUES (new.id, new.content);
END;
CREATE TRIGGER block_fts_delete AFTER DELETE ON block BEGIN
  INSERT INTO block_fts (block_fts, rowid, content) VALUES ('delete', old.id, old.content);
END;
CREATE TRIGGER block_fts_update AFTER UPDATE OF content ON block BEGIN
  INSERT INTO block_fts (block_fts, rowid, content) VALUES ('delete', old.id, old.content);
  INSERT INTO block_fts (rowid, content) VALUES (new.id, new.content);
END;

CREATE TABLE setting (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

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
  own_block_id    INTEGER REFERENCES block (id) ON DELETE CASCADE,
  portal_block_id INTEGER REFERENCES block (id) ON DELETE SET NULL,
  shape           TEXT CHECK (shape IN ('rect','ellipse','diamond','path')),
  text            TEXT NOT NULL DEFAULT '',
  points          TEXT,
  x               REAL NOT NULL,
  y               REAL NOT NULL,
  w               REAL NOT NULL CHECK (w >= 48),
  h               REAL NOT NULL CHECK (h >= 32),
  z_key           TEXT NOT NULL,
  frame_source    TEXT NOT NULL DEFAULT 'derived'
                    CHECK (frame_source IN ('derived','authored')),
  stroke          TEXT NOT NULL DEFAULT 'border',
  fill            TEXT NOT NULL DEFAULT 'none',
  stroke_width    REAL NOT NULL DEFAULT 2 CHECK (stroke_width >= 0),
  dash            TEXT NOT NULL DEFAULT 'solid' CHECK (dash IN ('solid','dashed','dotted')),
  opacity         REAL NOT NULL DEFAULT 1 CHECK (opacity > 0 AND opacity <= 1),
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL
);
CREATE UNIQUE INDEX node_z ON node (board_id, z_key);

CREATE TABLE edge (
  id         INTEGER PRIMARY KEY,
  board_id   INTEGER NOT NULL,
  from_node  INTEGER NOT NULL,
  to_node    INTEGER NOT NULL,
  label      TEXT NOT NULL DEFAULT '',
  style      TEXT NOT NULL DEFAULT 'solid' CHECK (style IN ('solid','dashed')),
  arrow      TEXT NOT NULL DEFAULT 'end' CHECK (arrow IN ('none','end','both')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TRIGGER board_named_page BEFORE INSERT ON board
WHEN (SELECT kind FROM page WHERE id = NEW.page_id) <> 'page'
BEGIN SELECT RAISE(ABORT, 'a board must be a named page'); END;

INSERT INTO page (id, name, name_key, kind, journal_date, created_at, updated_at) VALUES
  (1, 'My Project', 'my project', 'page', NULL, '2026-11-02T08:00:00Z', '2026-11-02T08:00:00Z'),
  (2, '2026-11-02', '2026-11-02', 'journal', '2026-11-02', '2026-11-02T08:00:00Z', '2026-11-02T08:00:00Z'),
  (3, 'Auth flow', 'auth flow', 'page', NULL, '2026-11-02T08:00:00Z', '2026-11-02T08:00:00Z'),
  (4, 'journal', 'journal', 'page', NULL, '2026-11-02T08:00:00Z', '2026-11-02T08:00:00Z');

INSERT INTO block (id, page_id, parent_id, order_key, content, marker, scheduled_date, collapsed, created_at, updated_at) VALUES
  (1, 1, NULL, 'a', 'the project home', NULL, NULL, 0, '2026-11-02T08:00:00Z', '2026-11-02T08:00:00Z'),
  (2, 2, NULL, 'a', 'working on [[My Project]] #journal', 'TODO', '2026-11-05', 0, '2026-11-02T08:01:00Z', '2026-11-02T08:01:00Z');

INSERT INTO block_link (block_id, page_id, kind) VALUES
  (2, 1, 'link'),
  (2, 4, 'tag');

INSERT INTO block_fts (block_fts) VALUES ('rebuild');

INSERT INTO board (page_id, background, created_at, updated_at) VALUES
  (3, 'grid', '2026-11-02T09:00:00Z', '2026-11-02T09:00:00Z');

INSERT INTO node
  (id, board_id, kind, own_block_id, portal_block_id, shape, text, points, x, y, w, h, z_key,
   frame_source, stroke, fill, stroke_width, dash, opacity, created_at, updated_at)
VALUES
  (1, 3, 'card', NULL, 1, NULL, '', NULL, 40, 40, 240, 80, 'a', 'authored',
   'border', 'none', 2, 'solid', 1, '2026-11-02T09:00:00Z', '2026-11-02T09:00:00Z'),
  (2, 3, 'shape', NULL, NULL, 'rect', 'note', NULL, 380, 40, 160, 80, 'b', 'authored',
   'border', 'none', 2, 'solid', 1, '2026-11-02T09:00:00Z', '2026-11-02T09:00:00Z');

INSERT INTO edge (id, board_id, from_node, to_node, label, style, arrow, created_at, updated_at)
VALUES (1, 3, 1, 2, 'then', 'solid', 'end', '2026-11-02T09:00:00Z', '2026-11-02T09:00:00Z');
