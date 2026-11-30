# Tasks: restructure-chat-info-panel

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[approval]** = needs the user's explicit yes first, to the named target and to the run itself; **[needs-user]** = the user acts in the web client while the task observes; **[static]** = no account, public files and the repository only; **[unit P]**, **[unit S]**, **[unit L]**, **[unit E]** see "Merge units". All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the app's package is `blazing-telesram`, so `cargo test -p blazing-telesram ...`); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file (never filtered in the stream).

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity, **no hunk exceptions** (rule 1); every merge to `main` compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]` and no new `allow(` (rules 2, 3); a task that is not started locks nothing (rule 6). Every behaviour task is **red first**: write the test, see it fail for the stated reason on today's code, then change the code. **Nothing is written to the real account except by 2.2, 3.2 and 4.2**, each only after the user's approval and only into the one throwaway group of design D5 of the proposal; every other live task sets `BT_WRITE_ONLY_CHAT` to an id that matches no chat (so every write is refused and logged), **not** to the admin or self chat.

**Who writes where.** `research.md` (R1, R2) is the proposal's own research and no task writes it again; new notes go to `research-mute.md` (0.2, 0.3, then 2.2, 2.5), `research-settings.md` (0.4, then 4.2, 4.5) and `research-leave.md` (0.5, then 3.2, 3.5), one writer chain each. `openspec/changes/DEPENDENCIES.md` is **not** edited by this proposal: **the Integrator** adds the section for this change when the proposal is merged and is the only one who writes merge hashes and live results into it.

## Contracts (fixed here, so the units are independent)

- `InfoView` is `{ Root, Members }`, a field of `Desktop`; pure functions `members_count_text(state: Option<&MembersState>, connection) -> Option<String>` and `root_rows(kind: ChatKind, state, connection) -> Vec<RootRow>` live in `info_panel.rs`. New selectors (unit P): `info-avatar`, `info-title`, `info-row-members`, `info-row-members-count`, `info-back`; existing selectors keep their names (`info-members`, `info-count`, `info-partial`, `info-empty`, `info-loading`, `info-offline`, `info-error`, `info-retry`, `info-close`, `info-panel`).
- Units S, L, E (shapes final after 0.6; names fixed now): `ChatSummary.rights: ChatRights { leave, edit }` and `version`, `Command::SetChatMuted { chat, muted }`, `Command::LeaveChat { chat }`, `Command::EditChatInfo { chat, title, description }`, the same names on `Backend` (`set_chat_muted`, `leave_chat`, `edit_chat_info`) and on `ChatStore`; tile selectors `info-tile-sound`, `info-tile-leave`, `info-tile-settings`; dialog selectors `leave-confirm`, `leave-confirm-yes`, `leave-confirm-no`, `chat-settings`, `chat-settings-title`, `chat-settings-description`, `chat-settings-save`, `chat-settings-cancel`.

## Precondition: files held by other work

At the time of writing `DEPENDENCIES.md` (2026-11-30) has one open change, `move-create-actions-to-menu`: its unit M is on `main`; its unit C (active claim `MENU-3.1`) holds `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `store.rs`, and later `manage.rs`, `client.rs` (proto), `bin/bt-probe.rs`, `desktop.rs`, `info_panel.rs`, `tests.rs`. **Unit P starts when no active claim holds `info_panel.rs`, `desktop.rs` or `tests.rs`; units S, L, E start after the MENU unit C is merged.** The Integrator checks `.runtime/claims/*.md` and `git log main` for those files at each start (rule 7). The sibling changes `add-chat-content-lists` and `add-user-card-actions` also edit `info_panel.rs`, `desktop.rs`, `tests.rs`, `store.rs`: **the three changes are serialised by the order in "Order"; none starts a task on a file another one holds** (rule 1).

## Merge units

- **Unit P** (layout) = 1.1 on `integ/restructure-chat-info-panel`, then 1.2 (gate on the integration branch, live app check reads only, merge into `main`). Needs no research, sends no new request. Files: `info_panel.rs`, `desktop.rs`, `tests.rs`.
- **Research** 0.1 (done), 0.2-0.6 merge as docs (`research-*.md`, `design.md`, `tasks.md`, the delta spec); 0.3 needs the live slot and the user.
- **Unit S** (sound) = 2.1 (request and probe, merges **alone** to `main` after its own gate: the probe is its consumer), 2.2 live write, then 2.3, 2.4 (app side, one merge: a command, a backend method and a store method with no sender are `dead_code`, so they merge with the tile that sends them), 2.5 live app check, 2.6 merge.
- **Unit L** (leave) = 3.1 alone, 3.2 live write, 3.3, 3.4 together, 3.5 live app check, 3.6 merge. **Unit E** (settings) = 4.1 alone, 4.2 live write, 4.3, 4.4 together, 4.5 live app check, 4.6 merge.
- S, L, E share `store.rs`, `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `yandex_backend.rs`, `info_panel.rs`, `desktop.rs`, `tests.rs`, `bin/bt-probe.rs`: **they merge one after the other** (rule 1), in the order S, L, E unless a unit is split off.
- **Live slot** (rule 5): 0.3, 1.2 (its live part), 2.2, 2.5, 3.2, 3.5, 4.2 and 4.5 each take the one live slot, one at a time, against the same throwaway group.

## 0. Research (gates units S, L, E; not unit P)

- [x] 0.1 [static] The gap table and the web client's buttons
  - **Owns:** `research.md` (R1, R2; written with the proposal, closed).
  - **Done (2026-11-30, with the proposal):** R1 (23 elements of the two screens against code, specs and issues), R2 (the buttons, the «Ещё» menu, what the lists call, the leave request, calls). Nothing touched the account.

- [ ] 0.2 [static] The request that mutes a chat
  - **Owns:** `research-mute.md` (new, section "R3 web bundle"), nothing else.
  - **Depends:** none.
  - **Do:** as `add-user-profile-card` 0.3 did: public, cookie-less GETs of the static files of the current build (record the build and URL of each file); find the call that the chat list's context menu and the panel's «Звук» toggle make (the sidebar chunk's menu has the per-chat notification entry; the panel's `onMuteChange` handler is in `info-panel.chunk.js`); record the wire method, the body keys and their value kinds, whether the reply carries the new state, and whether a push tells other sessions. Also read `docs/protocol-research.md` of the public `yandex-messenger-mcp` reference the earlier changes used. Names and key paths only, no code copied. R2.4 already found that no `update_*` or `*mute*` registry request exists: the answer may be a `push` `ClientMessage` variant or a chat-info field.
  - **Done when:** `research-mute.md` says "the web client sends X" (file and symbol) or "not determined" and, if determined, whether the request is a registry call (`manage.rs`) or a `push` variant (`write.rs`).

- [ ] 0.3 [live, reads only, needs-user] The mute flag as the server shows it, before and after a toggle
  - **Owns:** `research-mute.md` (section "R4 live reads"), nothing else.
  - **Depends:** 0.2 (to know which keys to look for; it also orders writes to the file); the live slot free; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat; the user's throwaway group (open question O5 of the proposal).
  - **Do:** with `bt-probe chats --keys` (key names and value kinds only, as NB 0.2 and UC 0.1 did) read the throwaway group's entry; the user turns notifications off and on in the web client; read the entry again and watch the push channel (the part of #71 about mute changes): the key that flips, its values, whether a push arrives and its shape. Booleans and key paths only: no name, id or text. Nothing is written by the app.
  - **Done when:** `research-mute.md` records the key, the push and the delay, or "not observable"; the live slot is released. #71 gets a comment with the result.

- [ ] 0.4 [static] The request that changes a chat's title and description, and the right that allows it
  - **Owns:** `research-settings.md` (new), nothing else.
  - **Depends:** none (writes to the file in order after nobody else).
  - **Do:** as 0.2, for the edit dialog «Редактировать информацию о чате»: the wire method, the body keys (title, description, `version`), the reply, the push for other sessions; where the web client takes the description from (a `get_chats_info` field, a chat-list key); the right that `canOpenSettings` is derived from. R2.4 found `update_chat_settings` (member rights) and `update_chat_organizations`, not the title; also note why `update_chat` is on this repository's forbidden list (`request.rs:429`). The limits 250 / 500 are the page config's `maxChatTitle`, `maxChatDescription`.
  - **Done when:** `research-settings.md` says which request saves a title and a description, or "not determined".

- [ ] 0.5 [static] Leave: the request, the rights and the version
  - **Owns:** `research-leave.md` (new), nothing else.
  - **Depends:** none.
  - **Do:** from the bundle: the chat-list entry keys that `canLeaveChat` and `canOpenSettings` are computed from (names and kinds), the version value `leave` needs and where it comes from, the reply and the push (`info_left`, `chat.leave` system message), and whether a re-read of the entry on a 409 exists inside this repository's read allowlist (the chat-list read) or only through `get_chats_info` (outside it). Then, **reads only on the live account** with `bt-probe chats --keys` (key paths and kinds): do the entries carry the rights and a version at all.
  - **Done when:** the four facts (rights keys, version source, reply, re-read path) are written, each as observed, checked in the bundle or "not determined"; the live part is marked as run or not run.

- [ ] 0.6 Close the research: fix the tasks and the spec
  - **Owns:** `design.md` (D5, D7, D8, D9: "Result" paragraphs), `tasks.md` (2.1, 3.1, 4.1 and the `ChatRights` contract), the delta spec `specs/chat-members/spec.md` (wording of the three requirements if the evidence changes a behaviour), `proposal.md` (open questions).
  - **Depends:** 0.2-0.5 (0.3 if it ran).
  - **Do:** decide, per unit, "go" or "split off"; fix each unit's request body and reply shape from the notes; remove a unit's tasks and requirement if it is split off.
  - **Done when:** `openspec validate restructure-chat-info-panel --strict` is valid and each of 2.1, 3.1, 4.1 can be written from the text alone.

## 1. Layout [unit P]

- [ ] 1.1 The header shows the avatar; the panel has a first view and a list view
  - **Owns:** `crates/desktop/src/info_panel.rs` (header, `render`, `root_rows`, `members_count_text`), `crates/desktop/src/desktop.rs` (the `info_view` field, set to `Root` in `toggle_info`, `close_info` and every chat change; the `info-back` handler), `crates/desktop/src/tests.rs` (the info-panel sections and a new section `// ---- chat info layout (CIP 1.1) ----`).
  - **Depends:** the Precondition.
  - **Tests (red first; each fails today for the stated reason):** (a) opening the panel of a group shows `info-avatar` and `info-row-members` and **not** `info-members` (today the list is drawn at once); (b) `members_count_text` is `Some("3")` for three loaded users, `Some("50+")` for a partial list of fifty, `None` while loading, failed, or offline (does not compile before); (c) the row shows no number in those three states and is still shown; (d) clicking `info-row-members` shows `info-members` and `info-back`, and `info-back` shows the first view again with the list state unchanged (the request count did not grow); (e) changing the open chat, closing and reopening put the panel back on the first view; (f) a private chat's panel shows the partner row, no `info-row-members` and sends no member request (guard: green before); (g) `info-avatar` shows the chat's initials when the chat has no avatar.
  - **Do:** as design D1-D3. The list body is the existing `body()` code moved under the `Members` view; the first view is `root_rows`.
  - **Verify (VM):** `cargo test -p blazing-telesram info`, `cargo test -p blazing-telesram` for the touched sections, `cargo fmt --all --check`, `cargo build --workspace --all-targets` (0 warnings).
  - **Done when:** the tests above are green and (a), (c), (d) were red before; the old info-panel tests that read `info-count`, `info-partial`, `info-members` open the list first (migrated, not deleted).

- [ ] 1.2 Unit P gate and live app check
  - **Owns:** `research-layout.md` (new), nothing else.
  - **Depends:** 1.1 merged into `integ/restructure-chat-info-panel`; the live slot free for the check.
  - **Do:** (gate) fmt, build 0 warnings, `cargo test --workspace`, clippy no new warning over the baseline, `openspec validate --all --strict`. (live, reads only, `BT_WRITE_ONLY_CHAT` set to an id that matches no chat) in the release app: open a group, a channel, a private chat and the account's own chat: (a) the header avatar and title, (b) the row and its number for a small group, (c) the list opens and the back control returns, (d) a channel shows the notice that the member list is not available and not an empty list, (e) a private chat is as before, (f) no request that changes state was sent (the log). Booleans only, no name or id.
  - **Done when:** `research-layout.md` records the gate totals and (a)-(f); unit P is merged to `main`.

## 2. Sound [unit S, gated by 0.2, 0.3, 0.6]

- [ ] 2.1 The request and its probe (no app code)
  - **Owns:** `crates/yandex-proto/src/manage.rs` or `write.rs` (per 0.2), `client.rs`, `bin/bt-probe.rs` (`mute <chat> on|off --confirm-write`, which refuses without the flag and under a non-matching `BT_WRITE_ONLY_CHAT`), `tests/probe_write_guard.rs`, `tests/wire_fixtures.rs`, a sanitised fixture, `README.md` (the probe line).
  - **Depends:** 0.6 (go for S); MENU unit C merged (files).
  - **Tests (red first):** the request builder's body for on and off; the exact-list test of the method set changes by exactly this name; the probe refuses without `--confirm-write`; the guard test (the probe refuses a chat other than the allowed one).
  - **Do:** `Client::set_chat_muted(chat, muted)` and its probe; nothing in the app.
  - **Done when:** tests green; merged alone.

- [ ] 2.2 [live, approval] One real mute and unmute of the throwaway group, through the probe
  - **Owns:** `research-mute.md` (section "R5 write check"), nothing else.
  - **Depends:** 2.1 on `main`; the user's approval of the group and of the two writes; the live slot; `BT_WRITE_ONLY_CHAT` set to **that group's id** (the guard allows exactly it).
  - **Do:** `bt-probe mute <group> off --confirm-write`, read the entry, `mute <group> on --confirm-write`, read the entry; record the reply shape, the flag after each, the push the web client sees (the user watches). No other chat.
  - **Done when:** `research-mute.md` records both outcomes; a refusal is recorded and 5.2 applies.

- [ ] 2.3 The app side of «Звук»: command, backend, engine, store
  - **Owns:** `crates/chat-core/src/backend.rs`, `client.rs` (+ `client/tests/`), `model.rs`, `fixtures.rs`, `crates/desktop/src/store.rs`, `yandex_backend.rs` (`write_guard`, one log line).
  - **Depends:** 2.2 passed; the previous unit's merge.
  - **Tests (red first):** the engine sends one request per command and never retries; a confirmation updates `muted` only from the list entry, a push or the reply (design D7); a refusal leaves `muted` unchanged and reports `Rejected`; the guard refuses another chat without a request; a command offline is refused without a request.
  - **Done when:** green; nothing here has a visible effect until 2.4, so 2.3 and 2.4 merge together (rule 3).

- [ ] 2.4 The tile and its tests
  - **Owns:** `info_panel.rs` (the tile row and `info-tile-sound`), `desktop.rs` (the handler), `tests.rs` (section `// ---- chat sound (CIP 2.4) ----`).
  - **Depends:** 2.3.
  - **Tests (red first):** the tile shows the state; a click sends one command and the tile is disabled until the state arrives; a refused or failed change keeps the old state and shows the reason; offline the tile is disabled and sends nothing; the tile follows a push that changes `muted`.
  - **Done when:** green; 2.3 and 2.4 merged as one unit.

- [ ] 2.5 [live] App check of «Звук» against the throwaway group
  - **Owns:** `research-mute.md` (section "R6 app check"), nothing else.
  - **Depends:** 2.4 merged; the live slot; the user's approval (writes into the throwaway group only; `BT_WRITE_ONLY_CHAT` = its id).
  - **Do:** in the release app toggle «Звук» twice; the chat list's «🔇» follows; the web client shows the same; the badge total follows (the muted group does not count). Record booleans.
  - **Done when:** recorded; the unit is merged (2.6).

## 3. Leave [unit L, gated by 0.5, 0.6]

- [ ] 3.1 The request, rights and version, and the probe
  - **Owns:** `manage.rs` or `write.rs`, `wire.rs` (parse the entry's rights and version: `ChatRights`), `client.rs`, `bin/bt-probe.rs` (`leave <chat> --confirm-leave`), `tests/probe_write_guard.rs`, `tests/wire_fixtures.rs`, a sanitised fixture of an entry with rights, `README.md`.
  - **Depends:** 0.6 (go for L); unit S merged (files).
  - **Tests (red first):** the entry parser yields rights and version from the fixture and none for an entry without them; the request body (chat id and the fresh version); the exact-list tests; the probe refusals.
  - **Done when:** green; merged alone.

- [ ] 3.2 [live, approval] One real leave of the throwaway group, through the probe, last
  - **Owns:** `research-leave.md` (section "R-write"), nothing else.
  - **Depends:** 3.1 on `main`; 2.5 and 4.5 done or split off (leaving removes the target); the user's approval; the live slot.
  - **Do:** `bt-probe leave <group> --confirm-leave`; record the reply, the entry's disappearance from the list, the push; also one 409 only if it happens by itself (never provoked).
  - **Done when:** recorded.

- [ ] 3.3 The app side of «Выйти»: command, backend, engine, store, confirmation, tile
  - **Owns:** `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `store.rs`, `yandex_backend.rs`, `info_panel.rs`, `desktop.rs` (the confirmation, as sign-out does), `tests.rs`.
  - **Depends:** 3.2 passed; unit E merged or split off (files).
  - **Tests (red first):** the tile is absent when `rights.leave` is false and for an unknown right; a click opens the confirmation naming the chat and sends nothing; «Остаться» and Escape send nothing; the confirmation sends exactly one command; success closes the panel and removes the chat; a conflict re-reads once and asks again once; an unknown result refreshes the list and sends nothing again; offline the tile is disabled; the guard refuses another chat; a channel is worded «Отписаться».
  - **Done when:** green; merged with 3.4.

- [ ] 3.4 Leave of the open chat: the composer state and the draft
  - **Owns:** `tests.rs`, `store.rs` only if 3.3's tests show a leak.
  - **Depends:** 3.3.
  - **Do:** the leave of the open chat while a draft, a quote or an upload-free composer state exists: the chat pane returns to what it shows when no chat is open, the draft of that chat is dropped with the chat (check what the app does for a chat removed by a push today and follow it).
  - **Done when:** the test is green and states the rule it follows.

- [ ] 3.5 [live] App check of «Выйти» (the throwaway group; the last write)
  - **Owns:** `research-leave.md` (section "R-app"), nothing else.
  - **Depends:** 3.4 merged; the live slot; the user's approval.
  - **Done when:** booleans recorded (the confirmation names the chat, one request, the chat leaves the list and the web client agrees); merged (3.6).

## 4. Settings [unit E, gated by 0.4, 0.5, 0.6]

- [ ] 4.1 The request and its probe
  - **Owns:** `manage.rs` or `write.rs`, `client.rs`, `bin/bt-probe.rs` (`edit-chat <chat> --title --description --confirm-write`), `tests/probe_write_guard.rs`, `tests/wire_fixtures.rs`, a fixture, `README.md`.
  - **Depends:** 0.6 (go for E); unit L merged or split off.
  - **Tests (red first):** the body for title only, description only, both; the 250 / 500 bounds refused before a request; exact-list and probe guard tests.
  - **Done when:** green; merged alone.

- [ ] 4.2 [live, approval] One real edit of the throwaway group's title and description
  - **Owns:** `research-settings.md` (section "R-write"), nothing else.
  - **Depends:** 4.1 on `main`; the user's approval; the live slot; `BT_WRITE_ONLY_CHAT` = the group's id.
  - **Do:** change the title, read the entry, change it back; the same for the description; record the reply and the push; the user confirms in the web client.
  - **Done when:** recorded.

- [ ] 4.3 The app side of «Настройки»: command, backend, engine, store, dialog, tile
  - **Owns:** `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `store.rs`, `yandex_backend.rs`, `info_panel.rs` (the tile; the dialog is a new `chat_settings.rs`), `desktop.rs`, `main.rs` (module line), `tests.rs`.
  - **Depends:** 4.2 passed.
  - **Tests (red first):** the tile is absent without `rights.edit`; the dialog is prefilled; «Сохранить» is disabled until a valid change; Enter does not save; one command per save; the title shows after the entry changes; failure keeps the dialog and its values; offline refuses without a request; the guard refuses another chat.
  - **Done when:** green; merged with 4.4.

- [ ] 4.4 Settings: the whole-unit review
  - **Owns:** `tests.rs`, nothing else.
  - **Depends:** 4.3.
  - **Do:** a test per scenario of the requirement "Chat settings" that 4.3 did not name; delete nothing.
  - **Done when:** every scenario has a test.

- [ ] 4.5 [live] App check of «Настройки» against the throwaway group
  - **Owns:** `research-settings.md` (section "R-app"), nothing else.
  - **Depends:** 4.4 merged; the live slot; the user's approval.
  - **Done when:** booleans recorded; merged (4.6).

## 5. Close

- [ ] 5.1 Update `DEPENDENCIES.md` and archive
  - **Owns:** none by this change; **the Integrator** writes the section, the merge hashes and the live results, then `openspec archive restructure-chat-info-panel` (the delta syncs into `chat-members`; its Purpose line is checked by hand).
  - **Done when:** both changes validate strictly; the archived spec has the four new requirements; #64 gets a comment that «Покинуть чат» is done (or why not), and #71 the mute result.

- [ ] 5.2 If a unit is refused or split off
  - **Do:** move the unit's research, design paragraph, tasks and requirement into `add-chat-mute`, `add-chat-leave` or `add-chat-settings`, delete them here, archive the rest.
  - **Done when:** both changes validate strictly.

## Order

Research 0.2, 0.4, 0.5 (static, in parallel) → 0.3 (live, needs the user) → 0.6. Unit P (1.1, 1.2) can start at once when its files are free and **does not wait for research**. Then S, L, E one after the other (the throwaway group's leave last). The sibling changes: `restructure-chat-info-panel` unit P first (the others add rows and tiles to its first view), then `add-chat-content-lists`, then `add-user-card-actions`; units S, L, E of this change may interleave with them only where no file is shared.
