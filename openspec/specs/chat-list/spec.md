# chat-list Specification

## Purpose
Shows the signed-in account's chats in a Telegram Desktop style sidebar so the user can find and open any chat.

## Requirements

### Requirement: Real chat list
After sign-in the client SHALL list every chat the account sees in the Telemost web client, excluding namespaces the web client hides from its chat list.

#### Scenario: Chats load after sign-in
- **WHEN** the chat window opens with a valid session
- **THEN** the sidebar lists the account's private chats, groups and channels

#### Scenario: Empty account
- **WHEN** the account has no chats
- **THEN** the sidebar shows an empty state instead of a list

### Requirement: Chat row content
Each chat row SHALL show the avatar (or initials when no avatar exists), the chat name, the last message preview with its time, the unread counter, and pinned and muted markers.

#### Scenario: Chat with unread messages
- **WHEN** a chat has unread messages
- **THEN** its row shows the unread count

#### Scenario: Chat without avatar
- **WHEN** a chat or user has no avatar
- **THEN** its row shows initials on a colored circle

#### Scenario: Muted chat
- **WHEN** a chat is muted
- **THEN** its row shows the muted marker and a muted-style unread counter

### Requirement: Chat ordering
Pinned chats SHALL appear first in pin order; all other chats SHALL follow ordered by last activity, newest first.

#### Scenario: New activity reorders chats
- **WHEN** an unpinned chat receives a newer message than the chat above it
- **THEN** it moves above that chat

### Requirement: Local filtering
The client SHALL filter the loaded list by name as the user types and by kind (all, private, groups, channels, unread) without server requests; this filtering SHALL work offline and SHALL NOT depend on, or wait for, server search results (see `message-search`).

#### Scenario: Search by name
- **WHEN** the user types part of a chat name
- **THEN** only chats whose name contains it, case-insensitively, remain visible

#### Scenario: Unread filter
- **WHEN** the user selects the unread filter
- **THEN** only chats with unread messages remain visible

#### Scenario: Server search unavailable
- **GIVEN** the client is offline or the server search failed
- **WHEN** the user types part of a chat name
- **THEN** the local name matches are still shown immediately

### Requirement: Server results below the list
For a non-empty query the sidebar SHALL show the local matches first, unchanged in content and order, and the server search results of `message-search` below them; the kind filter SHALL narrow only the local matches.

#### Scenario: Local matches stay on top
- **WHEN** the user types a query that matches a chat name and the server returns message results
- **THEN** the matching chat rows appear above the server result sections

#### Scenario: Kind filter with server results
- **GIVEN** the groups filter is selected
- **WHEN** server results are shown for a query
- **THEN** only group chats remain among the local matches and the server sections are not narrowed

#### Scenario: Empty query
- **WHEN** the search field is empty
- **THEN** the sidebar shows the filtered chat list only, with no server result sections

### Requirement: Creation entries in the sidebar menu
The sidebar SHALL offer the creation actions as entries of the menu its «≡» button opens, and none beside the search field. The menu SHALL list, in order: «Новый чат», «Новая группа», «Новый канал», a separator, «Профиль», «Выйти из аккаунта». A creation entry SHALL close the menu and open the `chat-creation` dialog in its own variant. The creation entries SHALL be enabled only while online, otherwise disabled and doing nothing; the account entries SHALL NOT depend on the connection.

#### Scenario: The menu lists the entries in order
- **WHEN** the user opens the menu with the «≡» button
- **THEN** it lists «Новый чат», «Новая группа», «Новый канал», a separator, «Профиль» and «Выйти из аккаунта», in that order

#### Scenario: Open the dialog
- **WHEN** the user chooses «Новый чат» while online
- **THEN** the menu closes, the new chat dialog opens in its private chat variant and the chat list is unchanged

#### Scenario: Open the group dialog
- **WHEN** the user chooses «Новая группа» while online
- **THEN** the menu closes and the new chat dialog opens in its group variant

#### Scenario: Open the channel dialog
- **WHEN** the user chooses «Новый канал» while online
- **THEN** the menu closes and the new chat dialog opens in its channel variant

#### Scenario: No button beside the search field
- **WHEN** the user looks at the sidebar header
- **THEN** it has the «≡» button and the search field and no «Новый чат» or other creation control

#### Scenario: Offline
- **GIVEN** the client is offline or still connecting
- **WHEN** the user opens the menu
- **THEN** «Новый чат», «Новая группа» and «Новый канал» are shown disabled, pressing one opens nothing, and «Профиль» and «Выйти из аккаунта» work as usual

#### Scenario: The connection drops while the menu is open
- **GIVEN** the menu is open and the client is online
- **WHEN** the client goes offline
- **THEN** the three creation entries become disabled without the menu closing, and when the client is online again they are enabled again

### Requirement: Created chat appears in the list
A chat created by the user SHALL appear in the chat list through the normal list refresh, ordered like any other chat, and SHALL be opened for the user.

#### Scenario: Created chat shows up
- **WHEN** a creation succeeds
- **THEN** the new chat is listed, ordered by its last activity, and the timeline of the new chat is shown

### Requirement: A private chat is named by its partner's looked-up name

The name of a private chat SHALL be the partner's display name from the client's user lookup (the name the user card and member lists show) when it has a non-blank one; otherwise the name the server sent with the chat entry; otherwise «Без названия». A chat without a single partner (a group, a channel) SHALL keep its own name.

#### Scenario: The lookup names a partner that the chat entry names generically
- **GIVEN** a private chat whose entry carries a generic name (for example "Unknown") and whose partner the user lookup names «Иван Петров»
- **WHEN** the chat list is loaded
- **THEN** the chat is named «Иван Петров»

#### Scenario: The lookup has no name for the partner
- **GIVEN** a private chat whose partner the lookup does not return, or returns with a blank name
- **WHEN** the chat list is loaded
- **THEN** the chat is named by the name the server sent with the entry

#### Scenario: Neither source has a name
- **GIVEN** a private chat with no name in the entry and none from the lookup
- **WHEN** the chat list is loaded
- **THEN** the chat is named «Без названия»

#### Scenario: A group keeps its own name
- **GIVEN** a group chat
- **WHEN** the chat list is loaded
- **THEN** the chat is named by the group's name, whatever the lookup returns for its members

### Requirement: A chat has one name wherever the list names it

A chat SHALL carry the same name in the chat row, in the chat header and in the people the new chat dialog offers from the account's chats.

#### Scenario: The row and the dialog agree
- **GIVEN** a private chat named «Иван Петров» in the chat list
- **WHEN** the user opens the new chat dialog
- **THEN** the person is offered as «Иван Петров»

### Requirement: The sidebar menu closes without a choice
The menu of the «≡» button SHALL close on Escape, on a second press of the «≡» button and on choosing an entry, without opening anything and without sending anything.

#### Scenario: Escape closes the menu
- **GIVEN** the menu is open
- **WHEN** the user presses Escape
- **THEN** the menu closes and nothing else changes

#### Scenario: Choosing an entry closes the menu
- **WHEN** the user chooses any entry of the menu
- **THEN** the menu is closed as the entry's action starts

#### Scenario: The button closes it again
- **GIVEN** the menu is open
- **WHEN** the user presses the «≡» button
- **THEN** the menu closes

### Requirement: A chat row's text that does not fit ends with an ellipsis

A chat row's name, typing line, draft preview and last-message preview SHALL each be one line. When a text does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A text that fits SHALL be whole, and a text SHALL be cut again when its room changes. Line breaks in a message or draft SHALL read as spaces.

#### Scenario: A long name ends with an ellipsis

- **GIVEN** a chat whose name is longer than the row's name field, a field at least as wide as `…`
- **WHEN** the list is shown
- **THEN** the name ends with `…` inside the row, and the time and the mute marker stay where they are

#### Scenario: A long preview ends with an ellipsis

- **GIVEN** a row whose last-message preview, typing line or draft preview is longer than its line, a line at least as wide as `…`
- **WHEN** the list is shown
- **THEN** the text ends with `…` inside the row; the draft's label «Черновик:» stays before the text, and the pin marker and the unread badge stay where they are

#### Scenario: A change of room cuts the text again

- **GIVEN** a row whose preview does not fit its box
- **WHEN** the room for it changes (the window is resized and the sidebar's width follows it)
- **THEN** the text keeps its cut where the room does not change. While the original still does not fit and the box can hold `…`: after the box narrows the kept text is never longer, after it widens never shorter, unchanged when the box width is unchanged; for a long text the kept text changes when the box width changes by at least 100 px. If the original now fits, it is shown whole without `…`; below the width of `…`, only the room rule applies.

#### Scenario: A text that fits is whole

- **GIVEN** a name and a preview that fit their lines
- **WHEN** the list is shown
- **THEN** both are shown whole with no ellipsis

#### Scenario: A multi-line message reads on one line

- **GIVEN** a chat whose last message is `short` and `more text` on two lines
- **WHEN** the list is shown
- **THEN** the preview is one line and reads `short more text`

### Requirement: Threads entry above the filters
The sidebar SHALL show a «Треды» entry between the search row and the kind filters. The entry SHALL show the number of unread replies in threads (see `threads`) and SHALL open the thread list in place of the chat list; leaving the list SHALL show the chat list again with its filter unchanged.

#### Scenario: Entry position
- **WHEN** the sidebar is shown
- **THEN** «Треды» is above the filter row and below the search field

#### Scenario: Open and leave
- **GIVEN** the groups filter is selected
- **WHEN** the user opens «Треды» and then leaves the list
- **THEN** the chat list returns with the groups filter still selected

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the user opens «Треды»
- **THEN** the cached thread list is shown

### Requirement: Threads stay out of the chat list
A thread SHALL NOT be a row of the chat list, SHALL NOT be counted in any chat unread counter or in the application's unread badge, SHALL NOT be offered by chat search or by the new chat dialog, and a reply in a thread SHALL NOT raise a notification.

#### Scenario: Reply to a thread
- **WHEN** a reply arrives in a thread
- **THEN** no chat row appears or changes, the chat unread counters and the application badge are unchanged, and no notification is shown

#### Scenario: Thread among the chat entries
- **GIVEN** the server's chat list contains an entry whose id is a thread id
- **WHEN** the chat list is built
- **THEN** that entry is not shown as a chat
