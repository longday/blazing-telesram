# Spec Delta

## MODIFIED Requirements

### Requirement: Chat info panel
The client SHALL show a chat info panel for the open chat, opened from the chat header (except by the avatar of a private chat with a named partner, which opens that partner's user card) and closed by the user. The panel's header SHALL show the chat's avatar (or initials) and title. For a group chat or a channel the panel SHALL open on a first view with a row «Участники» (requirement "Participants row"); choosing it SHALL open the list of the server's member list users inside the panel. Each user row SHALL show the avatar (or initials) and the name; clicking either SHALL open that person's user card.

#### Scenario: Open the panel of a group
- **WHEN** the user opens the info panel of a group chat
- **THEN** the panel shows the group's avatar and title and the row «Участники», and not yet the list

#### Scenario: Open the list
- **WHEN** the user chooses the row «Участники»
- **THEN** the panel shows the group's users, with a control that returns to the first view

#### Scenario: Close the panel
- **WHEN** the user closes the panel or opens another chat
- **THEN** the panel disappears and the chat timeline keeps its scroll position, and the next panel opens on its first view

#### Scenario: Row opens the card
- **WHEN** the user clicks the avatar or the name of a user row
- **THEN** the user card of that person opens (`user-card`) and the panel stays as it was

#### Scenario: Private chat header
- **WHEN** the user clicks the avatar in the header of a private chat whose chat list entry names a partner
- **THEN** the partner's user card opens and the panel does not toggle; a click on the rest of the header opens or closes the panel as before

### Requirement: Viewing changes nothing
Opening the info panel or the profile SHALL send only read requests; it SHALL NOT change server state. The client SHALL NOT send any membership, role, invite, chat-info or profile management request, except the sound, leave and settings requests of the requirements "Sound toggle", "Leaving a chat" and "Chat settings", each sent only as the direct result of the user's action on its own control.

#### Scenario: Panel and profile opened
- **WHEN** the user opens the info panel, its member list and the profile
- **THEN** no request that changes server state is sent

## ADDED Requirements

### Requirement: Participants row
In a group chat or a channel the first view of the panel SHALL show the row «Участники» with the number of users of the loaded member list, followed by «+» when the list may be incomplete (requirement "Partial lists are never shown as complete"), and nothing in place of the number while the list is loading, failed or unavailable offline. The row SHALL be shown in every state, so that the states of the list can be reached.

#### Scenario: Complete list
- **GIVEN** the member list of a group has loaded and is complete
- **WHEN** the panel shows its first view
- **THEN** the row shows the number of users in the list

#### Scenario: Bounded list
- **GIVEN** the paging bound was reached with a full last page
- **WHEN** the panel shows its first view
- **THEN** the row shows the number loaded followed by «+», never the number alone

#### Scenario: Loading, failed or offline
- **WHEN** the list is loading, its request failed or the client is offline
- **THEN** the row shows no number, and choosing it shows the loading, error or offline state of the member list

#### Scenario: A channel whose member list is refused
- **GIVEN** the server refuses the member list of a channel
- **WHEN** the user chooses the row «Участники»
- **THEN** the panel shows the list view with the refusal and its reason, not an empty list, and the control that returns to the first view

#### Scenario: Back to the first view
- **GIVEN** the member list is open
- **WHEN** the user uses the control that returns
- **THEN** the first view is shown again and the list's state is kept

### Requirement: Sound toggle
For a chat whose notification state the server reports, the panel SHALL show a «Звук» control that states whether notifications of the chat are on and switches them. Choosing it SHALL send one request for the opposite state, SHALL stay unavailable while the request is in flight, and SHALL show the new state only when the server has confirmed it. The control SHALL be disabled while the client is offline.

#### Scenario: Turn notifications off
- **GIVEN** notifications of a chat are on
- **WHEN** the user chooses «Звук»
- **THEN** one request to turn them off is sent, and when the server confirms it the control shows them off and the chat list marks the chat as muted

#### Scenario: The server refuses
- **WHEN** the server rejects the request
- **THEN** the control keeps the state it had, the user is told that the change was not applied, the chat list is re-read once and no second request is sent

#### Scenario: The outcome is unknown
- **WHEN** the request was sent and no reply arrived
- **THEN** the user is told that the outcome is unknown, the chat list is refreshed once, no second request is sent, and the control shows the state of the refreshed entry

#### Scenario: The chat is gone from the refreshed list
- **GIVEN** the refreshed chat list no longer has the chat
- **WHEN** the outcome was refused or unknown
- **THEN** the ordinary list handling applies: the selection is cleared and the panel closes

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the panel is shown
- **THEN** the control is disabled and a click sends nothing

#### Scenario: Developer guard
- **GIVEN** the developer limited writes to another chat with `BT_WRITE_ONLY_CHAT`
- **WHEN** the user chooses «Звук»
- **THEN** the client refuses it without a request and says why

### Requirement: Leaving a chat
When the server's rights say the account may leave the chat, the panel SHALL offer «Выйти» («Отписаться» for a channel) and SHALL otherwise not draw it. Choosing it SHALL open a confirmation that names the chat; only the confirmation SHALL send the request, once, and the client SHALL NOT repeat it by itself. A refusal SHALL be shown with its reason and the chat list SHALL be re-read once.

#### Scenario: Confirm
- **WHEN** the user chooses «Выйти» and confirms
- **THEN** exactly one leave request is sent, and when the server confirms success the panel closes and the chat list is re-read once; the chat leaves the chat list once the server's list no longer has it

#### Scenario: Decline
- **WHEN** the user chooses «Остаться» or presses Escape in the confirmation
- **THEN** nothing is sent

#### Scenario: Not allowed
- **GIVEN** the server's rights for the chat do not allow the account to leave
- **WHEN** the panel is shown
- **THEN** it has no «Выйти»

#### Scenario: Unknown result
- **WHEN** the request was sent and no reply arrived
- **THEN** the user is told the result is unknown, the chat list is refreshed once, no second request is sent and the confirmation does not open again by itself; the panel stays open while the refreshed list still has the chat

#### Scenario: Reply lost, the chat is gone
- **GIVEN** the request was sent, no reply arrived, and the refreshed chat list no longer has the chat
- **THEN** the ordinary list handling applies: the selection is cleared, the panel closes and the chat state is cleaned up; no second request is sent

#### Scenario: Refused
- **WHEN** the server refuses the request
- **THEN** the user is told the reason, the chat list is re-read once, no second request is sent, the confirmation does not open again by itself and the panel stays open while the refreshed list still has the chat

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the panel is shown
- **THEN** «Выйти» is disabled and a click opens nothing

### Requirement: Chat settings
When the server's rights allow the account to edit a group chat, the panel SHALL offer «Настройки», a dialog for the title (non-blank, at most 250 characters) and the description (at most 500). «Сохранить» SHALL stay disabled until a value changed and both are valid, and saving SHALL send at most one request, none when the chat's current server data already holds every changed value. The dialog SHALL NOT offer the avatar, members or access.

#### Scenario: Change the title
- **WHEN** the user enters a new valid title and presses «Сохранить»
- **THEN** exactly one request is sent, and when the server confirms it the dialog closes and the panel shows the new title once the server's data carries it

#### Scenario: The description changed meanwhile
- **GIVEN** another person changed the chat's description after the dialog opened
- **WHEN** the user changes only the title and presses «Сохранить»
- **THEN** the request carries the new title and the description the server holds now, not the one the dialog showed

#### Scenario: Already saved elsewhere
- **GIVEN** the user changed only the title, and another person already gave the chat that title
- **WHEN** the user presses «Сохранить»
- **THEN** no request is sent and the dialog closes

#### Scenario: Unchanged value
- **WHEN** the user changes only one of the two values and presses «Сохранить»
- **THEN** the request carries the other value as the chat's current server data holds it

#### Scenario: Invalid values
- **WHEN** the title is blank or longer than 250 characters, or the description is longer than 500
- **THEN** «Сохранить» is disabled and nothing can be sent

#### Scenario: Enter does not save
- **WHEN** the user presses Enter in a field
- **THEN** nothing is sent

#### Scenario: Cancel
- **WHEN** the user presses «Отмена» or Escape
- **THEN** nothing is sent

#### Scenario: Refused
- **WHEN** the server refuses the save
- **THEN** the dialog stays with the user's values and shows the reason, the chat list is re-read once and no second request is sent by itself

#### Scenario: Unknown result
- **WHEN** the save was sent and no reply arrived
- **THEN** the user is told the result is unknown, the chat list is refreshed once and no second request is sent by itself; the dialog stays open with the user's values and «Сохранить» is enabled again, and the refreshed values are not forced into the fields

#### Scenario: The chat is gone from the refreshed list
- **GIVEN** the refreshed chat list no longer has the chat
- **WHEN** the save was refused or its outcome is unknown
- **THEN** the ordinary list handling applies: the selection is cleared, the panel and the dialog close and nothing is sent

#### Scenario: Not allowed
- **GIVEN** the server's rights for the chat do not allow the account to edit it, or the chat is a channel
- **WHEN** the panel is shown
- **THEN** it has no «Настройки»
