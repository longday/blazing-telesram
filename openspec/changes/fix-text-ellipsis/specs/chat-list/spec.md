## ADDED Requirements

### Requirement: A chat row's text that does not fit ends with an ellipsis

A chat row's name, typing line, draft preview and last-message preview SHALL each be one line. When a text does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A text that fits SHALL be whole, and a text SHALL be cut again when its room changes. Line breaks in a message or draft SHALL read as spaces.

#### Scenario: A long name ends with an ellipsis

- **GIVEN** a chat whose name is longer than the row's name field, a field at least as wide as `…`
- **WHEN** the list is shown
- **THEN** the name ends with `…` inside the row, and the time and the mute marker stay where they are

#### Scenario: A long preview ends with an ellipsis

- **GIVEN** a row whose last-message preview, typing line or draft preview is longer than its line, a line at least as wide as `…`
- **WHEN** the list is shown
- **THEN** the text ends with `…` inside the row; the draft's label «Черновик:» stays before the text, and the pin marker and the unread badge stay where they are

#### Scenario: A change of room cuts the text again

- **GIVEN** a row whose preview does not fit its box
- **WHEN** the room for it changes (the window is resized and the sidebar's width follows it)
- **THEN** the text is cut shorter when the room shrank by at least a character's width and longer when it grew by at least that, never longer after a shrink and never shorter after a growth, and keeps its cut where the room does not change; if it still does not fit, the room rule applies (it ends with `…` inside the box when the box is at least as wide as `…`, otherwise nothing is painted outside the box, the box does not grow and nothing overflows); if it now fits, it is shown whole without `…`

#### Scenario: A text that fits is whole

- **GIVEN** a name and a preview that fit their lines
- **WHEN** the list is shown
- **THEN** both are shown whole with no ellipsis

#### Scenario: A multi-line message reads on one line

- **GIVEN** a chat whose last message is `short` and `more text` on two lines
- **WHEN** the list is shown
- **THEN** the preview is one line and reads `short more text`
