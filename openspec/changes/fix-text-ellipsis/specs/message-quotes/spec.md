## ADDED Requirements

### Requirement: A one-line quote and the reply bar end with an ellipsis

A reply quote's author line, a whole-message quote's text, the reply bar's title and a whole-message reply bar's text SHALL each be one line. When a text does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A text that fits SHALL be whole. Line breaks read as spaces only in whole-message texts.

#### Scenario: A long quoted text ends with an ellipsis

- **GIVEN** a reply to a whole message whose text is longer than the quote block's line, a line at least as wide as `…`
- **WHEN** the timeline is shown
- **THEN** the quote's text and, if it is longer than the block, the author's name each end with `…` inside the block

#### Scenario: A change of room cuts the quote again

- **GIVEN** a whole-message reply whose quote does not fit its block
- **WHEN** the block's room changes because the window is resized
- **THEN** the quote is cut shorter when the room shrank by at least a character's width and longer when it grew by at least that, never longer after a shrink and never shorter after a growth, and keeps its cut where the room does not change; if it still does not fit, the room rule applies (it ends with `…` inside the block when the block is at least as wide as `…`, otherwise nothing is painted outside the block, the block does not grow and nothing overflows); if it now fits, it is shown whole without `…`

#### Scenario: A multi-line original reads on one line

- **GIVEN** a reply to a whole message whose text is `short` and `more text` on two lines
- **WHEN** the timeline is shown
- **THEN** the quote's text is one line that reads `short more text`, and the block is as tall as for the text `short more text`; a fragment quote of two lines still shows both lines

#### Scenario: The reply bar ends with an ellipsis

- **GIVEN** the reply bar is open for a whole message whose author's name or text is longer than the bar's line, a line at least as wide as `…`
- **WHEN** the bar is shown
- **THEN** the title and the text each end with `…` inside the bar, and the close control stays in place

#### Scenario: A quote that fits is whole

- **GIVEN** a quote's author and text that fit their lines
- **WHEN** the timeline or the bar is shown
- **THEN** both are shown whole with no ellipsis
