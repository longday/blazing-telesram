# Spec Delta

## Purpose

Lets the user see that a chat has a meeting running and join it in the system browser with one choice, without the client starting, ringing, answering or carrying any call.

## ADDED Requirements

### Requirement: A running meeting shows a bar
While the client is online and the latest chat entry it holds states that the open chat has a meeting running, the chat SHALL show a bar under its header that names «Активный звонок», says «Откроется в браузере» and offers the button «Присоединиться». No bar SHALL be shown when the entry states no meeting, a meeting that is not running, or a meeting whose identifier is not usable; nor while the client is offline or connecting.

#### Scenario: A meeting is running
- **GIVEN** the chat entry states a running meeting with a usable identifier and the client is online
- **WHEN** the chat is open
- **THEN** the bar with «Активный звонок», «Откроется в браузере» and «Присоединиться» is shown under the header

#### Scenario: No meeting
- **GIVEN** the chat entry states no meeting
- **WHEN** the chat is open
- **THEN** no bar is shown

#### Scenario: A meeting that is not running
- **GIVEN** the chat entry states a meeting whose status is not running, or a status the client does not know
- **WHEN** the chat is open
- **THEN** no bar is shown

#### Scenario: Offline
- **GIVEN** the chat entry stated a running meeting and the client went offline
- **WHEN** the chat is open
- **THEN** no bar is shown

#### Scenario: The meeting ends
- **GIVEN** the bar is shown
- **WHEN** the chat entry is updated to state no running meeting
- **THEN** the bar disappears

### Requirement: Join opens the meeting in the system browser
Choosing «Присоединиться» SHALL open one link in the system's default browser and do nothing else: the client SHALL NOT send any request, SHALL NOT change the chat or the bar, and SHALL NOT use the microphone or camera. The link SHALL be `https://` followed by the application's fixed meeting host, `/j/` and the meeting's identifier.

#### Scenario: Join
- **GIVEN** the bar is shown for a meeting
- **WHEN** the user chooses «Присоединиться»
- **THEN** exactly one link of the form above is handed to the system browser and no request is sent to the server

#### Scenario: Keyboard
- **GIVEN** the button has the focus
- **WHEN** the user presses Enter or Space
- **THEN** the same one link is opened

#### Scenario: The bar stays
- **WHEN** the user has chosen «Присоединиться»
- **THEN** the bar is unchanged and no state of the chat changed

### Requirement: The link comes only from a validated identifier and a fixed host
The client SHALL build the link only from the meeting identifier taken from the chat entry and the application's own host, and SHALL use an identifier only if it consists solely of the characters and the length the client accepts. No message text, chat or person name, or other server string SHALL become part of a link. An entry whose identifier is not accepted SHALL be treated as having no meeting.

#### Scenario: A usable identifier
- **GIVEN** the chat entry's meeting identifier is of the accepted form
- **WHEN** the link is built
- **THEN** it is the fixed host with `/j/` and that identifier, and nothing else

#### Scenario: A hostile identifier
- **GIVEN** the identifier contains a slash, a question mark, a hash, an at sign, a colon, a percent sign, a dot, whitespace or a non-ASCII character, is empty or is longer than accepted
- **WHEN** the chat entry is read
- **THEN** the chat has no meeting, no bar is shown and no link is built

### Requirement: The client never starts or answers a call
The client SHALL NOT create a meeting, ring a person, answer, decline or end a ringing, or invite anyone, and the bar SHALL NOT offer any of it.

#### Scenario: A meeting is running
- **WHEN** the bar is shown and the user does nothing
- **THEN** the client sends nothing about the meeting

#### Scenario: Another person calls the account
- **GIVEN** another person starts a call to the account
- **WHEN** the call is ringing
- **THEN** the client sends no reply and shows no incoming-call control

### Requirement: The meeting is not stored or logged
The running meeting and its link SHALL live in memory only: not in the offline cache, not after sign-out or a restart. At `debug` and above the diagnostic log SHALL NOT contain the identifier or the link.

#### Scenario: Restart
- **GIVEN** a chat entry stated a running meeting
- **WHEN** the client is restarted and the chat is opened before the chat list has loaded
- **THEN** no bar is shown

#### Scenario: Debug log
- **GIVEN** `BT_LOG=debug`
- **WHEN** the bar is shown and the user chooses «Присоединиться»
- **THEN** the log holds neither the identifier nor the link
