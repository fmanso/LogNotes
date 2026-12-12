# dialog-presentation Specification

## Purpose

Makes every in-app modal dialog read as part of the window in both the light and dark themes, regardless
of the system palette, while keeping the app's existing dialog interactions.

## MODIFIED Requirements

### Requirement: Dialogs share the window's surface and controls

In-app dialogs SHALL use the same visual vocabulary as the window's other overlays: the themed page
surface, a hairline border, rounded corners, themed hover states, and the window's quiet buttons for their
actions. The rename, delete, import-mode, restore-confirmation, export-confirmation, and shortcuts-help
dialogs SHALL all use that presentation. A control inside a dialog that has keyboard focus SHALL paint the
same theme-accent focus ring as a control in the window, in both themes.

#### Scenario: One presentation across dialogs

- **WHEN** any of the rename, delete, import-mode, restore, or export dialogs opens
- **THEN** it shows the same themed panel, border, title treatment, and button style as the app's date
  picker and menus

#### Scenario: A focused control in a dialog

- **WHEN** a button in a themed dialog takes keyboard focus
- **THEN** its ring is drawn in the theme's accent colour, as the same button in the window would be
