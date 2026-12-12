# window-chrome Specification

## Purpose

Gives the window a frame drawn by the app on Windows, so the top bar reaches the top of the window and the
window controls come from the active theme instead of the system palette.

## MODIFIED Requirements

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
