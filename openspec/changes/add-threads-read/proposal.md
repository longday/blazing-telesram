# Proposal: add-threads-read

## Why

The official web client has a «Треды» entry in the sidebar: a list of the threads the user takes part in, each opening as its own conversation under a message of some chat. This client shows none of it. A thread message that arrives is stored under an id no chat row owns and is never shown, and a message that has replies looks like any other. Threads are the one item of roadmap 3 (reactions, importance, pins, mentions, forwarding, threads) still open; the earlier research ruled them a separate change because they need their own model, cache keys, navigation and live state (GitHub issue #46, `add-message-reactions` research, mockup `docs/mockups/2-threads.svg`).

The research of this change (`research.md`) shows that a thread **is a chat on the wire** (its id is derived from the parent chat and the parent message's timestamp) and that the read side needs one new list request and no new method, while join/leave and the first reply are writes the repository does not represent at all. So the change is split on that line, as issue #46 asks: the read side now, the write side only after the read side is verified.

## What Changes

- **Thread list.** A «Треды» entry above the chat filters of the sidebar, with the number of unmuted threads that have unread replies. It opens the list of the account's threads as the server returns them (300 entries in every answer of the research, 302 once; a response of 300 or more entries is not known to be the whole list and prunes nothing): parent chat name, time of the last reply, parent author and text, reply count, an unread mark, a «Непрочитанные» filter, empty and error states. It works from the cache offline.
- **Thread view, read only.** Opening a thread shows its parent message and its replies oldest to newest, older pages on scroll, the same message rendering as a chat. The composer is replaced by a notice; no message of a thread can be written to, reacted to, marked read or left from this change.
- **Live updates.** A reply that arrives (push) appears in the open thread and moves the row, the reply count and the unread mark in the list; edits and deletions apply; a reconnect refreshes the list and the open thread.
- **Reply count on a message.** A message that has a thread shows «N ответов» in its chat and opens the thread (unit B, after the list and the view are on `main`).
- **Cache.** Thread rows get their own table; thread messages are stored under the thread's id in the existing `messages` table; nothing a thread owns enters the `chats` table, the chat list, the Dock badge, notifications or search of chats.
- **Wire.** Two new `ReadRequest` variants (the thread list and the batch of parent messages, both the socket method `history`), thread history through the existing `History` request, the pure functions that derive and parse a thread id, `bt-probe threads`. `ALLOWED_METHODS` does not change. The list is one full read: the live research found `MinTimestamp` and the web client's resync flags inert, so a refresh is the same read.
- **Not in this change (follow-up `add-threads-write`, gated on G1 in `tasks.md`):** subscribe/unsubscribe (`join_to_thread`, `leave_thread`), the first reply and later replies, the read marker of a thread, reactions and edits inside a thread, thread notifications, mentions marks, search in a thread, a thread panel next to the chat (the mockup's right column).

## Capabilities

### New Capabilities
- `threads`: the thread list, the read-only thread view, unread state of threads, and the reply count of a message with a thread.

### Modified Capabilities
- `chat-list`: ADDED «Треды» entry above the filters; ADDED threads stay out of the chat list.
- `live-updates`: ADDED thread messages and thread state apply live.
- `offline-cache`: ADDED threads are cached and readable offline, with the account.

## Impact

- `crates/yandex-proto`: `wire.rs`, `client.rs`, `tests/wire_fixtures.rs` and new sanitised fixtures (`request.rs` and `bin/bt-probe.rs` are done in unit P; `xiva.rs` only in task 3.7b, if 3.7 (e) observes the state-sync push).
- `crates/chat-core`: `model.rs`, `backend.rs`, `cache.rs` (migration 3; `replace_chats` keeps thread history), `client.rs` (engine classification of thread ids, thread commands and events), `fixtures.rs`.
- `crates/desktop`: `yandex_backend.rs`, `store.rs`, `desktop.rs` (sidebar entry, thread mode), new `threads.rs` (list and view), `desktop/composer.rs` and `timeline.rs` (the read-only guard at dispatch and at the controls; later the reply count, unit B), `format.rs`, `main.rs` (module line), `tests.rs`.
- No new dependency. No write request is added; the write guard and the closed write sets stay as they are.
- Live work is reads only on the signed-in account (tasks 2.1, 2.1b and 2.2 are done, 2.3 was skipped; 3.7, 4.4 remain); the one second-party step (a reply by the web client in a thread) needs the user's approval (3.7).

## Open questions after the live research (task 2.4)

`research.md` R4 (Q1-Q10) stays as written; `design.md` records where the live reads changed an answer (Q3: the number excludes muted threads; Q9: the mention field is not parsed). What the evidence cannot settle is listed here; none of it blocks unit A, and the user's own part is the comparison with the web client in 3.7 (a) and the approved reply in 3.7 (e).

- **Q7 (derived thread ids, unit B).** Radix 10, `100 + N`, is untested: no thread of a namespace the web client refuses and no message without a thread was reachable. Unit B opens a thread by the id it derives and falls back to listed threads only if the server rejects it (4.4).
- **Q11 (`Limit` on the list).** `Limit` is the number of messages each list entry carries inline (with 1 every observed `Messages` array had length one, with 50 an entry carried up to 50) and does not bound the entries. Which end of the thread those messages come from (newest or oldest) was not read, so «a row's last message without a history read» is **not** a contract of this change: no 3.x task sets `Limit`, the app sends `Limit:0`. If a later change wants it, the first step is a probe-internal check (the single inline message's `TimestampMcs` equals the newest `TimestampMcs` of that thread's history: yes or no and counts only); nothing here depends on it.
- **Q12 (is 300 the server's limit).** Not proven, and not a hard cap: the same count in 37 answers whatever the request (the chat list of the account has 118), then 302 in the app check (3.7). Decided: `complete` needs fewer than 300 entries and no skipped entry, dropped row or failed lookup; a response of 300 or more entries never prunes, so a thread deleted on the server may keep a stale row for such an account. The user's comparison of the web client's thread count with the app's (3.7 (a)) verifies one snapshot only and does not alone enable pruning.
- **Q13 (absent `Muted`).** Read as not muted, the rule the chat-list parser already applies; no read paired a missing key with a known unmuted thread. The spec states the rule; 3.7 (a) compares the sidebar number with the web client's.
- **Q14 (not observed).** Whether every list entry carries the parent inline (a row without it is looked up, and may end with no parent); a thread with more replies than one page at a limit above 1; a thread without replies; a parent in a hidden namespace; whether a message in a chat's own history carries `ThreadState` (unit B, first seen by 4.4); whether the reply count equals the number of replies shown (3.7 (a)).
- **Q15 (push).** Task 2.3 was skipped: the shape of a thread state-sync push and whether replies to a listed thread that is not open arrive without a per-thread subscribe are not observed. 3.7 (e) with the user's approved reply is the only observation; 3.7b builds the `ThreadsChanged` chain only if it shows a shape.
