# Research: in-chat search and the important filter

Notes of the change `add-chat-content-lists` (CCL) for units S (search in a chat) and I (important messages). One writer at a time per section: **R-bundle** is task 0.2 (static, below); R-search-live is 0.3 (after 1.1), R-app-search 1.3, R-app-important 2.2. The sister note is `research-media.md` (get_media_messages); both read the same bundle, the findings that concern both are in the section "Finding that changes unit I" below and again in the media note.

## R-bundle (task 0.2, static, 2026-11-30)

### Method

Anonymous, cookie-less GETs of the public web client, no account, no request to the messenger's API, nothing called. `https://yandex.ru/chat/` answered HTTP 200 (125 kB page, build **3.7.5**); the static files below were taken from `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/web/`. The scratch copy was deleted after reading. No code is reproduced: names of wire methods, request and reply keys, i18n keys and module roles only. Minified names and module ids are specific to this build and only help to find the place again; the readable names (class method names, `sourceMethod` strings, i18n keys, exported container names) are given first.

| File (under the base URL) | Bytes | SHA-256 (first 16 hex) |
|---|---|---|
| `app.js` | 4125153 | `bc2e4c19eeb18281` |
| `info-panel.chunk.js` | 609791 | `19ba1974385b7967` |
| `ui.chunk.js` | 1637991 | `c3969f595fcfacf8` |
| `ui-additionals.chunk.js` | 1890881 | `97ea9ef09e24fda2` |
| `quick-access-panel.chunk.js` | 348534 | `a470187b452ceec5` |
| `lang-ru.chunk.js` | 185306 | `cac51b2b02bd3009` |

The other chunks of the build (`calls`, `global-bar`, `meetings`, `message-editor`, `search`, `settings`, `sidebar`, `webm-to-ogg-converter`) were fetched and searched for `get_media_messages`, `is_important`, `messages_filter`: no hit outside the files above. `restructure-chat-info-panel/research.md` R2.3 read the same build.

### What the web client sends for `search`

Bundle shows (app.js, the backend class method `search`; every caller below goes through it):

- **Wire method and route:** registry `search`, called with CSRF off (`enableCSRF: false`), so a read on the bare cookie, the same route as the global search in `request.rs`.
- **Request keys:** `query`, `limit` (the method's own default is 10 when the caller omits it), `entities`, `chat_id`, `suggest_chat_id`, `new_chat`, `invite_hash`, `messages_filter`. `undefined` values are not sent. **No `page`, `offset` or cursor key exists in the request.**
- **The in-chat messages call** (app.js, the thunk of the in-chat search panel, entity `messages`): `entities: ["messages"]`, `limit: 100`, `chat_id` = the chat, `invite_hash` (the app sends none), `messages_filter` when a filter is on, `query` = the trimmed term. The quick-access panel (`quick-access-panel.chunk.js`) makes the same call with `limit: 100`, and, depending on a switch, either with `chat_id` or without it (global).
- **The filter object `messages_filter`** (app.js, the selector that builds the request of the chat search): keys `sender` (a guid), `after` and `before` (ISO date-time strings; `before` is the start of the day after the chosen end date), and **`is_important: true`**, which is **added only when the switch is on and is never sent as `false`**. The whole object is absent when no filter is chosen. The importance key is therefore a boolean `is_important` inside `messages_filter` (not a top-level key).
- **May the query be empty with a filter?** Bundle shows yes: the panel sends a request when the trimmed term is longer than one character **or** any of sender, period, importance is set (app.js, selector `MF`, the check at the top of the thunk), and then sends `query: ""` (the trimmed term, empty). So the web client sends an empty query together with `messages_filter: { is_important: true }`. It also never sends a one-character query. Whether the **server** answers that is not determined here (task 0.3).
- **Which chats?** Bundle shows the in-chat search offered for every kind: the chat card of the info panel has a search row for a channel too (labelled «Поиск в канале» instead of «Поиск в чате», i18n `chat_info.search_channel` against `chat_info.search_chat`, and «Поиск по записям» against «Найти в чате» in the other layout, `search_in_channel` against `search_in_chat`; `info-panel.chunk.js`, the card's row list), and the filter list of the search panel (`ui.chunk.js`, the function that lists the filters from `isPrivate` and `isChannel`) keeps the importance filter for private chats and channels and drops only the **sender** filter for them. So **the bundle shows no refusal of channels or private chats for the in-chat search or for its importance filter**; whether the server refuses for a channel is not determined (task 0.3).
- **Paging:** the bundle shows **no next-page request for `search`**: no caller passes a page, an offset or a cursor, each in-chat call asks `limit: 100` once and renders that page. The reply of the global search carries a paging envelope per set (`total`, `limit`, `page`, `pages`; the repository's `search.rs` and `tests/fixtures/live-search.json` already parse it), but the bundle never sends a key that would use it. **A cursor for the next page of `search` is "not determined"**; the live task 0.3 may only ask whether the reply of an in-chat query carries `total` and `pages`. The largest `limit` any caller sends is 100 (50 for the user lists, 30 in settings); whether a larger value is honoured is not determined.

### What a message hit is

Bundle shows (app.js, the `search` method's reply mapping; the same shape in `quick-access-panel.chunk.js`):

- The reply holds one object per entity under the entity's own name, here `messages`, with the container fields (`items` and, from the repository's fixture, `total`, `limit`, `page`, `pages`); only `items` is read by the web client.
- **Each item** has `data` and `matches`. `data` is a **bare `ServerMessage`** (`ClientMessage`, `ServerMessageInfo`, and `ForwardedMessages` / `MentionedUsers` when present): the web client wraps it itself in `{ServerMessage: data}` before the common message normaliser. So the repository's `search.rs` reading (`data.ClientMessage.Plain.ChatId`, `data.ServerMessageInfo.Timestamp`) is what the web client reads, and **the hit's chat is `ClientMessage.Plain.ChatId`**, its address `(chat, ServerMessageInfo.Timestamp)` (the web client keys a hit as `<chat>_<timestamp>`).
- The web client **drops** items whose `ClientMessage` has no `Plain` (system messages) and some robot-origin ones (a predicate on `ServerMessageInfo.From.IsRobot`).
- **`matches`** (the matched fragments, arrays of strings): `text`, `filename`, `poll_title`, `poll_answers`; the client treats absent or empty as no match and defaults `filename` to the query for a hit that has none. They only drive highlighting; this change shows no highlight (design D4).
- The web client does not compare a hit's chat with the asked one (no such check was found in the mapping). The check the task 1.1 plans (drop a hit of another chat) is the app's own belt; whether the server ever returns one is for 0.3.
- Order: not read; the web client renders the items as they come. Whether the server returns newest first is not determined (0.3 records the order as a boolean per chat kind).

### Finding that changes unit I (read this before 0.5)

**The web client does not build «Важные сообщения» with `search`.** The list in the chat panel (`ui.chunk.js`, exported container `ImportantListContainer`, hook `useImportantMessages`, its error tag `ImportantMessagesRequest`) calls registry **`get_media_messages`** with `types: ["important"]`, `prev: 40`, `next: 0`, a pivot, no query, and pages it with the reply's `info.has_prev`; it also refreshes the first page when the chat's last timestamp moves and applies the importance-change events. Details and keys are in `research-media.md` R-bundle. `restructure-chat-info-panel/research.md` R2.3 («the same `search` with the importance filter») is **wrong for the panel list** (it is right that `search` accepts `messages_filter.is_important`: the in-chat *search* panel has that switch, see above).

What this means for the tasks (a decision for 0.5, recorded here so that it is not lost):

- Unit I (2.1, 2.2) needs `get_media_messages`, i.e. **unit M's request and parser (3.1)**, not unit S's `search` with `important_only`. Its dependency "after S" in the tasks, design D2 («empty query is allowed only with `important_only`») and D4 («the important list is the same view with `important_only`») do not match the web client.
- The in-chat search with the importance switch (unit S) stays valid on `search`, but is a separate, optional filter of the field, not the important list.
- The row's visibility is not the one the design assumes (R1 row 10 says the backend restriction is off for channels; the bundle shows only this): the panel's row `chat-info-important` appears when (a) the page flag `importantMessages` is on, (b) the server's restriction `important_messages` (a table in the page config, per kind: private, groups, channels, namespaces; **not in the bundle**) enables it for the chat kind, (c) the chat record's `metadata.view_importants_list`, when present, is not false (absent counts as allowed), and (d) a check on the signed-in account's record (a predicate whose meaning was not traced). The repository's chat fixtures carry a `rights` array but no `metadata` key, so (c) is not observed here. For a person's card the rows exist only when a conversation exists (`canOpenAssetsBrowser` and `isImportanceEnabled` both need it).

### What is not determined by the bundle

| Question (task 0.2) | Result |
|---|---|
| Keys of a message hit | bundle shows `items[].data` (bare `ServerMessage`) and `items[].matches {text, filename, poll_title, poll_answers}` (app.js `search`) |
| Cursor for the next page of `search` | **not determined**: no request key; every caller sends `limit` ≤ 100 once; reply envelope has `page`, `pages` (repository fixture), unused by the bundle |
| Filter object keys for importance | bundle shows `messages_filter: { sender, after, before, is_important: true }`; `is_important` only when true (app.js, chat-search selector) |
| Empty query with the filter | the web client sends it (`query: ""`, trimmed; app.js `MF`: term longer than 1 **or** a filter set); **the server's answer not determined** (0.3) |
| Channels refused | the bundle offers the search and its importance switch for channels (`chat_info.search_in_channel`, `ui.chunk.js` filter list); a server refusal is **not determined** (0.3) |
| Whether the important list is `search` | **no**: it is `get_media_messages` with `types: ["important"]` (see above) |
| Wire spelling of `types` for the gallery | see `research-media.md` (`["image", "gallery"]`) |
| Link items carry title and favicon | see `research-media.md` (`preview.title`, `preview.favicon`, `preview.description`) |
