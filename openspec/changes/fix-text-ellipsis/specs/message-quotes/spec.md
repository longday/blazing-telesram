## ADDED Requirements

### Requirement: A one-line quote and the reply bar end with an ellipsis

A reply quote's author line, a whole-message quote's one-line text, the reply bar's title and a whole-message reply bar's one-line text SHALL each be one line. A text that does not fit SHALL end with an ellipsis `…` wholly inside its line and be cut again when its room changes; a room narrower than `…` SHALL get nothing painted outside its box. A text that fits SHALL be whole. Only whole-message texts read line breaks as spaces; a fragment quote keeps them.

#### Scenario: A long quoted text ends with an ellipsis

- **GIVEN** a reply to a whole message whose text is longer than the quote block's line
- **WHEN** the timeline is shown
- **THEN** the quote's text and, if it is longer than the block, the author's name each end with `…` inside the block

#### Scenario: A change of room cuts the quote again

- **GIVEN** a whole-message reply whose quote ends with `…`
- **WHEN** the block's room shrinks because the window is made narrower, and then grows again
- **THEN** the quote is cut shorter and still ends with `…` inside the block, and then longer again, never wider than the block

#### Scenario: A multi-line original reads on one line

- **GIVEN** a reply to a whole message whose text is `short` and `more text` on two lines
- **WHEN** the timeline is shown
- **THEN** the quote's text is one line that reads `short more text`, and the block is as tall as for the text `short more text`; a fragment quote of two lines still shows both lines

#### Scenario: The reply bar ends with an ellipsis

- **GIVEN** the reply bar is open for a whole message whose author's name or text is longer than the bar's line
- **WHEN** the bar is shown
- **THEN** the title and the text each end with `…` inside the bar, and the close control stays in place

#### Scenario: A quote that fits is whole

- **GIVEN** a quote's author and text that fit their lines
- **WHEN** the timeline or the bar is shown
- **THEN** both are shown whole with no ellipsis
