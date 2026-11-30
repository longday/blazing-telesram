# Tasks: add-user-card-actions

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[approval]** = needs the user's explicit yes first; **[needs-user]** = the user acts in the web client while the task observes; **[static]** = no account, public files and the repository only; **[unit A|R|G|C|K]** see "Merge units". All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the app's package is `blazing-telesram`); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file.

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity, no hunk exceptions (rule 1); every merge compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]`, no new `allow(` (rules 2, 3); a task not started locks nothing (rule 6). Behaviour tasks are **red first**. **No task of this change writes to the account**: units R and G are reads; unit K is research (static reads and a reads-only observation). Live tasks set `BT_WRITE_ONLY_CHAT` to an id that matches no chat. `openspec/changes/DEPENDENCIES.md` is **not** edited here: the Integrator adds the section and records merge hashes and live results.

## Contracts (fixed here)

- `Presence { Online, LastSeen(i64), Unknown }` and `ReadRequest::PersonPresence { guid }` (final name after 0.2); `ReadRequest::CommonChats { guid, limit }` with `CommonChat { chat, title, avatar }`; the card details gain `presence: Presence` and `common_chats: CommonChats { Loading, Ready { items, full }, Absent }`.
- Selectors: `user-card-header`, `user-card-scroll`, `user-card-presence`, `user-card-dot`, `user-card-common`, `user-card-common-row`, `user-card-row-media`, `user-card-row-important`; the existing ones keep their names.
- `Desktop::open_chat_panel_at(chat, view: InfoView)` (unit C).

## Precondition: files held by other work

At the time of writing (2026-11-30) no active claim holds `user_card.rs`. `desktop.rs`, `info_panel.rs`, `tests.rs` and the chat-core and store files are held by `move-create-actions-to-menu` (unit C, claim `MENU-3.1` and later) and are edited by `restructure-chat-info-panel` and `add-chat-content-lists`. **Unit A starts when no active claim holds `user_card.rs`, `desktop.rs`, `tests.rs`; units R, G start after the MENU unit C is merged and no other claim holds the chat-core and store files; unit C starts after `restructure-chat-info-panel` unit P and `add-chat-content-lists` unit I (and M, for its row) are merged.** The Integrator checks `.runtime/claims/*.md` at each start (rule 7). Research 0.2-0.4 and 5.x write only new notes and can start at once.

## Merge units

- **Unit A** = 1.1 (title, scroll, label, tests), 1.2 gate and live app check.
- **Unit R** = 2.1 (request, parser, probe: merges **alone**), 2.2 (app side: engine, state, store, dot and line, one merge), 2.3 live app check.
- **Unit G** = 3.1 (request, parser, probe: alone), 3.2 (app side), 3.3 live app check.
- **Unit C** = 4.1 (rows, `open_chat_panel_at`), 4.2 live app check.
- **Unit K** = 5.1-5.6, research and decision notes only (merge as docs); it may run in parallel with everything.
- A, R, G, C share `user_card.rs`, `desktop.rs`, `tests.rs`, `store.rs`, `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `yandex_backend.rs`: **merge in the order A, R, G, C** (rule 1). Live slot (rule 5): 0.3, 0.4, 1.2, 2.3, 3.3, 4.2, 5.3, one at a time.

## 0. Research (reads only; gates R and G)

- [x] 0.1 [static] The web client's card and the gap table
  - **Owns:** `restructure-chat-info-panel/research.md` (R1, R2; closed).
  - **Done (2026-11-30):** every element of the screen compared; the buttons, «Ещё», the lists, the calls and the page flags read from the public bundle of build 3.7.5.

- [ ] 0.2 [static] Presence: the subscribe form, the reply, the update
  - **Owns:** `research-presence.md` (new, section "R-bundle"), nothing else.
  - **Depends:** none.
  - **Do:** from the archived `add-user-profile-card/research-r2.md` and the public bundle (cookie-less GETs; record the build and URL): the `subscribe` form for a person (the `USER_STATUS` and `HEARTBEAT` kinds), what the reply and the later events carry (online flag, last-seen time, a status text), how the web client unsubscribes, whether the subscription is per person or per list; the i18n keys of the last-seen texts (so the card uses the server's wording if it sends it, or the web client's wording if it formats it); whether the app's socket can express the form (`ReadRequest::SubscribeChat` cannot). Names and key paths only.
  - **Done when:** each is recorded as "bundle shows X (file, symbol)" or "not determined".

- [ ] 0.3 [live, reads only] What the server says about one person's presence
  - **Owns:** `research-presence.md` (section "R-live"), a sanitised fixture, nothing else.
  - **Depends:** 0.2; 2.1's probe command `presence` (the order is 2.1, then this live part); the live slot.
  - **Do:** `bt-probe presence <guid>` for (a) a colleague who is online in the web client at the time, (b) one who is not, (c) the account itself: booleans and shapes only (does it answer; which keys; does a later event arrive when the user toggles the state; is a time given). Nothing printed contains a name, id or time value.
  - **Done when:** recorded; D3 confirmed or amended in the same commit; #43 gets a comment.

- [ ] 0.4 [live, reads only] Common chats: does `get_chats_info` with `common_with` answer?
  - **Owns:** `research-common.md` (new), a sanitised fixture, nothing else.
  - **Depends:** 3.1's probe command `common-chats` (the order is 3.1, then this); the live slot.
  - **Do:** `bt-probe common-chats <guid>` for a colleague with shared groups and one without; the account itself: does it answer; the item keys (chat id, title, avatar, member count?); the count against the limit; whether chats of other kinds are included (private, channel); counts and booleans only.
  - **Done when:** recorded; D4 confirmed or amended in the same commit.

## 1. Layout and wording [unit A]

- [ ] 1.1 Title, scrolling body, «Подразделение»
  - **Owns:** `crates/desktop/src/user_card.rs`, `crates/desktop/src/desktop.rs` (only if the card's container needs a height limit), `crates/desktop/src/tests.rs` (the card sections and `// ---- user card layout (UCA 1.1) ----`).
  - **Depends:** the Precondition.
  - **Tests (red first):** the card has `user-card-header` with the text «Пользователь» and a close control that closes it; the department line's label is «Подразделение» (the old test reading «Отдел» is migrated, not deleted); with ten lines in a short window the body scrolls and `user-card-header` stays; a short card has no scroll; Escape and «Закрыть» still close; the stale-details tests stay green.
  - **Do:** as design D1.
  - **Done when:** green; no new `allow(`.

- [ ] 1.2 Gate and live app check
  - **Owns:** `research-card-layout.md` (new), nothing else.
  - **Depends:** 1.1 merged to the integration branch; the live slot.
  - **Do:** gate (fmt, build 0 warnings, `cargo test --workspace`, clippy over the baseline, `openspec validate --all --strict`); in the release app: the card of a colleague, of a person without a department, of the current user, with a short window: header, scroll, label, close, Escape. Booleans only.
  - **Done when:** recorded; unit A merged to `main`.

## 2. Presence [unit R, gated by 0.2, 0.3]

- [ ] 2.1 The request, parser and probe (no app code)
  - **Owns:** `crates/yandex-proto/src/request.rs` (the variant), a new `presence.rs` (the parser), `socket.rs` or its client file (the subscribe form, as 0.2 says), `client.rs`, `bin/bt-probe.rs` (`presence <guid>`, a read), `tests/wire_fixtures.rs`, `README.md`.
  - **Depends:** research 0.2; the Precondition.
  - **Tests (red first):** the subscribe body for a person; the parser yields `Online`, `LastSeen(ts)` and `Unknown` from the fixtures, and `Unknown` for a reply without the key; a reply for another person is dropped.
  - **Done when:** green; merged alone; then 0.3 runs.

- [ ] 2.2 The app side: engine, state, store, dot and line
  - **Owns:** `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `store.rs`, `yandex_backend.rs`, `user_card.rs`, `desktop.rs`, `tests.rs`.
  - **Depends:** 2.1 on `main`; 0.3 recorded; unit A merged.
  - **Tests (red first):** opening a card starts one subscription for that person; online shows `user-card-dot` and «В сети»; offline with a time shows the last-seen text and no dot; no presence shows nothing; an update replaces the state; a reply for another person is discarded; closing the card, signing out and opening another card end the subscription (one unsubscribe, none after); a card of the current user and of a deleted account sends no subscription; nothing is written to the offline cache or the log (counts and outcomes only); offline sends nothing and draws nothing.
  - **Done when:** green.

- [ ] 2.3 [live] App check of presence
  - **Owns:** `research-presence.md` (section "R-app"), nothing else.
  - **Depends:** 2.2 merged; the live slot; the user toggles their state in the web client during the check (needs-user).
  - **Done when:** booleans recorded (dot and line follow; closing the card stops updates).

## 3. Common chats [unit G, gated by 0.4]

- [ ] 3.1 The request, parser and probe (no app code)
  - **Owns:** `request.rs` (`get_chats_info` added to `ALLOWED_METHODS` and the variant; the exact-list test changes by exactly this name), a new `common_chats.rs` in `yandex-proto`, `client.rs`, `bin/bt-probe.rs` (`common-chats <guid>`), `tests/wire_fixtures.rs`, `README.md`.
  - **Depends:** the Precondition; the archived `add-user-profile-card/research-r2.md` §2.
  - **Tests (red first):** the body has the person's id under `common_with` and no other filter; the exact-list test; the parser yields `(chat, title, avatar)` and keeps the order; an item without a chat id is dropped.
  - **Done when:** green; merged alone; then 0.4 runs.

- [ ] 3.2 The app side: engine, state, store, section
  - **Owns:** `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `store.rs`, `yandex_backend.rs`, `user_card.rs`, `desktop.rs`, `tests.rs`.
  - **Depends:** 3.1 on `main`; 0.4 recorded; unit R merged.
  - **Tests (red first):** the request is sent once after the details loaded and never before; two chats show «Общие чаты» with the number two and two rows; none shows no section; a full page shows the number with «+»; a row of a chat in the loaded list closes the card and opens the chat; a row of a chat not in the list opens nothing; the section is absent for the current user and a deleted account; a reply for another person is discarded; nothing is cached; failure shows no section and no error line (optional text); offline sends nothing.
  - **Done when:** green.

- [ ] 3.3 [live] App check of common chats
  - **Owns:** `research-common.md` (section "R-app"), nothing else.
  - **Depends:** 3.2 merged; the live slot.
  - **Done when:** booleans recorded.

## 4. Content rows [unit C]

- [ ] 4.1 «Медиа, файлы и ссылки» and «Важные сообщения» on the card
  - **Owns:** `user_card.rs`, `desktop.rs` (`open_chat_panel_at`), `info_panel.rs` (the entry that sets the view), `tests.rs`.
  - **Depends:** `restructure-chat-info-panel` unit P and `add-chat-content-lists` units I and M merged (a row exists only for a merged list).
  - **Tests (red first):** a person with a private chat in the list gets both rows; choosing one closes the card, opens that chat and shows `media-view` on «Файлы» or `important-list`; a person without a private chat gets neither; the current user's card and a deleted account get none; the card draws no list of its own.
  - **Done when:** green.

- [ ] 4.2 [live] App check of the card rows
  - **Owns:** `research-card-layout.md` (section "R-rows"), nothing else.
  - **Depends:** 4.1 merged; the live slot.
  - **Done when:** booleans recorded.

## 5. Calls, video and «Ещё»: research and decision [unit K]

- [ ] 5.1 [static] Calls: the signalling
  - **Owns:** `research-calls.md` (new, section "R-signalling"), nothing else.
  - **Depends:** none.
  - **Do:** from the public bundle (`calls.chunk.js`, `app.js`; record the build and URL of each file) and the repository's earlier research: the meeting creation request (`create_meeting`, its body keys, the headers it needs: the Telemost environment header and the feature list), the ringing exchange (the outgoing and incoming events, the reasons ACCEPTED, DECLINED, BUSY, TIMEOUT, the timeouts), how a 1:1 call differs from a group meeting, the shape of the call entries in the timeline and in the chat list's last message, the page flags that gate calls (`calls`, `enableTelemostGroupCalls`, `enableTouchCalls`, `enableGoloom`) and what each switches. Names and key paths only; no code copied.
  - **Done when:** each is recorded as "bundle shows X (file, symbol)" or "not determined".

- [ ] 5.2 [static] Calls: the media stack and the options for a desktop client
  - **Owns:** `research-calls.md` (section "R-media"), nothing else.
  - **Depends:** 5.1 (the file; no code dependency).
  - **Do:** how the web client sets up media (the browser APIs, the vendor's client library and where it comes from, whether it is public, its licence and terms of use, whether a protocol description exists); the options for this client with the **effort, platform cost (macOS, Windows, Linux), permission and privacy cost (microphone and camera consent, nothing starts without the user's action), maintenance and risk** of each: (A) show call events in the timeline only, (B) hand the meeting link to the system browser, (C) a native WebRTC stack with the vendor's signalling, (D) nothing. State plainly what is not known.
  - **Done when:** the four options are in a table with each cell filled or "not determined".

- [ ] 5.3 [live, reads only, needs-user] The call events the account receives
  - **Owns:** `research-calls.md` (section "R-events"), nothing else.
  - **Depends:** 5.1; the live slot; the user calls this account from the web client of another account, or from the same account in another session, **and ends the call at once** (nothing is answered by the app; the app never sends a ringing reply).
  - **Do:** with the probe's existing read-only socket listen (no new write): record whether a ringing event, a missed-call entry or a call message arrives, the kinds and keys (booleans and key names only, no ids, names or times).
  - **Done when:** recorded, or "no event observed"; the live slot is released.

- [ ] 5.4 [static] «Ещё»: what each item is
  - **Owns:** `research-more.md` (new), nothing else.
  - **Depends:** none.
  - **Do:** for each item of the web client's menu (report, block and unblock, clear history, hide chat; R2.2): the wire request and its body keys (bundle), the right that allows it, whether the server's reply says anything, whether it can be undone from the web client, whether the state is visible to a reader (a blocked flag in the chat entry), the confirmation text it needs. Writes only: none is called.
  - **Done when:** a table row per item, with "not determined" where it is.

- [ ] 5.5 Decision record and follow-up changes
  - **Owns:** `research-calls.md` (section "Decision"), `research-more.md` (section "Decision"), and, **only for a «go»**, new change directories `add-calls-from-card` and `add-person-<item>` created with `openspec new change` and the usual artifacts; `proposal.md` (open questions O1, O6), `design.md` D6.
  - **Depends:** 5.2, 5.3 (if run), 5.4 and the user's answers to O1 and O6 (if unanswered: the recommended answers are taken and written down as such).
  - **Do:** write the go / no-go per call option and per «Ещё» item. For a go: a proposal, design, tasks and spec delta in the style of the sibling changes, with **its own** research, `[live][approval]` write checks and a guard; for calls the first slice is the one #48 names (call events in the timeline, hand-off of the meeting to the browser) and **no microphone or camera code**; each is separately mergeable and gated. For a no-go: the reason, and a comment on #48 or the issue that exists.
  - **Done when:** `openspec validate --all --strict` is green with whatever changes were created; every call option and «Ещё» item has a recorded decision.

- [ ] 5.6 Comment on #48
  - **Owns:** none (a GitHub comment by the Integrator).
  - **Depends:** 5.5.
  - **Done when:** #48 links the decision record.

## 6. Close

- [ ] 6.1 Archive
  - **Owns:** none by this change; **the Integrator** adds the section to `DEPENDENCIES.md`, records merge hashes and live results, runs `openspec archive add-user-card-actions` (the delta syncs into `user-card`) and closes #43 and #44 (its common groups; the media tab is `add-chat-content-lists`) with a comment.
  - **Done when:** `openspec validate --all --strict` is green.

- [ ] 6.2 If a unit is refused or not obtainable
  - **Do:** move the unit's tasks, requirement and design paragraph into a change of its own or delete them with a comment on the issue; archive the rest.
  - **Done when:** both validate strictly.

## Order

0.2, 5.1, 5.2, 5.4 (static) at once. Unit A when its files are free. Then, after `restructure-chat-info-panel` unit P and the MENU unit C: R (2.1 → 0.3 live → 2.2 → 2.3), G (3.1 → 0.4 live → 3.2 → 3.3), C after `add-chat-content-lists` units I and M. Unit K (5.3 live, then 5.5) is independent and can be the first thing to run: its decision unblocks the user's question about calls.
