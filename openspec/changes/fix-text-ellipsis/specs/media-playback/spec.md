## ADDED Requirements

### Requirement: A video card's name and status end with an ellipsis

A video card's name and its status line (the size, the loading progress or the failure text) SHALL each be one line. A text that does not fit its line SHALL end with an ellipsis `…` wholly inside the line, never cut at the card's edge without one, and SHALL be cut again when its room changes; a room narrower than `…` SHALL get nothing painted outside its box. A text that fits SHALL be shown whole with no ellipsis. The play control SHALL stay in place.

#### Scenario: A long video name ends with an ellipsis

- **GIVEN** a video card whose file name is longer than the card's name line
- **WHEN** the timeline is shown
- **THEN** the name ends with `…` inside the card, and the play control is shown

#### Scenario: A long status ends with an ellipsis

- **GIVEN** a video card that is loading, whose status text is longer than the card's status line
- **WHEN** the card is shown
- **THEN** the status is one line and ends with `…` inside the card

#### Scenario: A change of room cuts the text again

- **GIVEN** a video card whose name ends with `…`
- **WHEN** the room for it changes (the window is resized and the card's width follows it)
- **THEN** the name is cut shorter when the room shrank and longer when it grew, and ends with `…` inside the card while it does not fit; where the card's width does not change with the window, the name keeps its cut

#### Scenario: A name and status that fit are whole

- **GIVEN** a video name and a status that fit their lines
- **WHEN** the card is shown
- **THEN** both are shown whole with no ellipsis
