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
opening the same dialog or picker it opened before.

#### Scenario: New board from the sidebar

- **WHEN** the user chooses New board in the sidebar
- **THEN** the new-board dialog opens and creating a board behaves as before

#### Scenario: Go to date from the sidebar

- **WHEN** the user chooses Go to date in the sidebar and picks a day
- **THEN** that day opens as a page, as the overflow menu's item did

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

The sidebar SHALL be hideable and returnable from the top bar's toggle beside the wordmark and, while
the caret is in a block editor, with `Ctrl+B`; hiding it SHALL give the content the full width.

#### Scenario: Hide and show with Ctrl+B

- **WHEN** the user presses `Ctrl+B` in a block editor
- **THEN** the sidebar disappears, and pressing it again brings it back in place

#### Scenario: Hide and show with the toggle

- **WHEN** the user activates the top bar's sidebar toggle
- **THEN** the sidebar disappears, and activating it again brings it back
