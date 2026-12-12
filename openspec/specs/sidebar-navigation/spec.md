# sidebar-navigation Specification

## Purpose

Makes the sidebar the shell's navigation home: the primary destinations and the theme control stay
pinned and reachable above and below the scrolling Favourites and Recent collections, and the whole
panel can be hidden for focus and brought back.

## Requirements

### Requirement: Primary destinations sit above the collections

The sidebar SHALL offer Journal and Settings as destinations in a pinned section above Favourites,
each opening exactly what it opened from the top bar and showing its active state while its view is open.

#### Scenario: Journal from the sidebar

- **WHEN** the user chooses Journal in the sidebar
- **THEN** the journal column shows, and the control reads as active until another view opens

#### Scenario: Settings from the sidebar

- **WHEN** the user chooses Settings in the sidebar
- **THEN** the settings page shows, and the control reads as active while it is open

### Requirement: Creation and date navigation are first-class destinations

The sidebar SHALL offer New board and Go to date in the same pinned section, not behind a menu, each
opening the same dialog or picker it opened before. Page creation SHALL be the `[[` create row and the
Ctrl+K leading row, not a sidebar control.

#### Scenario: New board from the sidebar

- **WHEN** the user chooses New board in the sidebar
- **THEN** the new-board dialog opens and creating a board behaves as before

#### Scenario: Go to date from the sidebar

- **WHEN** the user chooses Go to date in the sidebar and picks a day
- **THEN** that day opens as a page, as the overflow menu's item did

#### Scenario: Create a page from Ctrl+K

- **WHEN** the user types a fresh name in Ctrl+K
- **THEN** the first row reads `Create page “…”` and Enter opens the new page

#### Scenario: No page-creation control

- **WHEN** the sidebar is shown
- **THEN** it offers Journal, New board, Go to date and Settings, and has no New page button

### Requirement: The collections scroll beneath the destinations

Favourites and Recent SHALL scroll together under the pinned destinations, so scrolling the collections
never carries the destinations or the theme control off screen.

#### Scenario: Long collections

- **WHEN** the favourites and recent lists are longer than the sidebar
- **THEN** the user can scroll through them while Journal, Settings, and the theme control stay in place

### Requirement: The theme control is pinned at the foot

The theme control SHALL sit pinned at the foot of the sidebar, below the collections. It SHALL show
the active theme's name with an icon derived from `isDark`, and activating it SHALL open the anchored
theme picker; choosing a theme from the picker SHALL switch and remember it exactly as the former
toggle did.

#### Scenario: Switch the theme

- **WHEN** the user activates the theme control at the foot of the sidebar and picks a theme
- **THEN** the window switches to that theme, the control names it, and the choice is remembered on
  restart

### Requirement: The sidebar collapses and returns

The sidebar SHALL be hideable and returnable from the top bar's toggle beside the wordmark and, from
anywhere in the window, with `Ctrl+B` — except while a modal dialog is open, and except where the
embedded board canvas holds keyboard focus and its web content takes the key (the documented
board-canvas limitation governs there); hiding it SHALL give the content the full width. `Ctrl+B`
SHALL NOT mean bold: bold is typed `**` in plain text.

#### Scenario: Hide and show with Ctrl+B

- **WHEN** the user presses `Ctrl+B` in a block editor or with focus elsewhere in the window
- **THEN** the sidebar disappears, and pressing it again brings it back in place

#### Scenario: Hide and show with the toggle

- **WHEN** the user activates the top bar's sidebar toggle
- **THEN** the sidebar disappears, and activating it again brings it back

### Requirement: The pinned destinations include Back and Forward

The sidebar SHALL offer Back and Forward in the pinned section beside Journal, New board, Go to date,
and Settings. Each control SHALL be enabled only while its stack has an entry and SHALL be disabled
otherwise, SHALL show its shortcut in a tooltip or secondary text without breaking the row density, and
activating it SHALL do what the shortcut does. The top bar SHALL NOT gain a navigation control.

#### Scenario: The controls follow their stacks

- **WHEN** the back stack has an entry and the forward stack does not
- **THEN** Back is enabled, Forward is disabled, and the states change as the user moves through history

#### Scenario: The Back control matches the shortcut

- **WHEN** the user activates Back in the sidebar
- **THEN** the column goes to the previous destination, as `Alt+Left` would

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

### Requirement: Board rows carry a type mark

A board row SHALL show a small `▦` at the right end of its name in Favourites, Recent and a Ctrl+K page
hit, after the name so names keep their alignment. A page row SHALL show none.

#### Scenario: A board carries the type mark

- **WHEN** a board and a plain page are listed in Favourites, Recent and the Ctrl+K results
- **THEN** the board rows show `▦` after the name and the page rows show none
