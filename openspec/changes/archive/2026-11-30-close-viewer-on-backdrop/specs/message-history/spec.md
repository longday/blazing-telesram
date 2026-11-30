# Spec Delta

## MODIFIED Requirements

### Requirement: Image viewer
Choosing an image or a grid cell SHALL open a viewer over the chat that shows that image large, with the position among the message's images, previous and next controls when the message has more than one, and a Download action. Left and Right arrow keys SHALL move between the message's images and Escape, the close control or a click on the viewer's free space (requirements "Viewer closes on a click on its free space", "Viewer closes only on a whole click" and "A click series does not close the viewer") SHALL close the viewer. The viewer SHALL cover the chat while open, so no message is marked as read and the composer ignores input until it closes.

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

## ADDED Requirements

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
