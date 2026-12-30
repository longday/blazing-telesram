# live-updates Specification

## Purpose
Keeps the chat list and open chat current while the app runs by applying server events in real time and recovering from network loss.

## Requirements

### Requirement: Incoming messages appear live
While connected, a new message in any chat SHALL appear without user action: in the open chat's timeline and in that chat's row preview, time, unread counter and position.

#### Scenario: Message in the open chat
- **WHEN** another user sends a message to the open chat
- **THEN** it appears at the bottom of the timeline, and the view follows it only if it was already at the bottom

#### Scenario: Message in another chat
- **WHEN** a message arrives in a chat that is not open
- **THEN** that chat's row updates its preview and unread counter and moves by the ordering rule

### Requirement: Edits and deletions apply live
Edits and deletions of loaded messages SHALL update them in place while connected.

#### Scenario: Message edited elsewhere
- **WHEN** a loaded message is edited from another client
- **THEN** its new text and edited marker appear

#### Scenario: Message deleted elsewhere
- **WHEN** a loaded message is deleted from another client
- **THEN** it is replaced by the deleted placeholder

### Requirement: Connection status
The client SHALL show when it is connecting or offline, and hide the indicator once connected.

#### Scenario: Network lost
- **WHEN** the connection drops
- **THEN** the window shows a connecting state

### Requirement: Reconnection and catch-up
After the connection drops the client SHALL reconnect automatically with backoff, then reload the chat list and the open chat's newest chunk so missed messages appear.

#### Scenario: Network restored
- **GIVEN** messages arrived while the client was offline
- **WHEN** the network returns
- **THEN** the client reconnects and shows those messages without a restart

### Requirement: Reactions apply live
Reaction changes of loaded messages SHALL update their chips in place while connected, whether another user or one of the user's other clients made them. An update SHALL NOT scroll the timeline, SHALL NOT change the chat row's preview, time, unread counter or position, and SHALL NOT clear the author's typing indicator.

#### Scenario: Reaction from another user
- **WHEN** another user reacts to a loaded message
- **THEN** its chips update without user action and the view does not scroll

#### Scenario: Own reaction from another device
- **WHEN** the user reacts to a loaded message from another client
- **THEN** the chips update and the user's own chip is highlighted

#### Scenario: Chat row unchanged
- **WHEN** a reaction update arrives for a message in a chat that is not open
- **THEN** that chat's row keeps its preview, unread counter and position

#### Scenario: Typing indicator stays
- **GIVEN** the author of a message is shown as typing
- **WHEN** someone reacts to one of that author's messages
- **THEN** the typing indicator stays

### Requirement: Pin and importance changes apply live
Changes of a chat's pinned message and of a loaded message's importance SHALL be applied while connected as `message-pins` and `message-importance` require. Neither SHALL move the timeline's scroll position, change a chat row's preview, unread counter or position, or clear a typing indicator, and a pin or importance event for a message the client has not loaded SHALL cause no error.

#### Scenario: Pin change in the open chat
- **WHEN** another user pins a message in the open chat
- **THEN** the bar updates without the timeline scrolling

#### Scenario: Importance change of an unloaded message
- **WHEN** an importance change arrives for a message that is neither loaded nor cached
- **THEN** nothing is shown for it and no error appears

#### Scenario: Typing indicator stays
- **GIVEN** a user is shown as typing
- **WHEN** a pin or importance change arrives in that chat
- **THEN** the typing indicator stays

### Requirement: Thread replies apply live
A reply that arrives live in a thread SHALL appear at the end of that thread's view when it is open, and SHALL update the thread's row (last reply time, reply count, unread mark, position), the unread number of the «Треды» entry and the reply count under the parent message. An edit or deletion of a reply SHALL apply in the same places.

#### Scenario: Reply in the open thread
- **GIVEN** a thread is open
- **WHEN** someone else replies in it
- **THEN** the reply appears at the bottom of the view and the row's reply count rises by one

#### Scenario: Reply in a listed thread
- **GIVEN** the thread list is shown and another thread is not open
- **WHEN** someone replies in a listed thread
- **THEN** its row moves to the top, shows the new count and an unread mark, and the entry's number is updated

#### Scenario: Own reply from another device
- **WHEN** the account's own reply arrives live
- **THEN** it appears and the reply count rises but the thread does not become unread

#### Scenario: Reply to a thread the list does not know
- **WHEN** a reply arrives in a thread that is not in the cached list
- **THEN** the thread list is refreshed from the server and the thread appears if it is returned

#### Scenario: Thread outside the returned list
- **GIVEN** a list refresh was requested for a reply in a thread and the server's list did not hold that thread
- **WHEN** more replies arrive in that thread
- **THEN** no further list refresh is requested for it until the connection is restored again, except one for the account's own first reply, which may have subscribed it

### Requirement: Threads recover after a reconnect
After the connection is restored the client SHALL refresh the thread list and the newest replies of the open thread, so that replies sent during the outage appear without reopening anything.

#### Scenario: Reply during an outage
- **GIVEN** a thread is open and the connection drops
- **WHEN** a reply is sent while the client is disconnected and the connection returns
- **THEN** the reply appears in the open thread and the list row shows the new count

### Requirement: Thread counts change only for a new reply
A thread's reply count SHALL change only when a reply that is new to the client arrives live or the user's own reply is confirmed. Its unread mark SHALL change only for such a live reply or a read report. Reopening, a repeated or late delivery and an edit SHALL NOT change them. A server answer SHALL replace them, except that it SHALL NOT undo a read report or drop a reply that is newer than its request.

#### Scenario: Answer older than a reply
- **GIVEN** a thread list or history request in flight
- **WHEN** a reply arrives or is confirmed before its answer, and the answer does not include it
- **THEN** the reply stays counted, once

#### Scenario: Duplicate delivery
- **GIVEN** a reply already shown in a thread
- **WHEN** the same reply is delivered again
- **THEN** the reply count and the unread mark are unchanged

#### Scenario: Reopening a thread
- **GIVEN** a thread with unread replies in the list, and a window that is not focused
- **WHEN** the thread is opened, closed and opened again
- **THEN** the reply count and the unread mark are the same as before opening

#### Scenario: Edit of a reply
- **WHEN** a reply of a thread is edited
- **THEN** the reply count and the unread mark are unchanged
