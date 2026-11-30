## ADDED Requirements

### Requirement: A name in the info panel that does not fit ends with an ellipsis

A member's name in the panel's member list and the panel's title SHALL each be one line. When a text does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A text that fits SHALL be whole, and a text SHALL be cut again when its room changes. The «админ» mark and the «Написать» button beside a name SHALL stay in place.

#### Scenario: A long member name ends with an ellipsis

- **GIVEN** a member whose name is longer than the row's name field, a field at least as wide as `…`
- **WHEN** the member list is shown
- **THEN** the name ends with `…` inside the row, and the «админ» mark (for an admin) and the «Написать» button are still shown

#### Scenario: A long title ends with an ellipsis

- **GIVEN** a chat whose name is longer than the panel's title line, a line at least as wide as `…`
- **WHEN** the panel is open
- **THEN** the title ends with `…` inside the panel, and the close control stays in place

#### Scenario: A change of room cuts the text again

- **GIVEN** a panel whose title does not fit its box
- **WHEN** the room for it changes (the window is resized and the panel's width follows it)
- **THEN** the title keeps its cut where the room does not change (a panel of fixed width). While the original still does not fit and the box can hold `…`, narrowing shortens the kept prefix when the previous prefix plus `…` no longer fits; widening lengthens it when a prefix with at least one more whole grapheme plus `…` fits, measured in the same text style. Otherwise the kept prefix may stay unchanged. If the original now fits, it is shown whole without `…`; below the width of `…`, only the room rule applies.

#### Scenario: A name that fits is whole

- **GIVEN** a member name and a title that fit their lines
- **WHEN** the panel is open
- **THEN** both are shown whole with no ellipsis
