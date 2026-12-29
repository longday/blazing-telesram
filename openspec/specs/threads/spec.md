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

### Requirement: Thread view is read only
In this version the thread view SHALL NOT allow any change: it SHALL show a notice in place of the message field, SHALL NOT send a read marker, and its messages SHALL NOT offer reply, reaction, edit, delete, forward or pin actions.

#### Scenario: No composer
- **WHEN** a thread is open
- **THEN** a notice that replies in threads are not available yet is shown instead of a message field

#### Scenario: Opening does not mark read
- **GIVEN** a thread with unread replies
- **WHEN** the user opens it
- **THEN** no read marker is sent and the thread keeps its unread mark

#### Scenario: Message menu
- **WHEN** the user opens the menu of a message in a thread
- **THEN** only read actions such as copy are offered

#### Scenario: Reaction is not sent
- **WHEN** the user clicks a reaction shown on a message of a thread
- **THEN** nothing is sent and the reaction is unchanged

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
