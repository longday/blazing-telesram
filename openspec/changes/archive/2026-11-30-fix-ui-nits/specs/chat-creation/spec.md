# Spec Delta

## ADDED Requirements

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
