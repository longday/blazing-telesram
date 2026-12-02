# Tasks: add-chat-content-lists

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[approval]** = needs the user's explicit yes first; **[static]** = no account, public files and the repository only; **[unit S|I|M|G]** see "Merge units". All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the app's package is `blazing-telesram`); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file.

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity, no hunk exceptions (rule 1); every merge compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]`, no new `allow(` (rules 2, 3); a task not started locks nothing (rule 6). Behaviour tasks are **red first**. **Every task of this change is a read: nothing is written to the account.** Live tasks set `BT_WRITE_ONLY_CHAT` to an id that matches no chat anyway, as a belt for any bug. `openspec/changes/DEPENDENCIES.md` is **not** edited here: the Integrator adds the section and records merge hashes and live results.

## Contracts (fixed here)

- `ReadRequest::SearchInChat { chat: String, query: String, limit: u32, important_only: bool }` and `ReadRequest::MediaMessages { chat: String, kind: MediaKind, before: Option<i64>, limit: u32 }` with `MediaKind { File, Link, Media }` in `yandex-proto`; parsers `search::parse_in_chat(...)` (the message-hit parser reused) and `media_list::parse_media_list(...)` (a new module `media_list.rs`; the existing `media.rs` is the avatar and file transfer code and is not touched).
- chat-core: `Command::SearchInChat { seq, chat, query, important_only }`, `Command::LoadMedia { chat, kind, before }`, states `InChatSearch`, `MediaState` as in design D3, D5; the same names on `Backend` (`search_in_chat`, `media_messages`) and on `ChatStore`.
- `InfoView` (from `restructure-chat-info-panel` D2) gains `Search`, `Important`, `Media(MediaTab)`. Selectors: `info-row-search`, `info-row-media`, `info-row-important`, `chat-search`, `chat-search-field`, `chat-search-hit`, `chat-search-more`, `important-list`, `important-empty`, `media-view`, `media-tab-files`, `media-tab-links`, `media-tab-media`, `media-file-row`, `media-link-row`, `media-thumb`, `media-more`, `media-retry`.

## Precondition: files held by other work

At the time of writing (2026-11-30): `move-create-actions-to-menu` unit C (claim `MENU-3.1` and the later 3.x) holds the chat-core and store files and, later, `desktop.rs`, `info_panel.rs`, `tests.rs`, `bin/bt-probe.rs`. `restructure-chat-info-panel` unit P holds `info_panel.rs`, `desktop.rs`, `tests.rs` while it runs and **defines `InfoView` and the first view**, which this change extends. **No unit of this change starts before unit P of `restructure-chat-info-panel` is merged, and none starts on a file that an active claim holds** (the Integrator checks `.runtime/claims/*.md` at each start, rule 7). Research 0.2-0.4 touch only new notes and can start at once.

## Merge units

- **Unit S** = 1.1 (request, probe: merges **alone**, its consumer is the probe), 1.2 (the app side with the row and the view, one merge: engine, state, store, row and view are `dead_code` without each other), 1.3 live app check.
- **Unit I** = 2.1, 2.2 (rows and view on S's request), after S.
- **Unit M** = 3.1 (request, probe: alone), 3.2 (app: engine, state, store, tabs Files and Links, one merge), 3.3 live app check; after I is merged or split off (files overlap), or in parallel only where no file is shared.
- **Unit G** = 4.1, 4.2 (the «Медиа» tab), after M.
- S, I, M, G share `info_panel.rs`, `desktop.rs`, `tests.rs`, `store.rs`, `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `yandex_backend.rs`: **merge in the order S, I, M, G** (rule 1). Live slot (rule 5): 0.3, 0.4, 1.3, 2.2's live part, 3.3, 4.2's live part, one at a time.

**Two notes, two independent chains.** `research-search.md` is written by 0.2, then 0.3 (after 1.1), 1.3, 2.2; `research-media.md` by 0.2, then 0.4 (after 3.1), 3.3, 4.2. **Neither chain waits for the other and neither waits for a unit of the other**: the media chain does not need unit I and the search chain does not need unit M, so a refusal or a split in one never blocks the other. **`design.md`, `tasks.md`, `proposal.md` and `specs/chat-content-lists/spec.md` are whole-file writers owned by one closing task at a time: 0.5 (units S and I) or 0.6 (units M and G), **in whichever order they become ready, never together** (neither waits for the other's research; the one that is ready first takes the window and the other waits only for that window to close). The split task 5.2 is not a queue position of its own: it runs as the tail of the decision task that triggered it, inside that task's window, so it never waits for a later task.** Research tasks list amendments in their note.

**Refusal and split-off.** A unit that the server refuses (a research decision, or a refused live read) is split off by 5.2 **at that moment**; every dependency on a split-off unit is dropped: a task that says "unit X merged" reads "merged or split off" and the merge order simply skips it. Unit G goes with unit M (it extends M's tabs); unit I goes with unit S if S itself is refused (it uses S's request), but I can be split off alone.

## 0. Research (reads only; gates S and M)

- [x] 0.1 [static] What the web client calls
  - **Owns:** `restructure-chat-info-panel/research.md` R2.3 (written with the proposals, closed).
  - **Done (2026-11-30):** the in-chat search, the important filter and `get_media_messages` request keys, from the public bundle of build 3.7.5.

- [x] 0.2 [static] The reply of `search` for an in-chat query, and of `get_media_messages`
  - **Owns:** `research-search.md` and `research-media.md` (new, section "R-bundle" in each), nothing else.
  - **Depends:** none.
  - **Do:** from the public bundle (cookie-less GETs; record the build and URL of each file): how the web client reads the replies: the keys of a message hit and of a media item; whether a cursor for the next page exists for `search` (R2.3 saw only `limit: 100`); the filter object's exact keys for importance and whether the query may be empty with it; whether channels are refused; how `types: image/video` is spelt for the gallery; whether the link items carry a title and favicon. Names and key paths only.
  - **Done when:** each of these is recorded as "bundle shows X (file, symbol)" or "not determined".
  - **Done (2026-11-30, `ccl/research`):** `research-search.md` and `research-media.md` section "R-bundle", build 3.7.5. **Two findings for the closing tasks:** (1) the web client builds «Важные сообщения» with `get_media_messages` and `types: ["important"]`, **not** with `search` (unit I's request is unit M's, design D2/D4 and the order S, I, M, G need 0.5/0.6 to decide); (2) the wire keys are `prev` / `next` and the picture types are `["image","gallery"]` (no `video`). The note files list the rest.

- [x] 0.3 [live, reads only] Does `search` answer an in-chat query, with and without the importance filter?
  - **Owns:** `research-search.md` (section "R-search-live"), nothing else. **No fixture and no code** (route below).
  - **Depends:** 0.2; 1.1 merged (`2157110`, its probe `search-chat`); the live slot; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat. A **temporary, local, uncommitted** probe variant is **not** allowed. Order: 1.1, then 0.3's live part.
  - **Capture route (decided 2026-12-02, no new code):** 0.3 records **counts and booleans only**, exactly what `search-chat` prints, and takes **no raw capture and makes no new fixture**. Why: (1) the counts-only rule of 1.1 is deliberate and pinned by tests (`bt-probe.rs` `counts_only`, `search_chat_logs_no_id_time_or_text_even_at_trace`; `README.md` "the log of this command stops at `debug`"), and the repository's other raw-reply routes do not reach this request: `BT_LOG=yandex_proto::xiva=trace` with `history` or `listen` (the route of the pin, voice and video fixtures, read by a throwaway script inside the VM) and `registry=trace` with the create commands are other commands, and the global `bt-probe search <query>` (the route of `live-search.json`, GS 1.3) sends no chat id; (2) the **shape is already a committed live capture**: `tests/fixtures/live-search.json` is the reply of the same method `search` (one set per entity with `items`, `total`, `limit`, `page`, `pages`), and 1.1's `the_in_chat_parser_reads_the_message_hits_of_the_asked_chat_from_the_live_shape` (`tests/wire_fixtures.rs`) already reads it through `parse_in_chat`; the probe's `items`, `hits`, `foreign`, `skipped`, envelope, `newest-first` and `bodies` lines answer, on the in-chat reply, the same question a second fixture would.
  - **Do:** with `bt-probe search-chat <chat> <query> [--important]` on (a) a small group of the account, (b) a private chat, (c) a channel, (d) the self chat: record, as booleans and counts only, whether the server answers, that every hit's chat id equals the one asked (`foreign=0`), the number of hits against the limit, `skipped`, the envelope numbers, and whether an empty query with `--important` answers. Nothing printed contains a name, text or id; nothing of the stderr log is saved beyond what the command prints. **Contingency:** a reply that `parse_in_chat` refuses (the error names a missing or malformed `messages` set) or that has `items` above 0 and `skipped` equal to `items` (an empty reply, `items=0`, is a valid answer and never triggers this) has **a shape unlike `live-search.json`**: 0.3 records "shape differs, not captured" for that chat kind and stops there; the Integrator then adds a probe-chain task after 3.1 (a key-path report `search-chat --keys`: names, counts and value kinds, never a value, as `chats --keys` does) before 0.3 resumes. No such task is added now.
  - **Done when:** `research-search.md` says per chat kind "answers / refuses / not tried", and the empty-query result, with an "Amendments" section naming what 0.5 must change in design D1 (channels) and D2 (empty query), **and that design D2's «fixed by the sanitised fixture of 0.3» (D1 and D2 otherwise as above) and the «a sanitised fixture» of the proposal's unit S line read «fixed by 1.1's request test and `live-search.json`» (0.5 owns those files)**. This task edits no artifact other than the note.
  - **Done (2026-12-02, `ccl/live03`, agent CclLive03):** counts and booleans in `research-search.md` "R-search-live" with its "Amendments". Full sweep on a probe built from `12e737b`, the four-kind, empty-query and one-letter checks re-run on a probe built from `main` `d61a0fc` with the same counts. 119 distinct chats (72 groups, 43 private partner chats, 1 self chat, 3 channels) all answer; nothing refused, no `foreign`, no `skipped`, no contingency; the empty query without the filter answers with no hits (0 of 119 chats) and with `--important` answers with hits in 7 of 119 chats (1 to 9 hits; that they are important messages is the filter's purpose, not verified by the probe); a one-letter query without the filter gave 0 hits on 6 of 6 chats (the server rule behind it is an inference; the one-character policy of the field is a proposal); a full page has `total` equal to the limit and `pages=1`.

- [ ] 0.4 [live, reads only] Does `get_media_messages` answer, and in which shape?
  - **Owns:** `research-media.md` (section "R-media-live"), a sanitised fixture, nothing else.
  - **Depends:** 0.2; 3.1's probe command `media` (the order is 3.1, then this live part); the live slot.
  - **Do:** `bt-probe media <chat> files|links|media` on a chat of each kind: whether it answers; the item shape against the timeline's message shape (booleans: «same parser works»); whether the next page by pivot returns older items only; whether `types` for pictures and videos is accepted; page size honoured.
  - **Done when:** recorded, with an "Amendments" section naming what 0.6 must change in design D5. This task edits no artifact other than the note and the fixture.

- [ ] 0.5 Close the search research: fix the artifacts for units S and I
  - **Owns:** `design.md` (D1, D2, D3), `tasks.md` (1.x, 2.x and the Contracts), `specs/chat-content-lists/spec.md` (the requirements «Search in a chat», «Search states and bounds», «Important messages of a chat»), `proposal.md` (decisions, open questions). **A whole-file writer: no other task of this change edits these files while it runs.**
  - **Depends:** 0.3.
  - **Do:** apply the "Amendments" of 0.2 and 0.3; decide whether unit I goes (an empty query with the filter answers) or is split off by 5.2 **in this task** (units S and I are decided here; M and G are not affected); fix the channel rule.
  - **Done when:** `openspec validate add-chat-content-lists --strict` is valid and 1.2 and 2.1 can be written from the text alone.

- [ ] 0.6 Close the media research: fix the artifacts for units M and G
  - **Owns:** the same four artifacts as 0.5, for D5, 3.x, 4.x and the requirements «Files and links of a chat», «Media of a chat». Whole-file writer.
  - **Depends:** 0.4 (and, for the files only, that 0.5 is not open at the same time; no order between 0.5 and 0.6 is required, and a split task 5.2 that either triggered closes inside its own window).
  - **Do:** apply the "Amendments" of 0.2 and 0.4; decide per unit go or split off (5.2 at once for a split).
  - **Done when:** `openspec validate add-chat-content-lists --strict` is valid and 3.2 and 4.1 can be written from the text alone.

## 1. «Поиск в чате» [unit S]

- [x] 1.1 The request and its probe (no app code)
  - **Owns:** `crates/yandex-proto/src/request.rs` (the variant and its body; `search` is already allowed, so the exact-list test of the method names does not change), `search.rs` (`parse_in_chat` reusing the message-hit parser), `client.rs`, `bin/bt-probe.rs` (`search-chat <chat> <query> [--important]`, a read), `tests/wire_fixtures.rs`, `README.md` (the probe line).
  - **Depends:** the Precondition; research 0.2.
  - **Tests (red first):** the body for a plain query has the chat id and the `messages` entity and no filter; with `important_only` it has the importance filter; the global `Search` body is unchanged and never carries a chat id (pinned today: stays green); the parser yields `(chat, timestamp, sender, text)` from the fixture and drops a hit whose chat is another one.
  - **Done when:** green; merged alone; then 0.3's live part runs.
  - **Done (2026-12-02):** merged into `main` as `2157110` (`--no-ff` from `ccl/p11` `5e1527f`, agent Ccl11, ReviewCcl11 correct on `54bbe12..5e1527f`, no findings; 6 files, +697/-16: `request.rs`, `search.rs`, `client.rs`, `bin/bt-probe.rs`, `tests/wire_fixtures.rs`, `README.md`). `ReadRequest::SearchInChat`, `search::parse_in_chat` (hits of another chat dropped and counted), `Client::search_in_chat`, probe `search-chat <chat> <query> [--important]` (counts and booleans only). **Probe log ceiling:** `search-chat` runs under a debug ceiling that `BT_LOG` cannot lift (the registry logs a whole reply body at `trace`), so the raw reply is not captured at all (see the capture route under 0.3).

- [ ] 1.2 The app side: engine, state, store, row, view
  - **Owns:** `crates/chat-core/src/backend.rs`, `client.rs` (+ `client/tests/`), `model.rs`, `fixtures.rs`, `crates/desktop/src/store.rs`, `yandex_backend.rs`, `info_panel.rs` (the row and the view), `desktop.rs` (the view state, reset rules, the field), `search_results.rs` (the row builder reused), `tests.rs`.
  - **Depends:** 1.1 on `main`; 0.5 (which applies 0.3); unit P of `restructure-chat-info-panel` merged.
  - **Tests (red first):** the row `info-row-search` exists in a group's and a private chat's first view and opens `chat-search`; a blank field sends no request and shows nothing; each typed query sends one request after the debounce; a stale reply is discarded; a full page shows the «first results» notice and a short page does not; failure shows the error and keeps the text; offline sends nothing and says so; opening another chat or closing the panel drops query and hits; the rows have no click handler; the channel rule of D1.
  - **Done when:** green; no new `allow(`; the old search tests unchanged and green.

- [ ] 1.3 [live] App check of the search view
  - **Owns:** `research-search.md` (section "R-app-search"), nothing else.
  - **Depends:** 1.2 merged; the live slot.
  - **Do:** in the release app: a word that occurs in a known chat gives hits of that chat only; a blank field gives nothing; a nonsense word gives «nothing found»; another chat resets; offline text. Booleans only.
  - **Done when:** recorded.

## 2. «Важные сообщения» [unit I]

- [ ] 2.1 Row, view and empty text
  - **Owns:** `info_panel.rs`, `desktop.rs`, `store.rs` (a call into S's request with `important_only` and an empty query), `tests.rs`.
  - **Depends:** unit S merged; 0.5 says the empty query answers (otherwise this unit is split off, 5.2).
  - **Tests (red first):** `info-row-important` exists for a group and a private chat and not for a channel; opening it sends one request with `important_only` and no text; hits are listed newest first; the empty text; the states of S; no control changes importance (the view has no button).
  - **Done when:** green.

- [ ] 2.2 [live] App check of the important list
  - **Owns:** `research-search.md` (section "R-app-important"), nothing else.
  - **Depends:** 2.1 merged; the live slot; a chat that has important messages (the user marks one in the web client, if none: the check is recorded as «empty only»).
  - **Done when:** booleans recorded.

## 3. «Медиа, файлы и ссылки»: files and links [unit M]

- [x] 3.1 The request, parser and probe (no app code)
  - **Owns:** `request.rs` (`get_media_messages` added to `ALLOWED_METHODS` and the variant; the exact-list test changes by exactly this name), a new `crates/yandex-proto/src/media_list.rs` and **`crates/yandex-proto/src/lib.rs`** (its module line; a file `add-user-card-actions` units R and G also edit, which merge after this unit: rule 1), `client.rs`, `bin/bt-probe.rs` (`media`), `tests/wire_fixtures.rs`, `README.md`.
  - **Depends:** research 0.2; the Precondition.
  - **Tests (red first):** the body for each kind (types, pivot, limit, the link options); the exact-list test; the parser (`media_list.rs`) yields file items (name, size, sender, timestamp, attachment handle) and link items (address, title); an item of another chat is dropped; the next pivot is the oldest timestamp minus one.
  - **Done when:** green; merged alone; then 0.4's live part runs.
  - **Done (2026-12-02):** merged into `main` as `4316d09` (`--no-ff` from `ccl/p31` `5eda869`, agent Ccl31, ReviewCcl31 correct in round 3 at `5eda869`; 11 files, +1801/-24: `request.rs`, new `media_list.rs`, `lib.rs`, `client.rs`, `bin/bt-probe.rs`, `tests/wire_fixtures.rs`, two synthetic fixtures `synthetic-media-files.json` and `synthetic-media-links.json`, `README.md`, and the one-name edit of the exact `ALLOWED_METHODS` assertions in `bucket.rs` and `write.rs`). `ReadRequest::GetMediaMessages` (kinds `MediaKind::{File, Link, Media, Important}`), `media_list::parse`, `Client::get_media_messages`, probe `media`. **Notes for 0.4 and 0.6 (the closing writer of the artifacts):** (1) `MediaKind::Important` was added (the web client's important list is this request, research 0.2; the reviewer: keep); the Contracts list `{File, Link, Media}` and the dependency of unit I on unit M are for 0.6 to reconcile. (2) `MEDIA_PAGE` is 40 (the bundle's `prev`), design D5 says 50: 0.6 decides which stands. (3) The first page's pivot comes from the local clock bounded by the sampled clock, not from the server: 0.4 checks the skew live. (4) A file of a forwarded or replied message is extracted only from synthetic fixtures: 0.4 checks it live. (5) A link's favicon and description are not carried. (6) `--next-page` cannot tell whether the pivot row itself is in the reply.

- [ ] 3.2 The app side: engine, state, store, view with tabs Files and Links
  - **Owns:** `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `store.rs`, `yandex_backend.rs`, `info_panel.rs`, `desktop.rs`, `tests.rs`; a new `crates/desktop/src/media_view.rs` (`main.rs` module line).
  - **Depends:** 3.1 on `main`; 0.6 (which applies 0.4); unit I merged or split off (files).
  - **Tests (red first):** the row `info-row-media` opens `media-view` on «Файлы»; items newest first; a file row shows name, size, sender, date and the timeline's download action (one request path: the same store method the timeline calls); nothing downloads without the action; the tab «Ссылки» shows address and title and nothing opens; reaching the end requests exactly one more page and not two at once; a failed page keeps the items and shows `media-retry`; an empty tab says so; offline sends nothing; leaving the view drops the items.
  - **Done when:** green.

- [ ] 3.3 [live] App check of files and links
  - **Owns:** `research-media.md` (section "R-app-media"), nothing else.
  - **Depends:** 3.2 merged; the live slot; the user names a chat that has files and links.
  - **Do:** open both tabs; scroll to the end; start one download of a small file **only with the user's approval of that file** (a read of the user's own data to the local disk). Booleans recorded.
  - **Done when:** recorded.

## 4. «Медиа»: the grid [unit G]

- [ ] 4.1 The tab and its tests
  - **Owns:** `media_view.rs`, `info_panel.rs`, `store.rs`, `tests.rs`, `viewer.rs` only if the viewer cannot open one picture without its timeline context (then say so in the commit).
  - **Depends:** unit M merged (if M was split off, G was split off with it); 0.6 says pictures and videos are answered.
  - **Tests (red first):** the tab shows thumbnails newest first via the timeline's thumbnail loader (no second image path); a click opens the viewer on that picture; nothing starts by itself; paging as in 3.2; empty text.
  - **Done when:** green.

- [ ] 4.2 [live] App check of the grid
  - **Owns:** `research-media.md` (section "R-app-grid"), nothing else.
  - **Depends:** 4.1 merged; the live slot.
  - **Done when:** booleans recorded.

## 5. Close

- [ ] 5.1 Archive
  - **Depends:** every surviving unit merged and its live checks recorded (a unit split off by 5.2 is not waited for and is not archived here).
  - **Owns:** none by this change; **the Integrator** adds the section to `DEPENDENCIES.md`, records merge hashes and live results, runs `openspec archive add-chat-content-lists` (the new capability `chat-content-lists` is created; its Purpose line is written by hand) and closes #35 and #36 with a comment (and comments #44 that its media tab is done; its common groups are in `add-user-card-actions`).
  - **Done when:** `openspec validate --all --strict` is green.

- [ ] 5.2 Split off a refused unit (runs at the moment of the decision, never queued behind later research)
  - **Owns:** `design.md`, `tasks.md`, `proposal.md`, `specs/chat-content-lists/spec.md` **inside the exclusive window of the task that triggered it** (0.5 or 0.6; or, for a refusal found by a live app check, the moment of that check, when no closing task is open) and the new change's directory.
  - **Depends:** only the decision that triggered it. **Not** 0.4, 0.6, any live task of the other chain or any unit's merge.
  - **Do:** move the unit's research, design paragraph, tasks and requirement into a change of its own (`add-chat-search-in-chat`, `add-chat-important-list`, `add-chat-media-lists`, as the case may be), delete them here, rewrite the "merged or split off" dependencies of the remaining tasks. **The split ends there: it archives nothing.** The surviving units are unfinished; archival is only task 5.1, after they finish.
  - **Done when:** `openspec validate --all --strict` is green and no remaining task waits for the split-off unit.

## Order

0.2 (static) at once. Units after unit P of `restructure-chat-info-panel`: S (1.1 → 0.3 live → 1.2 → 1.3), then I, then M (3.1 → 0.4 live → 3.2 → 3.3), then G. Then `add-user-card-actions` unit C uses these views for the person card's rows.
