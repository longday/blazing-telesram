## ADDED Requirements

### Requirement: A file card's name and status end with an ellipsis

A file card's name and its status line SHALL each be one line. When a text does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A text that fits SHALL be whole. The action button and the reveal control SHALL stay in place.

#### Scenario: A long file name ends with an ellipsis

- **GIVEN** a file card whose file name is longer than the card's name line, a line at least as wide as `…`
- **WHEN** the timeline is shown
- **THEN** the name ends with `…` inside the card, and the size and the action row are shown

#### Scenario: A long status ends with an ellipsis

- **GIVEN** a file card whose status text is longer than the room the action row leaves it, a room at least as wide as `…`
- **WHEN** the card is shown
- **THEN** the status is one line and ends with `…` inside its box, and the action button and the reveal control are shown

#### Scenario: A status with no room paints nothing outside its box

- **GIVEN** a file card whose action row leaves the status a room narrower than `…`, down to none
- **WHEN** the card is shown
- **THEN** nothing of the status is painted outside its box, the row does not grow or overflow the card, and the controls stay in place

#### Scenario: A change of room cuts the name again

- **GIVEN** a file card whose name does not fit its box
- **WHEN** the room for the name changes (the window is resized and the card's width follows it)
- **THEN** the name keeps its cut where the room does not change. While the original still does not fit and the box can hold `…`, narrowing shortens the kept prefix when the previous prefix plus `…` no longer fits; widening lengthens it when a prefix with at least one more whole grapheme plus `…` fits, measured in the same text style. Otherwise the kept prefix may stay unchanged. If the original now fits, it is shown whole without `…`; below the width of `…`, only the room rule applies.

#### Scenario: A name that fits is whole

- **GIVEN** a file name and a status that fit their lines
- **WHEN** the card is shown
- **THEN** both are shown whole with no ellipsis
