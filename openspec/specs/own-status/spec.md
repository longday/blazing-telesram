# own-status Specification

## Purpose

Lets the user see and change the status of their own account (availability, how long it lasts, and the notification mode that goes with it) from the sidebar, the way the official client's status selector does, without sending anything the user did not choose.

## Requirements

### Requirement: Status control in the sidebar
The sidebar SHALL show a status control that names the account's current status: the dot of its availability and the availability's name («В сети», «Нет на месте», «Отвечу позже», «Не беспокоить»), and, when the status carries an emoji or a text, that emoji and text. While the status is not known (not loaded yet, the request failed, offline) the control SHALL say so and SHALL NOT show «В сети» in its place.

#### Scenario: A known status
- **GIVEN** the account's status is «Нет на месте»
- **WHEN** the sidebar is shown
- **THEN** the control names «Нет на месте» with its dot

#### Scenario: A status with a text
- **GIVEN** the account's status carries an emoji and a text
- **WHEN** the sidebar is shown
- **THEN** the control shows that emoji and text with the availability's dot

#### Scenario: Status not known
- **GIVEN** the status has not been loaded, or loading it failed
- **WHEN** the sidebar is shown
- **THEN** the control shows no availability name and no «В сети»

### Requirement: Status menu
Choosing the status control SHALL open a menu that lists, from the top: «В сети», «Нет на месте», «Отвечу позже», «Не беспокоить». Choosing «В сети» SHALL set it at once; each of the other three SHALL open the duration choice instead of setting at once. The menu SHALL close on Escape, on a second press of the control and on choosing an entry that sets a status, without changing anything by itself.

#### Scenario: The menu lists the availabilities
- **WHEN** the user chooses the status control
- **THEN** the menu lists «В сети», «Нет на месте», «Отвечу позже», «Не беспокоить» in that order

#### Scenario: «В сети» sets at once
- **WHEN** the user chooses «В сети» while online
- **THEN** one status change is sent with no duration and the menu closes

#### Scenario: The others ask for a duration
- **WHEN** the user chooses «Нет на месте», «Отвечу позже» or «Не беспокоить»
- **THEN** the duration choice opens and nothing is sent yet

#### Scenario: Escape closes the menu
- **GIVEN** the status menu is open
- **WHEN** the user presses Escape
- **THEN** it closes and nothing is sent

### Requirement: Durations
The duration choice SHALL offer «На 30 минут», «На 1 час», «На 4 часа», «До конца дня» and «Пока не сменю». Each of the first four SHALL set a status that ends after that time (the fourth at the next local midnight); the last SHALL set a status with no end.

#### Scenario: A timed status
- **WHEN** the user chooses «Нет на месте» and then «На 1 час»
- **THEN** one status change is sent for the availability «Нет на месте» that lasts one hour

#### Scenario: A status with no end
- **WHEN** the user chooses «Отвечу позже» and then «Пока не сменю»
- **THEN** one status change is sent that carries no duration

#### Scenario: Until the end of the day
- **WHEN** the user chooses «До конца дня» at 15:00 local time
- **THEN** the status lasts until the next local midnight

### Requirement: Do not disturb turns notifications off
Choosing «Не беспокоить» from the menu SHALL also set the account's notification mode to disabled, and choosing «В сети», «Нет на месте» or «Отвечу позже» SHALL set it to the default. The control SHALL show that notifications are off while the account is in the disabled mode, whichever status set it.

#### Scenario: Do not disturb
- **WHEN** the user sets «Не беспокоить»
- **THEN** the status change carries the disabled notification mode and the control shows that notifications are off

#### Scenario: Back to available
- **WHEN** the user sets «В сети» while in «Не беспокоить»
- **THEN** the change carries the default notification mode and the control no longer shows notifications off

### Requirement: A status changes only on the user's choice and is confirmed
The client SHALL send a status change only as the direct result of the user choosing it, once per choice, and SHALL NOT resend it automatically. The control SHALL show the new status only after the server has acknowledged the change, showing that it is being sent meanwhile; a refused or failed change SHALL leave the previous status and SHALL show the reason.

#### Scenario: Acknowledged
- **WHEN** the user sets a status and the server acknowledges it
- **THEN** the control shows the new status

#### Scenario: In flight
- **WHEN** the user has chosen a status and the server has not answered
- **THEN** the control shows that the change is being sent and still names the previous status

#### Scenario: Refused
- **WHEN** the server refuses the change
- **THEN** the control keeps the previous status and the reason is shown, and the change is not sent again

#### Scenario: Nothing is sent on its own
- **WHEN** the client starts, reconnects, reloads chats or the status expires
- **THEN** it sends no status change

### Requirement: Offline and the write limit
The status entries SHALL be shown disabled and SHALL do nothing while the client is offline or connecting. While the environment limits writes to one chat for test runs (`BT_WRITE_ONLY_CHAT`), a status change SHALL be refused before any request is sent, with a reason that names the limit.

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the user opens the status menu
- **THEN** the entries are disabled and choosing one sends nothing

#### Scenario: Write limit set
- **GIVEN** the write limit is set to any value
- **WHEN** the user sets a status
- **THEN** nothing is sent, the previous status stays and the reason names the limit

### Requirement: The status is read at start and after a reconnect
The client SHALL read the account's own status once the connection is online and again after every reconnect, and SHALL NOT keep a status from an earlier session or connection as the current one. A status whose duration has run out SHALL be treated as «В сети».

#### Scenario: Loaded at start
- **WHEN** the client becomes online
- **THEN** the account's status is requested and shown when it arrives

#### Scenario: After a reconnect
- **GIVEN** the client went offline and came back
- **WHEN** it is online again
- **THEN** the status is requested again

#### Scenario: A status that has run out
- **GIVEN** the server's status has a duration that has elapsed
- **WHEN** the status is read
- **THEN** the control shows «В сети»

### Requirement: The status follows the server
While online the client SHALL follow the account's own status as the server reports it, so that a change made on another device appears in the control without a restart, and the end of a timed status SHALL change the control when it ends. The client SHALL NOT send anything in response to such a change.

#### Scenario: Changed on another device
- **WHEN** the account's status is changed elsewhere while the client is online
- **THEN** the control shows the new status

#### Scenario: A timed status ends
- **GIVEN** the account's status lasts 30 minutes
- **WHEN** the 30 minutes have passed
- **THEN** the control shows «В сети» and nothing is sent

### Requirement: Status text and emoji are not logged
At `debug` and above the diagnostic log SHALL NOT contain the text or the emoji of a status, whether it is the account's own status or a status set elsewhere. A status change SHALL be logged by its kind and outcome only. This does not change the `trace` level, which records raw frames and reply bodies of every read and push as for any other request.

#### Scenario: A change is logged
- **GIVEN** `BT_LOG=debug`
- **WHEN** the user sets a status with a text and the diagnostic log is read
- **THEN** it holds the kind and the outcome of the change and no part of the text or the emoji

#### Scenario: Status reads and pushes are logged
- **GIVEN** `BT_LOG=debug`
- **WHEN** the client reads the own status or receives a status push
- **THEN** the log carries at most a result and a count, never the text or the emoji

#### Scenario: Trace level is not covered
- **GIVEN** the developer enabled the `trace` level, which records raw frame and reply bodies
- **WHEN** a status is read, pushed or set
- **THEN** the raw bodies are logged there as for any other request, and this capability changes nothing about that level

### Requirement: The control does not claim presence
The status control and its menu SHALL describe the status the user chose and SHALL NOT present it as whether the account is online to other people. Choosing a status SHALL NOT send a presence heartbeat.

#### Scenario: Choosing a status
- **WHEN** the user sets any status
- **THEN** no presence heartbeat is sent

### Requirement: Saved statuses
The status menu SHALL list the account's saved statuses (at most five, with emoji and text) below the four availabilities and a separator, and none when there are none or they could not be read. Choosing one SHALL open the duration choice, then set it with its own availability, notification mode, emoji and text. Its text and emoji SHALL NOT be logged at `debug` and above.

#### Scenario: Saved statuses are listed
- **GIVEN** the account has two saved statuses
- **WHEN** the user opens the status menu
- **THEN** both are listed below the separator with their emoji and text

#### Scenario: None
- **GIVEN** the account has no saved status
- **WHEN** the user opens the status menu
- **THEN** the four availabilities and no saved status are listed

#### Scenario: Apply a saved status
- **WHEN** the user chooses a saved status and then «На 1 час»
- **THEN** one status change is sent with that status's availability, notification mode, emoji and text, lasting one hour

#### Scenario: A saved status keeps its own mode
- **GIVEN** a saved status with the disabled notification mode and the availability «Нет на месте»
- **WHEN** the user applies it
- **THEN** the change carries the disabled notification mode and the control shows notifications off

#### Scenario: Saved statuses are not logged
- **GIVEN** `BT_LOG=debug`
- **WHEN** the client reads the saved statuses or applies one
- **THEN** the log carries at most a result and a count, never the text or the emoji

### Requirement: Applying a saved status changes nothing else
Applying a saved status SHALL send the status change and nothing else: it SHALL NOT change the order or the content of the saved statuses or any other setting of the account.

#### Scenario: Only the status is written
- **WHEN** the user applies a saved status
- **THEN** exactly one request that changes server state is sent, the status change

### Requirement: Create a saved status
The status menu SHALL offer «Создать статус» while the account has fewer than five saved statuses. It SHALL open a form with an emoji, a text of at most 75 characters that is not blank, and a switch for notifications; saving SHALL add the status to the account's saved statuses and then open the duration choice for it. Saving SHALL be refused offline and while the write limit is set.

#### Scenario: Create
- **WHEN** the user enters a text, chooses an emoji and saves
- **THEN** the status is added to the saved statuses and the duration choice opens

#### Scenario: A blank text
- **WHEN** the text is blank
- **THEN** saving is disabled

#### Scenario: Too long
- **WHEN** the text is longer than 75 characters
- **THEN** saving is disabled

#### Scenario: Full
- **GIVEN** the account has five saved statuses
- **WHEN** the user opens the status menu
- **THEN** «Создать статус» is not offered

### Requirement: Change and remove a saved status
A saved status SHALL offer «Изменить» and «Удалить». Changing SHALL open the same form filled with the status and saving SHALL replace it; removing SHALL ask for confirmation and then delete it. A change that the server rejects because the saved statuses changed elsewhere in the meantime SHALL be shown as such and SHALL NOT overwrite the newer content.

#### Scenario: Change
- **WHEN** the user changes the text of a saved status and saves
- **THEN** the saved status has the new text

#### Scenario: Remove
- **WHEN** the user chooses «Удалить» and confirms
- **THEN** the saved status is gone from the menu

#### Scenario: Remove cancelled
- **WHEN** the user chooses «Удалить» and does not confirm
- **THEN** the saved status stays

#### Scenario: Saved statuses changed elsewhere
- **GIVEN** the saved statuses were changed on another device after the client read them
- **WHEN** the user saves a change
- **THEN** the client does not overwrite the newer list and shows that the list has changed

#### Scenario: Remove the saved copy of the current status
- **GIVEN** the current status was applied from a saved status
- **WHEN** the user removes that saved status and confirms
- **THEN** the client sends exactly one write, the removal of the saved status, and no status-change write
- **AND** the current status stays as it was and is still shown
