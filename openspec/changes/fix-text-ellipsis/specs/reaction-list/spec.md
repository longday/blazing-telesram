## ADDED Requirements

### Requirement: A reactor's name that does not fit ends with an ellipsis

A reactor's name in the reaction list SHALL be one line. A name that does not fit its line SHALL end with an ellipsis `…` wholly inside the line, never cut at the list's edge without one, and SHALL be cut again when its room changes; a room narrower than `…` SHALL get nothing painted outside its box. A name that fits SHALL be shown whole with no ellipsis. The «Вы» mark beside the current user's name SHALL stay in place.

#### Scenario: A long name ends with an ellipsis

- **GIVEN** a reactor whose name is longer than the list's name field
- **WHEN** the list is shown
- **THEN** the name ends with `…` inside the row

#### Scenario: The own-reaction mark stays

- **GIVEN** the current user is a reactor with a name longer than the name field
- **WHEN** the list is shown
- **THEN** the name ends with `…` and the «Вы» mark is shown after it, inside the row

#### Scenario: A change of room cuts the text again

- **GIVEN** a name that ends with `…`
- **WHEN** the room for it changes (the window is resized and the list's width follows it)
- **THEN** the name is cut shorter when the room shrank and longer when it grew, and ends with `…` inside the row while it does not fit; where the list's width does not change with the window, the name keeps its cut

#### Scenario: A name that fits is whole

- **GIVEN** a name that fits its line
- **WHEN** the list is shown
- **THEN** it is shown whole with no ellipsis
