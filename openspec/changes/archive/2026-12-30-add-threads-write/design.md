# Design

## Context

A thread is addressed by its own id, derived from the parent chat and message (`model.rs`). The engine keeps its replies under that id and its row in the `threads` table; the UI shows it in the place of a chat. The wire facts and the open live questions are in `research.md`.

## Goals / Non-Goals

**Goals:** answer, react, edit, delete, read, follow and start threads with the code a chat already uses; every write is a direct user action and obeys `BT_WRITE_ONLY_CHAT`.

**Non-Goals:** the list in `proposal.md`.

## Decisions

**D1. A thread id goes through the existing write path.** `SendText`, `Edit`, `Delete`, `Reaction` and `Seen` take the thread id as the chat. Alternative: separate thread requests. Rejected: same wire form, twice the code.

**D2. Existing events carry a thread id; an own reply is counted once also across a reconnect.** The store already routes the chat events of a thread id to its timeline (R3), so none is added. Chat side effects (preview, chat row, incoming notification) never run for a thread id. The send reply carries the new message's `SeqNo`, so confirmation, echo, push and history name one reply by the same pair. Per thread the engine keeps the highest pair it has seen in this session; an answer requested before that is merged by maximum, a later one replaces it. A first version kept a ledger of replies and corrected counts afterwards; two reviews found ordering holes in it, so it was dropped.

**D3. The parent row stays read only.** The timeline context keeps "this is a thread" (rendering with author and avatar, no selection) apart from "this row may not be changed" (the parent only). An edit there would target the parent chat, not the thread; the user can do it in the chat. Alternative: full actions on the parent. Deferred: two write targets in one view.

**D4. Pending replies sort after the thread row's `last_ts` too.** `next_local_ts` uses the thread row where a chat uses its chat row.

**D5. The read report updates the thread row.** `mark_read` for a thread id keeps the reported number as a floor **in memory** and shows `unread` as the reply count minus the greater of the floor and the server's number, never below zero. So a report of reply 7 of 10 leaves 3 unread and the mark; only the newest reply clears it; the cached `last_seen_seq` stays the server's. Applying a server list uses the greater of the server's number and the floor. The floor is dropped once the server's number reaches it or the report is rejected. As for a chat, an offline report is lost on restart, and then the thread is unread again, which is the truth on the server. Persisting the floor was rejected: a lost report would hide an unread thread for good.

**D6. Join and leave are `ManageRequest` variants.** They are attempted once and never queued. `RegistryClient::manage` has no write guard, so `YandexBackend` and `bt-probe` each check the exact thread id before the call, each with a refusal test. After success the list is refreshed; no row is removed locally.

**D7. The control follows the thread list** (the user's decision, 2026-12-30). A thread in the last list the server answered with is followed; any other is not, and offers «Подписаться на тред» with a refusal shown. Until the server's list was read there is no control, nor in a thread nobody has answered in. No read returns the relation of an unlisted thread (L0), and L4 showed that leaving removes a thread from the list and joining brings it back. Accepted risk: a followed thread the answer lacks (truncated or unreadable entry) offers to subscribe. A change the server took outweighs every list asked for within 5 s of it: the live check showed the server still listing a thread right after it took the leave. An unfollowed thread's row is removed at once, because an answer of 300 rows or more never counts as complete and removes nothing; its replies stay while its view is open. The list is read again 5 s after every answer to a change.

**D8. «Обсудить» derives the id and opens the view.** No request creates anything until the first reply. The view needs a state for "no thread yet" that is not «Ответов пока нет» of a loaded thread and not an error if the history read of a missing thread fails. The parent comes from the chat's cached message.

**D9. No client copy of the namespace restrictions.** The page config is server-tuned (R1.7). The entry is shown for every sent message whose thread id can be derived (`thread_id_of` returns one), and a refusal is shown on the failed reply. Alternative: hard-code the lists; rejected, they would go stale silently.

**D10. A thread sends no typing report.** `composer_event` skips it for a thread id.

## Risks / Trade-offs

- [A reply goes to the parent chat by mistake] → tests assert the chat id of every write from a thread view; the live check uses the guard with the thread id only.
- [A live test creates data other people see] → only the test group named by the user, one approval per write.
- [Seen marker on a thread moves the parent chat's read position] → L3 compares both positions before and after.
- [Replying subscribes the account silently] → L1 records it; if so, the control must follow after a reply.
- [A parent dropped by a history answer is not read again: accepted limit of `add-threads-read` D7] → unchanged here.

## Migration Plan

Units A, B, C, D in order, each merged on its own. Code that needs no live write may be prepared on the branch `threads/write-app` before its gate; it is merged into `main` only after the gate has passed. Rollback is a revert: the cache layout does not change.

## Decisions for the user

Answered on 2026-12-30: a thread outside the loaded list counts as not followed (D7). The alternative, no control there, was rejected by the user.

Accepted as recommended on 2026-12-30: the user was given the three recommended answers and then asked for autonomous work. Changing one changes the listed unit only.

1. Scope of unit A: replies with edit, delete and reactions (recommended), or replies alone.
2. Seeing a thread marks it read, as a chat does (recommended), or only an explicit «Отметить прочитанным» does (unit B).
3. «Обсудить» is offered everywhere and a refusal is shown (recommended), or only in private chats and groups (unit D).
