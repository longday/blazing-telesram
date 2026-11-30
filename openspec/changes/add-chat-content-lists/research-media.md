# Research: media, files and links of a chat (`get_media_messages`)

Notes of the change `add-chat-content-lists` (CCL) for units M (files and links) and G (the picture grid), and for the important list (see the finding below). One writer at a time per section: **R-bundle** is task 0.2 (static, below); R-media-live is 0.4 (after 3.1), R-app-media 3.3, R-app-grid 4.2. The sister note is `research-search.md` (in-chat `search`); the method, the build and the file list are recorded there once and are not repeated: **build 3.7.5, files under `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/web/`, read on 2026-11-30, anonymous and cookie-less, nothing called** (see "Method" in `research-search.md`). No code is reproduced; names of wire methods, keys, i18n keys and module roles only.

## R-bundle (task 0.2, static, 2026-11-30)

### The request

Bundle shows (app.js, the backend class method `getMediaMessages`; every caller below goes through it):

- **Wire method and route:** registry **`get_media_messages`**, CSRF off (`enableCSRF: false`): a read on the bare cookie, like `search`.
- **Request keys on the wire:** `chat_id`, `pivot_id`, `prev`, `next`, `types`, `query`, `invite_hash`, `link_options`, `messages_filter`. **The wire keys are `prev` and `next`**: `prevNum` / `nextNum` (and `prev_num` / `next_num`, as `restructure-chat-info-panel/research.md` R2.3 wrote them) are only the JavaScript parameter names. The method's own default is 5 for both when a caller omits them; the server's default is not determined. `undefined` keys are not sent.
- **The pivot:** `pivot_id` is a **microsecond** timestamp (the client multiplies milliseconds by 1000). The first page is `now − 1`; the next, older page is `cursor − 1` where **the cursor is the timestamp of the oldest message of the previous page**; both with `next: 0` and `prev: <page size>`. The viewer's paging in the other direction (newer pictures) is `pivot = timestamp + 1`, `prev: 0`, `next: 10`; older is `pivot = timestamp − 1`, `prev: 10`, `next: 0`. So **`prev` counts older items, `next` newer ones, and the pivot itself is excluded by the ±1** (whether the server includes the pivot is not determined; the client's ±1 suggests it does).
- **Page sizes** the web client uses: 40 for the panel's files, links and important lists, 36 for the picture grid, 100 for the files and links tabs of the in-chat search, 20 in the quick-access panel, 10 in the viewer. The largest honoured value is not determined.
- **`types` spelling** (the answer to «how `image/video` is spelt for the gallery»): the values seen are **`["file"]`** (files), **`["link"]`** (links), **`["image", "gallery"]`** (the picture grid of the panel, `info-panel.chunk.js`, the list `["image","gallery"]` handed to the paging hook; and the viewer's map `image → ["image","gallery"]`, `file → ["file"]` in `ui-additionals.chunk.js`) and **`["important"]`** (the important list, below). **No `video` value occurs in any `types` list of the build**: the grid shows images and multi-image messages (`gallery`) only, and the app's own rule (a video is a file with a video extension, `add-media-playback` D8) matches a tab that has no video type. The design's `["image","video"]` (D5) has no bundle basis; whether the server accepts `video` is not determined (0.4).
- **`query`:** an optional string (the tabs' own search box; empty string or absent when empty).
- **`link_options`** (links tab only): `{ favicon_size: 120, multiple_links: true, filter_links: true }`. `multiple_links` makes one reply item carry several addresses; what `filter_links` filters is not determined.
- **`messages_filter`:** the same object as for `search` (`sender`, `after`, `before`, `is_important: true`; see `research-search.md`); the in-chat search panel passes it to the files and links tabs too. The panel's plain tabs send none.
- **`invite_hash`:** the app sends none.

### The reply

Bundle shows (the method's `then` and the paging hook `useCallback` of the shared media-browser request, app.js module of `MediaBrowserRequest`):

- **Top-level keys:** `info`, `messages`, `metadata`. **`info` keys read: `has_prev` and `has_next`** (booleans: more older items, more newer items). The hook that pages older items stops when `info.has_prev` is false; the viewer reads `has_prev` and `has_next` for its two directions. Other `info` keys are not determined.
- **Order:** `messages` and `metadata` come **oldest first** (the client reverses both to get newest first) and are **parallel arrays**: `metadata[i]` belongs to `messages[i]`. The next cursor is the timestamp of the oldest message of the page.
- **Rule for "is there more":** the web client trusts `info.has_prev`, never "the page was full". Design D5's `more` («true while a page came back full») should read `info.has_prev` when the reply carries it.
- **A message item** is `{ ServerMessage: { ClientMessage: { Plain: { ChatId, PayloadId, … } }, ServerMessageInfo: { Timestamp, From, … }, ForwardedMessages?, MentionedUsers? } }`: the web client runs each item through the same deserializer that wraps a plain message from the history (`deserializePlainMessageWrapped`, which reads `item.ServerMessage` and `Plain.ChatId`). This is the **wrapped form that the repository's history parser reads** (`wire.rs` reads `row.ServerMessage`), **not the bare `ServerMessage` of a `search` hit** (`items[].data`). So the media item needs no new message parser: unwrap `ServerMessage` and call `parse_server_message`, as for a history row. Whether the live reply is byte-compatible is for 0.4.
- **`metadata[i]`** is an object with: `matches` (arrays of matched fragments; the client defaults `filename`, `links`, `first_link_title`, `first_link_snippet` to the query when a query was sent), and, for the links tab, **`links`** (the addresses of that message, an array of strings) and **`preview`** (see below).
- The client drops items it deleted locally and, for deleted-message events, removes them from the list; it does not check the item's chat against the asked one (no such check found).

### Files

Bundle shows (app.js, files transform; `info-panel.chunk.js`, the file row):

- A file item is a message for which the client's "has a file" predicate holds; **the files of a forwarded message** (`ForwardedMessages`) **also yield items**, attached to the parent message's key (parent chat and timestamp), deduplicated by key. A message with several files is one item per message in the list (the file row reads the normalised `file_info` of the message). A forwarded file therefore appears under the forwarding message's timestamp, not the original's.
- The row shows the file's name, a size line, the sender (display name of the message's sender, from the users the client already knows) and the date; actions (menu, open, download) come from the message, the same record the timeline uses (`downloadData`, `fileType`). The key path of name and size inside the message is the timeline's one (`Plain` attachment record); it was not re-traced here.
- `matches.filename` (array) feeds the highlight of the tab's own search box; this change shows no highlight.

### Links

Bundle shows (app.js, links transform; `ui.chunk.js`, the link row builder; `info-panel.chunk.js`, the panel's link row):

- **One list item per address**: the client flat-maps a message's `metadata.links` into items, taking `preview` by the same index (`preview` may be one object or an array of them, one per link). So a message with three links is three rows of the same message.
- **Title and favicon are carried:** `preview.title`, `preview.favicon` (an image URL the client puts in an `<img src>`; the size asked is 120 by `link_options`), and, in the panel's row, `preview.description`. The panel's row also reads a message-level preview (a normalised `preview` of the message with `title`, `description`, `image.src` and a validity time compared with now) before the reply's, and falls back to the reply's. `matches.first_link_title` and `matches.first_link_snippet` carry the highlight fragments of the title and of the description. Whether `preview` is always present is not determined; the client's row works without it (a plain link icon, no title).
- The row's address text is the address with a leading `mailto:` removed; the row's actions are open, copy and forward (the client's menu). The app's design has no opener and no forward (design D5, proposal D6).
- **The favicon is a URL that a client loads:** fetching it would be a network path that no part of this app has (proposal D6). The first view of the app should show the icon of the "link" kind, not the favicon, unless 0.6 decides otherwise.

### Pictures («Медиа», unit G)

Bundle shows (`info-panel.chunk.js`, the media-browser container; `ui-additionals.chunk.js`, the viewer):

- Request: `types: ["image", "gallery"]`, page 36, newest first, paged by `info.has_prev` (same hook as files and links; the hook is `MediaBrowserRequest`).
- The grid keeps from each message only its image media (transform to `["image"]` media, one thumbnail each; that a multi-image message gives several was not traced); a row of the grid has a fixed height (114) and several thumbnails; a click opens the viewer with the grid's items reversed (oldest first) and the clicked index, and the viewer pages further in both directions with the same request (`types` mapped from `["image"]`).
- The empty text of the grid: i18n `chat_info.media_in_chat_empty` («В этом чате пока нет изображений. …»); the section's title in the panel is «Картинки, файлы и ссылки» (`assets_browser.menu_title`) or «Медиа, файлы и ссылки» (`chat_info.media_files_and_links`, the label of the row).

### The important list (this answers the question "how is «Важные сообщения» called")

Bundle shows (`ui.chunk.js`, container `ImportantListContainer`, hook `useImportantMessages`, error tag `ImportantMessagesRequest`):

- **`get_media_messages` with `types: ["important"]`**, `prev: 40`, `next: 0`, the pivot as above, **no `query`**, no `messages_filter`, paged by `info.has_prev`. Newest first after the client's reversal.
- The reply's messages are full messages; the client inserts the ones it has not cached into the timeline's message cache and lists them; a row click opens that message in the timeline (`from: "important_messages"`). It also updates the list on importance-change events and reloads the first page when the chat's last timestamp moves.
- Empty and error texts: i18n `important_messages.empty_title` («Важных сообщений нет»), `empty_description` («Чтобы добавить сообщения в Важные, нажмите ⚡ или «Сделать важным» в меню сообщения»), `error_title` («Ошибка загрузки»), `error_description`.
- Consequence: **unit I's request is this one, not `search` with `is_important`** (see `research-search.md`, "Finding that changes unit I"). The design's D2/D4 text for the important list and the dependency "I after S" do not match the web client; unit I depends on unit M's request and parser.

### Channels, private chats, persons

Bundle shows no exclusion by chat kind for the media row: the chat card passes the media row's handler unconditionally, for a group and a channel alike (`info-panel.chunk.js`); the person card shows it only when a conversation with the person exists (`canOpenAssetsBrowser`). The importance row is conditional (flag, server restriction table, chat `metadata.view_importants_list`; see `research-search.md`). Whether the **server** answers `get_media_messages` for a channel, a private chat or the self chat is **not determined** here (task 0.4).

### Amendments the bundle suggests for 0.6 (and 0.5)

For the closing tasks to weigh; nothing here edits an artifact.

1. **Wire keys:** `prev` / `next` (not `prev_num` / `next_num`); the body of a page is `{chat_id, pivot_id, prev, next: 0, types, …}` with the pivot rule above (tasks 3.1: the pivot is the oldest timestamp minus one, matches).
2. **`types`:** `["file"]`, `["link"]`, `["image","gallery"]`, `["important"]`; no `video`. `MediaKind` of the contract gets a fourth value `Important`, or unit I carries its own request variant; the design's `["image","video"]` goes away.
3. **"More":** `info.has_prev`, with "page came back full" as the fallback only when `info` is missing.
4. **Parser:** the media item is a history row (`ServerMessage` wrapper), the metadata is a parallel array; a link row is one per address; forwarded files count.
5. **Unit I** moves to `get_media_messages` (`types: ["important"]`) and after unit M's request; its own spec text (no query, no filter; the empty texts above are the web client's) is for 0.6/0.5 to decide; the order of units (S, I, M, G) of the Merge units paragraph no longer fits it.
6. **Links:** carry the title (and the description); the favicon is a URL the app must not fetch without a decision.

### What is not determined by the bundle

| Question (task 0.2) | Result |
|---|---|
| Keys of a media item | bundle shows `{ServerMessage: …}` wrapped messages (as history rows) plus a parallel `metadata[i]` with `matches`, and for links `links` and `preview` (app.js, `getMediaMessages`) |
| Reply top-level keys | bundle shows `info` (`has_prev`, `has_next`), `messages`, `metadata`; other `info` keys **not determined** |
| Cursor for the next page | bundle shows the pivot rule: `pivot_id` = oldest timestamp of the last page − 1, `prev` = page size, `next` = 0 (app.js, the media-browser hook) |
| Spelling of the picture types | bundle shows `["image","gallery"]`; `video` **not determined** (never sent) |
| Link items carry title and favicon | bundle shows `preview.title`, `preview.favicon`, `preview.description`, `matches.first_link_title` (`ui.chunk.js` link row, `info-panel.chunk.js` link row) |
| Channels refused | the bundle shows no exclusion; the server's answer **not determined** (0.4) |
| Largest page size honoured | **not determined** (the client uses 10 to 100) |
| Whether the pivot is included | **not determined** (the client's ±1 suggests it is) |
| Filter `messages_filter` on this method | the client sends it with the in-chat search's tabs; the server's use is **not determined** |
