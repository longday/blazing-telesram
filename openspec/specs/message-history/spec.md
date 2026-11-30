# message-history Specification

## Purpose
Lets the user read a chat's real messages in a Telegram Desktop style timeline, scrolling back through older history, without changing anything on the server.

## Requirements

### Requirement: Open a chat
Selecting a chat SHALL show its newest messages, scrolled to the bottom, in the web client's history chunk size.

#### Scenario: Open chat
- **WHEN** the user selects a chat
- **THEN** the timeline shows its latest messages with the newest at the bottom

### Requirement: Load older history
Scrolling to the top of the loaded messages SHALL load the previous chunk and keep the message the user was looking at in place.

#### Scenario: Scroll to the top
- **WHEN** the user reaches the oldest loaded message and older messages exist
- **THEN** the previous chunk appears above it without moving the visible message

#### Scenario: Start of history
- **WHEN** the user reaches the first message of the chat
- **THEN** no further loading happens and no loading indicator remains

### Requirement: Message content
Each message SHALL show its author (in groups), text as received with line breaks kept and selectable with the mouse (text-selection), send time, edited marker, reply quote and forwarded-from line; a reply quote of a fragment SHALL show up to three lines (message-quotes), any other reply quote one line; deleted messages SHALL show a deleted placeholder.

#### Scenario: Group message
- **WHEN** a group message from another user is shown
- **THEN** it shows the author's name and avatar

#### Scenario: Own message
- **WHEN** a message was sent by the signed-in account
- **THEN** it is shown on the right in the outgoing bubble style

#### Scenario: Unsupported message type
- **WHEN** a message has a type the client does not render
- **THEN** it shows a placeholder naming the type instead of being hidden

#### Scenario: Selectable text
- **WHEN** the user drags over the text of a message
- **THEN** the dragged text is highlighted, with the layout and the row height unchanged

#### Scenario: Fragment quote
- **WHEN** a reply quotes a fragment of its original
- **THEN** its quote block shows up to three lines of the fragment

### Requirement: Attachments preview
Image attachments SHALL show a thumbnail; a message with several images (a gallery) SHALL show all of them as a grid of thumbnails; a voice message SHALL show a player and a video a video card (see `media-playback`); other files SHALL show a card with name and size and a Download action (see `attachment-download`). Previews SHALL load without a click; originals and playback audio or video SHALL NOT.

#### Scenario: Image message
- **WHEN** a message contains an image
- **THEN** a thumbnail is shown at the image's aspect ratio

#### Scenario: File message
- **WHEN** a message contains a non-image file
- **THEN** a card with the file name, size and a Download action is shown

#### Scenario: Gallery message
- **WHEN** a message contains several images
- **THEN** every image is shown as a cell of a grid inside the bubble, in message order, and the caption, if any, is shown below the grid

#### Scenario: Preview not loaded yet
- **WHEN** the preview of an image or grid cell has not arrived
- **THEN** a placeholder of the same size is shown, so the row height does not change when the preview arrives

#### Scenario: Voice message
- **WHEN** a message contains a voice message
- **THEN** a player with a play control, a track and the duration is shown instead of an unsupported-type placeholder, and nothing is fetched for it

#### Scenario: Video message
- **WHEN** a message contains a video attachment
- **THEN** a video card with a play control, the name, the size and a Download action is shown, with the duration when the server states it, and nothing is fetched for it

#### Scenario: Voice message cached by an earlier version
- **GIVEN** the cache holds a voice message stored as an unsupported type
- **WHEN** the chat is opened
- **THEN** the message shows the placeholder without an error until the server's copy of that part of the history replaces it

### Requirement: Image viewer
Choosing an image or a grid cell SHALL open a viewer over the chat that shows that image large, with the position among the message's images, previous and next controls when the message has more than one, and a Download action. Left and Right arrow keys SHALL move between the message's images; Escape, the close control or a click on the viewer's free space SHALL close it. The viewer SHALL cover the chat while open, so no message is marked as read and the composer ignores input until it closes.

#### Scenario: Open from a gallery
- **WHEN** the user chooses the third cell of a four-image gallery
- **THEN** the viewer shows the third image with the position "3 / 4"

#### Scenario: Navigate
- **GIVEN** the viewer shows the third of four images
- **WHEN** the user presses Right
- **THEN** the fourth image is shown, and pressing Right again changes nothing

#### Scenario: Single image
- **WHEN** the user chooses the image of a message that holds one image
- **THEN** the viewer shows it without previous or next controls

#### Scenario: Close
- **WHEN** the user presses Escape in the viewer
- **THEN** the viewer closes and the chat is shown as before

#### Scenario: Message removed while open
- **GIVEN** the viewer shows an image of a message
- **WHEN** that message is deleted
- **THEN** the viewer closes

### Requirement: Viewer closes on a click on its free space

A click on the free space of the image viewer SHALL close it, the same as Escape. The free space is everything the viewer covers except the picture and the controls: the dim space, the empty parts of the bars, the position label and the status text are free; the picture, the close, previous and next controls and the download and reveal actions are not, even when they cannot act.

#### Scenario: A click on the dim space closes the viewer
- **GIVEN** the viewer shows an image
- **WHEN** the user clicks on the dim space beside the picture
- **THEN** the viewer closes, the chat is shown as before and the composer takes the focus again

#### Scenario: A click on the position label or an empty part of a bar closes the viewer
- **GIVEN** the viewer shows the third of four images
- **WHEN** the user clicks on the position "3 / 4", or on an empty part of the top bar or the bottom bar
- **THEN** the viewer closes

#### Scenario: A click on the picture does not close it
- **GIVEN** the viewer shows an image
- **WHEN** the user clicks on the picture
- **THEN** the viewer stays open on the same image

#### Scenario: A click on a control does what the control does
- **GIVEN** the viewer shows the first of four images with the connection offline
- **WHEN** the user clicks the previous control, which is dimmed because it is the first image, or the Download action, which is inert offline
- **THEN** nothing happens and the viewer stays open on the first image

#### Scenario: Voice messages and videos
- **GIVEN** a chat with a voice message and a video
- **WHEN** the user chooses either
- **THEN** no viewer opens, so there is nothing to close by a click

### Requirement: Viewer closes only on a whole click

The viewer SHALL close only for a left-button press and release that both lie on the free space. A gesture that starts or ends on the picture or on a control SHALL NOT close it and SHALL leave the control's own behaviour as it is; the right and middle buttons SHALL NOT close it.

#### Scenario: A press and a release that are not both on the free space
- **GIVEN** the viewer shows an image
- **WHEN** the user presses on the picture or on a control and releases on the free space, or presses on the free space and releases on the picture or on a control
- **THEN** the viewer stays open and no download starts

#### Scenario: Another button
- **GIVEN** the viewer shows an image
- **WHEN** the user presses and releases the right button on the free space
- **THEN** the viewer stays open

### Requirement: A click series does not close the viewer

The second or a later click of a quick series SHALL NOT close the viewer, so a double-click on an image that opens it does not close it again. The click that closes the viewer SHALL NOT reach the chat under it.

#### Scenario: The click that opened the viewer does not close it
- **GIVEN** the chat shows a gallery
- **WHEN** the user clicks a cell, or double-clicks it
- **THEN** the viewer opens on that image and stays open

#### Scenario: The chat under the viewer is not touched
- **GIVEN** the viewer is open over a chat with a message under the pointer
- **WHEN** the user clicks on the free space and the viewer closes
- **THEN** the message under the pointer was not chosen, selected or opened and nothing was sent
