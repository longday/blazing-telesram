# Spec Delta

## ADDED Requirements

### Requirement: Threads are cached
The cache SHALL keep the thread list (with the parent message and parent chat name of every row) and the replies of every thread the user opened, each thread's replies under that thread alone, so that the list and those threads can be read offline. Nothing of a thread SHALL be stored in a chat's own rows, and the parent message SHALL NOT be added to the chat's history.

#### Scenario: Offline list
- **GIVEN** the thread list was loaded earlier
- **WHEN** the client starts offline and the user opens «Треды»
- **THEN** the rows are shown from the cache

#### Scenario: Offline thread
- **GIVEN** a thread was opened earlier
- **WHEN** the user opens it offline
- **THEN** the cached parent message and replies are shown

#### Scenario: Offline thread never loaded
- **GIVEN** a thread of the cached list that was never opened online
- **WHEN** the user opens it offline
- **THEN** the view says its replies are unavailable without a connection and does not say that the thread has no replies; once the connection returns the replies are loaded and shown

#### Scenario: Chat history is not touched
- **GIVEN** a chat whose history is cached up to a point
- **WHEN** a thread of one of its messages is loaded
- **THEN** the chat's cached messages and its loaded range are unchanged

#### Scenario: Chat list refresh keeps thread history
- **GIVEN** a thread's replies are cached
- **WHEN** the client starts online and refreshes the chat list
- **THEN** the thread's cached replies are still there when the thread is opened offline

### Requirement: A thread's cache is separate from its chat's
The cached replies of a thread SHALL be identified by the thread's own id, so that two threads, and a thread and its parent chat, never share or overwrite messages.

#### Scenario: Two threads of one chat
- **GIVEN** two threads of the same parent chat, each with a reply of the same timestamp
- **WHEN** both are cached
- **THEN** each thread shows only its own reply

### Requirement: Old caches stay valid
A cache written before threads existed SHALL open without loss and without a manual step, with an empty thread list.

#### Scenario: Upgrade
- **GIVEN** a cache file from the previous version
- **WHEN** the new version opens it
- **THEN** all chats and messages are still shown and the thread list is empty until it is loaded
