## MODIFIED Requirements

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
