## ADDED Requirements

### Requirement: A file card's name and status end with an ellipsis

A file card's name and its status line (the progress, failure or saved text) SHALL each be one line. A text that does not fit its line SHALL end with an ellipsis `…` wholly inside the line, never cut at the card's edge without one, at any window width, and SHALL be cut again when the width changes. A text that fits SHALL be shown whole with no ellipsis. The card's action button and reveal control SHALL stay in place.

#### Scenario: A long file name ends with an ellipsis

- **GIVEN** a file card whose file name is longer than the card's name line
- **WHEN** the timeline is shown
- **THEN** the name ends with `…` inside the card, and the size and the action row are shown

#### Scenario: A long status ends with an ellipsis

- **GIVEN** a file card whose status text is longer than the room the action row leaves it
- **WHEN** the card is shown
- **THEN** the status is one line and ends with `…` inside the card, and the action button and the reveal control are shown

#### Scenario: A narrower window cuts the name again

- **GIVEN** a file card whose name ends with `…`
- **WHEN** the window is made narrower, and then wider again
- **THEN** the name is cut shorter and still ends with `…` inside the card, and then longer again

#### Scenario: A name that fits is whole

- **GIVEN** a file name and a status that fit their lines
- **WHEN** the card is shown
- **THEN** both are shown whole with no ellipsis
