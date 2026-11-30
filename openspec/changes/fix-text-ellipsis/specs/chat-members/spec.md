## ADDED Requirements

### Requirement: A name in the info panel that does not fit ends with an ellipsis

A member's name in the panel's member list and the panel's title SHALL each be one line. A text that does not fit its line SHALL end with an ellipsis `…` wholly inside the line, never cut at the panel's edge without one, and SHALL be cut again when its room changes; a room narrower than `…` SHALL get nothing painted outside its box. A text that fits SHALL be shown whole with no ellipsis. The «админ» mark and the «Написать» button beside a name SHALL stay in place.

#### Scenario: A long member name ends with an ellipsis

- **GIVEN** a member whose name is longer than the row's name field
- **WHEN** the member list is shown
- **THEN** the name ends with `…` inside the row, and the «админ» mark (for an admin) and the «Написать» button are still shown

#### Scenario: A long title ends with an ellipsis

- **GIVEN** a chat whose name is longer than the panel's title line
- **WHEN** the panel is open
- **THEN** the title ends with `…` inside the panel, and the close control stays in place

#### Scenario: A change of room cuts the text again

- **GIVEN** a panel whose title ends with `…`
- **WHEN** the room for the title changes (the window is resized and the panel's width follows it)
- **THEN** the title is cut shorter when the room shrank and longer when it grew, and ends with `…` inside the panel while it does not fit; where the panel's width does not change with the window, the title keeps its cut

#### Scenario: A name that fits is whole

- **GIVEN** a member name and a title that fit their lines
- **WHEN** the panel is open
- **THEN** both are shown whole with no ellipsis
