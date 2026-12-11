# sidebar-navigation Specification

## Purpose

Makes the sidebar the shell's navigation home: the primary destinations and the theme control stay
pinned and reachable above and below the scrolling Favourites and Recent collections, and the whole
panel can be hidden for focus and brought back.

## ADDED Requirements

### Requirement: The pinned section is keyboard reachable

Journal, Back, Forward, New board, Go to date, Settings and the theme control SHALL join the Tab chain in
the order they appear, in the order Journal, Back, Forward, New board, Go to date, Settings, and the theme
control at the foot. Each SHALL activate with Enter and Space, and a disabled Back or Forward SHALL be
reported disabled and SHALL NOT be in the Tab chain.

#### Scenario: Tab walks the pinned section

- **WHEN** focus is outside a block editor and the user presses Tab through the sidebar
- **THEN** focus visits Journal, Back, Forward, New board, Go to date, Settings and the theme control in
  that order

#### Scenario: Enter opens the destination

- **WHEN** Settings has focus and the user presses Enter
- **THEN** the settings page opens, as a click does

### Requirement: The collections are one Tab station

Favourites and Recent SHALL together be one Tab station, not one per row: Tab into the collections SHALL
focus the first row, Up and Down SHALL move between the rows of both collections, Enter and Space SHALL open
the page the row names, and Tab SHALL leave the collection. A long collection SHALL NOT add one Tab stop per
page.

#### Scenario: One station, arrow navigation

- **WHEN** the collections hold several pages and the user Tabs into them
- **THEN** the first row takes focus, Down moves to the next row, Enter opens that page, and Tab leaves for
  the theme control

#### Scenario: The first row of Recent

- **WHEN** Favourites is empty and Recent holds pages
- **THEN** the first Recent row is the collection's Tab station
