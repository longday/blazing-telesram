# Design

## Context

See `proposal.md`; the gap table and the web client's reading are in `restructure-chat-info-panel/research.md` (R1 rows 11-23, R2.1, R2.2, R2.5, R2.6).

- `user_card.rs`: a 380 px modal; avatar 96 px and name (`:134-155`); lines «Должность», «Отдел», «Почта» with «Копировать почту», «Ник» (`:211-228`); buttons «Копировать ID», «Написать», «Закрыть» (`:258-282`); the state is the store's card state (loading, ready, failed, deleted) with `No stale details` rules.
- The read allowlist is eight methods (`request.rs:20-29`); `ReadRequest::SubscribeChat` subscribes a chat, not a person; `get_chats_info` is not allowed.
- The archived `add-user-profile-card` research (r2 §2, §4) found: the per-person presence is a `subscribe` form `USER_STATUS` / `HEARTBEAT`; common groups are `get_chats_info` with `common_with`; neither was called.

## Decisions

### D1. Layout (unit A)

The modal keeps its 380 px and gets a header line «Пользователь» with the existing «Закрыть» behaviour moved up as a «✕» (the bottom «Закрыть» stays: the spec names it and Escape), and a body in a vertical scroll container with a maximum height of the window minus 64 px; the header is not part of the scrolled area. The label «Отдел» becomes «Подразделение». No new state, no new request.

### D2. Actions

Today the buttons are a stack: «Копировать ID», «Написать», «Закрыть». The web client's tiles are a row of icon-over-label cells. The app has no icon set and no second tile in sight until a follow-up implements a call or a menu item, so this change does **not** restyle the stack. When a follow-up adds the second working action, **that** change introduces the tile row (with «Написать» as the first tile) in the same commit, so no one-tile row and no disabled tile exists meanwhile.

### D3. Presence (unit R)

Go (0.5). Use socket `subscribe` with `HEARTBEAT` only. A `LastMessage` heartbeat has `ServerMessageInfo.Timestamp` in microseconds; tolerate `LastMessages[]`, taking the newest matching sample. Prefer reply `CurrentTime` to the local clock. For local expiry and relative text use the existing server clock offset when known, wall time otherwise. Carry `Online { last_seen, until }` (absolute microseconds, `OnlineUntil` seconds added to the timestamp, default 60 s), `LastSeen(timestamp)` or `Unknown`. Pushes need `ServerMessageInfo.From.Guid`; forward `PushEvent::Presence` through Xiva and `LiveEvent::PersonPresence`, never logging the id or times below `trace` (raw frames at `trace` are the `diagnostic-log` rule; decided by the user, 2026-12-29). No heartbeat is sent.

Only a ready, online card of another non-deleted account starts a read; repeat every 50 s while eligible. Match replies to the current request and person, pushes to the person. Stop timers and forget presence on close, replacement, disconnect and sign-out. There is no unsubscribe command. No cache. Show nothing on missing data or refusal (refusal not observed): absence could reflect privacy. A removed employee whose account is not deleted follows the same heartbeat rule. Do not infer gender or subscribe to custom statuses.

Show «В сети» and a dot until the window ends; expire locally even without another event. Format «был(а) … назад» in minutes, hours or days with Russian plurals. Whether the server also signals going offline remains for 2.5; the observed lapse alone is not proof. See `research-presence.md` S1–S9 and Amendments 1–16.

### D4. Common chats (unit G)

Go (0.6, `research-common.md`). Registry `get_chats_info` takes only `common_with`. Decode `data.chats[]` in order. Use only the observed group namespace 0: unlike the chat list these rows have no established private-chat marker. Use group ids, `name` or «Без названия», optional `avatar_id` with the usual initials fallback. Do not display `members_count`. No pagination or total was observed: «Общие чаты N» counts returned groups without «+» or a local cap.

Read once after a ready card of another active account loads online. Keep the rows only on that card; match its user and generation, ignore late or duplicate replies. No section while loading, offline, on failure or when empty. Place the rows after details. A loaded chat opens after the card closes. Other rows stay visible but inactive.

### D5. Content rows (unit C)

For a person with a private chat in the loaded list, two rows after the common chats: «Медиа, файлы и ссылки» and «Важные сообщения». Choosing one closes the card, opens that private chat and opens its panel at `InfoView::Media(Files)` or `InfoView::Important` (`add-chat-content-lists`). `Desktop` gets one method `open_chat_panel_at(chat, view)`; no list is built in the card. Rows exist only when the corresponding unit of `add-chat-content-lists` is merged (rule 2).

### D6. Calls, video and «Ещё» (unit K): research and decision

Unit K produces two notes and no code:

- `research-calls.md`: the signalling (the meeting creation, the ringing exchange and its event shapes, which side needs which header and flag), the media (what the vendor's client library does, which browser APIs it needs, whether the library or a protocol description is public, its terms), the options for a Rust + GPUI client (link hand-off to the browser; call events in the timeline; native WebRTC with the vendor's signalling), and for each option: the effort, the platform and permission cost (macOS, Windows, Linux), the privacy cost (microphone and camera consent, nothing sent without the user's action), and the risks. A reads-only live observation records the shapes of the call events the account receives when the user calls it from the web client (task 5.3).
- `research-more.md`: for each «Ещё» item (report, block / unblock, clear history, hide chat), the wire request (static), the rights that allow it, whether it is reversible, and the confirmation text it would need.
- A decision record at the end of each: go / no-go per option and item, with the user's answer to O1 and O6. For a «go» the task creates the follow-up change with `openspec new change` and the usual artifacts, in the same style, with its own research and live checks; for «no-go» the reason is recorded and #48 gets a comment.

### D7. Spec

`user-card` gets two modified requirements («What the card shows»: labels named; «What the card never shows»: presence removed from the list) and four added («Card layout», «Presence», «Common chats», «Content rows»). Nothing is said about calls or «Ещё»: no behaviour exists to specify.

## Risks

- Presence may not be obtainable for this account, or only through a form that needs the chat-list subscription: 0.3 decides; unit R is then split off or dropped with #43's comment.
- `common_with` returned only groups in 0.4; whether the server caps larger lists remains unknown.
- A scroll container inside a modal that the spec says blocks the chat beneath it: the modal's backdrop handling is unchanged; only the body scrolls.
- Calls may be infeasible or forbidden by the vendor's terms: the decision record says so; the card then simply has no call tiles.
