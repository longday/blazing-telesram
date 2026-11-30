## ADDED Requirements

### Requirement: A name in the new-chat dialog that does not fit ends with an ellipsis

A candidate's, the chosen participant's and a group member's name SHALL each be one line. When a name does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A name that fits SHALL be whole, and a name SHALL be cut again when its room changes. The check mark and the remove control SHALL stay in place.

#### Scenario: A long candidate name ends with an ellipsis

- **GIVEN** a candidate whose name is longer than the row's name field, a field at least as wide as `…`, who is chosen in a group
- **WHEN** the list is shown
- **THEN** the name ends with `…` inside the row, and the check mark is shown

#### Scenario: A long group member keeps the remove control

- **GIVEN** a group with a member whose name is longer than the row's name field, a field at least as wide as `…`
- **WHEN** the member rows are shown
- **THEN** the name ends with `…` inside the row, and the remove control is shown and reachable

#### Scenario: A long chosen participant ends with an ellipsis

- **GIVEN** a private chat whose chosen participant has a name longer than the dialog's line, a line at least as wide as `…`
- **WHEN** the dialog is shown
- **THEN** the name ends with `…` inside the dialog

#### Scenario: A change of room cuts the text again

- **GIVEN** a name that does not fit its box
- **WHEN** the room for it changes (the window is resized and the dialog's width follows it)
- **THEN** the name is cut shorter when the room shrank by at least a character's width and longer when it grew by at least that, never longer after a shrink and never shorter after a growth, and keeps its cut where the room does not change; if it still does not fit, the room rule applies (it ends with `…` inside the box when the box is at least as wide as `…`, otherwise nothing is painted outside the box, the box does not grow and nothing overflows); if it now fits, it is shown whole without `…`

#### Scenario: A name that fits is whole

- **GIVEN** a name that fits its line
- **WHEN** the dialog is shown
- **THEN** it is shown whole with no ellipsis
