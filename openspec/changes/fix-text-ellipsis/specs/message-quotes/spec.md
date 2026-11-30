## ADDED Requirements

### Requirement: A one-line quote and the reply bar end with an ellipsis

The author line and the one-line text of a reply's quote in the timeline, and the title and one-line text of the reply bar above the composer, SHALL each be one line. A text that does not fit its line SHALL end with an ellipsis `…` wholly inside the line, never cut at the block's edge without one, at any window width, and SHALL be cut again when the width changes. A text that fits SHALL be shown whole with no ellipsis. Line breaks in the quoted message SHALL read as spaces.

#### Scenario: A long quoted text ends with an ellipsis

- **GIVEN** a reply to a whole message whose text is longer than the quote block's line
- **WHEN** the timeline is shown
- **THEN** the quote's text and, if it is longer than the block, the author's name each end with `…` inside the block

#### Scenario: A narrower window cuts the quote again

- **GIVEN** a reply whose quote ends with `…`
- **WHEN** the window is made narrower so that the block shrinks, and then wider again
- **THEN** the quote is cut shorter and still ends with `…` inside the block, and then longer again, never wider than the block

#### Scenario: A multi-line original reads on one line

- **GIVEN** a reply to a whole message whose text is `short` and `more text` on two lines
- **WHEN** the timeline is shown
- **THEN** the quote's text is one line that reads `short more text`, and the block is as tall as for the text `short more text`

#### Scenario: The reply bar ends with an ellipsis

- **GIVEN** the reply bar is open for a message whose author's name or text is longer than the bar's line
- **WHEN** the bar is shown
- **THEN** the title and the text each end with `…` inside the bar, and the close control stays in place

#### Scenario: A quote that fits is whole

- **GIVEN** a quote's author and text that fit their lines
- **WHEN** the timeline or the bar is shown
- **THEN** both are shown whole with no ellipsis
