## ADDED Requirements

### Requirement: A one-line quote and the reply bar end with an ellipsis

The author line of a reply's quote and the one-line text of a whole-message quote in the timeline, and the title of the reply bar and the one-line text of a whole-message reply bar, SHALL each be one line ending with an ellipsis `…` wholly inside it when the text does not fit, cut again when its room changes, and whole with no ellipsis when it fits. Line breaks SHALL read as spaces in the whole-message texts only; a fragment quote keeps its line breaks.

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
