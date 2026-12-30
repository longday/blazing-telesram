# threads Specification

## Purpose

Shows the threads the signed-in account takes part in: a list, a read-only view of one thread with its parent message and replies, unread state, and the reply count of a message that has a thread.

## Requirements

### Requirement: Thread list
The client SHALL show the threads of the account in a list opened from the «Треды» entry of the sidebar, ordered by the time of the last reply, newest first. A row SHALL show the name of the parent chat, the time of the last reply, the author and text of the parent message, the reply count and an unread mark.

#### Scenario: Open the list
- **WHEN** the user opens «Треды» while online
- **THEN** the cached rows are shown at once and are updated from the server's list when it arrives

#### Scenario: Row content
- **GIVEN** a thread with three replies, the last at 14:05
- **WHEN** the list is shown
- **THEN** its row names the parent chat, shows 14:05, the parent message author and text, and «3 ответа»

#### Scenario: Ordering
- **WHEN** a thread receives a newer reply than the thread above it
- **THEN** its row moves above that thread

#### Scenario: Response of 300 or more threads
- **GIVEN** the server's response holds 300 or more threads (300 was the size of every response seen until one of 302, so the size is not a proven cap), and the cache holds a thread that the response does not mention
- **WHEN** the list is shown
- **THEN** every returned thread is listed, and cached threads absent from the response remain listed with their last-known state (a response of that size is not known to be the whole list, so nothing is removed from the cache)

#### Scenario: Response below 300 threads
- **GIVEN** the server's response holds fewer than 300 threads, every entry was read, no row was dropped and any required parent lookup succeeded, and the cache holds a thread that the response does not mention
- **WHEN** the list is shown
- **THEN** that thread is no longer listed and its cached replies are removed (unless it is the open thread)

#### Scenario: Response with an entry that could not be read
- **GIVEN** the server's response holds fewer than 300 threads but one entry could not be read, a row was dropped or the parent lookup failed, and the cache holds a thread that the response does not mention
- **WHEN** the list is shown
- **THEN** every returned thread is listed and the cached thread remains listed with its last-known state

#### Scenario: Back arrow of the list
- **GIVEN** a thread is open and the thread list is shown
- **WHEN** the user uses the back arrow in the list header
- **THEN** the chat list is shown and the thread view is closed (the chat that was open before the thread comes back)

### Requirement: Thread list states and filter
The thread list SHALL show an empty state when the account has no threads, a loading state until the first list is known, an error state with a retry when the first load fails, and a «Непрочитанные» filter that keeps only threads with unread replies. Typing in the search field SHALL filter the rows locally by parent chat name, parent author and parent text.

#### Scenario: No threads
- **WHEN** the server returns no threads
- **THEN** the list shows «У вас пока нет тредов»

#### Scenario: Unread filter with none unread
- **WHEN** the filter is on and no thread has unread replies
- **THEN** the list shows «Нет непрочитанных тредов»

#### Scenario: First load fails
- **GIVEN** the cache has no threads and the list request fails
- **WHEN** the user opens the list
- **THEN** an error state with a retry control is shown, not the empty state

### Requirement: Thread view
Opening a thread SHALL show, in the main area, a header naming the parent chat and the reply count with a close control, the parent message first, and the replies below it oldest to newest, rendered as the messages of a chat are. Older replies SHALL load when the user scrolls to the top.

#### Scenario: Open a thread
- **WHEN** the user selects a row of the thread list
- **THEN** the main area shows the parent message followed by the replies, newest at the bottom

#### Scenario: Older replies
- **GIVEN** a thread with more replies than one page
- **WHEN** the user scrolls to the top
- **THEN** the next older page is loaded and the scroll position is kept

#### Scenario: Parent message unavailable
- **GIVEN** the parent message was deleted or cannot be loaded and no earlier copy of it is cached
- **WHEN** the thread is opened
- **THEN** a placeholder stands in the place of the parent and the replies are still shown

#### Scenario: Parent kept from the cache
- **GIVEN** the parent message was cached and the server's later list entry for the thread carries no parent
- **WHEN** the thread is opened
- **THEN** the cached parent is shown, not a placeholder

#### Scenario: Close
- **WHEN** the user closes the thread view
- **THEN** the main area shows the chat that was open before the thread, if any, and the sidebar keeps the list it shows (the threads, or the chats when the thread was opened from a message)

#### Scenario: Thread never loaded, opened offline
- **GIVEN** a thread that was never loaded and the client is offline
- **WHEN** the user opens it from the list
- **THEN** a notice that its replies are unavailable without a connection is shown («Ответы недоступны без сети»), not «Ответов пока нет», whatever reply count its row shows

#### Scenario: Thread known to have no replies
- **GIVEN** a thread whose cached page reaches the start of the thread and holds no replies
- **WHEN** the thread is opened, online or offline
- **THEN** «Ответов пока нет» is shown

### Requirement: Thread unread state
A thread SHALL be unread when its newest reply number is greater than the number the account has read up to. The sidebar entry SHALL show the sum of the unread replies of the threads that are not muted and SHALL hide the number at zero; a muted thread keeps its unread mark in the list. A thread is muted when the server's entry says so; an entry without that flag is not muted.

#### Scenario: Count of replies, not threads
- **GIVEN** two threads, one with five unread replies and one with one
- **WHEN** the sidebar is shown
- **THEN** the «Треды» entry shows 6

#### Scenario: Muted thread
- **GIVEN** two threads with one unread reply each, one of them muted
- **WHEN** the sidebar is shown
- **THEN** the «Треды» entry shows 1 and the muted thread's row still shows its unread mark

#### Scenario: No mute flag
- **GIVEN** an unread thread whose entry carries no mute flag
- **WHEN** the sidebar is shown
- **THEN** its unread replies are counted in the entry's number

#### Scenario: Nothing unread
- **WHEN** no thread has unread replies
- **THEN** the entry shows no number

### Requirement: Reply count on a message
A message that has a thread SHALL show its reply count under it in its chat, and activating the count SHALL open that thread in the thread view.

#### Scenario: Message with replies
- **GIVEN** a message whose thread has four replies
- **WHEN** the chat is shown
- **THEN** «4 ответа» is shown under the message

#### Scenario: Open from the message
- **WHEN** the user activates the reply count
- **THEN** the thread of that message opens in the thread view

#### Scenario: Message without a thread
- **WHEN** a message has no thread
- **THEN** nothing is shown under it

### Requirement: Reply counts are pluralised in Russian
Reply counts SHALL be written «ответ» after one (21, 31, …) except 11, «ответа» after 2 to 4 except 12 to 14, and «ответов» otherwise.

#### Scenario: Forms
- **WHEN** counts 1, 2, 5, 11, 12, 21 and 24 are written
- **THEN** they read «1 ответ», «2 ответа», «5 ответов», «11 ответов», «12 ответов», «21 ответ», «24 ответа»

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
