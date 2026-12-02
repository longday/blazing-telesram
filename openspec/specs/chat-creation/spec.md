# chat-creation Specification

## Purpose
Lets the user start a private chat, a group chat or a channel from an explicit action, showing exactly who will be in it first, and handles failures without creating duplicate chats.

## Requirements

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

### Requirement: Private chat
The user SHALL be able to start a private chat with a person the client knows. If the account already has a private chat with that person, the client SHALL open it instead of creating one.

#### Scenario: New private chat
- **WHEN** the user confirms a private chat with a person who has no chat with the account
- **THEN** a private chat is created and opened once it appears in the chat list

#### Scenario: The reply names no chat
- **WHEN** the create reply and the refreshed chat list do not name the new private chat
- **THEN** the dialog closes and says the chat will appear in the list, the open chat stays, and the chat is opened when a later list holds the private chat with that person, unless the user chose another chat meanwhile

#### Scenario: Chat already exists
- **WHEN** the user chooses a person who already has a private chat with the account
- **THEN** that chat is opened and no create request is sent

### Requirement: Participants come from known people
The private chat and group variants of the dialog SHALL offer only people the client already knows: the other participants of the account's private chats and the members of the group whose info panel is open. They SHALL NOT offer the current user. The channel variant SHALL offer no people (requirement "Channel"). «Написать» from a member row or a user card SHALL open the dialog with that person already chosen, even when the person is in none of those lists.

#### Scenario: Pick participants
- **WHEN** the user opens the new chat dialog in its private chat or group variant
- **THEN** the choice lists names of known people, excluding the current user

#### Scenario: Person from a user card
- **GIVEN** the user opened the user card of a person who has no private chat with the account and is in no list of the dialog (the info panel is closed)
- **WHEN** the user chooses «Написать» on the card
- **THEN** the dialog opens with that person chosen, named as on the card, and the confirmation lists exactly that person

#### Scenario: The current user is never chosen
- **WHEN** the dialog is started with the current user as the person
- **THEN** no person is chosen and nothing can be created

### Requirement: Group chat
The user SHALL be able to create a group chat with a non-empty title and at least one other participant. "Создать" SHALL stay disabled until both are given.

#### Scenario: Valid group
- **WHEN** the user enters a title, selects participants and confirms
- **THEN** a group chat with that title and those participants is created and opened once it appears in the chat list

#### Scenario: Missing title or participants
- **WHEN** the title is blank or no participant is selected
- **THEN** "Создать" is disabled and nothing can be sent

### Requirement: No duplicate creation
While a creation is in flight the client SHALL ignore further creation requests. It SHALL NOT repeat a creation automatically and SHALL NOT queue creations while offline.

#### Scenario: Double click
- **WHEN** the user presses "Создать" twice quickly
- **THEN** only one create request is sent

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the user confirms a creation
- **THEN** nothing is sent, the dialog says the connection is missing and keeps the entered data

### Requirement: Unknown result is reported honestly
When the connection fails after the create request was sent, the client SHALL say the result is unknown, refresh the chat list and let the user decide; it SHALL NOT retry by itself. It SHALL say the list was refreshed only when it was, and before another attempt it SHALL open an existing chat with that person instead, and after an unchecked result send nothing until a read of the list succeeds.

#### Scenario: Connection lost after sending
- **WHEN** the create request was sent and no reply arrived
- **THEN** the dialog says the result is unknown, the chat list is refreshed and no second request is sent

#### Scenario: The chat appeared after all
- **WHEN** the refreshed list contains the private chat the user wanted
- **THEN** the client opens it instead of creating another

#### Scenario: The list could not be refreshed
- **WHEN** the create request was sent, no reply arrived and the chat list could not be read afterwards
- **THEN** the dialog says the result is unknown and the list could not be read (it does not say the list was refreshed), keeps the entered data and sends no second request

#### Scenario: Another attempt after an unchecked unknown result
- **GIVEN** the last creation ended unknown and the list could not be read
- **WHEN** the user presses "Создать" again
- **THEN** the client reads the chat list first; if that fails the dialog says so and nothing is sent, if the list holds the private chat it is opened, otherwise the create request is sent

### Requirement: Rejection is shown
When the server rejects a creation, the client SHALL show the reason, keep the entered data, and SHALL NOT retry by itself.

#### Scenario: Server refuses
- **WHEN** the server refuses to create the chat
- **THEN** the dialog shows the reason and stays open with its data

#### Scenario: Session expired
- **WHEN** the server rejects the session during creation
- **THEN** the client handles it as the session expiry of `account-session`

### Requirement: Creation is the only chat management write
The client SHALL send no request that changes chat membership, roles, invites, chat information or the profile; creating a chat is the only chat-management write it can make.

#### Scenario: Idle client
- **WHEN** the client runs without user input
- **THEN** no create or other management request is sent

#### Scenario: Developer guard
- **GIVEN** the developer limited writes to one chat with `BT_WRITE_ONLY_CHAT`
- **WHEN** the user confirms a creation
- **THEN** the client refuses it without a request and says why

### Requirement: The dialog names a person as the chat list names the chat

A person the new chat dialog offers from one of the account's private chats SHALL carry the name that chat has in the chat list, so the dialog never offers the same person under a different name than the row. A person SHALL NOT be left out of the offered people because of the name they carry; a generic or missing name does not hide them. Choosing such a person SHALL keep opening the existing chat and sending no create request, as for any person who already has a chat with the account.

#### Scenario: The dialog and the row agree
- **GIVEN** a private chat that the chat list names «Иван Петров»
- **WHEN** the user opens the dialog
- **THEN** the person is offered as «Иван Петров»

#### Scenario: A person the server names generically is not hidden
- **GIVEN** a private chat whose name neither the server nor the user lookup gives better than a generic one
- **WHEN** the user opens the dialog
- **THEN** the person is still offered, under the name the chat list shows, and choosing them opens that chat without a create request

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

### Requirement: A name in the new-chat dialog that does not fit ends with an ellipsis

A candidate's, the chosen participant's and a group member's name SHALL each be one line. When a name does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A name that fits SHALL be whole, and a name SHALL be cut again when its room changes. The check mark and the remove control SHALL stay in place.

#### Scenario: A long candidate name ends with an ellipsis

- **GIVEN** a candidate whose name is longer than the row's name field, a field at least as wide as `…`, who is chosen in a group
- **WHEN** the list is shown
- **THEN** the name ends with `…` inside the row, and the check mark is shown

#### Scenario: A long group member keeps the remove control

- **GIVEN** a group with a member whose name is longer than the row's name field, a field at least as wide as `…`
- **WHEN** the member rows are shown
- **THEN** the name ends with `…` inside the row, and the remove control is shown and reachable

#### Scenario: A long chosen participant ends with an ellipsis

- **GIVEN** a private chat whose chosen participant has a name longer than the dialog's line, a line at least as wide as `…`
- **WHEN** the dialog is shown
- **THEN** the name ends with `…` inside the dialog

#### Scenario: A change of room cuts the text again

- **GIVEN** a name that does not fit its box
- **WHEN** the room for it changes (the window is resized and the dialog's width follows it)
- **THEN** the name keeps its cut where the room does not change. While the original still does not fit and the box can hold `…`: after the box narrows the kept text is never longer, after it widens never shorter, unchanged when the box width is unchanged; for a long text the kept text changes when the box width changes by at least 100 px. If the original now fits, it is shown whole without `…`; below the width of `…`, only the room rule applies.

#### Scenario: A name that fits is whole

- **GIVEN** a name that fits its line
- **WHEN** the dialog is shown
- **THEN** it is shown whole with no ellipsis
