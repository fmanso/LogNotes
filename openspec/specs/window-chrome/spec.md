# window-chrome Specification

## Purpose

Gives the window a frame drawn by the app on Windows, so the top bar reaches the top of the window and the
window controls come from the active theme instead of the system palette.

## Requirements

### Requirement: The window draws its own frame on Windows

On Windows the window SHALL NOT show the operating system's title bar, and the top bar SHALL start at the
window's top edge. The window SHALL NOT inset its content by the title bar height the platform reports as a
safe-area margin. On other platforms the window SHALL keep the platform's own frame.

#### Scenario: No title bar on Windows

- **WHEN** the app runs on Windows
- **THEN** no operating system title bar is drawn and the top bar occupies the top of the window

#### Scenario: Linux keeps its frame

- **WHEN** the app runs on Linux
- **THEN** the compositor's frame and title bar are shown, as before

### Requirement: The window still behaves like a window

Without the operating system's title bar, the window SHALL keep the behaviours the bar provided: dragging
the top bar moves the window, the window resizes from its edges and corners, double-clicking the bar
maximizes and restores it, the system menu offers Minimize, Maximize, and Close, and the native shadow and
rounded corners remain.

#### Scenario: Drag the top bar

- **WHEN** the user presses on an empty part of the top bar and drags
- **THEN** the window moves with the pointer

#### Scenario: Resize from an edge

- **WHEN** the user drags the window's edge or corner
- **THEN** the window resizes, with the pointer showing the resize cursor

#### Scenario: Double-click the bar

- **WHEN** the user double-clicks an empty part of the top bar
- **THEN** the window maximizes, and double-clicking again restores it

#### Scenario: System menu

- **WHEN** the user right-clicks the top bar or presses Alt+Space
- **THEN** the system menu opens with Minimize, Maximize, and Close enabled

### Requirement: The window controls are part of the app's chrome

The top bar SHALL hold the window's controls at its right end: minimize, maximize or restore, and close.
They SHALL be drawn from the active light or dark theme rather than the system palette, and SHALL follow
the same hover treatment as the bar's other buttons. The maximize control SHALL show the restore action
while the window is maximized. Each control SHALL have a written accessible name — `Minimize`, `Maximize`,
`Restore`, or `Close` — and the role of a button, so a glyph alone is never its name.

#### Scenario: Controls in the light theme

- **WHEN** the theme is light
- **THEN** the controls are drawn on the light bar with the light theme's text and hover colours

#### Scenario: Controls in the dark theme

- **WHEN** the theme is dark
- **THEN** the controls are drawn on the dark bar with the dark theme's text and hover colours

#### Scenario: Close warns on hover

- **WHEN** the pointer is over the close control
- **THEN** it takes the theme's danger colour, and clicking it closes the window

#### Scenario: Maximize becomes restore

- **WHEN** the window is maximized
- **THEN** the middle control offers restore, and clicking it returns the window to its previous size

#### Scenario: The controls have written names

- **WHEN** the window controls are on screen in either state
- **THEN** each announces `Minimize`, `Maximize` or `Restore`, and `Close` rather than its drawn glyph

### Requirement: The top bar holds search and chrome only

The top bar SHALL hold the wordmark, the sidebar toggle, the search field, and - on Windows - the
window controls, and no other commands. The search field SHALL extend from the wordmark to the
window controls, and the window controls SHALL NOT push it below the width its placeholder needs at
the default window size. `Ctrl+K` SHALL focus the search field from anywhere in the window —
a rendered block, the page header, the sidebar, or Settings included — except where the embedded
board canvas holds keyboard focus and its web content takes the key.

#### Scenario: Search reaches the window controls

- **WHEN** the window is open at any size
- **THEN** the search field runs from beside the wordmark to the window controls, with no command
  buttons between it and them

#### Scenario: Search keeps its placeholder

- **WHEN** the window is at its default size
- **THEN** the search field shows its full placeholder without clipping

#### Scenario: Ctrl+K focuses search outside an editor

- **WHEN** the user presses `Ctrl+K` with focus outside a block editor, on a rendered block or in
  Settings among other places
- **THEN** the search field takes focus
