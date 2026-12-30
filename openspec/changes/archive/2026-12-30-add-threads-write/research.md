# Research

Read from the public web bundle on 2026-12-30, build **3.12.6** (earlier thread research used 3.7.5). Nothing was sent. sha256: `app.js` `575e6116687000db689376b513040bf8237fa67e330b3b72feb9b4a66e767a8d`, `ui.chunk.js` `9eb0bc4c2afad1d505933b8c03997ae58bc322fcc7c420cb5a786894b8e6314e`, `lang-ru.chunk.js` `04fc5e04743eb684c9e61ccbd36abfc988feca60a8f5938277a4da0428a9c33b`. "Code" is `main` at `c85a787`. Names only, no source is copied.

## R1. Wire

| # | Fact | Status |
|---|---|---|
| R1.1 | The thread id is derived as in 3.7.5 (`parse_thread_id` and its inverse in `model.rs` stay valid) | bundle |
| R1.2 | A reply is a `push` of `Plain` whose `ChatId` is the thread id; «Обсудить» makes no request, the first `Plain` creates the thread | protocol notes of `add-threads-read`, not seen live |
| R1.3 | The web client sends `SeenMarker` with the thread's own id, and only when the user is a member of the **parent** chat (the membership check uses `threadData.chatId`) | bundle; server effect not seen live |
| R1.4 | Subscribe and unsubscribe are registry calls `join_to_thread {thread_id}` and `leave_thread {thread_id}`; both answer `{chat_member}`, read as the user's relation to the thread | bundle |
| R1.5 | Socket events `you_added_to_thread` and `you_removed_from_thread` carry `thread_id` | bundle |
| R1.6 | The web client shows subscribe when the thread's relation holds the right `JOIN`, unsubscribe when it holds `LEAVE`. There is a separate right `WRITE_TO_THREAD` («Обсуждать сообщения»); where the web client applies it was not traced | bundle |
| R1.7 | Page config `threads.restrictions`: threads are on in private chats, off with robots, and otherwise allowed by namespace lists for groups and channels | page config; per-organisation validity unknown |

## R2. Russian strings of the web client

«Обсудить», «Начало обсуждения», «Ответ...», «Обсуждение недоступно», «Отписаться от треда», «Вы подписались на тред», «Вы отписались от треда», «Не удалось подписаться на тред», «Не удалось отписаться от треда», «Подпишитесь на тред, чтобы получать уведомления об ответах».

## R3. Code

- `WriteRequest` takes any chat id, and the write guard compares that id, so `BT_WRITE_ONLY_CHAT` can name a thread id.
- `MANAGE_METHODS` in `manage.rs` lists the registry writes; the read allowlist test forbids `join` and `leave` there, so the two calls belong to `manage.rs`.
- `confirm` turns an accepted send into a live upsert without a sequence number, and `thread_message` counts it; the later echo finds the message cached. If the echo comes first, `confirm` finds no outbox entry and stops. So an own reply is counted once in either order **while connected**.
- **Not during recovery.** After a reconnect the list refresh and the outbox start together (`client.rs:1375-1395`). While `incoming_hold` is set, `thread_message` does not count and `raise_parent` skips a reply without a sequence number; the later echo is already cached and repairs nothing. A list answer taken before the delivery leaves the count one short. History-based settlement (`settle_delivered`) has the same gap.
- `send`, `reject`, `retry` and the reaction overlay emit `MessageUpserted`, `PendingSettled` or `ReactionsChanged` with the thread id. The store routes them to the timeline of that id without needing a chat row (`store.rs:849-857`, `932`, `1415-1427`), so no new event is needed.
- `composer_event` sends `Typing` when the chat has no row (`composer.rs:344`). A thread never has one, so a composer in a thread would report typing on every edit.
- `read_only` of the timeline also selects the rendering with author and avatar, and turns off modifier-click selection (`timeline.rs:125-145`, `385-405`).
- The offline read report (`read_deferred`) is memory only.
- `RegistryClient::manage` has no write guard. The desktop guards pushes and creation in `yandex_backend.rs`, the probe in `bt-probe.rs`.
- `next_local_ts` looks at cached messages, the chat row and the outbox. A thread has no chat row; an unopened thread with a newer server reply than the local clock would order a pending reply too early.
- `mark_read` clears `unread` on a chat row only; a thread row has its own `unread` and `last_seen_seq`.
- Read-only gates: `composer.rs` (`enter_chat`, `begin_reply`, `start_edit`, `toggle_reaction`, `run_menu_action`, `confirm_delete`, `check_read`), `timeline.rs` (`read_only`), `desktop.rs` (context of the timeline).

## R4. What only a live write can answer

| # | Question | Gates |
|---|---|---|
| L1 | Is a `Plain` to an existing thread accepted, and what do the reply, its echo and the thread list entry hold? Does replying subscribe the account? | A |
| L2 | Do edit, delete and reaction on a reply work with the thread id? | A |
| L3 | Does `SeenMarker` with a thread id move `LastSeenByMeSeqNo`, and does the web client show the thread as read? | B |
| L4 | What do `join_to_thread` and `leave_thread` answer, and does the thread leave and re-enter the list? | C |
| L5 | Does the first `Plain` create the thread? | D |

The server's answer where threads are not allowed stays unknown: it would take a write in a chat that forbids them. The refusal path is covered by tests with a rejected send.

### Live writes (2026-12-30, approved by the user, in the test group only)

- **L1:** accepted. The answer carries `SeqNo`, and the echo has the same timestamp and `SeqNo`. The thread's read position moves to the own reply; the parent chat's does not.
- **L2:** edit, reaction, its removal and delete work with the thread id, and their pushes arrive under it. A delete does **not** lower the thread's last number or its reply count; the row stays as deleted.
- **L3:** `SeenMarker` with `SeqNo` 3 of 4 moves the thread's read position to 3 and leaves 1 unread; the parent chat is unchanged.
- **L4:** `leave_thread` answers with the rights `join` and not `leave`, and the thread leaves the list; its history stays readable. `join_to_thread` answers the reverse, and the thread is back in the list with its read position. So here the list is the set of followed threads. From the app: a list read right after the accepted leave still held the thread; seconds later it did not. A second leave is refused.
- **L5:** the first `Plain` with a derived id creates the thread with `SeqNo` 1 and puts it into the author's list, so it subscribes the author.

Read only, no approval needed: **L0**, which existing read returns the account's relation (`JOIN`, `LEAVE`) to a thread, listed and unlisted. Static half (2026-12-30):

- A listed thread's entry has `MyRole.Rights`, an integer mask in the order of the bundle's right list: `join` bit 0, `leave` bit 1, `write` bit 3, `write_to_thread` bit 15.
- A thread's history answer has no `MyRole` (`add-threads-read` research-live R6), so an unlisted thread needs another read.
- The web client reads one chat with registry `get_chats_info {chat_id, supported_features, dont_fill_chat_members}` without CSRF; the relation carries `rights` as a list of names. The method is on this repository's allowlist, today only in its `common_with` form.
- Live half (2026-12-30, `bt-probe thread-rights`, reads only). All 308 entries of the thread list had `MyRole.Rights`; every mask had `leave` and none had `join`. So being in the list and being subscribed coincided for this account.
- Live: `get_chats_info` with a thread's id answered with the record of the **parent chat** (3 listed threads and 1 unlisted). Its `rights` is a list of names on the record itself, and it describes the chat, not the thread. Asked without `supported_features`; not tried with it.
- A missing thread (live, read only, 2026-12-30): the `history` read of a derived id that has no thread is answered `ok` with no messages.
- Outcome: the relation is known for a listed thread and, per the bundle, from the answer of `join_to_thread` or `leave_thread` (L4 checks it). No read found gives it for an unlisted thread. The user decided on 2026-12-30 to derive it from the list (design D7).
