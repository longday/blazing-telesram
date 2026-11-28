# read-markers Specification

## Purpose

Keeps the server's read position in step with what the user actually saw, so unread counters drop here and in the user's other clients.

## Requirements

### Requirement: Mark what the user saw
While the window is focused, the client SHALL report the newest message of the open chat that is visible in the timeline as read, at most once per newer message. It SHALL NOT report messages the user has not scrolled to, and SHALL report nothing while the window is unfocused or a dialog or the log view covers the chat.

#### Scenario: Open an unread chat at the bottom
- **GIVEN** a chat with unread messages
- **WHEN** the user opens it in the focused window and its newest message is visible
- **THEN** the chat becomes read here and in the web client

#### Scenario: Unfocused window
- **WHEN** a new message arrives in the open chat while the window is not focused
- **THEN** the chat stays unread until the window is focused with that message visible

#### Scenario: Scrolled up
- **GIVEN** the user is reading older messages and newer unread ones are below the visible area
- **WHEN** they stay there
- **THEN** the unread messages below are not reported as read

### Requirement: Unread counter follows the read position
When the client reports the newest message of a chat as read, the chat's unread counter SHALL drop to zero at once; read positions set in other clients SHALL update the counter live.

#### Scenario: Read elsewhere
- **WHEN** the user reads a chat in the web client
- **THEN** its unread counter here drops without a restart

### Requirement: Reading history alone changes nothing
Loading the chat list or history, opening a chat in an unfocused window, or paging through older messages SHALL NOT change the server's read position.

#### Scenario: Background loading
- **WHEN** the client loads chats and history at startup without the user opening a chat
- **THEN** every chat keeps its unread state in the web client

### Requirement: The read report names the message by timestamp and sequence number
When the client reports a message as read, the report SHALL carry the message's own timestamp and sequence number as the server numbered them. The client SHALL NOT report a message whose sequence number it does not know; when it learns the number later, the report is decided then under the same conditions as any other report and nothing is stored meanwhile.

#### Scenario: The report carries both numbers
- **GIVEN** an unread chat whose newest message has timestamp T and sequence number S
- **WHEN** the user opens it in the focused window and that message is visible
- **THEN** the read report names T and S, and the server's read position of the chat becomes S

#### Scenario: A cached message without a sequence number
- **GIVEN** a chat cached before sequence numbers were kept, so its newest cached message has none
- **WHEN** the user opens it in the focused window
- **THEN** no read report is sent for that cached copy; once the history refresh or a live update delivers the message with its sequence number, the report goes out for it only if the window is still focused, nothing covers the chat, the chat is still open and the message is still visible

#### Scenario: The refreshed copy arrives after the user looked away
- **GIVEN** the same cached chat opened in the focused window, its newest cached message without a sequence number
- **WHEN** the window loses focus, or the user scrolls the message out of view, or opens another chat, before the history refresh delivers that message with its sequence number
- **THEN** no read report is sent when the copy arrives, and the report for it goes out only when the window is focused again with that message visible in its chat

#### Scenario: A message just sent from this client
- **WHEN** the user sends a message and it is confirmed
- **THEN** no read report is required for it (sending moves the read position), and the report for a later incoming message names that message's own numbers

#### Scenario: A repeated or older report is accepted and changes nothing
- **GIVEN** a chat whose read position the server holds at the message with sequence number S
- **WHEN** the client reports that same message again, or reports an older message of the chat (its own timestamp and sequence number)
- **THEN** the server answers that the report is a duplicate, the read position stays at S, and the client treats the answer as success: no failure is logged and the report is not retried

### Requirement: A read chat stays read after a reload
The unread counter of a chat the user read in the client SHALL still be zero after the chat list is reloaded from the server, after a reconnect and after a restart, because the server holds the read position the client reported. The counter SHALL NOT come back to the number of messages that were unread before the user read the chat.

#### Scenario: Reload after reading
- **GIVEN** an unread chat that the user opened in the focused window and read to its newest message
- **WHEN** the chat list is reloaded from the server, or the client is restarted
- **THEN** the chat's unread counter is still zero and the chat is read in the web client too

#### Scenario: Another client's message after reading
- **GIVEN** a chat the user has read to its newest message
- **WHEN** another person sends one more message
- **THEN** the counter shows 1, and reading that message makes it zero again, also after a reload
