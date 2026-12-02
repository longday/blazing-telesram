# Design

## Context

See `proposal.md`; the gap table and the web client's calls are in `restructure-chat-info-panel/research.md` (R1 rows 8-10, 18-19; R2.3).

- The read client has `ReadRequest::Search { query, limit, entities }` (global; `request.rs:63-68`) and a parser that turns a message hit into a `chat`, a timestamp and text (`search.rs`); the sidebar shows it with `search_results.rs` (`view`, `render`, `row_view`) under the rules of `message-search` («First page only», stale results discarded, read-only).
- `get_media_messages` is on `ALLOWED_METHODS` since 3.1 (`ReadRequest::GetMediaMessages`, `media_list.rs`, `Client::media_messages`, probe `media`); no app code uses it yet.
- The panel after `restructure-chat-info-panel` unit P has `InfoView { Root, Members }` and a first view with rows (design D2, D3 there). This change adds views and rows; it does not change unit P's layout.
- Jump-to-message does not exist (#34).

## Goals / Non-Goals

**Goals:** the three rows of the web client, honest about what is loaded, read-only, built from what exists. **Non-Goals:** see `proposal.md`.

## Decisions

### D1. Views and rows

`InfoView` gets `Search`, `Important` and `Media(MediaTab)`, with `MediaTab { Files, Links, Media }`. Every view draws the panel's header and the «‹» control of unit P (back to the first view). Opening another chat, closing the panel or going back to the first view resets to `Root`, and **the query, the field text and the loaded hits are dropped with the view** (a list of one chat must never show under another). The two views of units S and I share **one** in-chat slot in the store: opening one replaces what the other held.

Rows in the first view of a group, **a channel and a private chat** (the partner's chat has the same lists; for a private chat the first view is the partner row followed by these rows; the self chat is a private chat), in this order after «Участники» (the web client's order): «Поиск в чате», «Медиа, файлы и ссылки», «Важные сообщения». A row exists only when its unit is merged.

- **Search: shown for every chat kind** (0.3: the server answered for every group, private chat, channel and the self chat it was asked, with no foreign hit). In a channel the row reads «Поиск в канале» (the web client's own label, R-bundle); the selector `info-row-search` is the same. No rule hides the search.
- **Important: shown for a group and a private chat, hidden for a channel. The hiding is existing policy, not a live finding:** it rests on `restructure-chat-info-panel/research.md` R1 row 10 (the web client's server restriction `important_messages` is off for channels), which the bundle read of 0.2 does not confirm (R-bundle: the restriction table is not in the bundle). 0.3 saw a channel accept the filter, but 0 hits in 3 of 3 channels, so the filter's effect on a channel is unverified. The web client's other conditions (a page flag, the chat record's `metadata.view_importants_list`) are not read by the app: the kind is the only rule.
- **Media:** not decided here (0.6, with 0.4).

### D2. The chat-scoped search request, and where unit I's list comes from

`ReadRequest::SearchInChat { chat, query, limit, important_only }` is merged (1.1, `2157110`): registry `search` with `entities: ["messages"]`, `chat_id`, the page `IN_CHAT_SEARCH_LIMIT` = 100 (the web client's own) and, when `important_only`, `messages_filter { is_important: true }`; no invite hash. Its keys are fixed by 1.1's request test, and the reply shape by `tests/fixtures/live-search.json` (a live capture of the same method) read through `parse_in_chat`, which drops and counts a hit of another chat (the belt: the server never sent one, 0.3). A hit is `WireSearchMessage { chat, timestamp, from, body }`; the backend maps it to the existing `MessageHit` with the mapping the global search uses (an author name, the text, the «вложение»-style placeholder for a hit without text). **What the server answers (0.3):** an in-chat query answers for every chat kind it was asked; **an empty query without the filter answers with no hits** (0 of 119 chats), so the app never sends it; **an empty query with the filter is accepted and answers with hits in the chats that have important messages** (7 of 119, 1 to 9 hits; that those hits are exactly the important messages is the filter's purpose, not verified by the probe, which is what 2.2's cross-check and the user's marked message test). Which queries the field sends:

- the trimmed text, if it has at least `SEARCH_MIN_CHARS` (2) characters, exactly the rule of the global search (`search_query` in `desktop.rs`, `message-search`: «at least 2 characters»), which is also the web client's («never one character», R-bundle); a shorter or blank field sends **no request** and shows the idle state, never «nothing found». This is the app's own policy, not a measured server rule: 0.3 measured only that the one letter «и» without the filter gave no hits on 6 of 6 chats, and the server's rule behind it is an inference;
- the importance list sends `query: ""` with `important_only` and has no field.

The wire form is not promised by the spec; it says what the user sees.

**D2b. Unit I's route: `search`, not `get_media_messages` (decision of 0.5, 2026-12-02).** Both requests are in the tree: `Client::search_in_chat(chat, "", 100, true)` (1.1) and `Client::media_messages(chat, MediaKind::Important, before, limit)` (3.1, `MEDIA_PAGE` 40). The web client uses the second, paged by `info.has_prev`, and the first research assumed the first (the finding of 0.2). The evidence at 0.5:

- **`search` with `important_only` and an empty query is observed live** (0.3): every kind answers, no foreign hit, newest first on every reply that could tell, and the largest important reply held 9 hits against a page of 100. **`get_media_messages` with `important` is not observed live** (0.4 has not run; the fixtures are synthetic) and the media bundle only says what the web client sends.
- **The cost of `search`: no cursor** (R-bundle: no caller passes a page; `total` of a full page equals the page, so only `items == limit` says «there may be more»). A chat with more than 100 important messages lists its 100 newest and says so (design D3, «Показаны первые 100»); the older ones are not reachable from the list. None was seen.
- **The cost of `get_media_messages`:** the complete list needs unit M's engine (a paging state and the end-of-list rule, 3.2) and 0.4's answer, so unit I would wait for the whole media chain, its text would be written by 0.6, and its first live read would be the app's.

So unit I rides on unit S's request and engine and stays in the order S, I, M, G; it needs nothing from unit M. **`MediaKind::Important` stays in the proto** (3.1, reviewed; the probe's `media <chat> important` uses it) and no app code uses it in this change. **Revisit trigger:** a chat that shows the «first 100» notice on the important list (2.2 or a user's report), or 2.2's cross-check finding that the two requests disagree. A follow-up change then moves only the request and the paging of the important view onto unit M's engine; the row, the view texts and the spec stay.

### D3. State and staleness

chat-core adds `Command::SearchInChat { id: SearchId, chat: ChatId, query: String, important_only: bool }` (the `SearchId` counter of the global search, so ids never collide), answered by `ClientEvent::InChatSearchResults { id, chat, hits: Vec<MessageHit>, full: bool }` or `ClientEvent::InChatSearchFailed { id, chat, reason: SearchFailure }` (`Offline` when the core could not ask, `Failed` otherwise), and `Backend::search_in_chat(chat, query, limit, important_only) -> Result<InChatHits { hits, full }, BackendError>`; **`full` is `reply.set.items.len() == limit`** (what the server sent; `hits` is that minus the belts, which were always empty in 0.3). The engine sorts the important list newest first by timestamp (a stable sort, ≤ 100 items) so the spec's «newest first» does not depend on the server's order; a search keeps the server's order (newest first on every reply that could tell).

The store holds one `InChatSearchState { chat, important: bool, id: SearchId, query: String, status: Loading | Ready | Failed(SearchFailure), hits: Vec<MessageHit>, full: bool }` next to, and independent of, the global `SearchState`. Each request has a new id and **a reply whose id is not the latest issued, or whose chat is not the state's chat, is discarded** (`message-search` «Stale results are discarded»). **The id check alone is not enough: a request is sent only after the debounce, so a reply to A can arrive after B was typed and before B is sent, and it is still the latest id.** Therefore, **on every edit of the field that leaves a sendable text (at least `SEARCH_MIN_CHARS`), before the debounce timer starts, `desktop.rs` calls `ChatStore::supersede_in_chat_search(next)`**, exactly as the global field calls `supersede_search` (`desktop.rs` `search_changed`): when the state is `Loading` and its query differs from `next`, it gets the id 0 (never issued) and an empty query, so the reply to A is dropped on arrival and the next `search_in_chat` is not mistaken for a repeat; the hits already shown stay until B's reply. A text under `SEARCH_MIN_CHARS` cancels at once (drops the state and any reply on its way). The important list has no field and needs no supersede (it is sent once per opening). Like the global state, `hits` of the last reply stay while the next request is in flight; a new query never blanks the list. The field's debounce is the global one: `SEARCH_DEBOUNCE` and the same `generation/seen/settled` struct, a second instance for this field in `desktop.rs`. **The notice «Показаны первые N»** (N = the page, 100) is drawn when `full`, on a search and on the important list; **the envelope's `total` and `pages` are never shown or used** (0.3: a full page has `total` equal to the page and `pages` 1, so they do not say that more exist). A short page shows no notice. **A connection that comes back** re-sends a `Failed` state whose reason is `Offline` (as `resume_reads` does for the members); a `Ready` list is not re-read.

### D4. Rows

A hit row is the global result's message row (sender name, time, the text with the matched part kept as plain text, no highlight): `search_results::row_view` is reused with the chat label omitted (a flag of the builder, the global list unchanged). Rows have no click handler and no pointer cursor (proposal D3). The text of a row is selectable with the existing `text-selection` where the list is a text surface; if the list is not, that is not added here.

The important list is the same view with `important: true` and **no field**: title «Важные сообщения», empty text «В этом чате нет важных сообщений», the same states, the same notice. It is read when it opens and again only when it is reopened (no live update when a message is marked or unmarked while it is open; the web client does refresh, this change does not).

### D5. Media

`ReadRequest::MediaMessages { chat, types, before: Option<i64>, limit }`: the pivot (a µs timestamp, the next page's pivot is the oldest timestamp seen minus one), a page of `limit` (the web client uses 100; the app uses 50: the panel is 320 px wide and a page is more than a screen), `types` one of `["file"]`, `["link"]`, `["image","video"]` per tab (fixed by 0.4, R2.3 saw `file` and `link` only). `MediaState` per tab: `Idle`, `Loading`, `Ready { items, more }`, `Failed`; `more` is true while a page came back full. Scrolling to the end sends the next page once at a time (a second one is not sent while one is in flight) and a failed page keeps what is loaded and shows a retry at the end, as the timeline's history paging does.

Items are messages in the shape the timeline parses (confirmed by 0.4; if the shape differs, the parser is the unit's own). **Files:** the row shows the name, size, sender and date; the download action is the timeline's (`attachment-download`: explicit action, destination, progress, cancel, reveal), reached through the same store entry, so there is no second download path. **Links:** address and title from the message; selectable text, no opener (proposal D6). **Media:** a grid of thumbnails loaded by the timeline's thumbnail code, a click opens the existing viewer (`viewer.rs`) on that picture only (no gallery paging across messages in this change).

### D6. Offline and the cache

Offline, the rows are drawn and open a view that says the connection is missing and sends nothing. Nothing from these lists is written to the offline cache and no list survives a restart (the lists are cheap to re-read and the cache's schema does not change).

### D7. No write, no guard issue

Every request is a read on the bare cookie; the write guard is not involved; `message-importance`'s «not changed» holds because the list has no action.

## Risks

- `search` has no cursor: an important list or a search that fills the 100-hit page loses the older hits, and says so (D3); the live check 2.2 looks for a chat that shows the notice (D2b revisit trigger). The importance filter of `search` may lag behind the web client's list for a message marked a moment ago: not observed, checked by 2.2 with a message the user marks.
- `get_media_messages` may return a shape the timeline parser cannot take: caught by 0.4 (fixture), which fixes D5 before unit M starts.
- The first view grows to five rows in a 320 px column: they are 52 px lines; the view scrolls if the viewport is short.
