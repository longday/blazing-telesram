## MODIFIED Requirements

### Requirement: Thread counts change only for a new reply
A thread's reply count SHALL change only when a reply that is new to the client arrives live or the user's own reply is confirmed. Its unread mark SHALL change only for such a live reply or for a read report. Loading history, reopening a thread, a duplicate delivery, an edit and a late reply older than the thread's last reply SHALL NOT change them; a refreshed thread list SHALL replace them with the server's values, except that it SHALL NOT undo a read report.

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
