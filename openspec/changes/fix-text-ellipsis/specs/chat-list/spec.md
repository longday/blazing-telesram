## ADDED Requirements

### Requirement: A chat row's text that does not fit ends with an ellipsis

A chat row's name, typing line, draft preview and last-message preview SHALL each be one line. A text that does not fit its line SHALL end with an ellipsis `…` wholly inside the line, never cut at the row's edge without one, and SHALL be cut again when its room changes; a room narrower than `…` SHALL get nothing painted outside its box. A text that fits SHALL be shown whole with no ellipsis. Line breaks in a message or draft SHALL read as spaces.

#### Scenario: A long name ends with an ellipsis

- **GIVEN** a chat whose name is longer than the row's name field
- **WHEN** the list is shown
- **THEN** the name ends with `…` inside the row, and the time and the mute marker stay where they are

#### Scenario: A long preview ends with an ellipsis

- **GIVEN** a row whose last-message preview, typing line or draft preview is longer than its line
- **WHEN** the list is shown
- **THEN** the text ends with `…` inside the row; the draft's label «Черновик:» stays before the text, and the pin marker and the unread badge stay where they are

#### Scenario: A change of room cuts the text again

- **GIVEN** a row whose preview ends with `…`
- **WHEN** the window is made narrower so that the room for the preview shrinks, and then wider again
- **THEN** the shown text is shorter and still ends with `…` inside the row, and then longer again; at no width is it cut at the row's edge without `…`; where the room does not change with the window (a fixed sidebar width) the text keeps its cut

#### Scenario: A text that fits is whole

- **GIVEN** a name and a preview that fit their lines
- **WHEN** the list is shown
- **THEN** both are shown whole with no ellipsis

#### Scenario: A multi-line message reads on one line

- **GIVEN** a chat whose last message is `short` and `more text` on two lines
- **WHEN** the list is shown
- **THEN** the preview is one line and reads `short more text`
