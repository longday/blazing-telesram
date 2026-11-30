# Proposal: add-threads-read

## Why

The official web client has a «Треды» entry in the sidebar: a list of the threads the user takes part in, each opening as its own conversation under a message of some chat. This client shows none of it. A thread message that arrives is stored under an id no chat row owns and is never shown, and a message that has replies looks like any other. Threads are the one item of roadmap 3 (reactions, importance, pins, mentions, forwarding, threads) still open; the earlier research ruled them a separate change because they need their own model, cache keys, navigation and live state (GitHub issue #46, `add-message-reactions` research, mockup `docs/mockups/2-threads.svg`).

The research of this change (`research.md`) shows that a thread **is a chat on the wire** (its id is derived from the parent chat and the parent message's timestamp) and that the read side needs one new list request and no new method, while join/leave and the first reply are writes the repository does not represent at all. So the change is split on that line, as issue #46 asks: the read side now, the write side only after the read side is verified.

## What Changes

- **Thread list.** A «Треды» entry above the chat filters of the sidebar, with the number of threads that have unread replies. It opens the list of the account's threads: parent chat name, time of the last reply, parent author and text, reply count, an unread mark, a «Непрочитанные» filter, empty and error states. It works from the cache offline.
- **Thread view, read only.** Opening a thread shows its parent message and its replies oldest to newest, older pages on scroll, the same message rendering as a chat. The composer is replaced by a notice; no message of a thread can be written to, reacted to, marked read or left from this change.
- **Live updates.** A reply that arrives (push) appears in the open thread and moves the row, the reply count and the unread mark in the list; edits and deletions apply; a reconnect refreshes the list and the open thread.
- **Reply count on a message.** A message that has a thread shows «N ответов» in its chat and opens the thread (unit B, after the list and the view are on `main`).
- **Cache.** Thread rows get their own table; thread messages are stored under the thread's id in the existing `messages` table; nothing a thread owns enters the `chats` table, the chat list, the Dock badge, notifications or search of chats.
- **Wire.** Two new `ReadRequest` variants (the thread list and the batch of parent messages, both the socket method `history`), thread history through the existing `History` request, the pure functions that derive and parse a thread id, `bt-probe threads`. `ALLOWED_METHODS` does not change.
- **Not in this change (follow-up `add-threads-write`, gated on G1 in `tasks.md`):** subscribe/unsubscribe (`join_to_thread`, `leave_thread`), the first reply and later replies, the read marker of a thread, reactions and edits inside a thread, thread notifications, mentions marks, search in a thread, a thread panel next to the chat (the mockup's right column).

## Capabilities

### New Capabilities
- `threads`: the thread list, the read-only thread view, unread state of threads, and the reply count of a message with a thread.

### Modified Capabilities
- `chat-list`: ADDED «Треды» entry above the filters; ADDED threads stay out of the chat list.
- `live-updates`: ADDED thread messages and thread state apply live.
- `offline-cache`: ADDED threads are cached and readable offline, with the account.

## Impact

- `crates/yandex-proto`: `request.rs`, `wire.rs`, `client.rs`, `xiva.rs` (only if the thread state-sync push is built), `bin/bt-probe.rs`, `tests/wire_fixtures.rs` and new sanitised fixtures.
- `crates/chat-core`: `model.rs`, `backend.rs`, `cache.rs` (migration 3; `replace_chats` keeps thread history), `client.rs` (engine classification of thread ids, thread commands and events), `fixtures.rs`.
- `crates/desktop`: `yandex_backend.rs`, `store.rs`, `desktop.rs` (sidebar entry, thread mode), new `threads.rs` (list and view), `desktop/composer.rs` and `timeline.rs` (the read-only guard at dispatch and at the controls; later the reply count, unit B), `format.rs`, `main.rs` (module line), `tests.rs`.
- No new dependency. No write request is added; the write guard and the closed write sets stay as they are.
- Live work is reads only on the signed-in account (tasks 2.1-2.3, 3.7, 4.4); the one second-party step (a reply by the web client in a thread) needs the user's approval (3.7).
