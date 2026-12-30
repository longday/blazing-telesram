# Tasks: add-user-card-actions

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[approval]** = needs the user's explicit yes first; **[needs-user]** = the user acts in the web client while the task observes; **[static]** = no account, public files and the repository only; **[unit A|R|G|C|K]** see "Merge units". All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the app's package is `blazing-telesram`); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file.

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity, no hunk exceptions (rule 1); every merge compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]`, no new `allow(` (rules 2, 3); a task not started locks nothing (rule 6). Behaviour tasks are **red first**. **No task of this change writes to the account**: units R and G are reads; unit K is research (static reads and a reads-only observation). Live tasks set `BT_WRITE_ONLY_CHAT` to an id that matches no chat. `openspec/changes/DEPENDENCIES.md` is **not** edited here: the Integrator adds the section and records merge hashes and live results.

## Contracts (fixed here)

- `Presence { Online { last_seen: i64, until: i64 }, LastSeen(i64), Unknown }` in microseconds. `Backend::subscribe_presence(&UserId)` reads one sample. `Command::SubscribePresence { user, request }` → `ClientEvent::PersonPresence { user, request: Some(request), presence }`; `PushEvent::Presence { user, presence }` → `LiveEvent::PersonPresence { user, presence }` → the same client event with `request: None`. `ChatStore` owns renewal and expiry while the card is open. No outbound heartbeat or unsubscribe.
- `ReadRequest::CommonChats { guid }` with `CommonChat { chat, title, avatar }`; the card details gain a card-scoped list. `Command::LoadCommonChats { user, request }` → `ClientEvent::CommonChats { user, request, items }`; `Backend::common_chats(&UserId)` returns `Result<Vec<CommonChat>, BackendError>`. Reuse the loaded card token. Errors give no rows.
- Selectors: `user-card-header`, `user-card-scroll`, `user-card-presence`, `user-card-dot`, `user-card-common`, `user-card-common-<index>`, `user-card-row-media`, `user-card-row-important`; the existing ones keep their names.
- `Desktop::open_chat_panel_at(chat, view: InfoView)` (unit C).

## Precondition: files held by other work

At the time of writing (2026-11-30) no active claim holds `user_card.rs`. `desktop.rs`, `info_panel.rs`, `tests.rs` and the chat-core and store files are held by `move-create-actions-to-menu` (unit C, claim `MENU-3.1` and later) and are edited by `restructure-chat-info-panel` and `add-chat-content-lists`. **Unit A starts when no active claim holds `user_card.rs`, `desktop.rs`, `tests.rs`; units R, G start after the MENU unit C is merged and no other claim holds the chat-core and store files; unit C starts after `restructure-chat-info-panel` unit P and `add-chat-content-lists` unit I (and M, for its row) are merged.** The Integrator checks `.runtime/claims/*.md` at each start (rule 7). Research 0.2-0.4 and 5.x write only new notes and can start at once. **`crates/yandex-proto/src/lib.rs` is a one-line-per-module file that `add-chat-content-lists` 3.1 (`media_list`) and this change's 2.1 (`presence`) and 3.1 (`common_chats`) each edit: they merge in that order and no two of them are open at once. `wire.rs`, `xiva.rs` and `yandex_backend.rs` are edited by unit R only in this change; other open changes that hold them (MENU unit C, `add-threads-read` if it adds push kinds) are checked by the Integrator at the start of 2.1 and 2.2.**

**Whole-file artifacts.** `design.md`, `tasks.md`, `proposal.md` and `specs/user-card/spec.md` are whole-file writers owned by one closing task at a time: **0.5 (unit R) or 0.6 (unit G), in whichever order they become ready, never together** (neither waits for the other's research; the one that is ready first takes the window and the other waits only for that window to close). The split task 6.2 is not a queue position of its own: it runs as the tail of the decision task that triggered it, inside that task's window, so it never waits for a later task. Research tasks write only their own note and list amendments in it ("Amendments"); unit K's 5.5 writes only `research-calls.md`, `research-more.md` and the new change directories it creates.

**Refusal and split-off.** A unit that the server refuses is split off by 6.2 **at the moment of the decision**; every dependency on a split-off unit is dropped: "unit X merged" reads "merged or split off" and the merge order skips it. Presence (R) and common chats (G) are independent: neither needs the other, only the order of merges for shared files.

**Gate of every unit.** The last task of a unit, run in the VM `bt-vm` (own `~/bt/src-<name>`, `--locked --offline`): `cargo fmt --all --check`; `cargo build --workspace --all-targets` with 0 warnings; `cargo test --workspace` with 0 failures; `cargo clippy --workspace --all-targets` with no warning over the baseline; `openspec validate --all --strict`; a reviewer agent reviews the unit's whole diff against the spec and this file, findings are fixed and the approval recorded; then the Integrator merges (merge commit) and records the hash. A unit's live app check runs before its gate.

## Merge units

- **Unit A** = 1.1 (title, scroll, label, tests), 1.1b (label wrap fix), 1.1c (long value ellipsis), 1.2 (live app check and gate).
- **Unit R** = 2.1 (the subscribe form and the probe, which is its consumer: merges **alone**), then **2.2 + 2.3 + 2.4 as one merge** (the decoded push variant forces arms in `push_kind` and in the adapter's exhaustive match and has no consumer without the store and the card, so decoding, routing, store, card and the end-to-end test land together, never in separate merges), 2.5 live app check, gate.
- **Unit G** = 3.1 (request, parser, probe: alone), 3.2 (app side), 3.3 live app check, gate.
- **Unit C** = 4.1 (rows, `open_chat_panel_at`), 4.2 live app check, gate.
- **Unit K** = 5.1-5.6, research and decision notes only (merge as docs); it may run in parallel with everything.
- (A split-off unit drops out of the order below.) A, R, G, C share `user_card.rs`, `desktop.rs`, `tests.rs`, `store.rs`, `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `yandex_backend.rs`: **merge in the order A, R, G, C** (rule 1). Live slot (rule 5): 0.3, 0.4, 1.2, 2.5, 3.3, 4.2, 5.3, one at a time.

## 0. Research (reads only; gates R and G)

- [x] 0.1 [static] The web client's card and the gap table
  - **Owns:** `restructure-chat-info-panel/research.md` (R1, R2; closed).
  - **Done (2026-11-30):** every element of the screen compared; the buttons, «Ещё», the lists, the calls and the page flags read from the public bundle of build 3.7.5.

- [x] 0.2 [static] Presence: the subscribe form, the reply, the update
  - **Owns:** `research-presence.md` (new, section "R-bundle"), nothing else.
  - **Depends:** none.
  - **Do:** from the archived `add-user-profile-card/research-r2.md` and the public bundle (cookie-less GETs; record the build and URL): the `subscribe` form for a person (the `USER_STATUS` and `HEARTBEAT` kinds), what the reply and the later events carry (online flag, last-seen time, a status text), how the web client unsubscribes, whether the subscription is per person or per list; the i18n keys of the last-seen texts (so the card uses the server's wording if it sends it, or the web client's wording if it formats it); whether the app's socket can express the form (`ReadRequest::SubscribeChat` cannot). Names and key paths only.
  - **Done when:** each is recorded as "bundle shows X (file, symbol)" or "not determined".
  - **Done (2026-12-01):** `research-presence.md` "R-bundle", build 3.7.5 (`https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/`): every item "bundle shows" or "not determined"; the socket can express the form with a new `ReadRequest` variant; no server wording, the web client formats the last-seen text.

- [x] 0.3 [live, reads only] What the server says about one person's presence
  - **Owns:** `research-presence.md` (section "R-live"), a sanitised fixture, nothing else.
  - **Depends:** 0.2; 2.1's probe command `presence` (the order is 2.1, then this live part); the live slot; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat.
  - **Do:** `bt-probe presence <guid>` (it subscribes, prints the reply's key names and the key names of the pushes that the existing decoder classes `Ignored`) for (a) a colleague who is online in the web client at the time, (b) one who is not, (c) the account itself: booleans and shapes only (does it answer; which keys; does a later event arrive when the user toggles the state; is a time given). Nothing printed contains a name, id or time value.
  - **Done when:** recorded, with an "Amendments" section naming what 0.5 must change in design D3 and the requirement «Presence»; this task edits no artifact other than the note and the fixture; #43 gets a comment.
  - **Partial (2026-12-02; merged into `main` as `9a18921`), second run (2026-12-04, `uca/live03b`):** first run, `uca/live03`, reads only, `BT_WRITE_ONLY_CHAT` set to an id that matches no chat; `research-presence.md` "R-live" and "Amendments" are written. Observed: 44 private partners probed twice (identical): `LastSeen` 39 (35 colleagues, 1 deleted, 1 removed, 1 external, the account itself), `Unknown` 5 (2 bots, 3 deleted: an empty reply, not an error), `Online` 0 (early morning); 14 sockets watched 480 s (140 replies, all `LastSeen`): no push of any kind. The reply is `CurrentTime` + `LastMessage.{ClientMessage.Heartbeat.Type, ServerMessageInfo.{From.Guid, Timestamp}}`, no `OnlineUntil`, no `LastMessages`, no text. **Second run** (reads only; ground truth the web client signed in as the administrator account, read only; one colleague online): (a) observed: an online colleague, `online` in the probe while the web client's header read the online label, 5 of 5 subscriptions of a 4-minute watch, and an online reply has the `last-seen` reply's key set and no `OnlineUntil`; (b) done: six persons the web client showed as last seen (minutes to a week) were `last-seen` and `Timestamp` is in microseconds (label and probe's gap agree within one unit), a bot the web client showed as plainly offline was `unknown`; (c) the account itself was `online`, then `last-seen`; the colleague's `Heartbeat` pushes (about every 30 s) arrive on the subscribing socket with the existing fixture's key set, and pushes arrived simultaneously on sockets that had subscribed to different persons (senders not compared; the `From.Guid` comparison rests on the bundle); in the one incidental online to last-seen lapse of the account itself **no push came between** (not an answer to whether the server signals going offline, which stays open for 2.5; the window timer stays required); the subscriber needs no heartbeat of its own. New fixture `live-presence-subscribe-reply.json` (captured by a scratch, uncommitted probe copy that sanitised the reply; `bt-probe.rs` unchanged). "R-live" "Second run" S1 to S9 and Amendments 10 to 16 are written. **Pending, user:** the **deliberate** toggle of a user's state in the web client (a later push of a state change; S6 is incidental), the #43 comment after the user's approval (text proposed in the report); not observed at all: a person who hides presence, `OnlineUntil` with a value, the gender field. **0.3 stays unticked:** the toggle in its Do list and the #43 comment in its Done-when are open (both user).
  - **Toggle (2026-12-29):** observed in 2.5 ("R-app"): in three lapses (one closed web client, two without focus) no separate push announced going offline; a manual status change was not checked. #43 has its comment, so the task is done.

- [x] 0.4 [live, reads only] Common chats: does `get_chats_info` with `common_with` answer?
  - **Owns:** `research-common.md` (new), a sanitised fixture, nothing else.
  - **Depends:** 3.1's probe command `common-chats` (the order is 3.1, then this); the live slot; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat.
  - **Do:** `bt-probe common-chats <guid>` for a colleague with shared groups and one without; the account itself: does it answer; the item keys (chat id, title, avatar, member count?); the count against the limit; whether chats of other kinds are included (private, channel); counts and booleans only.
  - **Done when:** recorded, with an "Amendments" section naming what 0.6 must change in design D4 and the requirement «Common chats»; this task edits no artifact other than the note and the fixture.

- [x] 0.5 Close the presence research: fix the artifacts for unit R
  - **Owns:** `design.md` (D3), `tasks.md` (2.x and the Contracts), `specs/user-card/spec.md` (the requirement «Presence» and, if the evidence requires, «What the card never shows»), `proposal.md` (decisions, open questions). **A whole-file writer: no other task of this change edits these files while it runs.**
  - **Depends:** 0.3 evidence through the second live read (Integrator release 2026-12-28); the deliberate toggle remains in 0.3 and 2.5.
  - **Do:** apply the "Amendments" of 0.2 and 0.3; fix the subscribe form, the push or reply kind that carries presence and the shape of `Presence`; decide go or split off: a no-go for presence is executed **in this task** by 6.2 (unit R removed, `Presence` requirement and D3 moved, the dependencies on R rewritten), not queued behind 0.6.
  - **Done when:** `openspec validate add-user-card-actions --strict` is valid and 2.2 can be written from the text alone.

- [x] 0.6 Close the common-chats research: fix the artifacts for unit G
  - **Owns:** the same four artifacts as 0.5, for D4, 3.x and the requirement «Common chats». Whole-file writer.
  - **Depends:** 0.4 (and, for the files only, that 0.5 is not open at the same time; no order between 0.5 and 0.6 is required, and a split task 6.2 that either triggered closes inside its own window).
  - **Do:** apply the "Amendments" of 0.4; decide go or split off (6.2 at once for a split).
  - **Done when:** `openspec validate add-user-card-actions --strict` is valid and 3.2 can be written from the text alone.

## 1. Layout and wording [unit A]

- [x] 1.1 Title, scrolling body, «Подразделение»
  - **Owns:** `crates/desktop/src/user_card.rs`, `crates/desktop/src/desktop.rs` (only if the card's container needs a height limit), `crates/desktop/src/tests.rs` (the card sections and `// ---- user card layout (UCA 1.1) ----`).
  - **Depends:** the Precondition.
  - **Tests (red first):** the card has `user-card-header` with the text «Пользователь» and a close control that closes it; the department line's label is «Подразделение» (the old test reading «Отдел» is migrated, not deleted); with ten lines in a short window the body scrolls and `user-card-header` stays; a short card has no scroll; Escape and «Закрыть» still close; the stale-details tests stay green.
  - **Do:** as design D1.
  - **Done when:** green; no new `allow(`.
  - **Done** (2026-12-01, `uca/u11` `60e38d6`, merged into `main` as `fda63db`; `user_card.rs`, `tests.rs`; `desktop.rs` not needed): header «Пользователь» with ✕, a scrolling body under a window height limit of window minus 64 px, label «Подразделение». Gate on `main` `fda63db` in `bt-vm`: fmt OK, build 0 warnings, tests 1135 + 381 + 9 + 253 + 87 + 16 + 25, clippy 9 (baseline).
  - **Deviation:** Replaced the ten-line fixture with a fully populated four-detail-line card plus «Копировать почту» in an 850×300 test window; equivalent overflow and fixed-control assertions (reviewer accepted).

- [x] 1.1b Labels never break inside a word
  - **Owns:** `crates/desktop/src/user_card.rs`, `crates/desktop/src/tests.rs` (the section `// ---- user card layout (UCA 1.1) ----`).
  - **Depends:** 1.1 (merged, `fda63db`). Found by the live check 1.2 (`research-card-layout.md` "R-app"): on every card with a department line the label «Подразделение» broke into «Подразделе» / «ние», because `line()` fixed the label column at 88 px with `flex_none`.
  - **Tests (red first):** in a full card, at a window wider and at one narrower than the card, every label is as tall as its one-line value (no label wraps), every label has the same width and every value starts at one x to the right of its label (fails today: «Подразделение» is two lines tall).
  - **Do:** size the label column by the widest label of the card and keep each label on one line (no fixed pixel width); the value column keeps its alignment; no new `allow(`.
  - **Done when:** green; fmt, build 0 warnings, clippy not over the baseline.
  - **Done** (2026-12-01, `uca/u11b`; `user_card.rs`, `tests.rs`): the label cell holds an invisible zero-line-height copy of every label of the card, so its width is that of the widest label whatever the font, and the label itself is `nowrap`; the new tests `no_label_of_the_card_breaks_in_the_middle_of_a_word` and `no_label_breaks_in_a_window_narrower_than_the_card` failed first (label 45.5 px tall against a 22.5 px value) and pass. `a_card_that_fits_does_not_scroll` now allows the half-pixel rounding of the layout (the shorter «Подразделение» row moved the rounding by 0.5 px). Gate in `bt-vm`: fmt OK, build 0 warnings, tests 1137 + 381 + 9 + 253 + 87 + 16 + 25, clippy 9 (baseline), `openspec validate --all --strict` 34/34.

- [x] 1.1c A long detail value and a long name end with «…» inside the card
  - **Owns:** `crates/desktop/src/user_card.rs`, `crates/desktop/src/tests.rs` (the section `// ---- long values of the user card (UCA 1.1c) ----`, after the 1.1 / 1.1b tests).
  - **Depends:** 1.1b (merged, `9a29ca3`). Found by the live recheck of 1.1b (`research-card-layout.md` "Recheck after the fix 1.1b"): a long position value is cut at the card's right edge with no ellipsis, at both window sizes. Main-session decision: fix it as 1.1c. The spec and design name no wrapping for a value («each on its own labelled line, verbatim»), so a value that does not fit is one row ending with «…»; «Копировать почту» still copies the whole address.
  - **Tests (red first):** with a position, a department, an email and a nickname each longer than the card, at a window wider and at one narrower than the card, every value is painted as one row that ends with «…», keeps the start of the server's text, is no wider than its box and ends inside the card's padding, and is as tall as its label; a value that fits is painted whole with no «…»; a value of 5000 characters is one cut row; «Копировать почту» puts the whole long email on the clipboard. **Extension (main session):** a name longer than the card, at the same two window sizes, is one row that ends with «…», keeps the start of the name, is no wider than its box and lies inside the card; a short name is painted whole. The tests read what the value or the name painted through `timeline::painted::CLAMPED` (as the pinned bar's tests do): gpui's own text records nothing, so they failed first for want of that record (the text was not drawn by a text measured at its paint width).
  - **Do:** draw the value with `fragment_lines(&bar_text(&value), 1)` (one row of `ClampedText`, the text bounded to its first 1000 code points) inside the value cell instead of `.truncate()`, and the name (`user-card-name`, `max_w_full` + `overflow_hidden`) the same way; no new `allow(`. Cause: gpui 0.2.2 measures text that does not wrap (`truncate()` sets `nowrap`) once, at the first width taffy offers, and `TextLayout::layout` (`elements/text.rs`) returns that cached size on subsequent measurements of that same `TextLayout` (`wrap_width.is_none()` skips the cache's width check), so the `…` is never computed for the card's width; a scratch test with a `StyledText` in the card's own structure gave the full text with no `…`, even with the value box fixed at 240 px. The same cause and the same remedy as `fix-ui-nits` 1.1 (the pinned bar).
  - **Done when:** green; fmt, build 0 warnings, clippy not over the baseline.
  - **Done** (2026-12-01, `uca/u11c`; `user_card.rs`, `tests.rs`): the value cell draws `fragment_lines(&bar_text(&value), 1)` in an `overflow_hidden` box, and so does the name (`user-card-name`, `max_w_full` + `overflow_hidden`). Eight new tests: five for the values (`long_values_end_with_an_ellipsis_inside_the_card`, `..._in_a_window_narrower_than_the_card`, `values_that_fit_are_painted_whole_without_an_ellipsis`, `a_value_of_five_thousand_characters_is_one_cut_row`, `copying_a_long_email_puts_all_of_it_on_the_clipboard`) and three for the name (`a_long_name_ends_with_an_ellipsis_inside_the_card`, `..._in_a_window_narrower_than_the_card`, `a_name_that_fits_is_painted_whole_without_an_ellipsis`); all eight failed first (no painted record for the text, the instrument of the pinned bar's tests) and pass. The 1.1b helper `assert_labels_whole_and_values_aligned` compares a label's and its value's height with a one-pixel tolerance now: a value is a measured leaf whose box the pixel grid rounds on its own (23 px against the label's 22.5 px on an integral row), a broken label is still a whole line taller. Gate in `bt-vm`: fmt OK, build 0 warnings, tests 1145 + 381 + 9 + 253 + 119 + 16 + 25, clippy 9 (baseline), `openspec validate --all --strict` 34/34.

- [x] 1.2 Gate and live app check
  - **Owns:** `research-card-layout.md` (new), nothing else.
  - **Depends:** 1.1 merged to the integration branch; the live slot.
  - **Do:** gate (fmt, build 0 warnings, `cargo test --workspace`, clippy over the baseline, `openspec validate --all --strict`); in the release app: the card of a colleague, of a person without a department, of the current user, with a short window: header, scroll, label, close, Escape. Booleans only.
  - **Done when:** recorded; unit A merged to `main`.
  - **Done** (2026-12-01): gate on `main` `35d39da` green (1135 + 381 + 9 + 253 + 87 + 16 + 25, clippy 9, validate 34/34); live reads-only check in `research-card-layout.md` "R-app" (`uca/app12` `5ccfb57`, merged `cd4686d`); defect label wrap -> fixed by 1.1b (merged `9a29ca3`), rechecked live on the release build of `main` `9a29ca3`: «Подразделение» whole on one line and the values aligned on 4 of 4 openings (2 persons, wide and minimum window); 0 account writes.

## 2. Presence [unit R, gated by 0.2, 0.3, 0.5]

Presence is not a registry read: the heartbeat of another person arrives as a **push** (`wire.rs` `decode_push` classes it `Ignored`; `xiva.rs` drops `Ignored` pushes in its push loop; `request.rs` and `write.rs` keep `heartbeat` forbidden **as a request**: the client never sends one, and that stays). The chain from the wire to the card therefore crosses five crates' files; each is assigned below.

- [x] 2.1 The subscribe form and its probe (no decoding, no app code)
  - **Owns:** `crates/yandex-proto/src/request.rs` and/or `xiva.rs` (the person-presence subscribe form and its sender, as 0.2 finds; if it becomes an allowlisted name the exact-list test changes by exactly it, and the test `allowlist_has_no_mutating_or_presence_methods` and the module doc at the top of `request.rs` are updated **on purpose**, with `heartbeat` staying in the forbidden markers), a new `crates/yandex-proto/src/presence.rs` (the parser of the subscribe **reply**) and **`crates/yandex-proto/src/lib.rs`** (its module line), `client.rs`, `bin/bt-probe.rs` (`presence <guid>`: subscribes, prints the reply's key names and the key names of the pushes the existing decoder classes `Ignored`; a read), `tests/wire_fixtures.rs`, `README.md`.
  - **Depends:** research 0.2; the Precondition; `add-chat-content-lists` 3.1 merged or not open (`lib.rs`).
  - **Tests (red first):** the subscribe body for a person; the parser yields `Online`, `LastSeen(ts)` and `Unknown` from the fixtures and `Unknown` for a reply without the key; a reply for another person is dropped; the forbidden-names test still flags `heartbeat`.
  - **Done when:** green; merged alone (the probe is the consumer); then 0.3 runs.
  - **Done (2.1):** `ReadRequest::SubscribePresence { guid }` (method `subscribe`, already allowlisted, so the exact list is unchanged; the three subscribe forms share one envelope helper); `presence.rs` with `WirePresence { Online, LastSeen(micros), Unknown }` and `parse_presence` (reads both `LastMessage` and `LastMessages[]`; online while the reply's clock is before the heartbeat time plus `OnlineUntil` seconds, one minute by default; the person's own entries only); `Client::subscribe_presence` and `subscribe_presence_raw`; `bt-probe presence <guid> | --partner <private chat id> [--seconds <n>]`; the xiva `push ignored` debug line now names the key paths (names only) of an undecoded push, and the probe turns that on for its run. The reply shape is **not** live-confirmed: the fixture `synthetic-presence-subscribe-reply.json` is synthetic and 0.3 decides the key, the unit of `OnlineUntil` and what a person who hides presence answers. `WirePresence::Online` does not carry the end of the window: 2.2/2.3 add it if the card needs a countdown.
  - **Merged (2026-12-02):** `main` `8794d2e` (`--no-ff` from `uca/p21` `e323fd0`); gate on the merged tree 1162 + 381 + 9 + 350 + 189 + 32 + 32, build 0 warnings, clippy 9, fmt clean, validate 34/34; 0.3 runs next in the live slot, after CCL 0.3 and 0.4.

- [x] 2.2 Decode and forward the presence push (proto)
  - **Owns:** proto `presence.rs` (keep both heartbeat timestamps in `WirePresence::Online`), `client.rs` (tests), `bin/bt-probe.rs` (shape and watch), `crates/yandex-proto/src/wire.rs` (`PushEvent::Presence` and its branch in `decode_push`, before the `Ignored` fall-through; the doc of `PushEvent::Ignored` that says «Presence and other events» is corrected), `crates/yandex-proto/src/xiva.rs` (`push_kind` gets `"Presence"` and never the person's id; the push loop forwards the decoded event as `XivaEvent::Push` instead of dropping it; the log line carries the kind only; the `Ignored` count in the existing tests that expect a heartbeat to be dropped is updated, not deleted), `tests/wire_fixtures.rs` (the sanitised heartbeat push fixture).
  - **Depends:** 0.5; 2.1 on `main`; MENU unit C and any other claim on `wire.rs` / `xiva.rs` merged or absent.
  - **Tests (red first):** check the exact default and explicit online deadlines and watch only the requested sender; a heartbeat push fixture decodes to `Presence { user, presence }` and no longer to `Ignored` (fails today: it is `Ignored`); a heartbeat without a person id is `Ignored`; the xiva push loop forwards it (a test next to the existing ones that feed frames through the loop) and logs its kind without any id; every other push kind decodes as before (the existing tests stay green).
  - **Done when:** green. It does **not** merge alone: the new variant forces arms in `push_kind` (here) and in the adapter's exhaustive match (2.3), so 2.2, 2.3, 2.4 are one merge unit and compile together.

- [x] 2.3 The app side: routing, engine, state, store, dot and line
  - **Owns:** `crates/desktop/src/yandex_backend.rs` (the arm for `XivaEvent::Push(PushEvent::Presence {..})` in the exhaustive match of `subscribe`, mapping it to `LiveEvent::PersonPresence`; the read-only subscription for a person), `crates/chat-core/src/backend.rs` (`LiveEvent::PersonPresence`, the `Backend` method), `client.rs` (+ `client/tests/`), `model.rs`, `fixtures.rs`, `crates/desktop/src/store.rs`, `user_card.rs`, `desktop.rs`, `tests.rs`.
  - **Depends:** 2.2 (on the same integration branch); 0.5; unit A merged.
  - **Tests (red first):** loading an eligible card starts a subscription, renewed every 50 s; the online window expires locally without a push; online shows `user-card-dot` and «В сети»; offline with a time shows the last-seen text and no dot; no presence shows nothing; an update replaces the state; an update for another person is discarded; closing the card, signing out and opening another card end the subscription (cancel local timers, no unsubscribe on the wire); a card of the current user and of a deleted account sends no subscription; nothing is written to the offline cache or the log (counts and outcomes only); offline sends nothing and draws nothing; the adapter's match has an arm for the variant (the build fails without it).
  - **Done when:** green.

- [x] 2.4 The end-to-end heartbeat test
  - **Owns:** `crates/desktop/src/yandex_backend.rs` (its `#[cfg(test)]` module, the adapter test next to the existing push tests), `crates/desktop/src/tests.rs` (a section `// ---- card presence end to end (UCA 2.4) ----`).
  - **Depends:** 2.3.
  - **Do:** feed the sanitised heartbeat push frame of 2.2 through `decode_push`, the xiva loop's forwarding, the adapter and the store; with a card open for that person the card state shows «В сети»; the same frame for another person changes nothing; after the card closes the same frame changes nothing.
  - **Done when:** green; this test is the proof that the chain is connected, and the unit merges only with it.

- [x] 2.5 [live] App check of presence and the unit gate
  - **Owns:** `research-presence.md` (section "R-app" and "R-gate"), nothing else.
  - **Depends:** 2.4 on the integration branch; the live slot; the user toggles their state in the web client during the check (needs-user); `BT_WRITE_ONLY_CHAT` set to an id that matches no chat.
  - **Done when:** booleans recorded (dot and line follow the expiry timer and any observed server signal; closing the card stops updates); the unit gate (see the Precondition) is recorded; the Integrator merged unit R (merge commit) and recorded the hash.
  - **Done (2026-12-29):** `research-presence.md` "R-app" and "R-gate". Units R, G and C are on `main` in one merge, `d621545`; the gate was repeated after the live check and its one finding fixed in `f3dfe5c`.

## 3. Common chats [unit G, gated by 0.4, 0.6]

- [x] 3.1 The request, parser and probe (no app code)
  - **Owns:** `request.rs` (`get_chats_info` added to `ALLOWED_METHODS` and the variant; the exact-list test changes by exactly this name), a new `common_chats.rs` in `yandex-proto` and **`crates/yandex-proto/src/lib.rs`** (its module line), `client.rs`, `bin/bt-probe.rs` (`common-chats <guid>`), `tests/wire_fixtures.rs`, `README.md`.
  - **Depends:** the Precondition; the archived `add-user-profile-card/research-r2.md` §2; unit R 2.1 merged (`lib.rs` released by the Integrator 2026-12-28).
  - **Tests (red first):** the body has the person's id under `common_with` and no other filter; the exact-list test; the parser yields `(chat, title, avatar)` and keeps the order; an item without a chat id is dropped.
  - **Done when:** green; merged alone; then 0.4 runs.

- [x] 3.2 The app side: engine, state, store, section
  - **Owns:** `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `store.rs`, `yandex_backend.rs`, `user_card.rs`, `desktop.rs`, `tests.rs`.
  - **Depends:** 3.1 on `main`; 0.6 (which applies 0.4); unit R merged or split off.
  - **Tests (red first):** the request is sent once after the details loaded and never before; two chats show «Общие чаты» with the number two and two rows; none shows no section; count only returned groups in a mixed group/channel/private reply, without «+»; a row of a chat in the loaded list closes the card and opens the chat; a row of a chat not in the list opens nothing; the section is absent for the current user and a deleted account; a reply for another person is discarded; nothing is cached; failure shows no section and no error line (optional text); offline sends nothing.
  - **Done when:** green.

- [x] 3.3 [live] App check of common chats
  - **Owns:** `research-common.md` (section "R-app"), nothing else.
  - **Depends:** 3.2 merged; the live slot.
  - **Done when:** booleans recorded.

## 4. Content rows [unit C]

- [x] 4.1 «Медиа, файлы и ссылки» and «Важные сообщения» on the card
  - **Owns:** `user_card.rs`, `desktop.rs` (`open_chat_panel_at`), `info_panel.rs` (the entry that sets the view), `tests.rs`.
  - **Depends:** `restructure-chat-info-panel` unit P merged; `add-chat-content-lists` units I and M each merged or split off (a row exists only for a merged list; with both split off this unit has nothing to add and is dropped by 6.2).
  - **Tests (red first), for the lists that exist when this task starts (merged, not split off):** a person with a private chat in the list gets the row of each existing list and **no row for a list that is not available** (asserted absent: `user-card-row-media` is absent if the media list is not merged or was split off, `user-card-row-important` likewise); choosing a present row closes the card, opens that chat and shows its destination (`media-view` on «Файлы», or `important-list`); a person without a private chat gets no row; the current user's card and a deleted account get none; the card draws no list of its own. If only one list survives the tests cover that one and the absence of the other; if neither survives this task is dropped by 6.2.
  - **Done when:** green.

- [x] 4.2 [live] App check of the card rows
  - **Owns:** `research-card-layout.md` (section "R-rows"), nothing else.
  - **Depends:** 4.1 merged; the live slot.
  - **Done when:** booleans recorded.

## 5. Calls, video and «Ещё»: research and decision [unit K]

- [x] 5.1 [static] Calls: the signalling
  - **Owns:** `research-calls.md` (new, section "R-signalling"), nothing else.
  - **Depends:** none.
  - **Do:** from the public bundle (`calls.chunk.js`, `app.js`; record the build and URL of each file) and the repository's earlier research: the meeting creation request (`create_meeting`, its body keys, the headers it needs: the Telemost environment header and the feature list), the ringing exchange (the outgoing and incoming events, the reasons ACCEPTED, DECLINED, BUSY, TIMEOUT, the timeouts), how a 1:1 call differs from a group meeting, the shape of the call entries in the timeline and in the chat list's last message, the page flags that gate calls (`calls`, `enableTelemostGroupCalls`, `enableTouchCalls`, `enableGoloom`) and what each switches. Names and key paths only; no code copied.
  - **Done when:** each is recorded as "bundle shows X (file, symbol)" or "not determined".
  - **Done (2026-12-01):** `research-calls.md` "R-signalling", build 3.7.5.

- [x] 5.2 [static] Calls: the media stack and the options for a desktop client
  - **Owns:** `research-calls.md` (section "R-media"), nothing else.
  - **Depends:** 5.1 (the file; no code dependency).
  - **Do:** how the web client sets up media (the browser APIs, the vendor's client library and where it comes from, whether it is public, its licence and terms of use, whether a protocol description exists); the options for this client with the **effort, platform cost (macOS, Windows, Linux), permission and privacy cost (microphone and camera consent, nothing starts without the user's action), maintenance and risk** of each: (A) show call events in the timeline only, (B) hand the meeting link to the system browser, (C) a native WebRTC stack with the vendor's signalling, (D) nothing. State plainly what is not known.
  - **Done when:** the four options are in a table with each cell filled or "not determined".
  - **Done (2026-12-01):** `research-calls.md` "R-media": the four options A-D in one table, every cell filled; the vendor library's licence and terms, the media signalling and the account's flag values are "not determined".

- [x] 5.3 (not needed) [live, reads only, needs-user] The call events the account receives
  - **Owns:** `research-calls.md` (section "R-events"), nothing else.
  - **Depends:** 5.1; the live slot; the user calls this account from the web client of another account, or from the same account in another session, **and ends the call at once** (nothing is answered by the app; the app never sends a ringing reply).
  - **Do:** with the probe's existing read-only socket listen (no new write): record whether a ringing event, a missed-call entry or a call message arrives, the kinds and keys (booleans and key names only, no ids, names or times).
  - **Done when:** recorded, or "no event observed"; the live slot is released.
  - **Not run (2026-12-01, decision record 5.5):** not needed for the two slices that were chosen (they read entries the account already holds); what it would observe moved into `add-call-events` 0.2 and `add-join-meeting-link` 0.2. The ringing exchange is not consumed by the app. Closed as not needed (2026-12-30): `add-call-events` is archived without it, and the running meeting is observed by `add-join-meeting-link` 0.2.

- [x] 5.4 [static] «Ещё»: what each item is
  - **Owns:** `research-more.md` (new), nothing else.
  - **Depends:** none.
  - **Do:** for each item of the web client's menu (report, block and unblock, clear history, hide chat; R2.2): the wire request and its body keys (bundle), the right that allows it, whether the server's reply says anything, whether it can be undone from the web client, whether the state is visible to a reader (a blocked flag in the chat entry), the confirmation text it needs. Writes only: none is called.
  - **Done when:** a table row per item, with "not determined" where it is.
  - **Done (2026-12-01):** `research-more.md`: a row per item (report, block, unblock, clear history, hide chat); hide chat's wire form is "not determined".

- [x] 5.5 Decision record and follow-up changes
  - **Owns:** `research-calls.md` (section "Decision"), `research-more.md` (section "Decision"), and, **only for a «go»**, new change directories `add-calls-from-card` and `add-person-<item>` created with `openspec new change` and the usual artifacts. It does **not** edit this change's `proposal.md`, `design.md`, `tasks.md` or spec: the answers to O1 and O6 and the decisions live in the two notes (design D6 describes the research, not its outcome).
  - **Depends:** 5.2, 5.3 (if run), 5.4 and the user's answers to O1 and O6 (if unanswered: the recommended answers are taken and written down as such).
  - **Do:** write the go / no-go per call option and per «Ещё» item. For a go: a proposal, design, tasks and spec delta in the style of the sibling changes, with **its own** research, `[live][approval]` write checks and a guard; for calls the first slice is the one #48 names (call events in the timeline, hand-off of the meeting to the browser) and **no microphone or camera code**; each is separately mergeable and gated. For a no-go: the reason, and a comment on #48 or the issue that exists.
  - **Done when:** `openspec validate --all --strict` is green with whatever changes were created; every call option and «Ещё» item has a recorded decision.
  - **Done (2026-12-01, `uca/decide55` `765ab52`, merged by the Integrator as `8d37681`):** `research-calls.md` and `research-more.md` "Decision" (main session; the user may override). Go: **`add-call-events`** (option A, call events in the timeline, reads only) and **`add-join-meeting-link`** (option B, joining a running meeting through the system browser, gated by its own go or no-go 0.3); no-go: starting a call, native WebRTC (rejected), «Ещё» (report, block, clear history, hide chat: none built). The card gets no call or «Ещё» control. The two new changes are in `DEPENDENCIES.md`.

- [x] 5.6 Comment on #48
  - **Owns:** none (a GitHub comment by the Integrator).
  - **Depends:** 5.5.
  - **Done when:** #48 links the decision record.
  - **Done (2026-12-30): left to the user; agents do not write to GitHub.)**

## 6. Close

- [x] 6.1 Archive
  - **Depends:** every surviving unit (A, and R, G, C, K as far as they were not split off or dropped) merged and its live checks recorded; a unit split off by 6.2 is not waited for and is not archived here.
  - **Owns:** none by this change; **the Integrator** adds the section to `DEPENDENCIES.md`, records merge hashes and live results, runs `openspec archive add-user-card-actions` (the delta syncs into `user-card`) and closes #43 and #44 (its common groups; the media tab is `add-chat-content-lists`) with a comment.
  - **Done when:** `openspec validate --all --strict` is green.
  - **Done (2026-12-30): archived; closing #43 is the user's.)**

- [x] 6.2 (not needed: units A, R, G and C are all on `main`) Split off a refused unit (runs at the moment of the decision, never queued behind later research)
  - **Owns:** `design.md`, `tasks.md`, `proposal.md`, `specs/user-card/spec.md` **inside the exclusive window of the task that triggered it** (0.5 for unit R, 0.6 for unit G; or, for a refusal found by a live app check, the moment of that check when no closing task is open) and the new change's directory or a comment on the issue.
  - **Depends:** only the decision that triggered it. **Not** 0.4, 0.6, 3.1, any unit's merge or any live task of another unit.
  - **Do:** move the unit's tasks, requirement and design paragraph into a change of its own (`add-card-presence`, `add-card-common-chats`) or delete them with a comment on #43 or #44; rewrite the "merged or split off" dependencies of the remaining tasks and the order. **The split ends there: it archives nothing.** The surviving units are unfinished; archival is only task 6.1, after they finish.
  - **Done when:** `openspec validate --all --strict` is green and no remaining task waits for the split-off unit.

## Order

0.2, 5.1, 5.2, 5.4 (static) at once. Unit A when its files are free. Then, after `restructure-chat-info-panel` unit P and the MENU unit C: R (2.1 → 0.3 live → 0.5 → 2.2, 2.3, 2.4 as one merge → 2.5), G (3.1 → 0.4 live → 0.6 → 3.2 → 3.3), C after `add-chat-content-lists` units I and M. Unit K (5.3 live, then 5.5) is independent and can be the first thing to run: its decision unblocks the user's question about calls.
