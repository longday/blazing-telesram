# Spec Delta

## RENAMED Requirements

- FROM: `### Requirement: New chat entry point`
- TO: `### Requirement: Creation entries in the sidebar menu`

## MODIFIED Requirements

### Requirement: Creation entries in the sidebar menu
The sidebar SHALL offer the creation actions as entries of the menu its «≡» button opens, and SHALL NOT offer any of them as a control beside the search field. The menu SHALL list, from the top: «Новый чат», «Новая группа», «Новый канал», a separator, «Профиль», «Выйти из аккаунта». Choosing a creation entry SHALL close the menu and open the dialog of `chat-creation` in the variant of that entry. The three creation entries SHALL be enabled only while the client is online; otherwise they SHALL stay in the menu, shown as disabled, and pressing one SHALL do nothing. «Профиль» and «Выйти из аккаунта» SHALL NOT depend on the connection.

#### Scenario: The menu lists the entries in order
- **WHEN** the user opens the menu with the «≡» button
- **THEN** it lists «Новый чат», «Новая группа», «Новый канал», a separator, «Профиль» and «Выйти из аккаунта», in that order

#### Scenario: Open the dialog
- **WHEN** the user chooses «Новый чат» while online
- **THEN** the menu closes, the new chat dialog opens in its private chat variant and the chat list is unchanged

#### Scenario: Open the group dialog
- **WHEN** the user chooses «Новая группа» while online
- **THEN** the menu closes and the new chat dialog opens in its group variant

#### Scenario: Open the channel dialog
- **WHEN** the user chooses «Новый канал» while online
- **THEN** the menu closes and the new chat dialog opens in its channel variant

#### Scenario: No button beside the search field
- **WHEN** the user looks at the sidebar header
- **THEN** it has the «≡» button and the search field and no «Новый чат» or other creation control

#### Scenario: Offline
- **GIVEN** the client is offline or still connecting
- **WHEN** the user opens the menu
- **THEN** «Новый чат», «Новая группа» and «Новый канал» are shown disabled, pressing one opens nothing, and «Профиль» and «Выйти из аккаунта» work as usual

#### Scenario: The connection drops while the menu is open
- **GIVEN** the menu is open and the client is online
- **WHEN** the client goes offline
- **THEN** the three creation entries become disabled without the menu closing, and when the client is online again they are enabled again

## ADDED Requirements

### Requirement: The sidebar menu closes without a choice
The menu of the «≡» button SHALL close on Escape, on a click outside it and on a second press of the «≡» button, without opening anything and without sending anything. A click outside SHALL only close the menu: it SHALL NOT also act on what lies under it.

#### Scenario: Escape closes the menu
- **GIVEN** the menu is open
- **WHEN** the user presses Escape
- **THEN** the menu closes and nothing else changes

#### Scenario: A click outside closes the menu
- **GIVEN** the menu is open
- **WHEN** the user clicks a chat row, the timeline or the composer
- **THEN** the menu closes and that click does not open the chat, act on the message or move the focus

#### Scenario: Choosing an entry closes the menu
- **WHEN** the user chooses any entry of the menu
- **THEN** the menu is closed as the entry's action starts

#### Scenario: The button closes it again
- **GIVEN** the menu is open
- **WHEN** the user presses the «≡» button
- **THEN** the menu closes
