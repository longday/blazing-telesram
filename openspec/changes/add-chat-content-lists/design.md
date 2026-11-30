# Design

## Context

See `proposal.md`; the gap table and the web client's calls are in `restructure-chat-info-panel/research.md` (R1 rows 8-10, 18-19; R2.3).

- The read client has `ReadRequest::Search { query, limit, entities }` (global; `request.rs:63-68`) and a parser that turns a message hit into a `chat`, a timestamp and text (`search.rs`); the sidebar shows it with `search_results.rs` (`view`, `render`, `row_view`) under the rules of `message-search` («First page only», stale results discarded, read-only).
- `get_media_messages` is not on `ALLOWED_METHODS` (`request.rs:20-29`) and nothing parses it.
- The panel after `restructure-chat-info-panel` unit P has `InfoView { Root, Members }` and a first view with rows (design D2, D3 there). This change adds views and rows; it does not change unit P's layout.
- Jump-to-message does not exist (#34).

## Goals / Non-Goals

**Goals:** the three rows of the web client, honest about what is loaded, read-only, built from what exists. **Non-Goals:** see `proposal.md`.

## Decisions

### D1. Views

`InfoView` gets `Search`, `Important` and `Media(MediaTab)`, with `MediaTab { Files, Links, Media }`. Every view draws the panel's header and the «‹» control of unit P (back to the first view). Opening another chat or closing the panel resets to `Root`, and **the query and the loaded pages are dropped with the view** (a list of one chat must never show under another).

Rows in the first view of a group **and of a private chat** (the partner's chat has the same three lists; for a private chat the first view is the partner row followed by these rows): «Поиск в чате», «Медиа, файлы и ссылки», «Важные сообщения», in that order after «Участники» (the web client's order). A row exists only when its unit is merged. **Channels:** the importance list is hidden for a channel (the web client's backend restriction `important_messages` is off for channels, R1 row 10); search and media are shown if the live read says the server answers for a channel, otherwise hidden by a rule recorded in 0.3, 0.4.

### D2. The chat-scoped search request

`ReadRequest::SearchInChat { chat, query: String, limit, important_only }` builds the registry `search` request with `entities: ["messages"]`, the chat id and, when `important_only`, the importance filter; the exact keys are fixed by the sanitised fixture of 0.3 (research R2.3 lists what the web client sends: `chat_id`, `entities`, `limit`, `messages_filter { is_important }`, `invite_hash`). No invite hash is sent (the app has no invite links). The reply is parsed by the same message-hit parser as the global search, so a hit is `(chat, timestamp, sender, text)`; a hit without a text keeps its «вложение»-style placeholder that the global search shows. Empty query is allowed only with `important_only` (the unit S field never sends an empty query).

The wire form is not promised by the spec; it says what the user sees.

### D3. State and staleness

A new `InChatSearch` state in `chat-core` mirrors `SearchState` of the global search: `Idle`, `Loading { seq }`, `Ready { hits, full }`, `Failed`. Each request carries a sequence number and a reply for an older one is discarded (`message-search` «Stale results are discarded»). `full` is `hits.len() == limit`: it drives the text «Показаны первые N», never «найдено N». The query is debounced as the global search is (the same constant and function; no second debounce).

### D4. Rows

A hit row is the global result's message row (sender name, time, the text with the matched part kept as plain text, no highlight): `search_results::row_view` is reused with the chat label omitted. Rows have no click handler and no pointer cursor (proposal D3). The text of a row is selectable with the existing `text-selection` where the list is a text surface; if the list is not, that is not added here.

The important list is the same view with `important_only` and no field: title «Важные сообщения», empty text «В этом чате нет важных сообщений», the same states and the same first-page text.

### D5. Media

`ReadRequest::MediaMessages { chat, types, before: Option<i64>, limit }`: the pivot (a µs timestamp, the next page's pivot is the oldest timestamp seen minus one), a page of `limit` (the web client uses 100; the app uses 50: the panel is 320 px wide and a page is more than a screen), `types` one of `["file"]`, `["link"]`, `["image","video"]` per tab (fixed by 0.4, R2.3 saw `file` and `link` only). `MediaState` per tab: `Idle`, `Loading`, `Ready { items, more }`, `Failed`; `more` is true while a page came back full. Scrolling to the end sends the next page once at a time (a second one is not sent while one is in flight) and a failed page keeps what is loaded and shows a retry at the end, as the timeline's history paging does.

Items are messages in the shape the timeline parses (confirmed by 0.4; if the shape differs, the parser is the unit's own). **Files:** the row shows the name, size, sender and date; the download action is the timeline's (`attachment-download`: explicit action, destination, progress, cancel, reveal), reached through the same store entry, so there is no second download path. **Links:** address and title from the message; selectable text, no opener (proposal D6). **Media:** a grid of thumbnails loaded by the timeline's thumbnail code, a click opens the existing viewer (`viewer.rs`) on that picture only (no gallery paging across messages in this change).

### D6. Offline and the cache

Offline, the rows are drawn and open a view that says the connection is missing and sends nothing. Nothing from these lists is written to the offline cache and no list survives a restart (the lists are cheap to re-read and the cache's schema does not change).

### D7. No write, no guard issue

Every request is a read on the bare cookie; the write guard is not involved; `message-importance`'s «not changed» holds because the list has no action.

## Risks

- The server may refuse `search` with an empty query plus the importance filter, or ignore `chat_id` for some chat kinds: caught by 0.3 before any app code; the units that depend on it are then adjusted or split off (task 5.2).
- `get_media_messages` may return a shape the timeline parser cannot take: caught by 0.4 (fixture), which fixes D5 before unit M starts.
- The first view grows to five rows in a 320 px column: they are 52 px lines; the view scrolls if the viewport is short.
