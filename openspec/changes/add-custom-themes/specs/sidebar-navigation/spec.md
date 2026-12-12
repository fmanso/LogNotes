# sidebar-navigation Specification — Delta

## MODIFIED Requirements

### Requirement: The theme control is pinned at the foot

The theme control SHALL sit pinned at the foot of the sidebar, below the collections. It SHALL show
the active theme's name with an icon derived from `isDark`, and activating it SHALL open the anchored
theme picker; choosing a theme from the picker SHALL switch and remember it exactly as the former
toggle did.

#### Scenario: Switch the theme

- **WHEN** the user activates the theme control at the foot of the sidebar and picks a theme
- **THEN** the window switches to that theme, the control names it, and the choice is remembered on
  restart
