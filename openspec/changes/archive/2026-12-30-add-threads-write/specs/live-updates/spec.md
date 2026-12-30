## MODIFIED Requirements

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
