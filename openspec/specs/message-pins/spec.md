# message-pins Specification

## Purpose
Shows which message of a chat is pinned, keeps that state current while connected and in the offline cache. Display only: the client does not pin or unpin.

## Requirements

### Requirement: Pinned message bar
When the open chat has a pinned message the client SHALL show a bar between the chat header and the timeline that names the author (in groups and channels) and shows the beginning of the pinned message's text on one line, or the same placeholder a chat row preview uses for a message without text (a photo, a file, a deleted message). A chat without a pinned message SHALL show no bar. The bar SHALL be labelled as a pinned message and SHALL NOT use the chat row's pinned-chat marker.

#### Scenario: Chat with a pinned message
- **GIVEN** a message of the open chat is pinned
- **WHEN** the chat is shown
- **THEN** the bar shows the author and the text of that message

#### Scenario: Pinned photo
- **GIVEN** the pinned message has no text
- **WHEN** the chat is shown
- **THEN** the bar shows the same placeholder a chat row would show for that message

#### Scenario: No pin
- **WHEN** a chat has no pinned message
- **THEN** no bar is shown and the timeline starts directly under the header

#### Scenario: More than one pinned message
- **GIVEN** the server reports more than one pinned message for the chat
- **WHEN** the chat is shown
- **THEN** one bar is shown, for the most recently pinned message

### Requirement: Click on the bar
A click on the bar SHALL scroll the timeline to the pinned message when that message is among the loaded messages. When it is not loaded, the click SHALL do nothing: no request, no loading state, no error and no change of the timeline.

#### Scenario: Pinned message is loaded
- **GIVEN** the pinned message is among the loaded messages
- **WHEN** the user clicks the bar
- **THEN** the timeline scrolls to that message

#### Scenario: Pinned message is not loaded
- **GIVEN** the pinned message is older than the loaded history
- **WHEN** the user clicks the bar
- **THEN** nothing happens

### Requirement: Pin source
The client SHALL show the pin the server reports, from the chat list and from live changes. The text of the pinned message SHALL come from its loaded or cached copy, otherwise be requested once from the server, for the open chat only. That separate lookup SHALL NOT add the message to the chat's cached history.

#### Scenario: Pinned message is loaded
- **GIVEN** the pinned message is among the loaded messages
- **WHEN** the chat is opened
- **THEN** the bar shows its text without an extra server request

#### Scenario: Message also arrives as history
- **GIVEN** the pinned message is within a history chunk the server returns
- **WHEN** the chunk is loaded
- **THEN** the message is cached as history like any other

#### Scenario: Pinned message is far in the past
- **GIVEN** the pinned message is older than the loaded history
- **WHEN** the chat is opened while connected
- **THEN** the bar shows its text and the timeline still starts at the newest chunk with no gap

#### Scenario: Text cannot be fetched
- **GIVEN** the pinned message is not loaded and the request for it fails
- **WHEN** the chat is shown
- **THEN** the bar shows the pinned-message label with no text, no error dialog appears, and a later opening of the chat tries again

### Requirement: Pin changes apply live
While connected, a pin, an unpin or a change of the pinned message made by another user or another client of the account SHALL update the bar of that chat without user action. The update SHALL NOT scroll the timeline, SHALL NOT change the chat row's preview, time, unread counter or position, and SHALL NOT clear anyone's typing indicator.

#### Scenario: Another user pins a message
- **GIVEN** the chat is open and has no pinned message
- **WHEN** another user pins a message
- **THEN** the bar appears with that message and the view does not scroll

#### Scenario: Pin replaced
- **GIVEN** the bar shows message A
- **WHEN** another user pins message B
- **THEN** the bar shows message B

#### Scenario: Unpinned
- **GIVEN** the bar is shown
- **WHEN** the message is unpinned
- **THEN** the bar disappears

#### Scenario: Chat that is not open
- **WHEN** a pin changes in a chat that is not open
- **THEN** that chat's row keeps its preview, unread counter and position, and opening the chat shows the new state

### Requirement: Older pin state does not win
A pin state that the server reports as older than one already applied (for example a chat list reply produced before an unpin) SHALL NOT replace it. When the server gives no ordering between two states, the one received last SHALL win.

#### Scenario: Older state arrives late
- **GIVEN** a message was unpinned and the client has shown the bar disappear
- **WHEN** a chat list reply that the server produced before the unpin arrives afterwards
- **THEN** the bar stays gone

#### Scenario: No ordering available
- **GIVEN** the server gives no ordering between two pin states
- **WHEN** both have been received
- **THEN** the bar shows the one received last

### Requirement: Pinned message follows edits and deletions
While a message is pinned, an edit of it SHALL change the text in the bar and its deletion SHALL change the bar to the deleted placeholder, in the same way as in the timeline.

#### Scenario: Pinned message edited
- **GIVEN** the bar shows a message's text
- **WHEN** the message is edited
- **THEN** the bar shows the new text

#### Scenario: Pinned message deleted
- **GIVEN** the bar shows a message
- **WHEN** the message is deleted
- **THEN** the bar shows the deleted placeholder

### Requirement: Pin in the offline cache
The last known pin of every chat, with the text last shown for it, SHALL be kept in the cache, so that the bar appears before the server answers and without network. A cache written before pins existed SHALL load as chats without a pinned message.

#### Scenario: Launch offline
- **GIVEN** a previous run showed a bar for a chat
- **WHEN** the app starts offline and the user opens that chat
- **THEN** the bar shows the same text with the offline indicator

#### Scenario: Cache from an older version
- **GIVEN** a cache written before pins existed
- **WHEN** the app starts
- **THEN** chats load without a bar and without errors

#### Scenario: Unpinned while offline
- **GIVEN** a cached bar and a message unpinned while the app was closed
- **WHEN** the chat list is reloaded from the server
- **THEN** the bar is gone

### Requirement: A pinned message is not a pinned chat
The pinned-chat marker and the pinned-first ordering of the chat list SHALL depend only on the chat's own pin, never on whether a message of the chat is pinned.

#### Scenario: Chat with a pinned message
- **GIVEN** a chat is not pinned in the chat list and one of its messages is pinned
- **WHEN** the chat list is shown
- **THEN** the chat has no pinned marker and keeps its place by last activity

### Requirement: Pins are display only
The client SHALL NOT offer pinning or unpinning a message, and SHALL NOT send any pin request. The bar SHALL NOT offer an unpin control.

#### Scenario: Message menu
- **WHEN** the user opens the context menu of a message
- **THEN** it has no pin or unpin entry

#### Scenario: Bar controls
- **WHEN** the bar is shown
- **THEN** it has no unpin control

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
