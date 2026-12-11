# window-chrome Specification

## Purpose

Gives the window a frame drawn by the app on Windows, so the top bar reaches the top of the window and the
window controls come from the active theme instead of the system palette.

## MODIFIED Requirements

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
