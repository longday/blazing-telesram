# Spec Delta

## ADDED Requirements

### Requirement: Search in a chat
The chat info panel SHALL offer a row «Поиск в чате» («Поиск в канале» in a channel) that opens a search view for the open chat: a field and the list of that chat's messages that match the typed text. Only that chat SHALL be searched. A field that is blank, or whose trimmed text is shorter than 2 characters, SHALL send no request and show no results. A result row SHALL show the sender, the time and the text of the message, and SHALL open nothing.

#### Scenario: Matching messages
- **WHEN** the user types text of at least 2 characters in the field of the search view
- **THEN** the view lists messages of this chat only, each with its sender, time and text

#### Scenario: Blank or one-character field
- **WHEN** the field is empty, only blanks, or its trimmed text is a single character
- **THEN** no request is sent and no results or "nothing found" text is shown

#### Scenario: Channel
- **WHEN** the user opens the panel of a channel
- **THEN** the row «Поиск в канале» is offered and opens the same search view

#### Scenario: Nothing found
- **WHEN** the search answers with no message
- **THEN** the view says that nothing was found for the text

#### Scenario: Another chat
- **GIVEN** the search view of one chat is open with results
- **WHEN** the user opens another chat
- **THEN** the panel shows its first view, and no query or result of the previous chat is shown anywhere

### Requirement: Search states and bounds
The search view SHALL show a loading state while a request is in flight, an error state with a retry when it failed and a notice when the client is offline, and SHALL send nothing while offline. It SHALL show only the first page of results and, when the page is full, SHALL say that the first results are shown and not that nothing more exists. A reply to a query that is no longer the typed one SHALL be discarded.

#### Scenario: Full page
- **GIVEN** the search returned as many messages as one page holds
- **WHEN** the results are shown
- **THEN** the view says that only the first results are shown, and states no total

#### Scenario: Stale reply
- **GIVEN** the user typed a second query while the first was in flight
- **WHEN** the reply to the first arrives after the second was sent
- **THEN** it is discarded and never shown

#### Scenario: Failure
- **WHEN** the request fails
- **THEN** the view shows an error with a retry and the typed text is kept

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the user opens the search view
- **THEN** the view says the connection is missing and sends nothing

#### Scenario: The connection returns
- **GIVEN** the view showed the missing connection
- **WHEN** the connection returns
- **THEN** the request is sent once and its answer is shown

### Requirement: Important messages of a chat
For a group or a private chat the panel SHALL offer a row «Важные сообщения» that lists the messages of the chat marked important, newest first, with no field, in the states and with the first-page bound of the requirement "Search states and bounds". The list SHALL have no action that changes importance. The row SHALL NOT be drawn for a channel.

#### Scenario: Important messages exist
- **GIVEN** a chat whose marked messages fit in one page
- **WHEN** the user chooses «Важные сообщения»
- **THEN** the view lists exactly those messages, newest first, with sender, time and text

#### Scenario: None marked
- **WHEN** the chat has no message marked important
- **THEN** the view says that the chat has no important messages

#### Scenario: More than one page
- **GIVEN** the chat has more important messages than one page holds
- **WHEN** the user chooses «Важные сообщения»
- **THEN** the view lists the newest ones and says that only the first are shown

#### Scenario: Channel
- **WHEN** the user opens the panel of a channel
- **THEN** no row «Важные сообщения» is drawn

#### Scenario: Read-only
- **WHEN** the important list is shown
- **THEN** no control in it marks, unmarks or otherwise changes a message

### Requirement: Files and links of a chat
The panel SHALL offer a row «Медиа, файлы и ссылки» that opens a view with the tabs «Файлы» and «Ссылки». A file row SHALL show the file name, size, sender and date and SHALL offer the same explicit download action as the timeline (`attachment-download`). A link row SHALL show the address and its title as text. A tab SHALL load newest first and SHALL load the next page when the user reaches its end, one page at a time.

#### Scenario: Files
- **WHEN** the user opens the tab «Файлы» of a chat that has files
- **THEN** the files are listed newest first, each with name, size, sender and date

#### Scenario: Download from the list
- **WHEN** the user uses the download action of a file row
- **THEN** the file is downloaded under the rules of `attachment-download`, and nothing downloads without that action

#### Scenario: Links
- **WHEN** the user opens the tab «Ссылки»
- **THEN** each link is shown as text with its title, and nothing opens when it is clicked

#### Scenario: Next page
- **GIVEN** a tab loaded a full page
- **WHEN** the user reaches the end of the list
- **THEN** exactly one further page is requested, and a second one is not requested while it is in flight

#### Scenario: A page fails
- **WHEN** a further page fails to load
- **THEN** the loaded items stay and a retry is shown at the end

#### Scenario: Empty tab
- **WHEN** the chat has no file (or no link)
- **THEN** the tab says so

### Requirement: Media of a chat
The «Медиа, файлы и ссылки» view SHALL also have a tab «Медиа» with the chat's pictures and videos as a grid of thumbnails, newest first, paged like the other tabs. Choosing a picture SHALL open it in the viewer; the tab SHALL NOT start any download or playback by itself.

#### Scenario: Pictures
- **WHEN** the user opens the tab «Медиа» of a chat that has pictures
- **THEN** their thumbnails are shown newest first

#### Scenario: Open a picture
- **WHEN** the user chooses a thumbnail
- **THEN** that picture opens in the viewer

### Requirement: Content lists are read-only and per chat
Opening, searching or paging any of these lists SHALL send only read requests, SHALL NOT mark anything as read and SHALL NOT write to the offline cache. Closing the panel or opening another chat SHALL drop the lists' queries and loaded items.

#### Scenario: Nothing is reported as read
- **WHEN** the user opens, searches and pages the lists
- **THEN** no read marker is sent and no request that changes server state is sent

#### Scenario: Nothing is kept
- **GIVEN** the user closed the panel after using a list
- **WHEN** the panel is opened again
- **THEN** it shows its first view with no query and no loaded items
