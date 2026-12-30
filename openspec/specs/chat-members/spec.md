# chat-members Specification

## Purpose
Lets the user see who is in a chat and their own profile, and turn the chat's sound on or off, change a group's title and description, and leave a chat, without leaving the client. Looking at any of it changes nothing.

## Requirements

### Requirement: Chat info panel
The chat header SHALL open a dismissible panel showing the chat avatar (or initials) and title. In private chats with a named partner, the header avatar SHALL open their user card instead. Groups and channels SHALL first show «Участники» (see «Participants row»); choosing it SHALL list the server's members in the panel. Each row SHALL show an avatar (or initials) and name, either opening that member's user card.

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

### Requirement: Private chats need no member request
For a private chat, including the account's own chat, the panel SHALL NOT send a member request, because the server does not provide a member list for private chats. It SHALL show the other participant only when the chat list entry names one, and SHALL NOT invent a participant otherwise.

#### Scenario: Private chat with a partner
- **WHEN** the user opens the info panel of a private chat whose chat list entry names a partner
- **THEN** no member request is sent and the panel shows that partner

#### Scenario: Private chat without a named partner
- **WHEN** the user opens the info panel of a private chat (or the account's own chat) whose chat list entry names no partner
- **THEN** no member request is sent and the panel shows no participant rows

### Requirement: Admin role is shown
In a group chat the panel SHALL mark participants that the server reports with the admin role, and SHALL NOT mark anyone else: a participant with any other role, or with no role, is unmarked. The panel SHALL NOT assume administrators come first in the list.

#### Scenario: Group with administrators
- **WHEN** the server reports a participant with the admin role
- **THEN** that participant's row carries an administrator marker and the others do not

#### Scenario: Role not reported
- **WHEN** the participants carry no role information (a private chat's partner, or a member list without roles)
- **THEN** no participant is marked as administrator

### Requirement: Member list states
The panel SHALL show a loading state while the list is requested, an error state with the reason and a retry action when the request fails, an offline notice instead of a stale list when the client is offline, and a notice that the list is not available to the account when the server refuses it for lack of permission. Members SHALL NOT be stored in the offline cache.

#### Scenario: Loading
- **WHEN** the user opens the panel and the list has not arrived
- **THEN** the panel shows a loading state, not an empty list

#### Scenario: Request fails
- **WHEN** the server rejects the request or the network fails
- **THEN** the panel shows the reason and a retry action, and the chat itself keeps working

#### Scenario: Server refuses the list
- **WHEN** the server answers that the account has no permission to list the members of the chat (observed for channels)
- **THEN** the panel says the member list of this chat is not available to this account, does not show an empty list as if the chat had no members, and the chat itself keeps working

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the user opens the panel
- **THEN** the panel says the member list is unavailable offline

#### Scenario: Connection drops while a list is shown
- **GIVEN** the panel shows a loaded member list
- **WHEN** the client goes offline
- **THEN** the panel replaces the list with the offline notice, and a list that arrives while the client is not online is not shown; when the client is online again the panel requests the list anew instead of showing the earlier one as current

### Requirement: Partial lists are never shown as complete
The server returns members in pages and reports neither a total nor a "more" flag; a page shorter than the requested size is the last one. The client SHALL load the following pages until the last page or a fixed upper bound, and when the bound is reached while the last page was full it SHALL state that the list may be incomplete and how many members are shown; it SHALL NOT present a bounded list as the full one.

#### Scenario: Group larger than one page
- **WHEN** the group has more members than one page holds and the bound is not reached
- **THEN** every page is loaded and the panel lists all members as complete

#### Scenario: Bound reached
- **WHEN** the upper bound of pages is reached and the last page was full
- **THEN** the panel states that the list may be incomplete and how many members are shown

#### Scenario: A later page fails
- **WHEN** a request for a later page fails
- **THEN** the panel shows the error state of the member list, not a shortened list presented as complete

### Requirement: Start a private chat from a member
Each user row other than the current user's SHALL offer a "Написать" action that starts the private chat flow of `chat-creation` for that user, and SHALL NOT start anything without the user's action.

#### Scenario: Write to a member
- **WHEN** the user chooses "Написать" on a member who has no private chat with the account
- **THEN** the confirmation dialog of `chat-creation` opens for that user

#### Scenario: Own row
- **WHEN** the panel lists the current user
- **THEN** the row has no "Написать" action

### Requirement: Current user's profile
The client SHALL let the user open their own profile from the account menu. The profile SHALL be read-only and SHALL show the display name and avatar the server reports for the account, and the account's status text when the server's status information carries a non-blank text, verbatim and without interpretation as availability or presence. When the profile cannot be read (offline or the request fails) the view SHALL say so instead of showing stale data.

#### Scenario: Open the profile
- **WHEN** the user chooses the profile entry in the account menu
- **THEN** the profile shows the account's name and avatar, and the status text if the server gave one

#### Scenario: No status information
- **WHEN** the server's status information is empty (the server sends an empty status when none is set) or carries no text
- **THEN** the profile shows no status line

#### Scenario: Read-only
- **WHEN** the profile is open
- **THEN** it has no control that changes the name, avatar or status

#### Scenario: Profile unavailable
- **WHEN** the client is offline or the profile request fails
- **THEN** the view says the profile could not be loaded and shows no name, avatar or status from an earlier session

#### Scenario: Connection drops while the profile is shown
- **GIVEN** the profile view shows the account's name, avatar and status
- **WHEN** the client goes offline
- **THEN** the view replaces them with the offline notice, a profile that arrives while the client is not online is not shown, and when the client is online again the profile is requested anew

### Requirement: Viewing changes nothing
Opening the info panel or the profile SHALL send only read requests; it SHALL NOT change server state. The client SHALL NOT send any membership, role, invite, chat-info or profile management request, except the sound, leave and settings requests of the requirements "Sound toggle", "Leaving a chat" and "Chat settings", each sent only as the direct result of the user's action on its own control.

#### Scenario: Panel and profile opened
- **WHEN** the user opens the info panel, its member list and the profile
- **THEN** no request that changes server state is sent

### Requirement: A name in the info panel that does not fit ends with an ellipsis

A member's name in the panel's member list and the panel's title SHALL each be one line. When a text does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A text that fits SHALL be whole, and a text SHALL be cut again when its room changes. The «админ» mark and the «Написать» button beside a name SHALL stay in place.

#### Scenario: A long member name ends with an ellipsis

- **GIVEN** a member whose name is longer than the row's name field, a field at least as wide as `…`
- **WHEN** the member list is shown
- **THEN** the name ends with `…` inside the row, and the «админ» mark (for an admin) and the «Написать» button are still shown

#### Scenario: A long title ends with an ellipsis

- **GIVEN** a chat whose name is longer than the panel's title line, a line at least as wide as `…`
- **WHEN** the panel is open
- **THEN** the title ends with `…` inside the panel, and the close control stays in place

#### Scenario: A change of room cuts the text again

- **GIVEN** a panel whose title does not fit its box
- **WHEN** the room for it changes (the window is resized and the panel's width follows it)
- **THEN** the title keeps its cut where the room does not change (a panel of fixed width). While the original still does not fit and the box can hold `…`: after the box narrows the kept text is never longer, after it widens never shorter, unchanged when the box width is unchanged; for a long text the kept text changes when the box width changes by at least 100 px. If the original now fits, it is shown whole without `…`; below the width of `…`, only the room rule applies.

#### Scenario: A name that fits is whole

- **GIVEN** a member name and a title that fit their lines
- **WHEN** the panel is open
- **THEN** both are shown whole with no ellipsis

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
