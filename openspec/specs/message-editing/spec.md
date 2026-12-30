# message-editing Specification

## Purpose

Lets the user act on messages through a context menu and change or remove the messages they sent.

## Requirements

### Requirement: Message context menu
Right-clicking a message SHALL open a menu with Reply for a sent message with content, Copy text for a message with text, Delete for the user's own sent messages, and Edit for those the server can rewrite without losing content, and in a chat «Обсудить» (threads) for a sent message. A pending or failed message offers Copy text only. Escape or a click outside SHALL close the menu.

#### Scenario: Own message
- **WHEN** the user right-clicks their own sent message in a chat
- **THEN** the menu offers the reaction row, Reply, «Обсудить», Edit, Copy text, Select and Delete

#### Scenario: Other user's message
- **WHEN** the user right-clicks another user's message in a chat, and it has no reactions
- **THEN** the menu offers the reaction row, Reply, «Обсудить», Copy text and Select only

#### Scenario: Edit not offered
- **WHEN** the user right-clicks their own sent message that is forwarded, or a reply whose original is outside the chat or has no known id
- **THEN** the menu does not offer Edit

#### Scenario: Copy text
- **WHEN** the user chooses Copy text
- **THEN** the message text is on the clipboard

#### Scenario: Pending message
- **WHEN** the user right-clicks a pending or failed message
- **THEN** the menu offers Copy text only

### Requirement: Reaction and selection entries in the context menu
A sent, non-deleted message SHALL also show the reaction row (message-reactions) above the other entries and, with at least one reaction, «Кто отреагировал» (reaction-list), and in a chat SHALL offer «Выбрать» (message-selection). A message of a thread SHALL NOT offer «Выбрать».

#### Scenario: Message with reactions
- **WHEN** the user right-clicks a sent message that has reactions
- **THEN** the menu also offers «Кто отреагировал»

#### Scenario: Message without reactions
- **WHEN** the user right-clicks a sent message that has no reactions
- **THEN** the menu does not offer «Кто отреагировал»

#### Scenario: Reply in a thread
- **WHEN** the user right-clicks a sent reply in the thread view
- **THEN** the menu offers the reaction row and Reply, and offers neither «Выбрать» nor «Обсудить»

### Requirement: Context menu with a selection inside the message
When a text selection lies inside the message's text, the menu SHALL offer «Цитировать» (message-quotes) before Reply, and Copy text SHALL read «Скопировать выделенное» and copy the selected text only.

#### Scenario: Selection inside the message
- **WHEN** the user selects part of a message's text and right-clicks that message
- **THEN** the menu offers «Цитировать» before Reply, and «Скопировать выделенное» copies only the selected part

### Requirement: Context menu with a selection over several messages
When the selection covers several messages including the clicked one, Copy text SHALL read «Скопировать выделенное» and copy the selection, and «Цитировать» SHALL not be offered. Right-clicking a message outside the selection SHALL clear the selection.

#### Scenario: Selection over several messages
- **WHEN** the selection covers two messages and the user right-clicks one of them
- **THEN** the menu offers «Скопировать выделенное» for the whole selection and does not offer «Цитировать»

#### Scenario: Right-click outside the selection
- **WHEN** a selection exists and the user right-clicks a message that holds no part of it
- **THEN** the selection is cleared and the menu offers the entries for the clicked message as without a selection

### Requirement: Edit own message
Choosing Edit, or pressing Up in an empty composer, SHALL load the user's message into the composer under an edit bar; Enter SHALL save the new text, and Escape SHALL cancel without changes. Saving SHALL update the message in place with the edited marker and SHALL keep a reply a reply to the same message, with its quote when the quote is a fragment (message-quotes); a whole-message reply stays a reply without a quote text. Entering Edit mode SHALL clear a text selection.

#### Scenario: Save an edit
- **WHEN** the user edits their message and presses Enter
- **THEN** the message shows the new text and the edited marker, here and in other clients

#### Scenario: Edit a reply
- **WHEN** the user edits their reply to another message
- **THEN** the reply still answers that message, here and in other clients

#### Scenario: Edit a fragment reply
- **WHEN** the user edits their reply that quotes a fragment of another message
- **THEN** the reply keeps the same fragment as its quote, here and in other clients

#### Scenario: Up arrow
- **WHEN** the composer is empty and the user presses Up
- **THEN** the newest own sent message of the chat that can be edited opens for editing

#### Scenario: Cancel an edit
- **WHEN** the edit bar is shown and the user presses Escape
- **THEN** the message stays unchanged and the composer returns to the previous draft

### Requirement: Delete own message
Choosing Delete SHALL ask for confirmation; confirming SHALL delete the message for all chat members, replacing it with the deleted placeholder.

#### Scenario: Confirm deletion
- **WHEN** the user confirms deletion of their message
- **THEN** the message shows the deleted placeholder, here and in other clients

#### Scenario: Cancel deletion
- **WHEN** the user cancels the confirmation
- **THEN** the message stays

### Requirement: Failed edits and deletions
When the server rejects an edit or deletion, the message SHALL keep its previous state and the client SHALL show the reason.

#### Scenario: Rejected edit
- **WHEN** the server refuses an edit
- **THEN** the message keeps its old text and an error with the reason is shown
