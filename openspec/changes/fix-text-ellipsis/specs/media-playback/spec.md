## ADDED Requirements

### Requirement: A video card's name and status end with an ellipsis

A video card's name and its status line SHALL each be one line. When a text does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A text that fits SHALL be whole. The play control SHALL stay in place.

#### Scenario: A long video name ends with an ellipsis

- **GIVEN** a video card whose file name is longer than the card's name line, a line at least as wide as `…`
- **WHEN** the timeline is shown
- **THEN** the name ends with `…` inside the card, and the play control is shown

#### Scenario: A long status ends with an ellipsis

- **GIVEN** a video card that is loading, whose status text is longer than the card's status line, a line at least as wide as `…`
- **WHEN** the card is shown
- **THEN** the status is one line and ends with `…` inside the card

#### Scenario: A change of room cuts the text again

- **GIVEN** a video card whose name does not fit its box
- **WHEN** the room for it changes (the window is resized and the card's width follows it)
- **THEN** the name is cut shorter when the room shrank by at least a character's width and longer when it grew by at least that, never longer after a shrink and never shorter after a growth, and keeps its cut where the room does not change; if it still does not fit, the room rule applies (it ends with `…` inside the box when the box is at least as wide as `…`, otherwise nothing is painted outside the box, the box does not grow and nothing overflows); if it now fits, it is shown whole without `…`

#### Scenario: A name and status that fit are whole

- **GIVEN** a video name and a status that fit their lines
- **WHEN** the card is shown
- **THEN** both are shown whole with no ellipsis
