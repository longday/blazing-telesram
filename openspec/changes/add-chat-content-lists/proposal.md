# Proposal

## Why

The web client's chat panel has three rows that open lists of a chat's messages: **«Поиск в чате»**, **«Медиа, файлы и ссылки»** and **«Важные сообщения»** (the user's screenshot of 2026-11-30; gap table `restructure-chat-info-panel/research.md` R1 rows 8-10 and, for a person's card, 18-19). The app has none: search is global only (`message-search`, «First page only»), the media browser is not implemented (`get_media_messages` is outside the read allowlist), and the «⚡» important marker (`message-importance`) has no list behind it. The first two are open issues without a change (#35, #36 with #44's media tab); the third has no issue. The web client builds the important list with `get_media_messages` (`types: ["important"]`), not with `search`; this change builds it with the chat-scoped `search` filtered by importance, which the live read of 0.3 showed to answer for every chat kind (decision 1, design D2b).

All three are **reads**: no account is written.

## What Changes

**Unit S: «Поиск в чате» (#35).** A row in the panel's first view opens a search view inside the panel: a field, a result list of the chat's messages that match, the states of `message-search` (typing, loading, empty, failed, offline), the first page only. One new read request, the chat-scoped `search` (merged, 1.1; the server was shown to answer it for every chat kind, channels included). A text of fewer than 2 characters sends nothing, as in the global search.

**Unit I: «Важные сообщения».** A row (not for a channel) that opens the same list view filtered to the messages marked important in this chat, newest first, with no field and no query. It reuses unit S's request and engine with the importance filter and an empty query (the server answers that with the chat's important messages); its own work is the row, the title and the empty text. It needs nothing from unit M.

**Unit M: «Медиа, файлы и ссылки» (#36, #44's media tab).** A row that opens a view with tabs «Файлы» and «Ссылки» (and, in unit G, «Медиа»). One new read method, `get_media_messages`, paged backwards from the newest. File rows show name, size, sender and date and reuse the existing download action (`attachment-download`); link rows show the address and title.

**Unit G: the «Медиа» tab** (pictures and videos as a grid; reuses the thumbnail loading and the viewer of the timeline).

The panel entries of the person card («Медиа, файлы и ссылки», «Важные сообщения» of the person's private chat) are in `add-user-card-actions` unit C and use these views.

## Capabilities

### New Capabilities

- `chat-content-lists`: search inside one chat, the important messages of a chat, the files, links and media of a chat; the states, the paging and the read-only rule they share.

### Modified Capabilities

None. (`message-search` keeps its global scope; `message-importance` keeps «Importance is shown, not changed»: the list shows, never changes.)

## Impact

- Unit S: `crates/yandex-proto/src/request.rs` (a new `ReadRequest::SearchInChat`, the exact-list tests of `ALLOWED_METHODS` unchanged because `search` is already on it), `search.rs` (the request body and the reuse of the message-hit parser), `client.rs`, `bin/bt-probe.rs` (`search-chat`), `tests/wire_fixtures.rs`, `README.md` (all merged, 1.1; no new fixture: the request keys are fixed by 1.1's request test and the reply shape by `tests/fixtures/live-search.json`); `crates/chat-core` (`backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`: an in-chat search command, event and state), `crates/desktop` (`store.rs`, `yandex_backend.rs`, `info_panel.rs` for the row and the view, `desktop.rs`, `search_results.rs`, `tests.rs`).
- Unit I: `info_panel.rs`, `desktop.rs`, `tests.rs` only (`store.rs` if a test needs an accessor).
- Unit M: `request.rs` (`get_media_messages` added to `ALLOWED_METHODS` **on purpose**, with its exact-list test), a new `media_list.rs` in `yandex-proto` (and its module line in `lib.rs`; `media.rs` already exists for transfers), `client.rs`, `bin/bt-probe.rs` (`media`), fixtures; `chat-core` and `desktop` as for S.
- **File overlaps:** `info_panel.rs`, `desktop.rs`, `tests.rs`, `store.rs`, `backend.rs`, `client.rs`, `model.rs` are also edited by `restructure-chat-info-panel` (unit P adds the first view and `InfoView`) and by `add-user-card-actions`. Tasks "Precondition" and "Order": unit P first; this change's units after it; none starts on a file another claim holds (rule 1). This proposal does not edit `DEPENDENCIES.md`: the Integrator adds the section when it is merged.

## Non-goals

- **Jump to the message** (#34 is not implemented): a result row shows the message and opens nothing; no row is a button that does nothing (rule 2). When #34 lands, the rows get the jump in that change.
- Search by sender, date or type filters; the web client's filter object (`sender`, `after`, `before`) is not offered. Only the importance filter, for unit I.
- Searching all chats from the panel (the global search stays in the sidebar), searching a channel's comments, and any write: pinning, marking important (#62), deleting.
- A search index or an offline copy: results are online only and are not stored in the offline cache.
- Calls and the person card: `add-user-card-actions`.

## Follow-ups

- #34 (jump to a message), then results become openable.
- #63 (pins list) would reuse the unit S/I list view.
- Paging beyond the first page of a search: the server's reply has no cursor (0.2, 0.3), so the page of 100 is the bound.
- The important list on `get_media_messages` (paged by `has_prev`, the web client's route) if a chat shows the «first 100» notice on it or the two requests disagree (design D2b revisit trigger); only the request and the paging change.

## Decisions

1. **One read request serves «Поиск в чате» and «Важные сообщения».** Why: the live read of 0.3 shows that `search` with `messages_filter { is_important: true }` and an empty query is accepted for every chat kind that was asked and answers with hits in the chats that have important messages (7 of 119, 1 to 9 hits, in the same reply shape; that they are exactly the important messages is the filter's purpose, to be confirmed by 2.2), so the importance list needs no new method and no wait for unit M. Considered and not taken: the web client's own route, `get_media_messages` with `types: ["important"]` (paged, complete): it is not observed live, it would put unit I behind unit M's engine and the media research, and the cost of `search`, no cursor (a chat with more than 100 important messages lists its 100 newest and says so), was not met (the most seen was 9). Revisit trigger in design D2b.
2. **A new `ReadRequest::SearchInChat`, not an extra field on `Search`.** Why: the global `Search` never sends a chat id (its tests pin that), and a second variant leaves every caller and test of the global search untouched.
3. **Result rows open nothing.** Why: jump-to-message does not exist (#34). The list is still useful: the user can read and select the text (`text-selection`). Cost: a user may expect a click to jump; the empty hover state tells them nothing is clickable (no pointer cursor).
4. **First page only for search, cursor paging for media.** Why: `message-search` already decided «First page only» for the same `search` method; `get_media_messages` is a cursor read in the web client (pivot, `prev_num`), so its lists page on scroll to the end.
5. **File rows reuse `attachment-download`, no second download code.** Why: rule «no second convention»; the media list items are messages in the shape the timeline already parses (to be confirmed by 0.4).
6. **Links: show, copy-free, no opener.** The app has no «open a URL» action today, so a link row shows its address and title as selectable text. Adding an opener is a separate decision (open question O3).

## Open Questions

- **O1** Are result rows that open nothing acceptable until #34 (default yes)?
- **O2** Should «Важные сообщения» also be reachable from the chat header or the sidebar (default no: only the panel, like the web client)?
- **O3** Open a link in the system browser from the Links tab? A new «open URL» capability would need its own consent text; default no in this change.
- **O4** Include unit G (the «Медиа» tab) now, or only files and links (default: both, G last and separable)?
