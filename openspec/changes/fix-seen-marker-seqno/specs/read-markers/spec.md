# Spec Delta

## ADDED Requirements

### Requirement: The read report names the message by timestamp and sequence number
When the client reports a message as read, the report SHALL carry the message's own timestamp and its own sequence number as the server numbered them. The client SHALL NOT send a read report for a message whose sequence number it does not know; the report goes out once a copy of that message with its sequence number is known, and the rule "at most once per newer message" of "Mark what the user saw" is unchanged.

#### Scenario: The report carries both numbers
- **GIVEN** an unread chat whose newest message has timestamp T and sequence number S
- **WHEN** the user opens it in the focused window and that message is visible
- **THEN** the read report names T and S, and the server's read position of the chat becomes S

#### Scenario: A cached message without a sequence number
- **GIVEN** a chat cached before sequence numbers were kept, so its newest cached message has none
- **WHEN** the user opens it in the focused window
- **THEN** no read report is sent for that cached copy, and once the history refresh or a live update delivers the message with its sequence number the report goes out for it

#### Scenario: A message just sent from this client
- **WHEN** the user sends a message and it is confirmed
- **THEN** no read report is required for it (sending moves the read position), and the report for a later incoming message names that message's own numbers

### Requirement: A read chat stays read after a reload
The unread counter of a chat the user read in the client SHALL still be zero after the chat list is reloaded from the server, after a reconnect and after a restart, because the server holds the read position the client reported. The counter SHALL NOT come back to the number of messages that were unread before the user read the chat.

#### Scenario: Reload after reading
- **GIVEN** an unread chat that the user opened in the focused window and read to its newest message
- **WHEN** the chat list is reloaded from the server, or the client is restarted
- **THEN** the chat's unread counter is still zero and the chat is read in the web client too

#### Scenario: Another client's message after reading
- **GIVEN** a chat the user has read to its newest message
- **WHEN** another person sends one more message
- **THEN** the counter shows 1, and reading that message makes it zero again, also after a reload
