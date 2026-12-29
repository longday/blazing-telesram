# Spec Delta

## ADDED Requirements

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
