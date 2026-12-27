# message-quotes Specification

## Purpose
Lets the user reply to a selected fragment of a message instead of the whole message, and shows such quoted fragments, from this app or from other clients.

## Requirements

### Requirement: Quote a selected fragment
With a non-blank text selection inside one message, the context menu of that message SHALL offer «Цитировать» before «Ответить» when the message can be replied to. Choosing it SHALL start a reply to that message whose quote is the selected fragment, SHALL clear the selection and SHALL put the focus in the composer. «Цитировать» SHALL NOT be offered for a selection over several messages, for a blank selection, or for a message that cannot be replied to.

#### Scenario: Quote a fragment
- **WHEN** the user selects "world" in "hello world", right-clicks the message and chooses «Цитировать»
- **THEN** the composer shows a reply bar with the quote "world" and the selection is cleared

#### Scenario: No selection
- **WHEN** the user right-clicks a message with no selection
- **THEN** the menu does not offer «Цитировать»

#### Scenario: Selection over several messages
- **WHEN** the selection covers two messages and the user right-clicks one of them
- **THEN** the menu does not offer «Цитировать»

#### Scenario: Blank selection
- **WHEN** only spaces or line breaks are selected
- **THEN** the menu does not offer «Цитировать»

#### Scenario: Right-click elsewhere
- **WHEN** a selection exists in one message and the user right-clicks another message
- **THEN** the selection is cleared and the menu for the clicked message does not offer «Цитировать»

#### Scenario: Whole text selected
- **WHEN** the user selects the entire text of a message, of any length, and chooses «Цитировать»
- **THEN** the reply is a whole-message reply, shown and sent like one chosen with «Ответить»

#### Scenario: Quote without own text
- **WHEN** a fragment quote is pending and the composer text is empty
- **THEN** nothing is sent, as for any message, and the quote bar stays

### Requirement: Quote bar for a fragment
While a fragment quote is pending, the bar above the composer SHALL show the title «Цитата · {author}» and the fragment up to two lines with its line breaks, and SHALL be dismissed like a reply bar (Escape, the close button, or sending). The reply bar of a whole message SHALL stay as it is.

#### Scenario: Multi-line fragment
- **WHEN** the user quotes a fragment of three lines
- **THEN** the bar shows its first two lines and an ellipsis

#### Scenario: Cancel
- **WHEN** the quote bar is shown and the user presses Escape
- **THEN** the bar disappears and the next message is sent without a quote

#### Scenario: Whole-message reply
- **WHEN** the user chooses «Ответить» on a message
- **THEN** the bar shows the author and one line of the text, as before

### Requirement: Send a fragment quote
Sending with a fragment quote SHALL send a reply to the whole original message whose quote is the fragment, with line breaks as `\n` and without leading and trailing whitespace, **not cut**. The sent message SHALL show the fragment as its quote, here and in other clients. The pending message SHALL show the quote before the server confirms it.

#### Scenario: Send
- **WHEN** the user quotes "world" from "hello world" and sends "yes"
- **THEN** the sent message "yes" shows the quote "world" with the original's author, here and in the web client

#### Scenario: Long fragment
- **WHEN** the user quotes a fragment of 300 characters and sends
- **THEN** the quote is all 300 characters, the bar showed its first two lines, and nothing is cut

#### Scenario: Multi-line fragment
- **WHEN** the user quotes a fragment of three lines
- **THEN** the quote keeps its three lines separated by `\n`

#### Scenario: Pending
- **WHEN** the user sends a fragment reply while offline
- **THEN** the pending message shows the fragment quote and is delivered with it after connecting

#### Scenario: Send refused
- **WHEN** the server refuses the message
- **THEN** the message is shown as failed with the reason and the quote is restored with its flag when the user retries or cancels

### Requirement: Whole-message reply sends no quote text
A whole-message reply («Ответить», or a selection of the whole text) SHALL send a reply that names its original and carries no quote text, as the web client's plain reply does, so that other clients show it as a one-line preview and not as a quote block.

#### Scenario: Whole-message reply has no quote text
- **WHEN** the user chooses «Ответить» on a message and sends
- **THEN** the request carries the reference to the original and no quote text, and the web client of the other party shows a one-line preview of the original, not a quote block

### Requirement: Fragment quote in the timeline
A reply SHALL show its quote as a fragment (the author and up to three lines of the quote, line breaks kept, trimmed, an ellipsis when cut, in the bordered block) unless the quote is blank or, normalised and trimmed, equals the text of its original (the caption of an image or a gallery) or the first 200 characters of it, which earlier versions of this app sent. Such a quote, and a reply without one, SHALL show one truncated line. The data keeps the quote as received.

#### Scenario: Three lines
- **WHEN** a fragment quote has five lines
- **THEN** the block shows three and ends with an ellipsis

#### Scenario: Whole-message reply
- **WHEN** a reply has no quote text, as the web client's plain reply and this app's reply now are
- **THEN** the block shows one truncated line with the original's preview

#### Scenario: Blank quote
- **WHEN** a reply carries an empty or whitespace-only quote
- **THEN** the block shows one truncated line with the original's preview, not an empty quote, and an edit of the reply sends no quote

#### Scenario: Old whole-message quote
- **WHEN** a reply quotes the whole text of its original, or its first 200 characters, as earlier versions of this app sent it
- **THEN** the block shows one truncated line

#### Scenario: Whole text selected in the web client
- **WHEN** the web client sends a reply whose quote equals the whole text of an original longer than 200 characters
- **THEN** the block shows one truncated line

#### Scenario: Original edited later
- **WHEN** the original of a fragment quote is edited
- **THEN** the quote keeps showing the text it had when the reply was sent

### Requirement: Quotes of other clients are fragments whatever their form
Every quote that is not blank and does not equal the original or its first 200 characters SHALL be shown as a fragment as it arrived, with no test that it is a substring of the original. That includes a quote that is a shorter beginning, has padding or several lines, is above 200 characters, has marks re-emitted by the web client, repeats in the original, or whose original has no text or is unknown. Marks are shown as text.

#### Scenario: Fragment from another client
- **WHEN** another client sends a reply whose quote is a word from the middle of the original
- **THEN** the message shows the author and that word in the quote block

#### Scenario: Beginning of the original
- **WHEN** a reply quotes only "hello" from the original "hello world"
- **THEN** the block shows "hello" as a fragment quote

#### Scenario: Padded quote
- **WHEN** a quote arrives as "   world  " or "\nworld\n"
- **THEN** the block shows "world" without the padding, and an edit of the reply sends the quote as received

#### Scenario: Marks re-emitted by the web client
- **WHEN** the original is "a **bold words here** b" and the quote is "**words**", which is not a substring of it
- **THEN** the block shows the quote as a fragment, with the marks as text

#### Scenario: Quote above 200 characters
- **WHEN** a reply quotes 293 characters of a 299-character original
- **THEN** the block shows the author and the first three lines of the fragment

#### Scenario: Original unknown or without text
- **WHEN** a reply has a quote and its original is deleted, not loaded, or a picture without a caption
- **THEN** the block shows the quote as a fragment, and an edit of the reply repeats it

### Requirement: The fragment survives
The fragment quote SHALL be kept when the user edits the reply (the edit repeats the quote of a fragment reply; an edit of a whole-message reply sends no quote), when a draft with a pending quote is stored and restored, when a pending reply waits in the outbox across an app restart, and in the cache. Data stored before this capability, without the fragment flag, SHALL load as a whole-message quote.

#### Scenario: Edit a fragment reply
- **WHEN** the user edits the text of their fragment reply
- **THEN** the reply keeps the same fragment quote, here and in other clients

#### Scenario: Edit a whole-message reply
- **WHEN** the user edits the text of their reply that has no quote text, or whose quote is the whole original
- **THEN** the edit sends no quote text and the reply stays a plain reply

#### Scenario: Draft
- **WHEN** the user starts a fragment quote, types, opens another chat and returns
- **THEN** the bar shows the same fragment and the typed text

#### Scenario: Restart with a pending reply
- **GIVEN** a fragment reply is pending
- **WHEN** the app is restarted
- **THEN** it is still pending with the same fragment quote

#### Scenario: Old cache row
- **WHEN** a cached message or draft written before this capability has a quote without the flag
- **THEN** it loads and shows as a whole-message quote

### Requirement: Quoting writes only a send
Selecting a fragment and choosing «Цитировать» SHALL send nothing; the only request is the user's send of the reply.

#### Scenario: Quote and cancel
- **WHEN** the user chooses «Цитировать» and cancels with Escape
- **THEN** no request that changes server state is sent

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
