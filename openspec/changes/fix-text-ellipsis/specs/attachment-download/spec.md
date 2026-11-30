## ADDED Requirements

### Requirement: A file card's name and status end with an ellipsis

A file card's name and its status line (the progress, failure or saved text) SHALL each be one line. A text that does not fit its line SHALL end with an ellipsis `…` wholly inside the line, never cut at the card's edge without one, and SHALL be cut again when its room changes. A text that fits SHALL be shown whole with no ellipsis. The action button and the reveal control SHALL stay in place; a status with no room left beside them SHALL paint nothing outside its box.

#### Scenario: A long file name ends with an ellipsis

- **GIVEN** a file card whose file name is longer than the card's name line
- **WHEN** the timeline is shown
- **THEN** the name ends with `…` inside the card, and the size and the action row are shown

#### Scenario: A long status ends with an ellipsis

- **GIVEN** a file card whose status text is longer than the room the action row leaves it, and that room is wide enough for some of the text and `…`
- **WHEN** the card is shown
- **THEN** the status is one line and ends with `…` inside its box, and the action button and the reveal control are shown

#### Scenario: A status with no room paints nothing outside its box

- **GIVEN** a file card whose action row leaves the status a room narrower than `…`, down to none
- **WHEN** the card is shown
- **THEN** nothing of the status is painted outside its box, the row does not grow or overflow the card, and the controls stay in place

#### Scenario: A change of room cuts the name again

- **GIVEN** a file card whose name ends with `…`
- **WHEN** the room for the name changes (the window is resized and the card's width follows it)
- **THEN** the name is cut shorter when the room shrank and longer when it grew, and ends with `…` inside the card while it does not fit; where the card's width does not change with the window, the name keeps its cut

#### Scenario: A name that fits is whole

- **GIVEN** a file name and a status that fit their lines
- **WHEN** the card is shown
- **THEN** both are shown whole with no ellipsis
