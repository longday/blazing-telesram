## ADDED Requirements

### Requirement: A search result's title and author line end with an ellipsis

A search result's title and its one-row author or kind line SHALL each be one line. When a text does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A text that fits SHALL be whole, and a text SHALL be cut again when its room changes. The time beside the title SHALL stay in place.

#### Scenario: A long title ends with an ellipsis

- **GIVEN** a result whose chat or person name is longer than the title field, a field at least as wide as `…`
- **WHEN** the results are shown
- **THEN** the title ends with `…` inside the row, and the time is shown

#### Scenario: A long author name ends with an ellipsis

- **GIVEN** a message result whose author's name is longer than the row, a row at least as wide as `…`
- **WHEN** the results are shown
- **THEN** the author line is one row and ends with `…` inside the row

#### Scenario: A change of room cuts the text again

- **GIVEN** a result whose title does not fit its box
- **WHEN** the room for it changes (the window is resized and the results' width follows it)
- **THEN** the title keeps its cut where the room does not change. While the original still does not fit and the box can hold `…`, narrowing shortens the kept prefix when the previous prefix plus `…` no longer fits; widening lengthens it when a prefix with at least one more whole grapheme plus `…` fits, measured in the same text style. Otherwise the kept prefix may stay unchanged. If the original now fits, it is shown whole without `…`; below the width of `…`, only the room rule applies.

#### Scenario: A title that fits is whole

- **GIVEN** a title and an author line that fit their lines
- **WHEN** the results are shown
- **THEN** both are shown whole with no ellipsis
