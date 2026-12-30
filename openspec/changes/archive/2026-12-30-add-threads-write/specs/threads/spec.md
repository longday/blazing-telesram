## REMOVED Requirements

### Requirement: Thread view is read only
**Reason**: Threads can now be answered, marked read and followed.
**Migration**: None; the notice in place of the message field is replaced by the composer.

## ADDED Requirements

### Requirement: Reply in a thread
An open thread SHALL show the composer with the placeholder «Ответ...». A reply SHALL go to that thread only, and SHALL have the delivery states, retry, offline outbox, quotes and drafts that `message-sending` defines for a chat. A thread's draft SHALL be kept apart from the draft of its parent chat and SHALL NOT appear in the chat list. Typing in a thread SHALL send nothing.

#### Scenario: Send a reply
- **GIVEN** an open thread
- **WHEN** the user types text and presses Enter
- **THEN** the reply appears at the bottom as pending, becomes sent, and the parent chat's timeline gains no message

#### Scenario: Counted once
- **GIVEN** a thread with three replies
- **WHEN** the user's reply is confirmed and its echo arrives, in either order
- **THEN** one copy is shown and the header, the row and the parent message all show «4 ответа»

#### Scenario: Counted once across a reconnect
- **GIVEN** a reply waiting in the outbox of a thread with three replies
- **WHEN** the connection returns and the reply is delivered while a thread list requested before the delivery is still on its way
- **THEN** after both have settled the row and the parent message show «4 ответа»

#### Scenario: Typing sends nothing
- **WHEN** the user edits the text of a thread's composer without sending it
- **THEN** no typing report and no other write is sent

#### Scenario: Own reply is not unread
- **WHEN** the user's reply is confirmed
- **THEN** the thread's unread number does not rise

#### Scenario: Offline reply survives a restart
- **GIVEN** a reply sent offline
- **WHEN** the app is restarted and the network returns
- **THEN** the reply is shown as pending in that thread and is delivered once

#### Scenario: Two drafts
- **GIVEN** unsent text in a chat
- **WHEN** the user opens a thread of that chat, types other text and closes the thread
- **THEN** the chat's composer holds the chat's text, and reopening the thread restores the other text

#### Scenario: Server refuses the reply
- **WHEN** the server refuses a reply because the user may not write in the thread
- **THEN** the reply is shown as failed with the reason and is not retried automatically

### Requirement: Actions on replies
A sent reply SHALL offer reply, quote, reaction, copy and, for the user's own replies, edit and delete, under the rules those actions have in a chat. The parent message shown in the thread view SHALL offer read actions only. Multi-message selection, forwarding and pinning SHALL NOT be offered in a thread.

#### Scenario: Edit an own reply
- **WHEN** the user edits their reply in a thread
- **THEN** the text changes in the thread and the reply count and last reply time stay

#### Scenario: Delete an own reply
- **WHEN** the user deletes their reply and confirms
- **THEN** the reply is shown as deleted in the thread and no message of the parent chat changes

#### Scenario: React to a reply
- **WHEN** the user clicks a reaction on a reply
- **THEN** the chip changes at once, and returns to the previous state if the server refuses

#### Scenario: Parent message
- **WHEN** the user opens the menu of the parent message in the thread view, or clicks its reaction
- **THEN** only read actions are offered and nothing is sent

### Requirement: Seen replies are marked read
The client SHALL report the newest reply visible in an open thread as read under the conditions `read-markers` sets for a chat. The thread's unread number SHALL become the number of replies after the reported one, at once, and its mark SHALL clear only at zero; the number of «Треды» SHALL follow if the thread is not muted. The parent message SHALL NOT be reported, and the parent chat's read position SHALL NOT change.

#### Scenario: Open an unread thread
- **GIVEN** a thread that is not muted, with five unread replies
- **WHEN** the user opens it in the focused window and its newest reply is visible
- **THEN** the unread mark disappears and the number of «Треды» drops by five

#### Scenario: Read part of a thread
- **GIVEN** a thread that is not muted, with ten replies, none of them read
- **WHEN** reply 7 is the newest one the user has seen
- **THEN** the thread keeps its unread mark with 3 unread replies and the number of «Треды» drops by seven; the mark clears once reply 10 is seen

#### Scenario: Open a muted unread thread
- **WHEN** the user reads a muted thread to its newest reply
- **THEN** its row loses the unread mark and the number of «Треды» does not change

#### Scenario: Restart before the report is sent
- **GIVEN** a thread read offline whose report was not sent
- **WHEN** the app is restarted and the server's list still holds the thread as unread
- **THEN** the thread is shown as unread

#### Scenario: Unfocused window
- **WHEN** a reply arrives in the open thread while the window is not focused
- **THEN** nothing is reported and the thread stays unread

#### Scenario: Older list answer
- **GIVEN** a thread just read here
- **WHEN** a thread list requested before the report arrives with an older read position
- **THEN** the thread stays read

#### Scenario: Read offline
- **GIVEN** the client is offline
- **WHEN** the user reads a cached unread thread to its end
- **THEN** the mark clears at once and one report is sent after the connection returns

### Requirement: Thread subscription
The thread header SHALL offer «Подписаться на тред» or «Отписаться от треда» according to whether the server's thread list holds the thread, and neither before that list was read nor in a thread nobody has answered in. An unfollowed thread SHALL leave the list of «Треды» at once. The change SHALL be sent only on the user's click, SHALL be shown only after the server accepts it, and SHALL NOT be queued offline.

#### Scenario: Subscribe
- **GIVEN** an open thread the account does not follow
- **WHEN** the user chooses «Подписаться на тред» and the server accepts
- **THEN** «Вы подписались на тред» is shown, the control becomes «Отписаться от треда» and the thread list is refreshed

#### Scenario: Unsubscribe
- **WHEN** the user chooses «Отписаться от треда» and the server accepts
- **THEN** «Вы отписались от треда» is shown, the control becomes «Подписаться на тред», the thread leaves the list and the open thread stays open

#### Scenario: Failure
- **WHEN** the request fails or the client is offline
- **THEN** «Не удалось подписаться на тред» or «Не удалось отписаться от треда» is shown and the control keeps its state

#### Scenario: Repeated click
- **WHEN** the user clicks the control while its request is in flight
- **THEN** no second request is sent

### Requirement: Start a thread from a message
The menu of a sent, not deleted message of a chat SHALL offer «Обсудить» when the client can name its thread, which opens the thread of that message. For a message without a thread the view SHALL show the message, «Начало обсуждения» and the composer, and SHALL send nothing until the user sends a reply. The entry SHALL NOT be offered on a message of a thread.

#### Scenario: Open without replying
- **WHEN** the user chooses «Обсудить» on a message without a thread and closes the view
- **THEN** no request that changes server state is sent and the message shows no reply count

#### Scenario: First reply
- **WHEN** the user sends the first reply
- **THEN** the message shows «1 ответ» in its chat and the thread appears in the thread list if the server returns it

#### Scenario: Message that has a thread
- **WHEN** the user chooses «Обсудить» on a message with replies
- **THEN** the same thread opens as from its reply count

#### Scenario: Threads not allowed
- **WHEN** the server refuses the first reply of a message without a thread
- **THEN** the reply is shown as failed with the reason and the message shows no reply count
