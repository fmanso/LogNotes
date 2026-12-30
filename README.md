# LogNotes

A personal, trimmed-down rebuild of the Logseq 0.x workflow: a journal-first outliner with block
references, scheduled blocks and an agenda — as a native desktop app, on a local database.

![The journal column: recent days, a block being edited, and the sidebar](docs/screenshot.png)

Notes are blocks in a nested outliner on a journal day or a page. `[[brackets]]` and `#tags` link pages and
collect references; tasks carry `TODO` / `DONE` markers and a `SCHEDULED` date, so what is due
shows up on today's page. Markdown is rendered where it is read — bold, code, headings, links, mermaid
diagrams, images — and the block you are typing in stays plain text.

## What it does

- **Journal-first outliner.** A page per day, blocks typed and edited in place, indented and outdented from
  the keyboard. Empty days you never wrote in leave no trace. A Date control opens any day, written or not;
  blocks fold with the chevron beside them.
- **Pages, links, tags, backlinks.** `[[Page]]` and `#tag` create and link pages; a page ends with its linked
  references and its plain mentions. Pages can be renamed or deleted, and typing `[[` completes page names.
- **Tasks and scheduling.** A task box or `Ctrl+Enter` makes and toggles open/done tasks, `/Remove task`
  returns a block to plain, a `SCHEDULED` date comes from `Ctrl+Shift+S`, and what is due in the next week
  is listed under today's blocks.
- **Remote work, counted — and planned.** Mark a journal day `Remote` or `Office` from its heading or its
  page (future days included; office is the default when no remote mode is saved), or press
  `Ctrl+Shift+R` with that day in view to toggle remote/office. A strip above the journal shows the
  current quarter's remote share of written days, with two decimals, a mini-bar, and any planned days
  still to come; click it (or Settings → Remote work
  statistics) for the full page: the fact by quarter, a forecast over known days, and a clickable
  quarter calendar for planning ahead. The mode rides in the Markdown export as `remote-work:: true`, `office`, or a
  `planned` value for a future day.
- **Markdown, rendered.** Bold, italic, code, headings, quotes, links, fenced code coloured by language and
  ```mermaid diagrams — in a block at rest; click it and you get the raw markdown, plain, to edit. Typing
  `/` opens the block's commands, including `Code block`, which starts a fence without typing three
  backticks.
- **Images in blocks.** Paste a screenshot, drop image files on a block, or pick one with `/Image`: the
  picture draws under the block, its bytes live in the database (deduplicated by content), and the block
  text carries an ordinary Markdown reference. PNG, JPEG, WebP, and GIF up to 20 MiB; the export writes
  them to the Logseq `assets/` folder and import reads them back.
- **Boards.** A named page can be a canvas, drawn with Excalidraw: shapes, freehand, text, sticky notes,
  frames, arrows, pan, zoom, and the canvas's own undo. Any block can be placed as a read-only card, as
  many times as you like; clicking a card opens the block's page or day with the caret in it, and editing
  the block updates every card. A deleted block leaves `Missing block` with Relink and Remove. The board's
  own blocks stay in its outline. The Markdown export keeps them and a `whiteboard:: true` marker, and
  writes the canvas beside them as `boards/<name>.excalidraw`.
- **Dump and sort.** `/dump` sends one block to the chat-completions endpoint you configure and shows the
  proposed tree in a sheet. Accept writes it as ordinary blocks, with markers and dates, in one undo step.
  Nothing leaves the machine until you add `lognotes-ai.json`; [docs/ai.md](docs/ai.md) has the details.
- **Search.** `Ctrl+K` puts the caret in the bar from anywhere in the window; typing searches page names
  and block text, `Ctrl+Enter` opens every match in a full results view. `Ctrl+/` (or `?` outside a text
  field) lists the shortcuts.
- **A shell you can work from.** The top bar keeps the wordmark, sidebar toggle, and search; Windows adds
  its window controls. The sidebar pins Journal, Back, Forward, New board, Go to date, and Settings above
  scrollable Favourites and Recent, with the active theme's name at its foot opening the theme picker. Named pages share a header with the
  title, star, page menu, and Outline/Board switch. Boards also have Block +. Settings → About names the
  build version and platform. The note font and the note text size (12–24) are remembered too, and themes carry
  their own colours, font, and density: Settings → Appearance → Theme duplicates Light or Dark into a
  custom theme (`Ctrl+Shift+T` opens the picker anywhere).
- **A shell you can work from the keyboard.** Every custom control has a written accessible name and a
  role: the star, the page menu, the task box (a CheckBox named `Task: <block text>`) and the fold control,
  the Outline/Board switch, the sidebar rows,
  the date cells and the window controls. The star, page menu, view switch and pinned sidebar controls are
  in the Tab chain, activate with Enter or Space, and show a theme-accent focus ring; the collections are
  one Tab station with Up/Down. Tab inside a block still indents, so the route out is `Ctrl+K` then Tab.
  These are the properties and the real keyboard path, not a screen-reader run.
- **One local file.** Notes live in a single SQLite database; the app works fully offline, with no account.
- **A memory for local agents.** While LogNotes is running, a loopback-only MCP bridge lets a coding agent
  read project context and write one project digest plus its tasks. The digest is a clearly marked section
  of the project page; tasks land in today's journal under an `[agent]` root. The app stays the only writer,
  and one undo takes the whole consolidation back.
- **Not locked in.** A daily backup beside the database (newest seven kept, plus "Back up now" and restore
  from any listed copy), and a Settings page that opens either folder in your file manager, exports the graph
  as the Markdown folder Logseq 0.x reads, and imports such a folder back in merge or replace mode.

## Status

Built for one person's daily use, and honest about it: Linux is where it is developed and tested; Windows
builds in CI. There is no sync, no plugin host, and no Markdown mirror — the database is canonical. Backup
and export exist so that staying put is a choice rather than a trap; import covers Logseq 0.x folders, not
Logseq 2's triple-store database (yet). The local agent bridge is an external companion, not a plugin
host: it exists only while the app runs, and it writes through the app.

## Downloading a build

[v0.4.0](https://github.com/fmanso/LogNotes/releases) — a Linux tarball (both binaries, `.desktop`
entry, icon) and a Windows zip that carries its Qt libraries and both executables, with
`SHA256SUMS.txt` beside them. Both also carry the board's Excalidraw bundle as `web/` beside the
executable, and the Windows zip carries the WebEngine that draws it — `QtWebEngineProcess`, its
resource files, and the locale fallback — which makes it about 150 MB: a Chromium rides along for
the board. Pushing a `v*` tag is what publishes a release: CI builds both platforms and attaches
them. Every push to main also builds both packages and keeps them as that run's artifacts, named
with the commit SHA; nothing is published until a tag is pushed.

## Installing

On Linux, unpack the tarball and install the files it carries (the version in the names depends on the
release):

```bash
tar -xzf lognotes-0.4.0-linux-x86_64.tar.gz
install -Dm755 lognotes-0.4.0/lognotes-qt ~/.local/bin/lognotes-qt
install -Dm755 lognotes-0.4.0/lognotes-mcp ~/.local/bin/lognotes-mcp
cp -r lognotes-0.4.0/web/. ~/.local/bin/web/
install -Dm644 lognotes-0.4.0/lognotes.desktop ~/.local/share/applications/lognotes.desktop
install -Dm644 lognotes-0.4.0/lognotes.svg ~/.local/share/icons/hicolor/scalable/apps/lognotes.svg
install -Dm644 lognotes-0.4.0/README.md ~/.local/share/doc/lognotes/README.md
update-desktop-database ~/.local/share/applications 2>/dev/null || true
```

The `web/` line is the board's Excalidraw bundle: the app loads the canvas from `web/` beside its
executable, so it follows `lognotes-qt` into `~/.local/bin`, and the Windows zip already puts it beside
`LogNotes.exe`.

`~/.local/bin` has to be on `PATH` for the desktop entry's `lognotes-qt` and the agent client's
`lognotes-mcp`. On Windows, unpack the zip and run `LogNotes.exe`; it is portable, so there is nothing to
install. Windows may show a SmartScreen warning because the binary is unsigned. No AppImage, Flatpak, or
Windows installer is built for this release; a one-click installer waits for a code-signing certificate,
because an unsigned one adds no trust over the zip.

## Running it

Requires the Rust version pinned in `rust-toolchain.toml`, Qt 6.12 or newer with development headers —
including Qt WebEngine and Qt WebChannel for the board — and a C++ toolchain (cxx-qt builds the bridge). The
Linux tarball produced by `make dist` is linked against Qt 6.12, so it needs Qt 6.12 or newer on the
machine that runs it, WebEngine and WebChannel included — on Debian-family systems those runtimes are
the `qt6-webengine` and `libqt6webchannel6` packages; the Windows zip carries
its Qt libraries, including `QtWebEngineProcess`, its resource files, and the locale fallback.

The board's Excalidraw bundle is prebuilt in `lognotes-qt/web/dist`, so running the app needs no Node. To
rebuild it after changing the page, `make web` (Node 20+ and npm, build time only).

```bash
make run          # build and start the app
make build        # the app, debug
make release      # the app, release
make test         # every unit test
make livetest     # drive the real window through a scripted scenario, with screenshots
make web          # rebuild the local Excalidraw bundle (needs Node and npm)
```

On Linux under Wayland the compositor does not activate the harness window, so the window-shortcut
steps never receive their keys. When XWayland is present (`DISPLAY` is set), `make livetest` selects Qt's
`xcb` plugin by default, which does activate the window and lets the full scenario pass; override it with
`LIVETEST_PLATFORM=wayland` (or `LIVETEST_PLATFORM=` to leave Qt's default). On a Wayland session without
XWayland, run the scenario under Xvfb (`xvfb-run`, package `xvfb`):
`xvfb-run -a --server-args="-screen 0 1600x1200x24" make livetest`. The offscreen `make qml-diagnostics`
gate needs no active window and is unaffected. On native Wayland the non-shortcut steps pass, but the
window-shortcut steps and the menus, calendar and keyboard routes they open are not applicable because Qt
never delivers `WindowShortcut`s to an inactive window; with XWayland or Xvfb nothing is N/A.

Without `make`:

```bash
cargo run -p lognotes-qt
```

On Windows the same `make` targets work (the recipes run under cmd.exe and skip the Linux-only
systemd-run scope); `make dist` is replaced by `make release` followed by
`powershell -File packaging/windows.ps1`. `make qml-diagnostics` and
`make qml-diagnostics-navigation` also run natively on Windows through Qt's `offscreen` plugin (no
visible window); `make qml-diagnostics-full` is POSIX-only because that full keyboard scenario needs
an activated window and the platform font database, so run the visible-window `make livetest` on
Windows instead. Windows needs GNU make, Rust and an MSVC C++ toolchain
on `PATH`, plus Qt 6.12 or newer (`win64_msvc2022_64` with `qtwebengine@6.140.1`, `qtwebchannel` and
`qtpositioning`, as in `.github/workflows/ci.yml`) discoverable via `QTDIR` or with its `bin` on
`PATH` — this machine, for instance:

```pwsh
# aqtinstall's latest PyPI release predates Qt 6.11/6.12 support; pin the commit that carries it.
python -m pip install "git+https://github.com/miurahr/aqtinstall@4c759852b1108cc801d8e24979136b895b5155d4"
python -m aqt install-qt windows desktop 6.12.1 win64_msvc2022_64 -m qtwebengine@6.140.1 qtwebchannel qtpositioning -O "$HOME\Qt"
[Environment]::SetEnvironmentVariable('QTDIR', "$HOME\Qt\6.12.1\msvc2022_64", 'User')
$env:QTDIR = [Environment]::GetEnvironmentVariable('QTDIR', 'User')
$env:PATH = "$env:QTDIR\bin;$env:USERPROFILE\.cargo\bin;$env:PATH"
```

Your notes live in `$XDG_DATA_HOME/lognotes/lognotes.db` (or `~/.local/share/lognotes/lognotes.db`), and on
Windows in `%LOCALAPPDATA%\LogNotes\lognotes.db` (a v0.1.0 graph in `%APPDATA%\LogNotes` is moved there once,
with its backups, on first launch). Deleting the file starts an empty graph; copying it is a complete backup.
A `lognotes.log` sits beside it: the build version, platform, data path, and what startup did; it rotates at
1 MiB and keeps three files.

## Using it with an agent

LogNotes can act as the durable, human-readable memory for a local coding agent. The app exposes a
loopback-only bridge while it is running; `lognotes-mcp` is a thin MCP adapter over that bridge. The agent
never opens the database, and the app remains the only writer.

An opencode configuration looks like this (Claude Desktop uses the same `command` under `mcpServers`):

```json
{
  "mcp": {
    "lognotes": {
      "type": "local",
      "command": ["lognotes-mcp"],
      "enabled": true
    }
  }
}
```

The tools are `get_project_context`, `apply_project_consolidation`, `search_notes`, `get_page`, `get_day`,
`get_agenda`, and `get_backlinks`. `apply_project_consolidation` is the only write tool: it replaces the
`## Agent digest (auto-generated)` subtree of a named project page and adds or closes tasks under an
`[agent] … tasks` root on today's journal. It is one undo step. The app must be running; if it is not, the
tools say so.

`get_project_context` reads the explicit journal blocks that link the project, with their children and
ancestor framing, plus the project page's digest and human notes. Plain mentions and `[agent]` task
subtrees are not sources. The app refuses a write while a block editor is active (`editor_busy`), so an
agent cannot reset the model under unsaved text; click outside the block and retry. The whole consolidation
is one undo step.

No network endpoint is involved: the bridge is `127.0.0.1` with a per-launch token in
`lognotes-agent.json` beside the database. The file is user-only, and the token is never logged.

## How it is built

Three crates, and the edges between them are the rule:

- **`lognotes-core`** — the model, the SQLite store, sibling ordering, link extraction, the markdown
  scanner, the agenda query, and project consolidation. Pure Rust, no Qt, testable with `cargo test` alone.
- **`lognotes-qt`** — the cxx-qt bridge, the journal model the QML binds to, the QML itself, the local agent
  control server, and the one hand-written C++ shim that drives the window under the test-only `driver`
  feature.
- **`lognotes-mcp`** — the stdio MCP adapter. It speaks the agent's protocol, reads the app's control file,
  and forwards requests over loopback. It never links Qt and never opens the database.

The behaviour invariants live in [`architecture.md`](architecture.md); the design rationale lives in
[`goal-and-requirements.md`](goal-and-requirements.md), [`architecture.md`](architecture.md),
[`lognotes-core/SPEC.md`](lognotes-core/SPEC.md) and [`lognotes-qt/SPEC.md`](lognotes-qt/SPEC.md). They are kept
consistent: a module document may explain why, but it may not claim behaviour the invariants deny.

## Licence

MIT — see [LICENSE](LICENSE).
