# Spec Delta

## ADDED Requirements

### Requirement: A pinned text longer than the bar's line ends with an ellipsis

The bar's text line (the pinned text, with the author's name before it where the bar shows one) SHALL be one row high and SHALL show the beginning of the text as far as it fits. A text that does not fit SHALL end with an ellipsis `…` wholly inside the line, never cut at the bar's edge without it; a text that fits SHALL be shown whole with no ellipsis, except a very long text (next requirement).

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
- **GIVEN** a pinned text whose first row is filled exactly by whole characters, and which has more text after that row (so it does not fit one row), the row fitting without an ellipsis but not with one
- **WHEN** the bar is shown
- **THEN** the line ends with `…` inside the line, after the beginning of the text shortened by as many characters as the ellipsis needs (the last word may lose characters; the shown text is always a prefix of the pinned text)

### Requirement: A very long pinned text is shown as its first 1000 code points

The bar SHALL take at most the first 1000 Unicode code points of a pinned text (not 1000 visible characters: an accented letter or an emoji sequence is several). A longer text SHALL be shown as those code points followed by `…`, even if the line is wide enough for all of them; a visible character that the cut would split is left out whole. The full text is not changed; only the bar is limited.

#### Scenario: A text over the limit always ends with an ellipsis
- **GIVEN** a pinned text of 1001 or more code points
- **WHEN** the bar is shown, at any window size
- **THEN** the line ends with `…` and shows no code point beyond the first 1000

#### Scenario: A text at the limit is not marked
- **GIVEN** a pinned text of exactly 1000 code points that fits the line
- **WHEN** the bar is shown
- **THEN** the whole text is shown and the line has no `…`

#### Scenario: The cut never splits a visible character
- **GIVEN** a pinned text whose 1000th and 1001st code points belong to one visible character (a letter and its combining accent, a flag, a family emoji)
- **WHEN** the bar is shown
- **THEN** that character is not shown in part: the line shows the text before it and `…`

#### Scenario: A flood of combining marks is bounded
- **GIVEN** a pinned text of one letter followed by a hundred thousand combining marks
- **WHEN** the bar is shown
- **THEN** the line is `…` alone (that one visible character is longer than the limit) and the bar is as high as for a short text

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
