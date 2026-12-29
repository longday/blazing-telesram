# Spec Delta

## ADDED Requirements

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
- **THEN** no further list refresh is requested for it until the connection is restored again

### Requirement: Threads recover after a reconnect
After the connection is restored the client SHALL refresh the thread list and the newest replies of the open thread, so that replies sent during the outage appear without reopening anything.

#### Scenario: Reply during an outage
- **GIVEN** a thread is open and the connection drops
- **WHEN** a reply is sent while the client is disconnected and the connection returns
- **THEN** the reply appears in the open thread and the list row shows the new count

### Requirement: Thread counts change only for a new reply
A thread's reply count and unread mark SHALL change only when a reply that is new to the client arrives live. Loading history, reopening a thread, a duplicate delivery, an edit and a late reply older than the thread's last reply SHALL NOT change them; a refreshed thread list SHALL replace them with the server's values.

#### Scenario: Duplicate delivery
- **GIVEN** a reply already shown in a thread
- **WHEN** the same reply is delivered again
- **THEN** the reply count and the unread mark are unchanged

#### Scenario: Reopening a thread
- **GIVEN** a thread with unread replies in the list
- **WHEN** the user opens it, closes it and opens it again
- **THEN** the reply count and the unread mark are the same as before opening

#### Scenario: Edit of a reply
- **WHEN** a reply of a thread is edited
- **THEN** the reply count and the unread mark are unchanged
