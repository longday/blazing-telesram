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
- **THEN** the title is cut shorter when the room shrank by at least a character's width and longer when it grew by at least that, never longer after a shrink and never shorter after a growth, and keeps its cut where the room does not change; if it still does not fit, the room rule applies (it ends with `…` inside the box when the box is at least as wide as `…`, otherwise nothing is painted outside the box, the box does not grow and nothing overflows); if it now fits, it is shown whole without `…`

#### Scenario: A title that fits is whole

- **GIVEN** a title and an author line that fit their lines
- **WHEN** the results are shown
- **THEN** both are shown whole with no ellipsis
