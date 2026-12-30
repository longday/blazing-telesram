## MODIFIED Requirements

### Requirement: Writes only from user actions
The client SHALL change server state only as a direct result of the user's actions defined by the sending, editing, read-marker, typing, message-reactions, message-selection and threads capabilities. It SHALL NOT send presence heartbeats or status changes. Selecting text, quoting a fragment and marking messages SHALL send nothing by themselves.

#### Scenario: Idle client
- **WHEN** the client runs without user input
- **THEN** no request that changes server state is sent

#### Scenario: Server rejects writes to a chat
- **WHEN** the server refuses a message because the user may not write to that chat
- **THEN** the message is shown as failed with the reason, and no further automatic retries happen

#### Scenario: Reactions come from the user only
- **WHEN** the client receives reaction updates, reloads history or reconnects
- **THEN** it sends no reaction of its own

#### Scenario: Selecting sends nothing
- **WHEN** the user selects text, quotes a fragment and cancels, or marks messages without choosing an action
- **THEN** no request that changes server state is sent

#### Scenario: Opening a thread to discuss sends nothing
- **GIVEN** a message without a thread
- **WHEN** the user chooses «Обсудить» on it and closes the view without sending a reply
- **THEN** no request that changes server state is sent
