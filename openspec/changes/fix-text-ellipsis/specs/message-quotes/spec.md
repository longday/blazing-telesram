## ADDED Requirements

### Requirement: A one-line quote and the reply bar end with an ellipsis

A reply quote's author line, a whole-message quote's text, the reply bar's title and a whole-message reply bar's text SHALL each be one line. When a text does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A text that fits SHALL be whole. A line break in these texts SHALL read as a space; a fragment quote keeps its lines.

#### Scenario: A long quoted text ends with an ellipsis

- **GIVEN** a reply to a whole message whose text is longer than the quote block's line, a line at least as wide as `…`
- **WHEN** the timeline is shown
- **THEN** the quote's text and, if it is longer than the block, the author's name each end with `…` inside the block

#### Scenario: A change of room cuts the quote again

- **GIVEN** a whole-message reply whose quote does not fit its block
- **WHEN** the block's room changes because the window is resized
- **THEN** the quote keeps its cut where the room does not change. While the original still does not fit and the box can hold `…`: after the box narrows the kept text is never longer, after it widens never shorter, unchanged when the box width is unchanged; for a long text the kept text changes when the box width changes by at least 100 px. If the original now fits, it is shown whole without `…`; below the width of `…`, only the room rule applies.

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
