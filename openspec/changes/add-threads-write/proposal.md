# Proposal

## Why

`add-threads-read` (archived 2026-12-30) shows threads but changes nothing: the thread view has a notice instead of the message field, opening a thread leaves it unread, and there is no way to follow or leave a thread. Issue #46 asks for the write side after the read side is verified, which it is. Today a user who wants to answer in a thread, or to clear its unread mark, has to open the web client.

## What Changes

- **Unit A, replies in an existing thread**: the composer, drafts, quotes, the offline outbox, edit, delete and reactions work in a thread as they do in a chat. The parent message shown at the top stays read only.
- **Unit B, read marker**: replies seen in the focused window are reported as read; the row's unread mark and the number of «Треды» follow.
- **Unit C, subscription**: «Подписаться на тред» / «Отписаться от треда» in the thread header.
- **Unit D, first reply**: «Обсудить» in the menu of a chat message opens an empty thread; the first reply creates it on the server. Opening it sends nothing.
- The requirement «Thread view is read only» is removed.

The units ship in this order and each can ship alone. Every unit is gated by approved live writes (tasks, group 1): the wire is known from the web bundle only.

## Non-goals

Notifications for thread replies; typing reports in a thread; mentions (#45); forwarding, pinning, importance and multi-message selection inside a thread; «Отметить непрочитанным»; muting a thread; search in a thread; the web client's right-panel layout; actions on the parent message from the thread view; threads of channels where the server does not allow them.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `threads`: read-only requirement removed; replies, actions on replies, read marking, subscription and first reply added.
- `live-updates`: opening a thread may now change its unread mark, through the read report only.
- `message-editing`: the message menu gains «Обсудить» in a chat and omits «Выбрать» in a thread.
- `message-sending`: thread writes join the list of user actions that may change server state.

## Impact

- `crates/yandex-proto`: `manage.rs` gains `join_to_thread` and `leave_thread`; `write.rs` needs no new form (a thread id is a `ChatId`).
- `crates/chat-core`: `client.rs` (pending replies, actions and read marks of a thread id), `Backend` trait (join, leave).
- `crates/desktop`: `composer.rs`, `timeline.rs`, `desktop.rs`, `store.rs` (the read-only gates), thread header, message menu.
- No new dependency. No cache schema change is expected: outbox, drafts and messages are keyed by chat id, and thread rows already keep the read position.
- Risk: replies are visible to other people and a thread cannot be removed once created. `BT_WRITE_ONLY_CHAT` guards pushes and creation separately today; join and leave need their own check.
