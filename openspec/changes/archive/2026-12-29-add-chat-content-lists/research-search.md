# Research: in-chat search and the important filter

## R-app-search

Guarded release app, 2026-12-25. Hits for a common word: yes. Blank field sent a request: no. Nonsense word showed no results: yes. Switching chats reset the panel: yes. No-connection notice with outbound networking denied to the process: yes. Foreign hits are excluded in the protocol tests; live messages were not exported to check identity.

## R-app-important

Row visible in a group and a private chat: yes. Row visible in a channel: no. Empty notice: yes. Importance toggle in the list: no. Group count equal to `bt-probe media <chat> important --limit 100`: yes. Probe full: no. More-results notice observed: no. Outbound writes observed: no. Newest-first order checked by engine tests. Mark/unmark in the web client and re-open: not run; requires user action.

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

## R-search-live (task 0.3, live, reads only, 2026-12-02)

### Method

`bt-probe search-chat <chat> <query> [--important]` (task 1.1's request and parser, `2157110`), built in `bt-vm` (`cargo build --locked --offline --release -p yandex-proto --bin bt-probe`, own copy of the tree, removed afterwards), run with the VM's signed-in session and `BT_WRITE_ONLY_CHAT` set to an id that matches no chat (the command is a read and the guard does not apply to it; the variable is the belt). **Two builds.** The full sweep below ran on a probe built from `12e737b` (the tip of `origin/main` at the start of the session). `main` had meanwhile moved on, so the four-kind and empty-query-with-importance checks were **re-run on a probe built from `main` `d61a0fc`** (21 chats of the four kinds, plain, plain with the empty query, `--important` and `--important` with the empty query, 84 requests, and the one-letter query on 6 chats, 12 requests): **every count equals that of the sweep** (the same chats give the same `items`, `full`, `total`, `pages`, `newest-first`; `foreign=0`, `skipped=0`; the same chats have hits with the empty query and the importance filter). **Capture route as decided in `tasks.md` 0.3: counts and booleans only, no raw capture, no fixture, no code.** Only what the command prints was kept: `items`, `hits`, `foreign`, `skipped`, `limit`, `full`, the envelope's `total/limit/page/pages`, `newest-first`, `bodies text/other`; the stderr log of the command was not kept (and it stops at `debug`). The chat ids were read by a script inside the VM (`bt-probe chats`, a list with names and ids that stayed in the VM and was deleted) and never printed; the member counts used to pick the small groups come from `members` (the first page of 50, counted, nothing printed). The probe's first page is fixed at `limit` 100.

The account's chat list: **72 groups, 3 channels and 44 private rows = 119 distinct chats; the 44 private rows are 43 partner chats and the self chat** (a private row too). Queries: the common Russian words «не» (a plain 2-letter query), «что», one letter «и», and the empty query. **Request totals.** The sweep script walked four lists (`self`, `channels`, `privates`, `groups`) and the `privates` list held all 44 private rows, **so the self chat was requested twice per variant**: 120 requests per variant, **119 distinct chats**. The three-way sweep is 360 replies (3 × 120), of which 357 are distinct (chat, variant) pairs; the empty-query sweep is 120 replies for 119 chats. Altogether 518 `search-chat` requests on the first build (18 + 8 in the first small-group runs, 360 and 132 in the sweeps) plus 96 on the second (614, every request a read) and 40 `members` reads.

### Result per chat kind

Rows are the sweep of **every** chat of the kind (distinct chats counted once; the self chat is its own row and is not in the partner row) with the query «не», three ways: plain, `--important`, and `--important` with the empty query. "answers" = the reply parsed by `parse_in_chat` (exit 0, an envelope, `items == hits`); "refuses" = an error or a reply `parse_in_chat` rejects.

| Chat kind | Answers / refuses / not tried | Plain «не» | `--important` «не» | `--important`, empty query |
|---|---|---|---|---|
| Small group (3-8 members; 9 tried with «не» and «что», and all 72 groups in the sweep) | **answers** 72 of 72 groups, 0 refused | hits in 46 of 72, 3 full (100 of 100) | hits in 4 of 72 (at most 4) | hits in 6 of 72 (at most 9) |
| Private chat (43 partners) | **answers** 43 of 43, 0 refused | hits in 38 of 43, 9 full | 0 of 43 | hits in 1 of 43 (1) |
| Channel (3) | **answers** 3 of 3, 0 refused | hits in 2 of 3 (at most 46) | 0 hits in 3 of 3 (accepted without error; zero hits does not show whether a channel can hold or return an important message, so the filter's effect on a channel is **not observed**) | 0 hits in 3 of 3 (same) |
| Self chat (1) | **answers** 1 of 1, 0 refused | 1 hit | 0 (empty only) | 0 (empty only) |

Nothing is "not tried" per kind. What was **not** tried or **not observed**: a limit other than 100 (the probe's request is fixed), a second page (no request key exists, R-bundle), a channel whose importance filter returns a hit (none of the 3 did), a chat the account is not in, a filter of sender or period, and a query of only blanks.

### What the replies show (booleans and counts)

- **No reply was refused or malformed**: every request exited 0 with a parsed envelope; the contingency of the task (a `parse_in_chat` refusal, or `items` above 0 with `skipped` equal to `items`) **did not occur**; no probe-chain task is needed.
- **`foreign=0` on every reply** (0 of 360 sweep replies and of the 158 others): the server honours `chat_id` for every chat kind and with and without the filter. The drop of a foreign hit stays as the belt it is; the server was never seen to send one.
- **`skipped=0` on every reply**: every item has an address `(chat, timestamp)`; `hits == items` always.
- **Newest first**: `newest-first=true` on every reply that has at least two hits (82 replies in the sweep), `false` on none; the rest are `unknown` (zero or one hit).
- **Non-text hits exist**: `bodies other>0` on replies of 5 of the 9 small groups tried first (other 1-8 per reply), so the placeholder of design D2/D4 is exercised by real data.
- **Envelope**: `total == items` on every reply, `limit` the asked 100, `page=1`, **`pages=1` on all 360 sweep replies, including the 12 full ones (`items=100`, `total=100`)**. The envelope of a full page does not say that more exist: `total` is capped at the page. Only `items == limit` says "there may be more" (design D3's `full` is the only usable signal).
- **Counts with the importance filter** (what was observed, no more): in every chat the `--important` «не» reply has **no more hits than** the plain «не» reply of that chat and **no more than** the `--important` empty-query reply (1 against 9, 4 against 6, 2 against 3, 2 against 2 in the four groups that have hits; 0 elsewhere), and a filtered reply never reached 100 (the largest, the empty-query one, is 9). **Not checked:** the probe prints no id, time, text or importance flag of a hit, so whether the filtered hits are a subset of the unfiltered ones, and whether each is a message marked important, **was not verified**; only the count relation was seen.

### The empty query

- **Empty query, no filter: answers with no hits** on every chat: 120 replies (119 distinct chats, the self chat twice), `items=0`, **0 with a hit** (chats that give 100 hits for «не» give 0 for the empty query). The server does not list a chat's messages for an empty query; the unit S field must not send one (it never did, design D2).
- **Empty query with `--important`: answers with hits in 6 groups and 1 private partner chat of the 119 chats** (1 to 9 hits, newest first on every reply with 2 or more hits), none elsewhere, in the same reply shape (same parser). The web client's `query: ""` with `messages_filter: { is_important: true }` (R-bundle) is therefore **accepted** by the server and answers; that the hits are the chat's important messages is what the filter is for, but the probe prints no importance flag, so it was not verified here.
- **One letter** (the web client never sends one). **Measured:** «и» **without** the filter gave 0 hits on 6 of 6 chats (the self chat, a channel, 2 private chats, 2 groups; on both builds) where «не» gave 1, 46, 100, 100, 100 and 100 hits; «и» **with** `--important` gave 2 and 4 hits in the two groups that have hits for the empty query with the filter and 0 in the other four (which have none). «не» (two letters) was measured with the filter in every chat (the sweep). «что» (three letters) was probed only without the filter, on 9 small groups. Not measured: any other single character, or any two-letter query other than «не».
  - **Inferred server rule [INFERENCE]:** the server may apply a minimum query length unless a filter is set (this is also the web client's own gate: a trimmed term longer than one character, or a filter set; R-bundle). The six zero results do not show it: they are also what a search that never matches this one word would give, and only the contrast with the filtered reply of the same letter in two groups points that way.
  - **Proposed client policy (not a measurement):** the field sends no request for a trimmed query shorter than 2 characters, like the web client (Amendment 3).

### Amendments (for 0.5; not applied here)

0.5 owns the artifacts. What it must change or confirm:

1. **Design D1, channels.** The server answers the in-chat search for a channel (3 of 3, hits 2 of 3, no foreign; newest first on the one reply that can tell): the sentence «search and media are shown if the live read says the server answers for a channel, otherwise hidden by a rule recorded in 0.3, 0.4» resolves, **for search, to: shown for a channel** (the same row, «Поиск в канале» is the web client's own label, R-bundle). No rule hiding the search for a channel is needed. **Importance for a channel is unverified, not a live finding:** the three channels returned 0 hits with the filter, so 0.3 shows only that the filter is accepted there. D1's hiding of the importance row for a channel rests on R1 row 10 alone, which R-bundle (line 53) says the bundle does not confirm (the restriction table is not in the bundle); 0.5 keeps it as an existing policy choice, or decides otherwise, labelled as such. The media half of the sentence belongs to 0.4.
2. **Design D2, empty query.** Replace «Empty query is allowed only with `important_only`» by what was measured: the server **accepts** an empty query with `important_only` and answers with hits in the chats that have important messages (1 to 9 hits in 7 of 119 chats; that the hits are those messages is the filter's purpose, not verified by the probe), and **an empty query without the filter answers with no hits** (so the app never sends it: a blank field sends no request, as 1.2 already tests). **Unit I's routing is 0.5's decision**: both the empty-query `search` with `important_only` (answers, same parser, newest first, no new request; the reply has no cursor (R-bundle) and the probe's page is 100, so **[INFERENCE]** a chat with more than 100 important messages would lose the oldest; the most seen is 9) and the web client's `get_media_messages` with `types: ["important"]` (R-bundle; pages with `has_prev`, needs unit M's request; its answer is task 0.4's) are candidates; unit I is therefore **not** split off for want of an answer from `search`, and the choice is between the two requests (the R-bundle finding says which one is the web client's route).
3. **Design D2 and spec «Search states and bounds», one-letter query: a proposed policy, not a measured server rule.** Measured: a one-character query without the filter gave 0 hits on 6 of 6 chats (see "One letter"); the server's rule behind it is an inference. **Proposed:** the field sends no request for a trimmed query shorter than 2 characters (as the web client's gate does) and shows what a blank field shows, rather than «nothing found», which would claim a search was made. The 1.2 tests list gains «a one-character query sends no request».
4. **Design D3, `full`.** Confirmed and made exact: `full` is `hits.len() == limit`, and **the envelope's `total` and `pages` must not be shown or used** (`total` equals the page's item count even when the page is full: 12 full replies with `total=100`, `pages=1`). The text is «Показаны первые N» (N = limit) on a full page, nothing on a short one.
5. **Order.** The server's order is newest first (true on every reply that can tell, false on none): D4's «newest first» needs no sort in the app; whether the app sorts anyway is 0.5's choice, a hit list keeps the server's order.
6. **Fixture wording (0.5 owns these files).** Design D2's «the exact keys are fixed by the sanitised fixture of 0.3» reads «fixed by 1.1's request test and `tests/fixtures/live-search.json`» (D1 and D2 are otherwise as above), and the «a sanitised fixture» of the proposal's unit S line reads the same; no fixture of 0.3 exists, by the capture route.
