# Spec Delta

## ADDED Requirements

### Requirement: A private chat is named by its partner's looked-up name

The name of a private chat SHALL be the partner's display name from the client's user lookup (the name the user card and member lists show) when it has a non-blank one; otherwise the name the server sent with the chat entry; otherwise «Без названия». A chat without a single partner (a group, a channel) SHALL keep its own name.

#### Scenario: The lookup names a partner that the chat entry names generically
- **GIVEN** a private chat whose entry carries a generic name (for example "Unknown") and whose partner the user lookup names «Иван Петров»
- **WHEN** the chat list is loaded
- **THEN** the chat is named «Иван Петров»

#### Scenario: The lookup has no name for the partner
- **GIVEN** a private chat whose partner the lookup does not return, or returns with a blank name
- **WHEN** the chat list is loaded
- **THEN** the chat is named by the name the server sent with the entry

#### Scenario: Neither source has a name
- **GIVEN** a private chat with no name in the entry and none from the lookup
- **WHEN** the chat list is loaded
- **THEN** the chat is named «Без названия»

#### Scenario: A group keeps its own name
- **GIVEN** a group chat
- **WHEN** the chat list is loaded
- **THEN** the chat is named by the group's name, whatever the lookup returns for its members

### Requirement: A chat has one name wherever the list names it

A chat SHALL carry the same name in the chat row, in the chat header and in the people the new chat dialog offers from the account's chats.

#### Scenario: The row and the dialog agree
- **GIVEN** a private chat named «Иван Петров» in the chat list
- **WHEN** the user opens the new chat dialog
- **THEN** the person is offered as «Иван Петров»
