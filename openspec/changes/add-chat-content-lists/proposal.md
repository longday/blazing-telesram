# Proposal

## Why

The web client's chat panel has three rows that open lists of a chat's messages: **«Поиск в чате»**, **«Медиа, файлы и ссылки»** and **«Важные сообщения»** (the user's screenshot of 2026-11-30; gap table `restructure-chat-info-panel/research.md` R1 rows 8-10 and, for a person's card, 18-19). The app has none: search is global only (`message-search`, «First page only»), the media browser is not implemented (`get_media_messages` has been on the read allowlist since task 3.1, with its parser and a probe, and nothing in the app calls it), and the «⚡» important marker (`message-importance`) has no list behind it. The first two are open issues without a change (#35, #36 with #44's media tab); the third has no issue. The web client builds the important list with `get_media_messages` (`types: ["important"]`), not with `search`; this change builds it with the chat-scoped `search` filtered by importance, which the live read of 0.3 showed to answer for every chat kind (decision 1, design D2b).

All three are **reads**: no account is written.

## What Changes

**Unit S: «Поиск в чате» (#35).** A row in the panel's first view opens a search view inside the panel: a field, a result list of the chat's messages that match, the states of `message-search` (typing, loading, empty, failed, offline), the first page only. One new read request, the chat-scoped `search` (merged, 1.1; the server was shown to answer it for every chat kind, channels included). A text of fewer than 2 characters sends nothing, as in the global search.

**Unit I: «Важные сообщения».** A row (not for a channel) that opens the same list view filtered to the messages marked important in this chat, newest first, with no field and no query. It reuses unit S's request and engine with the importance filter and an empty query (the server answers that with the chat's important messages); its own work is the row, the title and the empty text. It needs nothing from unit M.

**Unit M: «Медиа, файлы и ссылки» (#36, #44's media tab).** A row, for every kind of chat, that opens a view with tabs «Файлы» and «Ссылки» (and, in unit G, «Медиа»). The read method, `get_media_messages`, is already on the allowlist and parsed (3.1); the app pages it backwards from the newest, 40 items a page, as long as the server says older items exist (`has_prev`). File rows show name, size, sender and date and reuse the existing download action (`attachment-download`); link rows show the address and, when the server gave one for that address, its title (a proto fix, task 3.1b, matches a title to its address by the preview's `url`: the merged parser matched them by position, which the live data showed to be wrong).

**Unit G: the «Медиа» tab** (pictures as a grid, one thumbnail for each message, forwarded pictures included; videos are files and are under «Файлы»; reuses the thumbnail loading and the viewer of the timeline; one proto task, 3.1c).

The panel entries of the person card («Медиа, файлы и ссылки», «Важные сообщения» of the person's private chat) are in `add-user-card-actions` unit C and use these views.

## Capabilities

### New Capabilities

- `chat-content-lists`: search inside one chat, the important messages of a chat, the files, links and media of a chat; the states, the paging and the read-only rule they share.

### Modified Capabilities

None. (`message-search` keeps its global scope; `message-importance` keeps «Importance is shown, not changed»: the list shows, never changes.)

## Impact

- Unit S: `crates/yandex-proto/src/request.rs` (a new `ReadRequest::SearchInChat`, the exact-list tests of `ALLOWED_METHODS` unchanged because `search` is already on it), `search.rs` (the request body and the reuse of the message-hit parser), `client.rs`, `bin/bt-probe.rs` (`search-chat`), `tests/wire_fixtures.rs`, `README.md` (all merged, 1.1; no new fixture: the request keys are fixed by 1.1's request test and the reply shape by `tests/fixtures/live-search.json`); `crates/chat-core` (`backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`: an in-chat search command, event and state), `crates/desktop` (`store.rs`, `yandex_backend.rs`, `info_panel.rs` for the row and the view, `desktop.rs`, `search_results.rs`, `tests.rs`).
- Unit I: `info_panel.rs`, `desktop.rs`, `tests.rs` only (`store.rs` if a test needs an accessor).
- Unit M: `request.rs` (`get_media_messages` added to `ALLOWED_METHODS` **on purpose**, with its exact-list test; merged, 3.1), a new `media_list.rs` in `yandex-proto` (and its module line in `lib.rs`; `media.rs` already exists for transfers), `client.rs`, `bin/bt-probe.rs` (`media`), fixtures (all merged, 3.1); **task 3.1b**: `media_list.rs` (the title matching) and the two synthetic fixtures corrected to the live key paths; `chat-core` and `desktop` as for S (the media row, `media_view.rs`, no change to `timeline.rs` or `viewer.rs`). Unit G: **task 3.1c** (`media_list.rs`: `pictures_of`) and the desktop files of 4.1, `desktop.rs` among them (the viewer opens from the list).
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
- An automatic retry of a Links first page that fails (the server answers a transient 503 on that list now and then): taken only if task 3.3 shows that first manual retries answer (decision 8).
- One grid cell for each picture of a gallery with a lazy thumbnail fetch (decision 10); paging the viewer across messages; opening a link (O3); the preview's favicon and description.

## Decisions

1. **One read request serves «Поиск в чате» and «Важные сообщения».** Why: the live read of 0.3 shows that `search` with `messages_filter { is_important: true }` and an empty query is accepted for every chat kind that was asked and answers with hits in the chats that have important messages (7 of 119, 1 to 9 hits, in the same reply shape; that they are exactly the important messages is the filter's purpose, to be confirmed by 2.2), so the importance list needs no new method and no wait for unit M. Considered and not taken: the web client's own route, `get_media_messages` with `types: ["important"]` (paged by `has_prev`, complete): it answers live (0.4: 116 of 118 chats give the same count as `search`, 2 give fewer) but it would put unit I behind unit M's engine and the media research, and the cost of `search`, no cursor (a chat with more than 100 important messages lists its 100 newest and says so), was not met (the most seen was 9). Revisit trigger in design D2b.
2. **A new `ReadRequest::SearchInChat`, not an extra field on `Search`.** Why: the global `Search` never sends a chat id (its tests pin that), and a second variant leaves every caller and test of the global search untouched.
3. **Result rows open nothing.** Why: jump-to-message does not exist (#34). The list is still useful: the user can read and select the text (`text-selection`). Cost: a user may expect a click to jump; the empty hover state tells them nothing is clickable (no pointer cursor).
4. **First page only for search, cursor paging for media.** Why: `message-search` already decided «First page only» for the same `search` method; `get_media_messages` is a cursor read in the web client (pivot, `info.prev`), so its lists page on scroll to the end, as long as the reply's `info.has_prev` says older items exist (confirmed live by 0.4).
5. **File rows reuse `attachment-download`, no second download code.** Why: rule «no second convention»; the media list items are messages in the shape the timeline already parses (confirmed live by 0.4), and the row calls the store's download entries that the timeline's card calls.
6. **Links: show, copy-free, no opener.** The app has no «open a URL» action today, so a link row shows its address and title as selectable text. Adding an opener is a separate decision (open question O3).
7. **A page is 40 items for every tab** (`MEDIA_PAGE` stays 40; the earlier 50 is dropped). Why: it is the web client's own value, and 0.4 found 40 and 50 the same to the user. Cost: none that was measured.
8. **A failed page is shown as failed, with a manual retry, and nothing retries by itself.** Why: the server answers a transient 503 on the Links list in some first pages (seen in 0.4; not counted); showing it as an empty list would be a lie and a silent retry loop is a rule-2 hazard. Cost: the user presses «Повторить» for what a retry would have fixed. Revisit trigger: task 3.3 counts the Links first pages that end in `media-error` and whether the first manual retry answered.
9. **A link's title is matched to its address by the preview's `url`, never by position.** Why: previews are absent for 45 of 92 sampled link rows and one reply had 5 previews for 25 addresses, so positions say nothing (0.4); a title that belongs to another address is worse than none (69 % of addresses have none anyway). Cost: if a preview's `url` is not the address string the share of titled addresses drops; [INFERENCE] that it is, checked by 3.3 against 0.4's 31 %.
10. **The «Медиа» grid shows one cell for each message, not for each picture.** Why: 600 of 854 sampled picture rows are galleries and the timeline's loader fetches one thumbnail a cell, so a cell for each picture would fetch every picture of a long gallery at once. The cell shows the first picture and a count. Cost: a gallery's later pictures are reached in the viewer; per-picture cells with a lazy fetch are a follow-up.
11. **Forwarded pictures and files are listed under the forwarding message.** Why: the server's lists return the forwarding message, which has no picture of its own (20 of the sampled picture rows, in 11 replies, were such messages); skipping them would leave out pictures the server itself lists. [INFERENCE] that the web client shows them. Task 3.1c's `pictures_of` reads the first original that has one (as the merged parser does for files). Cost: a picture quoted in a reply is not observed live; the parser treats it as the synthetic tests do.
12. **The «Медиа, файлы и ссылки» row is shown for every chat kind, a channel and the chat with oneself included.** Why: 0.4 read the lists on every kind that was asked and the server answered; unlike the importance row, there is no standing policy that hides it. The importance row stays hidden for a channel (0.5).

## Open Questions

- **O1** Are result rows that open nothing acceptable until #34 (default yes)?
- **O2** Should «Важные сообщения» also be reachable from the chat header or the sidebar (default no: only the panel, like the web client)?
- **O3** Open a link in the system browser from the Links tab? A new «open URL» capability would need its own consent text; default no in this change.
- **O4** Include unit G (the «Медиа» tab) now, or only files and links (default: both, G last and separable)?
