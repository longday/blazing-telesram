# Design: add-threads-read

## Context

Facts are in `research.md` (R1 repository, R2 web client). The ones that shape the design: a thread is a chat on the wire with an id derived from the parent chat and the parent message's timestamp (R2.8); the list of the user's threads is one `history{Threads:true, Limit:0}` call (R2.5); a thread's history is the ordinary `history` with that id (R2.9); a reply arrives as an ordinary push whose chat id is the thread id (R2.12); the repository has no thread type, and a thread chat inside the chat-list code would be shown as a group, counted in the Dock badge and announced (R1.7, R1.10).

Constraints: read side only (issue #46 acceptance: no write before the read side is verified); the closed read allowlist and the write guard stay as they are; the repo is public (fixtures are synthetic); response shapes are verified by live reads before the code that parses them (tasks 2.1, 2.2).

## Goals / Non-Goals

Goals: list the user's threads; open one read-only with live updates; cache and offline behaviour; reply count on a message with a thread; keep threads out of every chat-shaped feature.

Non-Goals (follow-up `add-threads-write`, gate G1): subscribe/unsubscribe, replies, read marker, reactions and edits in a thread, notifications, mention marks, search in a thread, right-panel layout.

## Decisions

### D1. A thread is its own entity, never a `ChatSummary`

`ThreadId(String)` holds the full server id. `ThreadRef { parent: ChatId, parent_ts: MessageTs }` is parsed from it by a pure function `parse_thread_id(&str) -> Option<ThreadRef>` (the pattern of R2.8, N in radix 10, private form `110/0/<pair>_<ts>`); the reverse `thread_id_of(parent, ts) -> Option<ThreadId>` serves unit B. Both live in `chat-core` `model.rs`, because the engine classifies ids at the live seam and `yandex-proto` and `chat-core` do not depend on each other (`desktop` maps between them); `yandex-proto` hands the id over as a string and holds no thread-id pattern.

`ThreadSummary { id, parent_chat, parent_chat_title, parent: Option<Message>, replies: u32, unread: u32, last_ts, last_seen_seq }`. `parent_chat_title` and `parent` are denormalised into the row so the list draws offline and without the parent chat being loaded.

Why not a new `ChatKind::Thread` in `ChatSummary`: `ChatKind` is matched exhaustively across the core and the desktop (filters, rows, alerts, the Dock badge total, search, the new-chat dialog's people). A thread row there would need an arm in every one of them, and the wrong default (a group) is silent. A separate type makes the compiler list the places and makes "threads never leak" a property of the type, not of 20 conditions.

Why not a history mode on a chat (`History{thread: Option<..>}`): the parent chat's history range, `chat_state.history_start` and gap logic describe the chat; a thread's messages have their own range and their own `LastSeqNo`. The earlier research already ruled this out.

### D2. Cache: one new table, messages under the thread id

Migration 3 adds `threads(id TEXT PRIMARY KEY, last_ts INTEGER, json TEXT NOT NULL)`; the `Cache` gets `upsert_thread`, `replace_threads`, `threads()` (ordered by `last_ts` descending), `thread(id)`, `delete_thread`. Thread messages go into the existing `messages` table with `chat` = the thread id and use `chat_state` for the loaded range, so the history engine (`store_chunk`, gap rules, ledger of live changes) is reused unchanged: the PK `(chat, ts)` cannot collide with a chat. The parent message is **not** written into the parent chat's rows (Q8). Account sign-out removes the cache file as it does today, so threads go with it. Outbox and drafts are untouched (no write).

**Pruning keeps thread history.** Today `Cache::replace_chats` (called by `handle_connected` on every online start) deletes the `messages` and `chat_state` rows of every chat id that is not in the new chat list. Thread ids are never in the chat list, so without a change the first online start after a restart would wipe all cached thread history. `replace_chats` therefore prunes only rows whose chat id is not a thread id (`is_thread_id`, applied in Rust to the distinct chat ids of the two tables) and leaves thread-owned rows alone. Thread history is pruned in one place: `replace_threads(list)`, called only for a `ThreadList` that is **complete**; it deletes the row, the messages and the `chat_state` of a listed thread that the list no longer holds (the user left it), except the thread open at that moment. **Completeness travels with the result:** a successful request is not a complete snapshot if one entry failed to parse or map (the parser skips a malformed entry and counts it, as the chat-list parser does), or if it was requested with `min_timestamp` (a partial page by design). `Backend::threads` therefore returns `ThreadList { rows, complete }`, and an incomplete list is merged by id and deletes nothing, so one unreadable row can never delete a cached thread and its history. History of a thread opened from a message but never listed (unit B) has no row and stays until the cache is dropped; the cost is bounded by what the user opened.

### D3. Wire: two read variants, one reused

`ReadRequest::ThreadList { min_timestamp: Option<i64>, drop_parent: bool }` and `ReadRequest::ThreadParents { threads: Vec<String> }`, both `Route::Socket`, method `history`; bodies per R2.5-R2.6: `MinTimestamp` is present only when `min_timestamp` is `Some`, `MessageDataFilter.DropThreadParentMessage` is `drop_parent` (the web client sends the value of its lazy-parents flag, so both values are legal and task 2.1 compares them; the app uses the value 2.4 freezes). `History{chat, before, limit}` is reused for a thread's pages (`before` is the `MaxTimestamp` paging cursor, `limit` the page size), so 2.2 can page with the existing fields. **Invariant:** threads adds and removes no method name of `ALLOWED_METHODS` relative to the integration baseline the unit is cut from (the lists of the sibling changes, which add `get_buckets`, `get_media_messages`, `get_chats_info`, are not this change's to pin); the test is "the set before equals the set after", not a count. New wire types `WireThread` (chat entry of the thread list with `LastTsMcs`, `HistoryStartTsMcs`, `LastSeqNo`, `LastSeenByMeSeqNo`, `MentionTsMcs` kept) and `WireMessage.thread_state: Option<WireThreadState>` (reply count and last-seen of a message's thread; used by unit B). The exact field set is frozen by task 2.4 before 3.1 starts. `bt-probe threads [--keys] [--min-ts <us>] [--drop-parent]` and `bt-probe thread-history <id> [--before <us>] [--limit <n>] [--keys]` print key paths and value kinds only, like the earlier probes.

### D4. Engine: classify at the live seam, keep threads out of chat paths

At `handle_live(MessageUpserted)` and the history path the engine asks `is_thread(&chat_id)` (one cheap prefix test; `parse_thread_id` when it must know the parent):

- the message is stored (D2) and emitted as `ClientEvent::ThreadMessage { thread, message }` instead of `MessageUpserted`;
- it never reaches `update_preview` and never produces `Incoming` (Q4);
- for a thread in the cache: **persistence and arrival accounting are two steps.** Persisting a message (live, history, echo, edit, replay) never touches the row's counts. Only a genuinely new live reply counts: another author's or the account's own message that was not in the cache (`was_cached` false, the test `is_arrival` uses), is not an edit and not a deletion, arrives outside the reconnect recovery hold, and is newer than the row's `last_ts`. For such a reply `replies` becomes `max(replies, seq)` when the message carries a sequence number (else `replies + 1`), `unread` is recomputed from the same numbers (`replies - last_seen_seq`, floored at 0) for another author's reply and left alone for the account's own, `last_ts` rises, and `ClientEvent::ThreadUpdated` follows. A reply delivered twice, an edit, a page of history (also a reopened thread or an overlapping page), a late reply older than `last_ts` and a replay of changes recorded during a history request all leave the counts as they are; the next server list (`LastSeqNo`, `LastSeenByMeSeqNo`, `LastTsMcs`) replaces the local numbers whatever they were;
- for a thread not in the cache (the user was added elsewhere): the engine schedules one thread-list refresh instead of guessing a row;
- a deletion or edit applies to the stored message like in a chat.

Commands: `Command::LoadThreads` (cache first, then the server list; merges rows by id and drops rows only when the `ThreadList` is `complete`, never on an incomplete, `min_timestamp` or failed answer), `Command::OpenThread(ThreadId)` and the existing `LoadHistory`/older-page commands for the thread's chat id (so no new paging code). **`ClientEvent::Threads` always carries the full list as the cache holds it after the merge or prune, ordered by `last_ts`, never the bare answer**: the event has no completeness flag and the store replaces its list with it, so a partial answer must not remove a cached thread from the visible list. `Reconnected` refreshes the list with `MinTimestamp` = newest known `last_ts` + 1 (R2.7), a merge-only refresh, and reloads the open thread's newest page through the same history path as a chat does after reconnect. The unread number for a row: `max(parent reply count, thread last_seq) - last_seen_seq`, floored at 0 (R2.11).

`Backend` gets one method, `threads(min_timestamp)`, returning `ThreadList { rows: Vec<ThreadSummary>, complete: bool }` (`complete` as in D2); `thread_parents` is **not** on the trait: the desktop adapter calls `Client::thread_parents` itself when the list answer carries no parents (and resolves parent chat titles from its chat cache; a row it had to drop makes the list incomplete). The fake backend in `fixtures.rs` implements `threads` with scripted data, including an incomplete list; history is unchanged.

### D5. Desktop: a mode of the sidebar, a mode of the main area

`store.rs` holds `ThreadsState { loaded, rows: Vec<ThreadSummary>, unread_total, error }` and a `Timeline` per thread id (the existing `Timeline` type; the store's timeline map is keyed by an id string, so a thread id fits). `ThreadFilter {All, Unread}` is separate from `ChatFilter` so the chat filter enum stays total over `ChatKind`.

`desktop.rs`: the sidebar gets one entry row «Треды» (badge = threads with `unread > 0`, hidden at 0) between the search row and the pills; clicking it sets `sidebar_mode = Threads`, which replaces the pills and the chat list by the thread list (header «Треды» with a back arrow, the «Непрочитанные» toggle, rows, empty/error states); selecting a row sets `open = Thread(id)`; the main area then draws the thread view: header «Тред · <parent chat> · N ответов» and a close control, the parent message as the first row, replies below, and in place of the composer a one-line notice that replies in threads are not available yet. The thread view reuses the timeline renderer; message menus in it offer only the read actions (copy); reactions, reply, edit, delete, forward, pin are not offered. The row layout follows `docs/mockups/2-threads.svg` (parent chat name and time; parent author and text; «💬 N ответов»); the bell and search icons of its header are not drawn (follow-up). `format.rs` gets `replies_label(n)` (1 ответ, 2-4 ответа, 5+ ответов, 11-14 ответов, 21 ответ).

**Read-only is enforced at dispatch, not only at the controls.** The reaction chips of `timeline.rs` call `Desktop::toggle_reaction` directly and every write action (send, reply, reaction, delete, and the edit, forward, pin and important entries of the message menu) is dispatched in `desktop/composer.rs`. Hiding menu entries alone would leave the chips and any shortcut live. So the thread view carries a `read_only` flag; each write entry point in `composer.rs` returns at once for a thread's message (no command, no state change), and `timeline.rs` draws the chips and menu without write handlers in that view. Both files belong to task 3.4 (unit A), before unit B touches `timeline.rs`.

Closing a thread returns to the thread list (sidebar mode kept); the back arrow returns to the chat list. The search field filters thread rows by parent chat name, parent author and parent text locally, like the chat list.

### D6. Live and offline behaviour

Offline: the entry, the list and any thread opened before are served from the cache; the list refresh and older pages report the same offline state the chat list uses; nothing is requested. Online: list refresh on entering the list (cache shown first), on `Reconnected`, and on the state-sync events if tasks 2.3 or 3.7 show they reach the push channel. That route is one chain, owned end to end by a task (3.1 or 3.7b, see `tasks.md`): the decoder's `PushEvent::ThreadsChanged` (and its arm in `push_kind` in `xiva.rs`, which matches `PushEvent` exhaustively), the adapter's dispatch in `yandex_backend.rs`, `LiveEvent::ThreadsChanged` in `backend.rs`, and the engine's one list refresh in `client.rs`. Until the live shape is known, the refresh on entering the list and the schedule of D4 cover additions, and removals show on the next refresh.

### D7. Reply count on a message (unit B)

`Message` gets `thread: Option<ThreadBrief { replies: u32, last_seen_seq: i64 }>` from `ServerMessageInfo.ThreadState`, serde-defaulted so old cache rows still load. The timeline draws a «N ответов» chip under such a message; a click opens the thread through `thread_id_of`; if the thread is not in the list it opens read-only all the same (Q7). Live: a thread reply bumps the count of the cached parent message (R2.12) and emits the normal message-changed event for it.

### D8. Privacy

Thread text is message content: not logged at info or above (same rule as chats), probe output is key paths and value kinds, fixtures are synthetic (generated ids, invented text), never copied from an account.

## Risks / Trade-offs

- The shape of the thread list is from the bundle and notes, not from this account. Mitigation: tasks 2.1/2.2 are reads that gate the parsing tasks; red-first tests use fixtures built from the captured key paths.
- Thread replies may need a per-thread `subscribe` to arrive live (R3.5). Mitigation: the engine's `watch` already exists for the open chat; for the open thread it is called with the thread id (same call, one more id); if replies for listed-but-unopened threads do not arrive, the list is refreshed on entering and on reconnect, and the spec for live updates is worded for "arrives", not "always arrives".
- A thread id of a namespace the web client refuses (radix-2 quirk) may be rejected by the server (Q7). Mitigation: unit B has a live check (2.2, 4.4) and a fallback, and the list path is unaffected because it takes ids from the server.
- The read-only view of an unread thread never clears its mark here (Q2). Accepted and stated in the spec; cleared by the write change.
- `Incoming` suppression changes today's behaviour for thread ids only (today: no visible effect, R1.10), so no user-visible regression.
