# call-events Specification

## Purpose

Shows the calls and meetings that happened in a chat as what they are, in the timeline and wherever a message is previewed, the way the official client's history does, without starting, answering or carrying any call.

## Requirements

### Requirement: A call entry is one line in the timeline
A chat entry that records a personal call or a group meeting (the bodies `PersonalMeetingEndedMessage`, `MeetingStartedMessage` and `MeetingEndedMessage`) SHALL be shown as one muted, centred line with its send time, not as a message bubble and not as an unsupported-type placeholder. The line SHALL name the call's outcome when the entry states it. It SHALL have no author line, no avatar, no reactions and no read marker.

#### Scenario: A completed call
- **GIVEN** a chat entry of a personal call that ended after talking, lasting 5 minutes 12 seconds
- **WHEN** the chat is shown
- **THEN** a muted line reads «Звонок завершён · 5 мин 12 с» with the send time

#### Scenario: A call with no duration
- **GIVEN** a personal call that ended after talking and the entry states no duration or a zero duration
- **WHEN** the chat is shown
- **THEN** the line reads «Звонок завершён» with no duration

#### Scenario: Missed, declined, cancelled
- **WHEN** the chat holds a personal call that was missed, declined or cancelled
- **THEN** the lines read «Пропущенный звонок», «Звонок отклонён» and «Звонок отменён» respectively

#### Scenario: A missed video call
- **GIVEN** a missed personal call whose type is video, or states no type
- **WHEN** the chat is shown
- **THEN** the line reads «Пропущенный видеозвонок»

#### Scenario: A call entry with an extra field beside its body
- **GIVEN** a personal call entry whose system message also carries a flag beside the call body, such as one that says the unread counter is incremented
- **WHEN** the chat is shown
- **THEN** a call line is shown, not the unsupported-type placeholder

#### Scenario: No bubble
- **WHEN** a call line is shown between two messages
- **THEN** it has no author name, no avatar and no reactions, and the messages around it keep their positions

### Requirement: Group call entries
A group-call entry SHALL be shown as one line: when it records the start of a call, «{author} начал(а) групповой звонок» when the author's name is known and «Групповой звонок начался» otherwise; when it records the end, «Групповой звонок завершился».

#### Scenario: A group call started by a named person
- **GIVEN** a chat entry that records the start of a group call by a person whose name is known
- **WHEN** the chat is shown
- **THEN** the line reads «{author} начал(а) групповой звонок» with that name

#### Scenario: A group call started, author unknown
- **GIVEN** a start entry whose author's name is not known
- **WHEN** the chat is shown
- **THEN** the line reads «Групповой звонок начался»

#### Scenario: A group call ended
- **WHEN** the chat holds the end entry of a group call
- **THEN** the line reads «Групповой звонок завершился»

#### Scenario: Start and end are two lines
- **GIVEN** a chat that holds the start entry and the end entry of one group call
- **WHEN** the chat is shown
- **THEN** each entry is its own line, in the order of their send times, and neither is merged into the other

### Requirement: Entries of the older call engine stay unsupported
An entry of the older call engine (the system body `CallInfo`) SHALL keep showing the unsupported-type placeholder, as every other type the client does not decode; only the three bodies of the first requirement are call lines.

#### Scenario: An entry of the older call engine
- **GIVEN** a chat entry whose system body is `CallInfo`, the older call engine's
- **WHEN** the chat is shown
- **THEN** the unsupported-type placeholder is shown for it, as before this change

### Requirement: An unknown call detail reads as a neutral line
When a personal call entry's end reason is missing or is a value the client does not know, the line SHALL NOT state an outcome it cannot know: it SHALL read «Звонок» (or «Видеозвонок» when the entry is a video call) and SHALL NOT be replaced by the unsupported-type placeholder. A personal call entry whose type is missing SHALL be a video call; one whose type is a value the client does not know SHALL NOT.

#### Scenario: Unknown reason
- **GIVEN** a personal call entry whose end reason is a value the client does not know
- **WHEN** the chat is shown
- **THEN** the line reads «Звонок» and does not say missed, declined or completed

#### Scenario: No reason
- **GIVEN** a personal audio call entry that states no end reason
- **WHEN** the chat is shown
- **THEN** the line reads «Звонок» and does not say missed, declined or completed

#### Scenario: No reason on a video call
- **GIVEN** a personal call entry that states no end reason and no type
- **WHEN** the chat is shown
- **THEN** the line reads «Видеозвонок»

#### Scenario: Nothing readable
- **GIVEN** an entry that has a call key but no readable field
- **WHEN** the chat is shown
- **THEN** a call line is shown, not the placeholder «пока не поддерживается»

### Requirement: A call line offers no message actions
A call line SHALL NOT be quotable, editable, copyable, forwardable, reactable, pinnable or markable as important, and choosing it SHALL open no message menu.

#### Scenario: Context menu
- **WHEN** the user opens the context menu on a call line
- **THEN** no menu appears

#### Scenario: Reply
- **GIVEN** a call line is shown
- **WHEN** the user tries to reply to it
- **THEN** no reply is started

#### Scenario: Selection
- **WHEN** the user selects a range of messages that includes a call line and copies it
- **THEN** the copied text contains nothing for the call line

### Requirement: Call entries in previews and notifications
Wherever the client shows a one-line preview of a message (the chat list, search results, a reply quote, a notification), a call entry SHALL show the same text as its timeline line without the duration and without the author's name.

#### Scenario: Chat list
- **GIVEN** the last entry of a chat is a missed personal call
- **WHEN** the chat list is shown
- **THEN** the chat's last-message line reads «Пропущенный звонок»

#### Scenario: Not the unsupported form
- **GIVEN** the last entry of a chat is a personal call or group-meeting entry
- **WHEN** the chat list is shown
- **THEN** the line does not read `[PersonalMeetingEndedMessage]`, `[MeetingStartedMessage]` or `[MeetingEndedMessage]`

#### Scenario: Notification
- **GIVEN** a call entry arrives as a new message while the notification rules allow a notification
- **WHEN** the notification is built
- **THEN** its text is the same one line

### Requirement: Call entries cached by an earlier version
A call entry that the cache holds as an unsupported type SHALL show the unsupported placeholder without an error until the server's copy of that part of the history replaces it.

#### Scenario: Old cache
- **GIVEN** the cache holds a call entry stored as an unsupported type
- **WHEN** the chat is opened
- **THEN** the placeholder is shown without an error until the history is loaded again, and then the call line replaces it

### Requirement: Reading calls sends nothing
Showing call entries SHALL NOT send any request that the client did not already send to load the history, SHALL NOT answer, decline, start or end any call, and SHALL NOT use the microphone or camera.

#### Scenario: Opening a chat with calls
- **WHEN** the user opens a chat whose history holds call entries
- **THEN** only the usual history requests are sent and nothing that rings, answers or ends a call

#### Scenario: A ringing arrives
- **GIVEN** another person starts a call to the account while the client is running
- **WHEN** the call is ringing
- **THEN** the client shows nothing and sends no reply to the ringing

### Requirement: Call entries are not logged
At `debug` and above the diagnostic log SHALL NOT contain the people, durations or identifiers of a call entry. The decoding of a call entry SHALL log nothing about the entry.

#### Scenario: Debug log
- **GIVEN** `BT_LOG=debug`
- **WHEN** a chat with call entries is opened
- **THEN** the log holds no identifier, name or duration taken from a call entry
