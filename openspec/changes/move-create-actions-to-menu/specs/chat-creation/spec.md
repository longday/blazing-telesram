# Spec Delta

## MODIFIED Requirements

### Requirement: Explicit confirmation before creating
The client SHALL create a chat only after the user confirms a dialog that lists the chat title (groups and channels) and every participant and has an explicit "Создать" button. Pressing Enter in a search or title field SHALL NOT create a chat.

#### Scenario: Confirm creation
- **WHEN** the user reviews the dialog and presses "Создать"
- **THEN** exactly one create request is sent

#### Scenario: Cancel
- **WHEN** the user presses "Отмена" or Escape in the dialog before pressing "Создать"
- **THEN** nothing is sent and no chat is created

#### Scenario: Cancel after confirming
- **GIVEN** the user pressed "Создать" and the create request is in flight
- **WHEN** the user presses "Отмена" or Escape
- **THEN** nothing changes: a request that already left cannot be recalled, so the dialog stays open until the outcome (created, rejected, unknown or unverified) is shown to the user and is never hidden by a cancel

#### Scenario: Enter in a field
- **WHEN** the user presses Enter in the search or title field of the dialog
- **THEN** no create request is sent

## ADDED Requirements

### Requirement: The dialog opens in the variant of its entry
The dialog SHALL open in the variant the user chose: a private chat from «Новый чат» (or from «Написать»), a group from «Новая группа», a channel from «Новый канал». The variant SHALL stay the same for the whole life of the dialog, with no control that switches it, and the heading SHALL name it. The first field of the variant SHALL have the focus when the dialog opens.

#### Scenario: Each entry opens its variant
- **WHEN** the user chooses «Новый чат», «Новая группа» or «Новый канал» in the sidebar menu
- **THEN** the dialog opens in the private chat, group or channel variant, with that heading and the focus in the variant's first field

#### Scenario: The variant cannot be switched
- **WHEN** the dialog is open in any variant
- **THEN** it offers no control that changes the variant; to create another kind the user closes it and chooses another entry

#### Scenario: Write to a person
- **WHEN** the user chooses «Написать» on a member row or on a user card
- **THEN** the dialog opens in the private chat variant with that person chosen

#### Scenario: Nothing is carried over
- **GIVEN** the user chose people or typed a title in a dialog and cancelled it
- **WHEN** the user opens any entry again
- **THEN** the new dialog is empty

### Requirement: Channel
The user SHALL be able to create a channel with a non-blank title of at most 250 characters. The channel dialog SHALL ask for the title only: it SHALL offer no participants and no description. "Создать" SHALL stay disabled until the title is usable. A created channel SHALL be opened once it appears in the chat list, like any created chat.

#### Scenario: Valid channel
- **WHEN** the user enters a title in the channel dialog and confirms
- **THEN** exactly one create request for a channel with that title is sent, and the channel is opened once it appears in the chat list

#### Scenario: Missing or too long title
- **WHEN** the title is blank or longer than 250 characters
- **THEN** "Создать" is disabled and nothing can be sent

#### Scenario: No participants
- **WHEN** the channel dialog is open
- **THEN** it shows no list of people, no search field and no participants

#### Scenario: The reply names no channel
- **WHEN** the create reply does not name the channel
- **THEN** the dialog closes and says the channel will appear in the list, and nothing is opened by guess

#### Scenario: Developer guard
- **GIVEN** the developer limited writes to one chat with `BT_WRITE_ONLY_CHAT`
- **WHEN** the user confirms a channel
- **THEN** the client refuses it without a request and says why, as for any creation

### Requirement: The channel's access is stated
Before "Создать" the channel dialog SHALL state whether the channel it will create is public, and the request SHALL carry exactly the access it states. The client SHALL NOT choose the access for the user in any way the dialog does not show.

#### Scenario: Access shown
- **WHEN** the channel dialog is open
- **THEN** it states the access of the channel to be created, next to the title field

#### Scenario: The request matches the statement
- **WHEN** the user confirms a channel
- **THEN** the create request carries the access the dialog stated

### Requirement: Channel results follow the group rules
An unknown, unverified, rejected or offline result of creating a channel SHALL be handled as for a group: the reason or the honest "unknown" text is shown, the entered title is kept, nothing is retried by itself, and a second request is not sent while one is in flight. A channel has nothing to be found by in the chat list, so after an unknown result the next attempt sends its request once the list has been read.

#### Scenario: Server refuses a channel
- **WHEN** the server refuses to create the channel
- **THEN** the dialog shows the reason and stays open with its title

#### Scenario: Connection lost after sending
- **WHEN** the create request was sent and no reply arrived
- **THEN** the dialog says the result is unknown, the chat list is refreshed and no second request is sent

#### Scenario: Double click
- **WHEN** the user presses "Создать" twice quickly
- **THEN** only one create request is sent

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the user confirms a channel
- **THEN** nothing is sent, the dialog says the connection is missing and keeps the title
