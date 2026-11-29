# Spec Delta

## ADDED Requirements

### Requirement: A pinned text longer than the bar's line ends with an ellipsis

The bar's text line (the pinned text, with the author's name before it where the bar shows one) SHALL be one row high and SHALL show the beginning of the text as far as it fits its width. A text that does not fit SHALL end with an ellipsis `…` that lies wholly inside the line and SHALL NOT be cut at the bar's edge without it; a text that fits SHALL be shown whole, with no ellipsis. The shown text is a prefix of the pinned text; the last word of it may be shortened to make room for the ellipsis.

#### Scenario: A long text ends with an ellipsis
- **GIVEN** a chat whose pinned message's text is longer than the bar's line
- **WHEN** the bar is shown, at any window size
- **THEN** the line shows the beginning of the text and ends with `…`, and the whole line, `…` included, lies inside the bar's text area

#### Scenario: A text that fits has no ellipsis
- **GIVEN** a pinned text shorter than the bar's line
- **WHEN** the bar is shown
- **THEN** the whole text is shown and the line has no `…`

#### Scenario: The author's name stays at the start
- **GIVEN** a group chat whose pinned text is longer than the line
- **WHEN** the bar is shown
- **THEN** the line starts with the author's name and its colon, and the cut falls in the text after them

#### Scenario: The ellipsis always fits
- **GIVEN** a pinned text whose first row is filled exactly by whole characters, so that the row fits without an ellipsis but not with one
- **WHEN** the bar is shown
- **THEN** the line ends with `…` inside the line, after the text shortened by as many characters as the ellipsis needs

### Requirement: The bar's line follows its width

The cut of the line SHALL be made for the width the line has at that moment: after the window or the pane is resized, the line SHALL be cut again for the new width. The length of the pinned text SHALL NOT change the bar's height.

#### Scenario: A resize cuts the text again
- **GIVEN** a pinned text longer than the line at the current window size
- **WHEN** the window is made narrower, then wider
- **THEN** the shown part is shorter at the narrow width and longer at the wide one, and the line ends with `…` at each width at which the text does not fit

#### Scenario: A very long text is one row
- **GIVEN** a pinned message of several thousand characters
- **WHEN** the bar is shown
- **THEN** the line is one row, ends with `…`, and the bar is as high as for a short text
