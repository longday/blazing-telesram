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
