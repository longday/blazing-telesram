## ADDED Requirements

### Requirement: A reactor's name that does not fit ends with an ellipsis

A reactor's name in the reaction list SHALL be one line. When a name does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A name that fits SHALL be whole, and a name SHALL be cut again when its room changes. The «Вы» mark beside the current user's name SHALL stay in place.

#### Scenario: A long name ends with an ellipsis

- **GIVEN** a reactor whose name is longer than the list's name field, a field at least as wide as `…`
- **WHEN** the list is shown
- **THEN** the name ends with `…` inside the row

#### Scenario: The own-reaction mark stays

- **GIVEN** the current user is a reactor with a name longer than the name field, a field at least as wide as `…`
- **WHEN** the list is shown
- **THEN** the name ends with `…` and the «Вы» mark is shown after it, inside the row

#### Scenario: A change of room cuts the text again

- **GIVEN** a name that does not fit its box
- **WHEN** the room for it changes (the window is resized and the list's width follows it)
- **THEN** the name is cut shorter when the room shrank by at least a character's width and longer when it grew by at least that, never longer after a shrink and never shorter after a growth, and keeps its cut where the room does not change; if it still does not fit, the room rule applies (it ends with `…` inside the box when the box is at least as wide as `…`, otherwise nothing is painted outside the box, the box does not grow and nothing overflows); if it now fits, it is shown whole without `…`

#### Scenario: A name that fits is whole

- **GIVEN** a name that fits its line
- **WHEN** the list is shown
- **THEN** it is shown whole with no ellipsis
