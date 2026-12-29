# Research: threads (static)

Static only: repository code and specs, the public web-client bundle fetched with cookie-less GETs, and a public protocol write-up. No account request was made; no account name, id or text appears here. Every item is marked:

- **[checked]** read in the code or the bundle (file, symbol or module given);
- **[notes]** stated by the protocol notes, not re-read in the bundle by this research;
- **not determined** needs a live read (tasks 2.1-2.3) or is an open question (Q1-Q10 below).

Bundle module ids and offsets belong to build 3.7.5 and are only a way to find the place again; they change with every build.

## R1. What the repository has today

| # | Fact | Evidence |
|---|------|----------|
| 1.1 | No code or spec knows threads. A search of `crates/`, `openspec/specs/`, `docs/`, `README.md` for `Threads`, `ThreadState`, `join_to_thread`, `leave_thread`, `thread_id` finds only an unrelated macOS notification-grouping call. **[checked]** | `crates/desktop/src/notifier.rs:322` (`setThreadIdentifier`) |
| 1.2 | The roadmap names threads as a separate change: «thread-scoped history (`Threads: true`, `ThreadState`), join/leave, cache keys, navigation, live thread state; a separate model, not a history mode». **[checked]** | `openspec/changes/archive/2026-11-26-add-message-reactions/proposal.md:52`; its `research.md` §Треды recommends "a separate thread context" and records that the shapes were never verified locally |
| 1.3 | The first client removed the demo thread panel and disabled thread reply inputs. **[checked]** | archived `add-read-only-client` design |
| 1.4 | Mockup of the target: sidebar entry «🧵 Треды» with a badge, list header «Треды» with a «Непрочитанные» toggle, rows (parent chat name and time, parent author and text, «💬 N ответов»), a right panel «Тред · chat · N ответов» with the parent message, replies, header icons 🔔 🔍 ✕, composer «Ответить в треде…». The mockup shows a 72 px rail, a list column and a right panel; this app has a sidebar and a timeline (Q1). **[checked]** | `docs/mockups/2-threads.svg` |
| 1.5 | Read allowlist is eight socket/registry method names; none is thread specific because the thread list is a `history` call. `join_to_thread` / `leave_thread` are absent, and both names contain the markers `join` / `leave` that the allowlist test treats as mutating, so they could only enter through the separate `MANAGE_METHODS` set. **[checked]** | `crates/yandex-proto/src/request.rs` `ALLOWED_METHODS` and the test `allowlist_has_no_mutating_or_presence_methods` (`MUTATING_MARKERS`, lines ~378-463); `crates/yandex-proto/src/manage.rs:5` (`MANAGE_METHODS` disjoint from `ALLOWED_METHODS`) |
| 1.6 | `ReadRequest::ChatList` sends `{Limit:1, ChatDataFilter:{}}` (no `Threads` key); `ReadRequest::History{chat,before,limit}` sends `{ChatId, Limit, MaxTimestamp?}`. A thread's history therefore already fits `History` once `chat` is the thread's id. **[checked]** | `crates/yandex-proto/src/request.rs` `ReadRequest`, `body` |
| 1.7 | `WireMessage` has no `ThreadState` field; `WireChat` carries `LastTsMcs`, unread (`LastSeqNo - LastSeenByMeSeqNo`) and a `raw` copy; `WireChatKind` is Private/Group/Channel only. `parse_chat` takes a chat whose `namespace_of(id) == 1` for a channel and everything else for a group, so a thread chat that ever appeared in the chat-list answer would be shown as a **group**. The `ChatList` filter drops hidden namespaces `[5, 15]`. **[checked]** | `crates/yandex-proto/src/wire.rs`: `WireMessage` (~l.278), `WireChat` (~l.300), `WireChatKind` (~l.36), `parse_chat` (~l.822), `namespace_of` (~l.441), hidden namespaces (~l.17) |
| 1.8 | `namespace_of` already reads the leading numeric segment: a unit test uses `"100/0/abc_1784"` as namespace 100. A thread id has exactly that shape. **[checked]** | `wire.rs` test near l.1301 |
| 1.9 | Push decoding: `PushEvent` has MessageUpserted, MessageDeleted, ChatChanged, PinChanged, Typing, Reaction, Ignored. A PLAIN push is decoded without looking at its chat id, so a thread reply decodes as an ordinary `MessageUpserted` whose `chat` is the thread id. `StateSync` is decoded only when it carries a string `ChatId`; the thread state-sync events of the web client (R2.9) name `thread_id`, so they would fall into `Ignored`. **[checked]** (decoding); the live key names of `StateSync` for threads **not determined** | `wire.rs` `decode_push` (~l.1171-1267) |
| 1.10 | What the engine does today with such a reply: `handle_live(MessageUpserted)` writes the message into the `messages` table under the thread id, emits `ClientEvent::MessageUpserted`, and, because no chat row exists, `row_last` is `None` and `is_arrival` is true, so `ClientEvent::Incoming` is emitted. `update_preview` returns at once for an unknown chat. The desktop store forwards `Incoming` as `StoreEvent::Incoming`; `Alerts` keeps an arrival for a chat the list does not know in `pending` until a chat row arrives, which for a thread never happens, so no notification is shown. **[checked]** (code reading); whether the account's stream delivers thread replies at all **not determined** | `crates/chat-core/src/client.rs:1301-1352` (`handle_live`), `:538` (`is_arrival`), `:1579` (`update_preview`); `crates/desktop/src/store.rs:485`; `crates/desktop/src/alerts.rs:180` (`decide`), `:211` (`Pending`) |
| 1.11 | Cache: tables `chats(id, pinned_rank, last_ts, json)`, `messages(chat, ts, json)` primary key `(chat, ts)`, `chat_state(chat, history_start)`, `media`, `outbox`, `drafts`; migrations are an ordered list applied by `PRAGMA user_version`, two exist. Messages are keyed by an opaque chat id string, so a thread id cannot collide with a chat id and needs no schema change for messages; a thread row needs a new table (migration 3). **[checked]** | `crates/chat-core/src/cache.rs:26-66` (`MIGRATIONS`) |
| 1.12 | Model: `ChatId(String)`, `ChatKind {Private, Group, Channel}`, `ChatSummary`, `Message` (has `seq: Option<i64>`), `HistoryChunk`, `ClientEvent`, `Command`; `Backend` trait has `chat_list`, `history`, `watch(open chat)`, `subscribe`, `mark_seen(chat, ts, seq)` and others, no thread method. **[checked]** | `crates/chat-core/src/model.rs` (~l.78, 336, 376, 460, 641), `backend.rs` (~l.97) |
| 1.13 | Sidebar: `desktop.rs` `sidebar()` draws, top to bottom, the connection banner, the search row (menu button «≡», search field, log button), the filter pills `FILTERS` (Все, Личные, Группы, Каналы, Непрочитанные), then the list or search results. `ChatFilter` is a closed enum in `store.rs` over `ChatKind` and unread. A «Треды» entry fits between the search row and the pills, which is where the web client puts it. **[checked]** | `crates/desktop/src/desktop.rs:62-67, 1284-1425`; `store.rs:37-56` |
| 1.14 | Writes are a closed set: `write.rs` is `push`-only kinds (plain, seen marker, typing, reaction, ...), `manage.rs` the chat-management registry methods, both guarded by the write guard. Nothing in them takes a thread id. **[checked]** | `crates/yandex-proto/src/write.rs`, `manage.rs` |

Conclusion R1: a thread reply that arrives today is cached but invisible, a thread list cannot be requested, and no type can express a thread. The chat-list and the alerts code would misbehave if a thread chat ever entered them (group row, unread badge, notification), so the new model must keep threads outside them by construction (design D1).

## R2. What the web client does (build 3.7.5)

Source: the public page `https://yandex.ru/chat/` names the build `telemessenger/_/3.7.5/web`; files are under `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/web/`. Fetched without cookies:

| file | bytes | sha256 |
|------|-------|--------|
| `app.js` | 4125153 | `bc2e4c19eeb18281b755836c12a74cd7c0f201bbd772e2109afcea6e9640f561` |
| `ui.chunk.js` | 1637991 | `c3969f595fcfacf8d31f9bff070d776981de1cb3c713c10feda83ffa713ef5a7` |
| `lang-ru.chunk.js` | 185306 | `cac51b2b02bd3009dd1784dfdb104b08c12dfb8392870f9b03ff3a803b015906` |
| `sidebar.chunk.js` | 117564 | `1e63f147be7350395c10a336efb5c22fd92f53dfc49948259c698182913d02a6` |
| `quick-access-panel.chunk.js` | 348534 | `a470187b452ceec536e5250d48049e629a25093a27d083bcabed64d8aa46791b` |

Secondary source: the public protocol notes `conarti/yandex-messenger-mcp`, `docs/protocol-research.md` §9.1, §10, §14.2, §17.10-17.12. Reverse-engineering notes, not official; marked **[notes]**.

| # | Fact | Evidence |
|---|------|----------|
| 2.1 | Feature flags in the page config: `enableThreads`, `enableThreadsList`, `lazyThreadParentMessages` are on; also `web_improved_thread_controls`, `web_thread_parent_message_menu`, `android_unread_threads`. **[checked]** | page config embedded in `/chat` |
| 2.2 | Not every chat supports threads. Config `threads.restrictions`: `private: enabled`, `robots: disabled`, `default: disabled`, `enabled.groupsNS` = a list of group namespaces, `enabled.channelsNS` = a list of channel namespaces. The values shipped in the build are not copied here. **[checked]** | page config |
| 2.3 | Sidebar entry: a navigation item `threads` (icon `chat-thread-outline-v2`, title «Треды») shown only when `enableThreadsList`; it carries `unreadCount` and a mention mark and opens the thread list. **[checked]** | `sidebar.chunk.js` near the nav items (@~62339) |
| 2.4 | The badge is the count of **unmuted threads with unread replies**, not of messages: the selector reads `metastore.unreadCounters` `.threadsUnmuted` (per organisation), falling back to a per-namespace sum of the same field. **[checked]** | module 81378 (`I(e)`) |
| 2.5 | Thread list request: socket `history` with `Threads:true, Limit:0, ChatDataFilter:{}, MessageDataFilter:{DropThreadParentMessage:<lazyThreadParentMessages>}`, plus an optional `MinTimestamp` for a resync, timeout `threadsHistoryTimeoutMS`. The ordinary chat-list request has no `Threads` key (`{Limit, ChatDataFilter, MinTimestamp}`), so threads are inferred to be absent from it. **[checked]** (requests); absence from the chat-list answer **not determined** | module 50573 (`rR` @~705412, `rI` @~705525) |
| 2.6 | Parent messages are loaded lazily in batches as list rows become visible: `history {Threads:true, ChatIds:[...], ChatDataFilter:{}, Limit:0}`. **[checked]** | module 59642 (`requestThreadsParentMessages` @~1653788); `ui.chunk.js` `threadParentMessageController` @~708297 |
| 2.7 | Resync of threads missed while offline: `history {MessageDataFilter:{OnlyTimestamps:true, DropPayload:true, DropThreadParentMessage}, MinTimestamp: lastKnown+1, Threads:true, Limit:0}`, entries filtered by `LastTsMcs` against the last known timestamp and `HistoryStartTsMcs`; missing parents fetched as in 2.6. **[checked]** | module 59642 (`getUndeliveredThreads` @~1655301) |
| 2.8 | Thread id derivation. Private chat `<guid>_<guid>` → `110/0/<guid>_<guid>_<ts>`; group or channel `N/ns/<uuid>` → `(100+N)/ns/<uuid>_<ts>`, `ts` being the parent message timestamp in microseconds (16 digits). Parsing uses `^1(\d\d)/(\d+)/(.+)_(\d{16})$`: `10` → private parent `<guid>_<guid>`, otherwise parent `<N>/<ns>/<uuid>` with N read in radix 10. The derivation in the build reads N with **radix 2** (`parseInt(prefix, 2)`), so a prefix that is not made of the digits 0 and 1 gives `NaN` and the web client builds no thread id for it (the notes call it a trap); parsing is unaffected. **[checked]** (both); effect on the server for a derived id of such a namespace **not determined** | module 71072 (`K` @~1050865), module 45501 (`a2`) |
| 2.9 | Opening a thread by id: parse the id, refuse when the parent chat is not loaded or the user lacks rights; load the thread like a chat; when the server answers "entity not found" synthesise an empty thread chat locally (`last_seqno: 0`); then load the parent message via 2.6. The history answer of a thread carries `ThreadParentMessage` inline. Paging is the ordinary chat `history` with `ChatId` = the thread id. **[checked]** (open, synthesis, inline parent); paging **[notes]** §17.10 (the loader body was not read) | module 18960 (`tz` @~750413); `normalize` @~1257675 |
| 2.10 | Thread state on the parent message: `ServerMessageInfo.ThreadState` with `LastSeqNo`, `LastSeenByMeSeqNo`, `LastSeenByMeTsMcs`, `LastSeenByMeVersion(2)`, `LastTsMcs`, `MentionTsMcs[]`, `HistoryStartTsMcs`; it yields the reply count, last-seen position and last reply time of the message. History chat entries also carry `LastTsMcs`, `HistoryStartTsMcs`, `LastSeqNo`, `LastSeenByMeSeqNo`. **[checked]** | module 22832 (`eS` @~1249202); notes §9.1 |
| 2.11 | Unread of a thread: `max(parent.threadState.lastSeqNo, thread chat last_seqno) - lastSeenByMeSeqNo > 0`; mention unread compares the newest `MentionTsMcs` with `lastSeenByMeTsMcs`. The unread filter of the list and the «Нет непрочитанных тредов» empty state exist. **[checked]** | module 81378 (@~1426175) |
| 2.12 | Live: a thread reply arrives as an ordinary `PLAIN` push whose `ChatId` is the thread id; the client's counters reducer parses any message's chat id and, for a thread id, raises the parent message's reply count to the message's seqno and sets its last-thread-message time. **[checked]** (client side); that the account's push stream delivers it without a per-chat subscription **not determined** | module 75331 (@~1821331) |
| 2.13 | State-sync events `you_added_to_thread` and `you_removed_from_thread`, data `{thread_id, chat_member}`, add the thread to or drop it from the list (the add is announced, the removal silent). **[checked]** (client side); their wire place in this app's connection **not determined** | module 87786 (switch @~4092081); handlers @~738785 |
| 2.14 | Subscription: registry methods `join_to_thread {thread_id}` and `leave_thread {thread_id}`, answered with `{chat_member}`; toasts «Вы подписались на тред» / «Вы отписались…». Write side: follow-up. **[checked]** | module 23366 (@~1466498) |
| 2.15 | Reply: the «Обсудить» button makes no network call; a thread comes into existence at the first `push` of a `Plain` whose `ChatId` is the derived thread id; a `Plain` carries no thread field. Subscription is not creation. **[notes]** §17.10 (not re-read in the bundle); follow-up | |
| 2.16 | List row: the **parent message as a bubble** (context `THREADS_LIST_MESSAGE`) under a header with the parent chat's name and avatar (clickable) and the parent author; ordered like the chat list by last activity; rows built from chats that carry `threadData{chatId, timestamp}`; paged lazily. **[checked]** | `ui.chunk.js` @~708079-711625 |
| 2.17 | Russian strings: «Треды» (sidebar and list header); «Вы подписаны на {n} тред/треда/тредов»; empty state «У вас пока нет тредов» / «Чтобы создать тред, нажмите значок рядом с нужным сообщением.»; «Нет непрочитанных тредов»; «{n} Ответ/Ответа/Ответов»; thread menu: mark seen/unseen, «Поиск по треду», «Отписаться от треда»; «Обсуждение недоступно»; «Перейти к исходному сообщению»; «Подписаться на тред». **[checked]** | `lang-ru.chunk.js` |
| 2.18 | Join links to a thread carry a third path segment (the thread message timestamp) and thread aliases are suppressed. **[notes]** §17.11; out of scope | |

## R3. Not determined, and where it is settled

| # | Question | Settled by |
|---|----------|------------|
| 3.1 | Real keys and value kinds of `history{Threads:true, Limit:0}`: what the chat entries hold, whether `ThreadParentMessage` is inlined or needs 2.6, the exact meaning of `HistoryStartTsMcs`, paging with `MinTimestamp`, hidden namespaces among parents | task 2.1 |
| 3.2 | Whether the ordinary chat-list answer contains thread chats (they would show as groups) | task 2.1 |
| 3.3 | `history{ChatId:<thread id>}` for a thread the user belongs to and for one the user does not; the error for a thread with no replies; whether a derived id for a namespace the radix-2 code refuses (2.8) answers | task 2.2 |
| 3.4 | Whether `Muted` exists on a thread chat entry (decides whether the badge can exclude muted threads) | task 2.1 |
| 3.5 | Whether thread replies reach the account's push stream without `subscribe`/`watch` per thread; the wire form of the thread state-sync events | tasks 2.3 and 3.7 (a second-party reply); 3.7b builds the push chain if only 3.7 sees it |
| 3.6 | Whether a seen marker sent to a thread chat id works and what it advances (`LastSeenByMeSeqNo` of the thread, of `ThreadState`, or both) | follow-up G1, not this change |
| 3.7 | Whether the server answers history for a thread of a parent in a hidden namespace | task 2.2 |

## R4. Open questions with the recommended answer

The recommended answer is what the tasks are written for; each can be changed before the unit that depends on it starts.

| # | Question | Recommended answer |
|---|----------|--------------------|
| Q1 | Where does a thread open: the main area (like a chat) or a right panel as in the mockup? | The main area, with the sidebar showing the list. It reuses the timeline and avoids a three-column layout; the mockup's right panel becomes a later layout pass, together with the chat info panel work. |
| Q2 | Does opening a thread mark it read? | No. A seen marker is a write; the read side sends none. Unread marks clear only when the thread is read elsewhere. The write change decides (G1). |
| Q3 | What does the sidebar badge count? | Threads with unread replies, as the web client does. Exclude muted threads only if task 2.1 shows a `Muted` flag on thread entries; until then count all. |
| Q4 | Notifications and Dock badge for thread replies? | None in this change. Thread replies emit no `Incoming` event and never enter the Dock badge total. A follow-up decides, after unread and mute are verified. |
| Q5 | Which threads are listed? | Exactly what `history{Threads:true}` returns (the threads the user is in), minus those whose parent chat lies in a namespace the chat list hides. No search for other threads. |
| Q6 | Is the entry always shown? | Yes, with an empty state. The flag `enableThreadsList` is a server-side page flag with no counterpart in this client; revisit if 2.1 shows the request failing for some accounts. |
| Q7 | How is the id of a thread of a given message built (unit B)? | Radix 10, `100 + N` for any namespace up to 99, per the parse side, not the radix-2 derivation of the build; task 2.2 checks one namespace the web client refuses. If the server rejects it, unit B opens only threads the list already knows. |
| Q8 | Is the parent message copied into the parent chat's cache? | No. The parent lives in the thread row (denormalised `Message`), because inserting it into the parent chat's `messages` would put a message into a history range the chat's `chat_state` did not load. |
| Q9 | Mention marks (`MentionTsMcs`) in the list? | Not in this change; the field is parsed and kept so that the mark can be added without a migration. |
| Q10 | One change or two? | Two: this one (read) and `add-threads-write` (subscribe/unsubscribe, replies, read marker, notifications), gated on G1 of `tasks.md`. |

### Open question added by the live checks

`proposal.md` lists Q11-Q15 (what the live reads left open); the next one is:

| # | Question | Status |
|---|----------|--------|
| Q16 | What does the web client's «Треды» number count: **threads** with unread replies (R2.4, design Q3 and the app's `ThreadsState::unread_total`) or the **sum of unread replies** over the unmuted threads? The reducer reads like a message count (`conversation.unread = max(0, last_seqno - last_seen_by_me_seqno)` added to `threadsUnmuted`, per organisation) **[INFERENCE: minified code]**; the third run of 3.7 (two threads with one unread reply each) cannot tell them apart. | **Answered 2026-12-29 (3.7): the sum of unread replies**; the app, design Q3 and both specs were changed to it. 3.7 (a) records three numbers: the web client's, the threads with unread, the sum of unread replies (`research-live.md` "Same-account comparison: routes"). If the web client counts replies, design Q3 and the chat-list requirement «Threads entry above the filters» need an amendment before archive. |
