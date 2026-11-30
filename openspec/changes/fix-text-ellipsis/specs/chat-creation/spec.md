## ADDED Requirements

### Requirement: A name in the new-chat dialog that does not fit ends with an ellipsis

A candidate's name in the dialog's lists, the chosen participant's name and each group member's name SHALL be one line. A name that does not fit its line SHALL end with an ellipsis `…` wholly inside the line, never cut at the dialog's edge without one, and SHALL be cut again when its room changes; a room narrower than `…` SHALL get nothing painted outside its box. A name that fits SHALL be shown whole with no ellipsis. The check mark and the remove control beside a name SHALL stay in place.

#### Scenario: A long candidate name ends with an ellipsis

- **GIVEN** a candidate whose name is longer than the row's name field, who is chosen in a group
- **WHEN** the list is shown
- **THEN** the name ends with `…` inside the row, and the check mark is shown

#### Scenario: A long group member keeps the remove control

- **GIVEN** a group with a member whose name is longer than the row's name field
- **WHEN** the member rows are shown
- **THEN** the name ends with `…` inside the row, and the remove control is shown and reachable

#### Scenario: A long chosen participant ends with an ellipsis

- **GIVEN** a private chat whose chosen participant has a name longer than the dialog's line
- **WHEN** the dialog is shown
- **THEN** the name ends with `…` inside the dialog

#### Scenario: A change of room cuts the text again

- **GIVEN** a name that ends with `…`
- **WHEN** the room for it changes (the window is resized and the dialog's width follows it)
- **THEN** the name is cut shorter when the room shrank and longer when it grew, and ends with `…` inside its row while it does not fit; where the dialog's width does not change with the window, the name keeps its cut

#### Scenario: A name that fits is whole

- **GIVEN** a name that fits its line
- **WHEN** the dialog is shown
- **THEN** it is shown whole with no ellipsis
