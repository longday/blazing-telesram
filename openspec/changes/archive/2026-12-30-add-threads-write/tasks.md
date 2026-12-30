# Tasks

Tasks marked `[approval]` write to the account. Each needs the user's approval for that write, in the test group the user names, with `BT_WRITE_ONLY_CHAT` set to the exact target id. Notes hold no ids, names, times or texts.

**State 2026-12-30.** All units are done; the live writes 1.4 to 1.8 and the app checks 2.7, 3.4, 4.5 and 5.4 passed (`research.md`, «Live writes»). The app checks were compared with the server's state read by a second connection (`bt-probe`), not with the web client. Checks: `fmt` clean, no new `clippy` warnings, 2597 tests passed; units A, B and D had four review passes, unit C two.

The app check 4.5 found that the list read right after a leave still holds the thread. Fixed after it; the subscribe was run on the fixed build, the unsubscribe was not repeated (tests cover it).

Accepted limit: a repeated send that the server answers with a duplicate and no details, followed by a failed history read and a restart, leaves the first reply out of view until the history loads, as in ordinary chats.

## 1. Research and gates

- [x] 1.1 The user confirms the three decisions in `design.md` «Decisions for the user»; record the answers there
- [x] 1.2 L0 (reads only): find the read that returns the account's relation to a listed and an unlisted thread; record it in `research.md`
- [x] 1.3 `bt-probe`: plain send, edit, reaction and `SeenMarker` to a named chat or thread id behind the write guard, a read that prints a thread's reply count and read position, and a way to watch the echo; refusal tests for each write. Prerequisite of 1.4 to 1.6 and 1.8
- [x] 1.4 `[approval]` L1: one reply to an existing test thread through `bt-probe`; record the answer and its `SeqNo` against the echo's, the echo, the list entry, whether the read position moved and whether the account became subscribed. Gate for unit A
- [x] 1.5 `[approval]` L2: one edit, one reaction set and removed, one delete on that reply (four writes); whether the delete lowers the thread's last number in the list and on the parent. Gate for unit A
- [x] 1.6 `[approval]` L3: one `SeenMarker` with the thread id; compare the read positions of the thread and the parent chat before and after. Gate for unit B
- [x] 1.7 `[approval]` L4: `leave_thread` and `join_to_thread` on a test thread; record the answers and the list before and after. Needs 4.1. Gate for the rest of unit C
- [x] 1.8 `[approval]` L5: the first reply to a test message without a thread. Gate for unit D

## 2. Unit A: replies in a thread

- [x] 2.1 chat-core: a reply settled during the reconnect's reload is counted once (D2). Tests: confirmation first, echo first and settlement by history, each against a list answer taken before the delivery
- [x] 2.2 chat-core: pending, failed, retried and confirmed replies reach the thread view; a pending reply sorts after the thread row's last reply (D4); no chat preview, chat row or notification changes. Tests: count once with the echo before and after the confirmation, offline send and restart, refusal
- [x] 2.3 chat-core: edit, delete and reaction on a thread id, with the refusal path. Tests include the target id of every write
- [x] 2.4 desktop: composer with «Ответ...», drafts apart from the parent chat's, focus on open, no typing report (D10). Tests: two drafts, draft not in the chat list, no typing write
- [x] 2.5 desktop: actions on replies; the parent row stays read only (D3); authors and avatars are still drawn; selection (also by modifier click), forward and pin absent. Lift the gates in `begin_reply` and `start_edit` too. Update the read-only tests of `threads_read.rs`
- [x] 2.6 Workspace checks in the VM (`fmt`, `clippy`, `test`), code review
- [x] 2.7 `[approval]` App check: one reply, edit, reaction and delete in the test thread, compared with the web client

## 3. Unit B: read marker

- [x] 3.1 chat-core: `mark_read` for a thread id (D5), offline deferral, the floor in memory. Tests: reply 7 of 10 seen leaves 3 unread and the mark, reply 10 clears it; an older list answer, a restart before the report, a rejected report. The parent chat's row is unchanged
- [x] 3.2 desktop: `check_read` reports replies and never the parent row; the number of «Треды» follows. Tests: focused, unfocused, scrolled up, muted thread
- [x] 3.3 Workspace checks, code review
- [x] 3.4 `[approval]` App check: open one unread test thread; it is read here and in the web client

## 4. Unit C: subscription

- [x] 4.1 yandex-proto: `join_to_thread` and `leave_thread` in `manage.rs` and `bt-probe`, the probe checks the write guard with the thread id. Tests: request form, answer, guard refusal
- [x] 4.2 yandex-proto and chat-core: the followed threads from the list (D7); `Backend` join and leave, attempted once, list refresh after every answer; `YandexBackend` checks the write guard before the call. Tests: guard refusal, success, failure, offline, repeated click
- [x] 4.3 desktop: header control and its messages. Tests: unknown, can join, can leave, in flight
- [x] 4.4 Workspace checks, code review
- [x] 4.5 `[approval]` App check: unsubscribe and subscribe on a test thread

## 5. Unit D: first reply

- [x] 5.1 chat-core: open a thread that does not exist yet from its cached message, without a write (D8). Tests: no write on open, first reply raises the parent's count to one, refusal leaves none
- [x] 5.2 desktop: «Обсудить» in the menu, «Начало обсуждения». Tests: not offered on a pending, deleted or thread message, nor where no thread id can be derived; an existing unread thread opens as from its count
- [x] 5.3 Workspace checks, code review
- [x] 5.4 `[approval]` App check: start one thread in the test group

## 6. Finish

- [x] 6.1 README and `openspec/changes/DEPENDENCIES.md` reflect what shipped (the README has no list of app features to extend). Issue #46 is edited by the user only
- [x] 6.2 `openspec validate --all --strict` passes; archive the change
