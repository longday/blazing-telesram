## ADDED Requirements

### Requirement: A search result's title and author line end with an ellipsis

A search result's title and its one-row author or kind line SHALL each be one line. A text that does not fit its line SHALL end with an ellipsis `…` wholly inside the line, never cut at the row's edge without one, and SHALL be cut again when its room changes; a room narrower than `…` SHALL get nothing painted outside its box. A text that fits SHALL be shown whole with no ellipsis. The time beside the title SHALL stay in place. The message text of a result stays as specified.

#### Scenario: A long title ends with an ellipsis

- **GIVEN** a result whose chat or person name is longer than the title field
- **WHEN** the results are shown
- **THEN** the title ends with `…` inside the row, and the time is shown

#### Scenario: A long author name ends with an ellipsis

- **GIVEN** a message result whose author's name is longer than the row
- **WHEN** the results are shown
- **THEN** the author line is one row and ends with `…` inside the row

#### Scenario: A change of room cuts the text again

- **GIVEN** a result whose title ends with `…`
- **WHEN** the room for it changes (the window is resized and the results' width follows it)
- **THEN** the title is cut shorter when the room shrank and longer when it grew, and ends with `…` inside the row while it does not fit; where the results' width does not change with the window, the title keeps its cut

#### Scenario: A title that fits is whole

- **GIVEN** a title and an author line that fit their lines
- **WHEN** the results are shown
- **THEN** both are shown whole with no ellipsis
