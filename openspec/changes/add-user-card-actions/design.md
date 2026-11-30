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

A per-person presence subscribe, fixed by research (0.2, 0.3; applied by task 0.5): a socket form that returns the current state, and the later updates, which arrive as **pushes** (the heartbeat of the person), so the chain is: the subscribe form and its reply parser (`presence.rs`), a decoded `PushEvent::Presence` (`wire.rs` `decode_push`, which classes heartbeats `Ignored` today), forwarding in the Xiva push loop (`xiva.rs`, which drops `Ignored`), a log kind in `push_kind` (kind only, never an id), the adapter's `LiveEvent::PersonPresence` (`yandex_backend.rs`'s exhaustive match) and the store, mapped to `Presence { Online, LastSeen(ts), Unknown }`. `Unknown` draws nothing. The card state gets `presence: Presence` (memory only, with the rest of the details, forgotten with the card, `user-card` «Privacy»); the avatar gets a dot (8 px, the app's green) at `Online`; the line is «В сети», or «был(а) в сети <relative time>» when the server gives a time, with the existing time formatter (`format.rs`) and a gender-neutral word if research shows the server's own text (use the server's text, verbatim, if it sends one).

The subscription lives while the card is open: opening starts it, closing, session end, account switch and opening another card end it, and a reply for another person is discarded (the `No stale details` rule). A card of the current user shows no presence (the account is on). A deleted account shows none. If the server refuses or the form does not answer, the card shows nothing and says nothing: presence is optional text, not a state of the card.

### D4. Common chats (unit G)

`ReadRequest::CommonChats { guid, limit }` is the registry `get_chats_info` with `common_with`, added to `ALLOWED_METHODS` on purpose with its exact-list test; the parser yields `(chat id, title, avatar)` for each chat; the reply's shape is fixed by 0.4. The section «Общие чаты N» shows after the detail lines: N is the number of chats the server returned (with «+» when the page is full, as `chat-members` does), then rows of avatar and title; choosing a row closes the card and opens that chat **when it is in the loaded chat list**, otherwise the row is shown but does not open (the `message-search` rule for people without a chat). The request is sent when the details have loaded (not before), once per card, with the `No stale details` guard.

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
- `common_with` may return only chats of one kind or require rights: 0.4 decides; unit G follows.
- A scroll container inside a modal that the spec says blocks the chat beneath it: the modal's backdrop handling is unchanged; only the body scrolls.
- Calls may be infeasible or forbidden by the vendor's terms: the decision record says so; the card then simply has no call tiles.
