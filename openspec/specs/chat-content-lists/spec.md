# chat-content-lists Specification

## Purpose

Lets the user find what a chat holds from its info panel: search its messages, list the important ones, and browse its media, files and links. Reading these lists changes nothing on the server.

## Requirements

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
For every kind of chat the panel SHALL offer a row «Медиа, файлы и ссылки» that opens a view with the tabs «Файлы» and «Ссылки». A file row SHALL show name, size, sender and date and the timeline's explicit download action (`attachment-download`); a video is a file. A link row SHALL show the address and, when the server gave one for that address, its title.

#### Scenario: Every chat kind
- **WHEN** the user opens the panel of a group, a private chat, a channel or the chat with oneself
- **THEN** the row «Медиа, файлы и ссылки» is offered and opens the view on the tab «Файлы»

#### Scenario: Files
- **WHEN** the user opens the tab «Файлы» of a chat that has files
- **THEN** the files are listed newest first, each with name, size, sender and date

#### Scenario: A forwarded file
- **GIVEN** a message that has no file of its own but forwards one
- **WHEN** the tab «Файлы» lists it
- **THEN** the file is shown under the time and the sender of the forwarding message

#### Scenario: A video
- **WHEN** the chat has a video file
- **THEN** it is listed in the tab «Файлы» as a file with a download action, and nothing plays by itself

#### Scenario: Download from the list
- **WHEN** the user uses the download action of a file row
- **THEN** the file is downloaded under the rules of `attachment-download`, and nothing downloads without that action

#### Scenario: Links
- **WHEN** the user opens the tab «Ссылки»
- **THEN** each link is shown as text, with its title when it has one, and nothing opens when it is clicked

#### Scenario: Titles belong to their addresses
- **GIVEN** a message with several links of which the server gave a title for only some, in any order
- **WHEN** the tab «Ссылки» lists them
- **THEN** each address shows its own title or none, never the title of another address

### Requirement: Paging and states of the media lists
Each tab of the «Медиа, файлы и ссылки» view SHALL load newest first and SHALL load the next page when the user reaches its end and the server says that older items exist, one page at a time, and SHALL NOT offer a page after the last one. A tab SHALL show a loading state, an error with a retry when a page failed, and a notice when the client is offline, and SHALL send nothing while offline. A failed page SHALL be retried only by the user.

#### Scenario: Next page
- **GIVEN** the server says that older items exist than the tab holds
- **WHEN** the user reaches the end of the list
- **THEN** exactly one further page is requested, and a second one is not requested while it is in flight

#### Scenario: The last page
- **GIVEN** the last page came back full and the server says no older item exists
- **WHEN** the user reaches the end of the list
- **THEN** no further page is requested

#### Scenario: A page fails
- **WHEN** a further page fails to load
- **THEN** the loaded items stay, a retry is shown at the end, and nothing is requested again until the user chooses it

#### Scenario: The first page fails
- **WHEN** the first page of a tab fails, as the list of links sometimes does for a moment
- **THEN** the tab shows an error with a retry, not an empty list and not a loading state that never ends, and nothing is requested again until the user chooses the retry

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the user opens a tab
- **THEN** the tab says the connection is missing and sends nothing, and when the connection returns the request is sent once

#### Scenario: Empty tab
- **WHEN** the chat has no file (or no link) and the server says no more exist
- **THEN** the tab says so

### Requirement: Media of a chat
The view SHALL also have a tab «Медиа»: the chat's pictures as thumbnails, newest first, one for each message (with a count when it holds several). A forwarded picture SHALL be listed under the forwarding message's time and sender; videos SHALL NOT be listed. Choosing a thumbnail SHALL open the viewer on that message's pictures, loaded in the chat or not. The tab SHALL NOT start any download or playback by itself.

#### Scenario: Pictures
- **WHEN** the user opens the tab «Медиа» of a chat that has pictures
- **THEN** their thumbnails are shown newest first

#### Scenario: Several pictures in one message
- **GIVEN** a message that holds three pictures
- **WHEN** the tab lists it
- **THEN** it is one thumbnail that shows the number 3

#### Scenario: A forwarded picture
- **GIVEN** a message that has no picture of its own but forwards one
- **WHEN** the tab lists it
- **THEN** the forwarded picture is shown under the time and the sender of the forwarding message

#### Scenario: A video
- **WHEN** the chat has a video
- **THEN** it is not in the tab «Медиа» and is in the tab «Файлы»

#### Scenario: Open a picture
- **WHEN** the user chooses a thumbnail
- **THEN** the viewer opens on that message's pictures, and the arrows of the viewer move through the others

#### Scenario: Closing the list
- **GIVEN** the viewer was opened from the tab
- **WHEN** the user leaves the view or opens another chat
- **THEN** the viewer closes

### Requirement: Content lists are read-only and per chat
Opening, searching or paging any of these lists SHALL send only read requests, SHALL NOT mark anything as read and SHALL NOT write to the offline cache. Closing the panel or opening another chat SHALL drop the lists' queries and loaded items.

#### Scenario: Nothing is reported as read
- **WHEN** the user opens, searches and pages the lists
- **THEN** no read marker is sent and no request that changes server state is sent

#### Scenario: Nothing is kept
- **GIVEN** the user closed the panel after using a list
- **WHEN** the panel is opened again
- **THEN** it shows its first view with no query and no loaded items
