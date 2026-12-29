# Spec Delta

## MODIFIED Requirements

### Requirement: What the card shows
From a read of the server the card SHALL show the position («Должность»), the department («Подразделение»), the email («Почта») and the nickname («Ник»), each on its own labelled line, verbatim, and only when the server gave a non-blank value. A person with several employments SHALL show one position and department, the server's current one.

#### Scenario: Full record
- **GIVEN** the server's record of the person has a position, a department, an email and a nickname
- **WHEN** the card has loaded
- **THEN** the card shows the name and avatar and one labelled line for each of the four, with the values as the server spelled them

#### Scenario: Fields the server did not send
- **WHEN** the record has no department, no nickname or a blank value for either
- **THEN** the card shows no line, no label and no placeholder for it

### Requirement: What the card never shows
The card SHALL NOT show a phone number, gender, any internal flag or category, the person's custom status or raw id, and SHALL NOT infer any of them from other fields. It SHALL show presence (online, last seen) only as the requirement "Presence" allows.

#### Scenario: Record with presence-like and personal fields
- **GIVEN** the server's record carries a connection flag, a gender, a category and an opaque phone id
- **WHEN** the card has loaded
- **THEN** none of them appears in the card

## ADDED Requirements

### Requirement: Card layout
The card SHALL have a header with the title «Пользователь» and a close control, and a body that scrolls vertically when its content is taller than the window allows. The header and the card's «Закрыть» action SHALL stay reachable while the body is scrolled.

#### Scenario: Long card
- **GIVEN** the card shows more lines than fit in the window
- **WHEN** the user scrolls the card
- **THEN** the body scrolls and the header stays in place

#### Scenario: Short card
- **WHEN** the content fits
- **THEN** the card shows no scrollbar

### Requirement: Presence
The card SHALL show whether the person is online, with a dot on the avatar and the line «В сети», or last-seen text formatted from the server heartbeat, only when the server says so and only while the card is open. When the server gives no presence, or the person is the current user or a deleted account, the card SHALL show nothing for it and SHALL NOT guess it from other data. Presence SHALL be kept in memory only, except in opt-in trace logs, and forgotten with the card.

#### Scenario: Person online
- **GIVEN** the server reports the person as online
- **WHEN** the card is open
- **THEN** the avatar has the online dot and the card says «В сети»

#### Scenario: Person offline with a last-seen time
- **GIVEN** the server reports the person as offline since some time
- **WHEN** the card is open
- **THEN** the card shows no dot and a relative last-seen time in minutes, hours or days

#### Scenario: No presence from the server
- **WHEN** the server gives no presence for the person
- **THEN** the card shows no dot and no presence line

#### Scenario: Presence changes while the card is open
- **GIVEN** the card shows the person online
- **WHEN** the heartbeat window expires without a newer heartbeat
- **THEN** the dot disappears and the card shows last seen without waiting for a push

#### Scenario: Another card
- **GIVEN** a presence reply for person A arrives after the user opened the card of person B
- **WHEN** the reply is processed
- **THEN** it is not shown in B's card

#### Scenario: Closed card
- **WHEN** the card closes
- **THEN** the presence is forgotten and no update for it is processed

#### Scenario: Presence in the diagnostic log
- **WHEN** a presence reply or push arrives
- **THEN** records at `debug` and above contain neither the person's id nor the time
- **AND** the raw frame is recorded only when the user turned on `trace` for the protocol component, as `diagnostic-log` says

### Requirement: Common chats
Once the details have loaded, the card SHALL show «Общие чаты» with the number of shared groups in the response and a row for each, with its avatar and title, as the server lists them. A row SHALL open that chat when it is in the loaded chat list and otherwise SHALL be shown without opening anything. The section SHALL NOT be shown for the current user, a deleted account, or when the server gives none.

#### Scenario: Shared chats
- **GIVEN** the server lists two group chats shared with the person
- **WHEN** the card has loaded
- **THEN** the card shows «Общие чаты» with the number two and one row for each

#### Scenario: Open a shared chat
- **WHEN** the user chooses a row whose chat is in the loaded chat list
- **THEN** the card closes and that chat opens

#### Scenario: No shared chats
- **WHEN** the server lists none
- **THEN** the card shows no «Общие чаты» section

#### Scenario: Count the returned groups
- **GIVEN** the reply lists groups without a total or a continuation flag
- **WHEN** the card shows the section
- **THEN** the count is the number of returned groups, without «+»

### Requirement: Content rows
When the account has a private chat with the person in the loaded chat list, the card SHALL offer «Медиа, файлы и ссылки» and «Важные сообщения» for each list that the client implements. Choosing one SHALL close the card, open that private chat and show that list in the chat's info panel. The card SHALL NOT draw the lists itself, and SHALL offer neither row for a person without such a private chat.

#### Scenario: Person with a private chat
- **GIVEN** the account has a private chat with the person
- **WHEN** the user chooses «Медиа, файлы и ссылки» on the card
- **THEN** the card closes and the private chat is open with its info panel showing that list

#### Scenario: Person without a private chat
- **GIVEN** the account has no private chat with the person
- **WHEN** the card has loaded
- **THEN** it offers neither row
