# Spec Delta

## ADDED Requirements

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
