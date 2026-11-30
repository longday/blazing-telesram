# Tasks: move-create-actions-to-menu

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[approval]** = needs the user's explicit yes first, to the named target and to the run itself; **[static]** = no account, public files and the repository only; **[unit M]** / **[unit C]** see "Merge units". All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the app's package is `blazing-telesram`, so `cargo test -p blazing-telesram ...`); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file (never filtered in the stream).

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity, **no hunk exceptions** (rule 1); every merge to `main` compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]` and no new `allow(` (rules 2, 3); a task that is not started locks nothing (rule 6). Every behaviour task is **red first**: write the test, see it fail for the stated reason on today's code, then change the code. **Nothing is written to the real account except by 2.2**, and only after the user's approval; every other live task sets `BT_WRITE_ONLY_CHAT` to an id that matches no chat (so that every write, creation included, is refused and logged), **not** to the admin or self chat (the one write the guard allows is a read marker there).

**Who writes where.** Each notes file has one writer chain, so rule 1 holds: `research.md` (R1-R5) is the proposal's own research and no task writes it again; `research-channel.md` is written, in this order and never in parallel, by 0.2 (R6), 0.3 (R7), 2.2 (R8), 3.4 (Gate C) and 3.5 (App check C); `research-gate-m.md` by 1.4 (Gate M) then 1.5 (App check M); `research-gate.md` by 4.1. `openspec/changes/DEPENDENCIES.md` is **not** edited by this proposal: **the Integrator** adds the section for this change when the proposal is merged (as for the earlier changes) and is the only one who writes merge hashes and live results into it (1.6, 3.6, 5.1).

## Contracts (fixed here, so the units are independent)

- `Mode` stays `{ Private, Group }` in unit M and gains `Channel` in unit C; `NewChat::new(mode: Mode, cx)`; `Desktop::open_new_chat(mode: Mode, person: Option<Candidate>, cx)`; `Mode::heading() -> &'static str` is a pure function («Новый чат», «Новая группа», «Новый канал»). `set_new_chat_mode` and the selectors `new-chat-mode-private`, `new-chat-mode-group`, `new-chat-button` do not exist after 1.2.
- New selectors (unit M): `menu-new-chat`, `menu-new-group`, `menu-separator`, `new-chat-heading`; unit C adds `menu-new-channel`, `new-chat-access`. Existing selectors `menu-button`, `menu-profile`, `menu-sign-out`, `new-chat-view`, `new-chat-title`, `new-chat-search`, `new-chat-create`, `new-chat-cancel` keep their names.
- The menu panel is `AccountMenu::Open`; no new state. `new_chat_available(cx)` (online only) is the one rule for the three creation entries. The panel stays inside `sidebar()`.
- Unit C: `ManageRequest::CreateChannel { title }` (wire method `create_chat`), `Client::create_channel(title) -> Result<CreatedChat, ManageError>`, `Command::CreateChannel { title }`, `Backend::create_channel(title) -> Result<Option<ChatId>, CreateError>`, `ChatStore::create_channel(title, cx)`; their shape is final only after 2.3 (design D8, outcome A).

## Precondition: files held by other work

`DEPENDENCIES.md` (2026-11-30) lists no in-flight task holding `crates/desktop/src/desktop.rs`, `info_panel.rs`, `new_chat.rs`, `tests.rs` (unit M) or `desktop/composer.rs` (1.3) (the one open change, XP, has no code task left; **8.3** needs a real Linux desktop and edits nothing). A session working on CM follow-ups was running when this proposal was written and its files were not visible: **the Integrator checks `git log main` and open worktrees for those five files when 1.1 starts** (and for `composer.rs` when 1.3 starts), and the task waits for any that is in flight (rule 1). Unit C's desktop tasks wait for unit M's merge into `main`.

## Merge units

- **Unit M** (menu move; chat and group) = 1.1, 1.2 (tasks merge into `integ/move-create-actions-to-menu`, each after its own gate), 1.4 gate, 1.5 live check, 1.6 merge into `main`. Files: `desktop.rs`, `info_panel.rs`, `new_chat.rs`, `tests.rs`. **Needs no research, sends no new request, is not blocked by any 0.x or 2.x task, and is not blocked by 1.3.** Order inside: 1.1, then 1.2 (both edit `desktop.rs` and `tests.rs`).
- **1.3** (Escape closes the menu; `desktop/composer.rs`, `tests.rs`) is a separate small merge **after** 1.6 and does **not** block 1.4-1.6. It never runs in parallel with 3.3 (both edit `tests.rs`): whichever starts second waits for the other's merge. 1.3b (which also edits `desktop.rs`) exists only if the user answers O6 "also a click outside".
- **Research** 0.1 (done), 0.2, 0.3, 0.4 (docs; `research-channel.md`, `design.md`, `tasks.md`).
- **2.1** (probe and request, no app code) merges alone to `main` after its own gate: `manage.rs`, `client.rs`, `bin/bt-probe.rs`, `probe_write_guard.rs`, `README.md`; the probe is its consumer (a `lib` `pub` item is no `dead_code`). It touches no file of unit M, so it may run in parallel with M.
- **2.2** live write, not a code task; merges its notes and fixture alone.
- **Unit C** (app side of the channel) = 3.1, 3.2, 3.3, 3.4 on `integ/move-create-actions-to-menu-c`, cut from `main` **after unit M is merged and 2.2 has passed**; rule 3: a command, a backend method and a store method with no sender are `dead_code`, so the three tasks merge together with the dialog that sends them. 3.5 live refusal check, then 3.6 merge.

## 0. Research (channel; gates unit C only)

- [x] 0.1 [static] Public help pages and the repository's own facts about creating a channel
  - **Owns:** `research.md` (R1-R5; written with the proposal, closed).
  - **Done (2026-11-30, with the proposal):** R1 (public Yandex Messenger help: where a channel is created, no people at creation, no limit, leaving removes it), R2 (the request, the id namespace, the guard, what the app does with channels), R3 (the mockup's order), R4 (the present UI and the tests that name it), R5 (the open questions Q1-Q6). Nothing touched the account.

- [ ] 0.2 [static] What the web client's **channel** path sends and shows
  - **Owns:** `research-channel.md` (new; section "R6 web bundle"), nothing else.
  - **Depends:** none.
  - **Do:** as `add-chat-members-and-creation` 0.1 did for groups: public, cookie-less GETs of the static files on `yastatic.net` and the public `https://yandex.ru/chat/` page (no request to the account, no title, no participant; record the build version/URL of each file read). Read, in the bundle that `https://yandex.ru/chat/` serves **now** (it may have moved on from 3.6.3), the create-chat wizard's **channel** path: (a) which steps it shows for a channel (is there a people step, a description step, an access control, a link step); (b) the payload it builds: `permissions.users` (empty or not), `is_public` (its initial value and whether a control changes it for a channel), `description`, any field only a channel sends; (c) the validation (minimum and maximum lengths, the `maxChatTitle`/`maxChatDescription` values); (d) what it does after a successful reply (opens the chat, retries history, shows an invite link); (e) the strings the UI uses for the access choice (for the dialog's access line, design D8); (f) the error codes it maps for a channel (rights, limits, e.g. a channel-creation limit). Record only key names and value kinds; nothing from any account.
  - **Done when:** `research-channel.md` answers Q1 and Q2 of R5 (in `research.md`) as "web client sends X" (marked [checked] with file and symbol) or "not determined"; Q6's static half is answered.

- [ ] 0.3 [live, reads only, optional, non-gating] The account's existing channels and its rights
  - **Owns:** `research-channel.md` (section "R7 live reads"), nothing else.
  - **Depends:** 0.2 (to know which keys to look for; it also orders the writes to the file); the live slot free; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat.
  - **Do:** with `bt-probe chats` / `chats --keys` (key names and value types only, as NB 0.2 and UC 0.1 did) look at the two channel entries of the account: the key paths of `ChatInfo` (`IsPublic`, `Rights`, `Role`, `Version`), whether the entry says the account may post, and the account's organisation `Rights` from `whoami` (a creation right, if one is named). Booleans and counts only: no name, id or text. Nothing is written.
  - **Done when:** Q5 and Q6 of R5 carry what was seen or "not observable" in `research-channel.md`; the live slot is released.

- [ ] 0.4 Close the research: decide the outcome and fix the tasks
  - **Owns:** `design.md` (D8 table: the outcome), `tasks.md` (2.1, 3.x wording), the delta `specs/chat-creation/spec.md` (if the access wording or the channel form changes), `proposal.md` (open questions).
  - **Depends:** 0.2 (0.3 if it ran).
  - **Do:** write the static result under D8 ("Static result: …"); say which row of the D8 table the evidence points to (A, or B if the wizard asks for people, or an access control exists); fix 2.1's body (`is_public` value, description) and 3.3's dialog accordingly; mark the open questions O1 and O2 for the user if the evidence needs a decision. No code.
  - **Done when:** `openspec validate move-create-actions-to-menu --strict` is valid and 2.1 can be written from the text alone.

## 1. The menu move [unit M]

- [x] 1.1 The dialog opens in a fixed variant; the tabs go
  - **Owns:** `crates/desktop/src/new_chat.rs` (`NewChat::new`, `Mode::heading`, the `modes` / `mode_button` block `532-561`, the heading, the first-field focus, the doc comment of `render` at `:288` that lists `new-chat-mode-private` / `new-chat-mode-group`), `crates/desktop/src/desktop.rs` (`open_new_chat` `603-636`, `set_new_chat_mode` `708-729`, `place_focus` `308-322`, the caller at `:560`), **`crates/desktop/src/info_panel.rs`** (the «Написать» caller at `:158`), `crates/desktop/src/tests.rs` (the dialog and group sections `6038-7520`).
  - **Depends:** the Precondition.
  - **Tests (red first; each fails today for the stated reason):** (a) `Mode::heading()` is «Новый чат» for `Private` and «Новая группа» for `Group` (does not compile before); (b) `open_new_chat(Mode::Group, None, cx)` opens the group variant (`new_chat_is_group()`) and shows both `new-chat-title` and `new-chat-search` (the search narrows the people of a group); `open_new_chat(Mode::Private, None, cx)` shows `new-chat-search` and no `new-chat-title` (fails today: no mode argument); (c) neither `new-chat-mode-private` nor `new-chat-mode-group` is shown in either variant (fails today: the tabs are drawn); (d) the focused element after opening is the search field for a private chat and the title field for a group (fails today: always the search field); (e) «Написать» from a member row (`info_panel.rs`) and from a user card opens `Private` with the person chosen (the existing tests `7503`, `15340` keep passing with the new signature); (f) a group dialog cancelled with a title and participants leaves an empty next dialog of every variant (the existing `cancel_before_confirming_a_group_...` generalised). Migrate every test that clicked a tab (`6843`, `6867-6884`, `7081`, `7214`, `7227`, `7257`, `7266`, `7316`) to open the variant directly; the test that pinned "switching keeps what was chosen in each variant" (`the_group_variant_shows_the_title_field_and_leaves_the_private_one_intact`, `6861`) is replaced by (b) and (c), and says so in the commit message.
  - **Do:** as design D3. `Mode` keeps its two values; `NewChat::new(mode, cx)`; `open_new_chat(mode, person, cx)`; the callers `desktop.rs:560` and `info_panel.rs:158` pass `Mode::Private`; until 1.2 the header button passes `Mode::Private` too, so the unit compiles (the group is unreachable only between 1.1 and 1.2, which merge as one unit); delete `set_new_chat_mode`, `mode_button`, `modes` and the tab selectors; heading from `Mode::heading()` with the selector `new-chat-heading`; `place_focus` focuses the dialog's first field of its mode; the doc comment of `render` is rewritten to the selectors that exist.
  - **Verify (VM):** `cargo test -p blazing-telesram new_chat`, `cargo test -p blazing-telesram` for the touched sections, `cargo fmt --all --check`, `cargo build --workspace --all-targets` (0 warnings).
  - **Done when:** the tests above are green and (b), (c), (d) were red before; no `set_new_chat_mode` and no `new-chat-mode-` is left anywhere under `crates/` (grep of the VM copy, doc comments included).
  - **Done (2026-11-30, `menu/m` `edc85f5`):** `bt-vm`, `~/bt/src-MenuM`, `--locked`: `cargo test -p blazing-telesram` 1072 passed, 0 failed (before: 1068); `cargo fmt --all --check` clean; `cargo build --workspace --all-targets` 0 warnings; `cargo clippy --workspace --all-targets` 9 warnings, all at the baseline places (none in `new_chat.rs`, `desktop.rs`, `info_panel.rs`; `tests.rs:626` is the old `:625`). Red before: the new tests did not compile on the old code (`open_new_chat` took 2 arguments, no `Mode::heading`: 7 errors); the no-tabs test (c), written against the old API, failed on the old code (`new-chat-mode-private` was drawn); (d) (first field) has no form that compiles on the old code. The grep for `set_new_chat_mode` finds nothing; `new-chat-mode-` is left only in the two negative assertions of the tests (`!shown(...)`), which exist because (c) names the selectors.

- [x] 1.2 The menu gets the creation entries; the header button goes
  - **Owns:** `crates/desktop/src/desktop.rs` (the header `1338-1420`, the menu panel `1505-1530`, `new_chat_available`), `crates/desktop/src/tests.rs` (`6090-6128`, `6785`, `15334`, the menu sections `1619-1658`, `2929`, `5564-5578`, new tests).
  - **Depends:** 1.1 merged into the integration branch (`desktop.rs`, `tests.rs`, rule 1).
  - **Tests (red first):** (a) with the menu open the y order of `menu-new-chat`, `menu-new-group`, `menu-separator`, `menu-profile`, `menu-sign-out` is strictly increasing, and `menu-new-channel` does not exist (unit M); (b) `new-chat-button` is not shown, online and offline, and the search field's right edge is at least the old button's width further right than before (a bound read from the log button's left edge); (c) online: clicking `menu-new-chat` closes the menu (`d.menu == Closed`), opens the dialog in `Private`, sends no command and leaves the chat list unchanged; `menu-new-group` opens `Group`; (d) offline and connecting: clicking either entry leaves the menu open and no dialog, no command; `menu-profile` and `menu-sign-out` still work; the entries' text is the muted colour and they show no hover (a pure helper `menu_entry_style(enabled)` pinned); (e) the connection drops with the menu open: the entries become disabled with the menu open, and enabled again online; (f) the panel's bottom is inside the window at 850 × 560, also with the connection banner shown; (g) the existing `sign_out_asks_for_confirmation_then_sends_the_command` and `the_account_menu_still_opens_the_profile` pass unchanged; (h) the «≡» button closes an open menu (toggle). The old `new_chat_is_disabled_offline_and_opens_the_dialog_online` (`6090`) is rewritten as (c)-(e); `open_dialog` / `open_dialog_again` / `open_group_dialog` helpers open through the menu.
  - **Do:** as design D1, D2, D4: delete the `new-chat-button` block; add `menu_entry(id, label, enabled)` and the three-part panel (creation entries, separator, account entries) inside `sidebar()` (the panel is not moved), with `online = connection == Online` from `sidebar()`; the enabled handler re-checks `new_chat_available`, closes the menu and calls `open_new_chat(mode, None, cx)`.
  - **Verify (VM):** `cargo test -p blazing-telesram`, `cargo fmt --all --check`, `cargo build --workspace --all-targets` (0 warnings), `cargo clippy -p blazing-telesram --all-targets` (no new warning).
  - **Done when:** (a) to (h) green, (a), (b), (c) red before; no `new-chat-button` is left under `crates/` (grep of the VM copy).
  - **Done (2026-11-30, `menu/m` `86bcb4f`):** `bt-vm`, `~/bt/src-MenuM`, `--locked`: `cargo test -p blazing-telesram` 1079 passed, 0 failed (after 1.1: 1072); `cargo fmt --all --check` clean; `cargo build --workspace --all-targets` 0 warnings; `cargo clippy --workspace --all-targets` 9 warnings, same places as the baseline (none in `desktop.rs`). Red before (the new tests on the 1.1 code with only `menu_entry_style` stubbed so they compile): 41 failed of 1079, among them (a) the order, (b) no button, (c) online entries, (d) offline/connecting, (e) connection drop; (f) window fit and (h) toggle are guards that were green before. (g) `sign_out_asks_for_confirmation_then_sends_the_command` and the account-menu-opens-profile tests pass unchanged. (c): the dialog's own `LoadProfile` is the only command (asserted exactly, as the old test did); nothing is created. `new-chat-button` is left under `crates/` only in the `!shown` assertion of (b).

- [ ] 1.3 Escape closes the menu (separate; not blocking 1.4-1.6)
  - **Owns:** `crates/desktop/src/desktop/composer.rs` (`dismiss`, one arm), `crates/desktop/src/tests.rs`.
  - **Depends:** 1.6 (unit M on `main`); the Precondition for `composer.rs`; not running together with 3.3.
  - **Tests (red first):** (a) Escape with the menu open closes it and changes nothing else (no dialog, no command, `selected_chat` unchanged); (b) Escape with the menu closed behaves as before (the existing `escape_*` tests pass unchanged); (c) with the sign-out confirmation open Escape still closes it first; (d) with a modal open (dialog, profile, user card, delete confirmation) Escape closes that modal and no sidebar menu is involved; (e) with the reactor list or the message menu open, a click on «≡» closes that popup and does not open the sidebar menu (at most one popup; asserts the existing behaviour, green before).
  - **Do:** as design D5, "Escape": one arm in `dismiss` after the `blocked` arm and before the reactors popover. No layer, no new state; the panel is not moved.
  - **Verify (VM):** `cargo test -p blazing-telesram`, fmt, build 0 warnings, clippy no new warning.
  - **Done when:** (a) was red before and is green; (b)-(e) green.

- [ ] 1.3b Click outside closes the menu (**only if the user answers O6 "yes"**)
  - **Owns:** `crates/desktop/src/desktop.rs`, `crates/desktop/src/tests.rs`, the delta `specs/chat-list/spec.md` (the added sentence and scenario of design D5).
  - **Depends:** 1.3 merged; the user's answer to O6.
  - **Tests (red first):** a click on a chat row, the timeline or the composer with the menu open closes the menu and does **not** select the chat, act on the message or move the focus; a right click on a message closes the menu and opens no message menu; the «≡» button still closes it; the panel's bounds are unchanged by the move into the layer (the bounds of `menu-new-chat` equal those read in 1.2).
  - **Do:** design D5, "Click outside": the layer is built **at the window root**, as a sibling of `reactors_view` in `render`, and not inside `sidebar()`; the panel moves into it at the same coordinates.
  - **Done when:** the tests are green and red before; `openspec validate --all --strict` is valid with the amended delta.

- [x] 1.4 Gate on `integ/move-create-actions-to-menu`, 1.1 and 1.2 merged into it
  - **Owns:** `research-gate-m.md` (new; section "Gate M").
  - **Depends:** 1.1, 1.2 merged into the integration branch.
  - **Do (VM `bt-vm`, own `~/bt/src-menu`, `--locked --offline`):** `cargo fmt --all --check`; `cargo build --workspace --all-targets` (0 warnings); `cargo test --workspace`; `cargo clippy --workspace --all-targets` (not above the baseline in `DEPENDENCIES.md`, none in the touched files); `openspec validate --all --strict`; no `allow(` added (`git diff main..integ/move-create-actions-to-menu -- '*.rs'` read for it); no `new-chat-button`, `new-chat-mode-`, `set_new_chat_mode` left under `crates/`.
  - **Done (2026-11-30, `menu/m`):** gate of the merged state of unit M recorded in `research-gate-m.md`, "Gate M": all green (fmt, build 0 warnings, tests desktop 1079 on macOS and 1076 + 1 ignored on Linux, clippy 9 at the baseline places, xwin 0 warnings, `openspec validate --all --strict` 27 passed, no `allow(`, no leftover names except the `!shown` assertions). The Integrator repeats it on the integration branch.
  - **Done when:** each result is recorded with its totals under "Gate M" in `research-gate-m.md`; any failure is fixed in the owning task, not here.

- [ ] 1.5 [live, reads only] App check of the menu (the live slot, rule 5)
  - **Owns:** `research-gate-m.md` (section "App check M") and screenshots under `.runtime/vm/` (paths reported).
  - **Depends:** 1.4; the slot free.
  - **Do:** release build of the integration branch in the VM; start with `BT_WRITE_ONLY_CHAT` set to **an id that matches no chat**. No account write is made. Record booleans and counts only (no name, text, id): (a) the «≡» menu shows the entries in the order of the spec and one separator, screenshot; (b) no button beside the search field, screenshot; (c) each of «Новый чат» and «Новая группа» opens its dialog with its heading and no tabs, the focus in the first field, screenshots; (d) «≡» closes the open menu; (e) in the group dialog choose a title and one person and press «Создать»: the dialog shows the guard's reason and the log has **no** `create_chat` request line (the log lists kind and outcome only); (f) «Профиль» still opens the profile. Offline cannot be forced in the VM without breaking the session; it is carried by the unit tests (say so). Log lines counted: writes attempted and refused.
  - **Done when:** (a)-(f) are recorded as true/false with screenshot paths; the live slot is released.

- [ ] 1.6 Merge unit M into `main` (the Integrator)
  - **Owns:** none (the Integrator writes `DEPENDENCIES.md`, not the unit's author).
  - **Depends:** 1.4, 1.5.
  - **Do:** merge `integ/move-create-actions-to-menu` into `main` `--no-ff`; **the Integrator** records the merge hash in `DEPENDENCIES.md`; rerun `cargo build --workspace --all-targets` and `cargo test --workspace` on `main` in the VM (totals recorded in the merge note). Unit C and 1.3 may now start.
  - **Done when:** `main` carries unit M with a green run; **the menu move has shipped** (private chat and group), whatever the state of 1.3 and unit C.

## 2. Channel request and probe [unit C, first half]

- [ ] 2.1 `ManageRequest::CreateChannel` and `bt-probe create-channel` (no app code)
  - **Owns:** `crates/yandex-proto/src/manage.rs`, `crates/yandex-proto/src/client.rs`, `crates/yandex-proto/src/bin/bt-probe.rs`, `crates/yandex-proto/tests/probe_write_guard.rs`, `README.md` (the probe lines 81 and 83).
  - **Depends:** 0.4 (the body). Not unit M.
  - **Tests (red first; none compiles before the variant exists):** (a) `CreateChannel { title }` has method `create_chat` and the exact body of design D8 (`name`, `description: ""`, `permissions: {users: []}` or as 0.4 fixed it, `group_refs: []`, `department_refs: []`, `channel: true`, `is_public` as 0.4 fixed it); (b) `MANAGE_METHODS` is unchanged and still disjoint from `ALLOWED_METHODS`; a `CreateChat` body still has `channel: false`; (c) `Client::create_channel` sends one guarded request and returns the reply's `chat_id` through `parse_created_chat`, a success without an id is success with none, failures keep their `ManageError` class (the pattern of `create_private_chat_sends_one_guarded_request_...`); (d) the probe: `create-channel <title>` without `--confirm-create` prints the title, `channel: true`, the access value and exits 2 without a request; a blank or over-250 title is refused; `creation_guard` runs first and refuses whenever `BT_WRITE_ONLY_CHAT` is set, even to an id matching no chat (the pattern of `creation_is_refused_whenever_a_limit_is_set`; `probe_write_guard.rs` gets the `create-channel` case); (e) the README's list of guard-obeying commands names `create-channel`.
  - **Do:** as design D8 (request) and D9 (probe). No `Backend`, engine or UI code; `MANAGE_METHODS` unchanged.
  - **Verify (VM):** `cargo test -p yandex-proto`, `cargo fmt --all --check`, `cargo build --workspace --all-targets` (0 warnings), `cargo clippy -p yandex-proto --all-targets` (no new warning).
  - **Done when:** the tests are green; **no request was sent to any account** (this task is code and offline tests only).

- [ ] 2.2 [live] [approval] The one real channel, through the probe
  - **Owns:** `research-channel.md` (section "R8 live creation"), `crates/yandex-proto/tests/fixtures/live-create-channel.json` (new, sanitised), `crates/yandex-proto/tests/wire_fixtures.rs` (its test).
  - **Depends:** 2.1 merged; 0.4 (the `is_public` value); **the user's approval**, asked with: the throwaway title, the exact command line, **the `is_public` value the request will carry**, and the effect (one permanent channel on the account, removed by the user leaving it in the web client); the live slot free (rule 5).
  - **Do (VM `bt-vm`, release probe from `main`):** (1) with `BT_WRITE_ONLY_CHAT` **set** to an id matching no chat run `bt-probe create-channel <title> --confirm-create` first and record that it is refused with exit 2 and **no request** (the guard, design D9); (2) then **unset it for this one command** and run it once, never retried; this is the only real creation of the change; (3) reads afterwards, nothing else written: `bt-probe chats` (one new row, its kind `Channel`, the id's namespace, counts only), `bt-probe members <channel>` (the creator's role, or the refusal code), `bt-probe history <channel>` (the service message's key paths); record the answers to Q1 to Q6 of R5: whether `channel: true` is accepted from this account, the reply's keys (`data.chat_id`, `errors`), the time, whether the list holds the channel at once. If the server refuses, record the refusal's `data.code` and **stop** (outcome C: task 5.2). Save the sanitised reply as the fixture and pin it with a `wire_fixtures` test (parse by `parse_created_chat`, id kind). Names, guids and the title are placeholders in the fixture.
  - **Done when:** each of Q1-Q6 is answered or marked not observable; the channel's removal is handed to the user (the channel's id is in the report, not in a repository file); the live slot is released. **A failure is a result, not a blocker:** it routes to 5.2.

- [ ] 2.3 Decide the outcome after the live creation
  - **Owns:** `design.md` (D8 "Live result", the table's row), `tasks.md` (3.x wording), the delta `specs/chat-creation/spec.md` (the edit for outcome B lives here), `proposal.md`.
  - **Depends:** 2.2.
  - **Do:** outcome A: write the live result under D8 and go on. Outcome B (a participant is required, or `is_public` must be chosen): **stop and ask the user (O1/O2)** before 3.x; then either rewrite the requirement "Channel" and its scenarios and the dialog tasks for the group's people picker, or choose 5.2. Outcome C: 5.2.
  - **Done when:** `openspec validate move-create-actions-to-menu --strict` is valid with the text the code will be written against.

## 3. Channel in the app [unit C, second half; needs M merged and 2.3 outcome A]

- [ ] 3.1 Command, backend method, engine path, store method
  - **Owns:** `crates/chat-core/src/backend.rs` (the trait), `crates/chat-core/src/client.rs` (`Command`, `Creation`, `create()`, and the test double `impl Backend for Fake` at `:3545`), `crates/chat-core/src/model.rs` (if a type is needed), `crates/chat-core/src/fixtures.rs`, `crates/desktop/src/store.rs` (`create_channel`, its tests). The only other `Backend` implementation is `YandexBackend` (`yandex_backend.rs:225`), owned by 3.2; a third one named by the compiler is added to this list before the task starts (grep `Backend for`: two today).
  - **Depends:** 2.3 (outcome A); 2.1 merged. Merges only with 3.2 and 3.3 (rule 3).
  - **Tests (red first, with the fake backend of the existing creation tests):** (a) `Command::CreateChannel { title }` makes exactly one `Backend::create_channel(title)` call; (b) offline: `CreationFailed { unknown: false }`, no call; (c) a reply naming an id: the list is refreshed and `ChatCreated { chat: Some(id), existing: false }`; (d) a reply without an id: `ChatCreated { chat: None }`; (e) `Unknown` with a readable list not holding it: `CreationFailed { unknown: true }`, nothing re-sent; `Unknown` with an unreadable list: `CreationUnverified`; the next `CreateChannel` reads the list first and then sends its request once (the group rule: nothing to find); (f) a second command while one is in flight is ignored; (g) the store: `create_channel` sets `InFlight` at once, a created channel is selected when the list holds the id, a reply with no id selects nothing and records no person to look for, a failure sets `Failed` with the reason; (h) the existing group and private tests are unchanged and pass.
  - **Do:** as design D8 (backend and engine).
  - **Verify (VM):** `cargo test -p chat-core`, `cargo test -p blazing-telesram store`, fmt; `cargo build --workspace --all-targets` compiles only together with 3.2 and 3.3.
  - **Done when:** the tests (a)-(h) are green in the unit branch and (a)-(g) were red before; no stub or `allow(dead_code)` in the diff.

- [ ] 3.2 `YandexBackend::create_channel`
  - **Owns:** `crates/desktop/src/yandex_backend.rs` (the method and its tests).
  - **Depends:** 3.1 (same unit).
  - **Tests (red first):** (a) `creation_guard` is the first thing: with a write limit set, `create_channel` returns `Failed(Rejected { permanent: true })` with the guard's reason, logs the kind only, and a scripted registry receives **no** request; (b) a blank or 251-character title is a permanent `Rejected`, nothing sent (`channel_request_check`); (c) a scripted registry reply shaped as the 2.2 fixture gives `Ok(Some(id))`, a `status: ok` reply without an id gives `Ok(None)`, a 4xx `Rejected`, a dropped connection `Unknown`; (d) the log lines of a creation hold the kind and the outcome and **not** the title (the pattern of the group's log test); (e) a namespace-1 id from the fixture is mapped to `ChatKind::Channel` by the list code already (no change; asserted).
  - **Do:** as design D8; `KIND = "create_chat"`, the same log lines as the group.
  - **Verify (VM):** `cargo test -p blazing-telesram yandex_backend`.
  - **Done when:** (a)-(e) are green and (a)-(d) were red before; the 2.2 fixture is the one scripted reply (no invented shape).

- [ ] 3.3 The channel dialog and the menu entry «Новый канал»
  - **Owns:** `crates/desktop/src/new_chat.rs` (`Mode::Channel`, the channel body, `can_create_channel`), `crates/desktop/src/desktop.rs` (the third menu entry, `confirm_new_chat`'s channel arm), `crates/desktop/src/tests.rs` (a section "channel").
  - **Depends:** 3.1, 3.2 (same unit); **unit M merged into `main`** and the integration branch cut from it (`desktop.rs`, `new_chat.rs`, `tests.rs`); not running together with 1.3.
  - **Tests (red first):** (a) `menu-new-channel` follows `menu-new-group` and precedes `menu-separator`; offline it is disabled like the other two; (b) it opens `Mode::Channel`, heading «Новый канал», the focus in the title field; (c) the channel body has `new-chat-title` and `new-chat-access` and **no** `new-chat-search`, no `new-chat-people`, no `new-chat-members`, no `new-chat-participant`; (d) «Создать» is disabled for a blank title and for 251 characters (`new-chat-title-long` shown), enabled for a usable one; Enter in the title field sends nothing; (e) one confirm sends one `Command::CreateChannel` with the **trimmed** title and the access line equals the one the request carries (the pure `access_text(public)` and the request's `is_public` come from one constant); (f) a created channel closes the dialog and selects it; a reply without an id closes the dialog with the toast «Канал создан, он появится в списке»; (g) a rejection shows the reason and keeps the title; an unknown result and an unverified one say so and keep the title; a second «Создать» while in flight sends nothing; offline shows the missing connection and keeps the title; (h) with the guard (fake backend returning the guard's `Rejected`) the dialog shows the reason and no request was made; (i) the channel dialog fits 850 × 560 and the title field stays in view; (j) cancel and Escape send nothing, the next dialog is empty; (k) the group and private tests of unit M are unchanged and pass.
  - **Do:** as design D8 (dialog) and D3; the access line's wording is the one 0.4/2.3 fixed (O2).
  - **Verify (VM):** `cargo test -p blazing-telesram`, fmt, build 0 warnings, clippy no new warning.
  - **Done when:** all green and (a) to (g) were red before.

- [ ] 3.4 Gate on `integ/move-create-actions-to-menu-c`, 3.1-3.3 merged into it
  - **Owns:** `research-channel.md` (section "Gate C").
  - **Depends:** 3.1, 3.2, 3.3 merged into the integration branch.
  - **Do:** the commands of 1.4 on this branch; `git diff main..HEAD -- crates/yandex-proto/src/request.rs` is empty (no allowlist change) and `MANAGE_METHODS` is unchanged.
  - **Done when:** each result is recorded with its totals under "Gate C".

- [ ] 3.5 [live, reads only] App check of the refusal path (the guard set)
  - **Owns:** `research-channel.md` (section "App check C"), screenshots under `.runtime/vm/`.
  - **Depends:** 3.4; the live slot free.
  - **Do:** release app from the integration branch in the VM with `BT_WRITE_ONLY_CHAT` **set** to an id matching no chat. Open «Новый канал», type a title, press «Создать»: the dialog shows the guard's reason and the log has **no** `create_chat` request line (screenshot); the new channel dialog shows no people and the access line. **No real creation is made from the app** (design D9: the one real creation is 2.2; the success path of the dialog is covered by the scripted tests of 3.1-3.3 on the 2.2 fixture). Booleans, counts and screenshot paths only.
  - **Done when:** the refusal and the absent request line are recorded; the live slot is released.

- [ ] 3.6 Merge unit C into `main` (the Integrator)
  - **Owns:** none (the Integrator writes `DEPENDENCIES.md`).
  - **Depends:** 3.4, 3.5.
  - **Do:** merge `--no-ff`; **the Integrator** records the merge hash and the live results of 2.2 and 3.5 in `DEPENDENCIES.md`; the run of 1.6 on `main`.
  - **Done when:** `main` carries unit C with a green build and test run.

## 4. Verification

- [ ] 4.1 Final run on `main`, all merged units
  - **Owns:** `research-gate.md` (new; section "Gate").
  - **Depends:** 1.6, 1.3 (or the O6 drop), 3.6 (or the split of 5.2 done).
  - **Do:** fmt, build 0 warnings, `cargo test --workspace`, clippy not above the baseline, `openspec validate --all --strict`, in the VM, totals recorded.
  - **Done when:** every result is recorded with its totals; a failure is routed to the owning task.

## 5. Closing

- [ ] 5.1 `DEPENDENCIES.md` and archive (the Integrator)
  - **Owns:** `openspec/changes/DEPENDENCIES.md`, `openspec/specs/**` (by the archive command, and the one-line edit of the Purpose of `chat-creation`), the change directory.
  - **Depends:** 1.6, 1.3 (or the user's drop of Escape, O6), 3.6, 4.1 (or the split of 5.2 done and its remainder archived).
  - **Do:** update `DEPENDENCIES.md` (units, hashes, live results); archive with `openspec archive move-create-actions-to-menu` (the deltas sync into `chat-list` and `chat-creation`); then edit the **Purpose** line of `openspec/specs/chat-creation/spec.md` by hand ("a private chat, a group chat or a channel"; skipped after a split); remove the integration branches and worktrees; hand the user the list of what is left for them (leaving the throwaway channel).
  - **Done when:** `openspec validate --all --strict` is green after the archive; the main specs carry exactly the requirements whose implementation is on `main`.

- [ ] 5.2 The split, only if unit C cannot finish (outcome C, a refused or never approved live creation, or the user drops the channel)
  - **Owns:** this change's artifacts, a new change directory `add-channel-creation/`.
  - **Depends:** the decision (2.2 refusal, outcome C or B declined, no approval, or the user's word); nothing of unit C merged into `main` (3.6 not done).
  - **Do:** **before** the archive of M, so that no requirement is published without its implementation: (1) create `openspec/changes/add-channel-creation/` (`openspec new change`) and move into it: `research.md` R1, R2 (channel parts), R5, `research-channel.md`; `design.md` D8, D9, and D10's unit C; `proposal.md`'s unit C text, decisions 6 and 7, O1-O3 and O7; tasks 0.2-0.4, 2.x, 3.x, the channel parts of 4.1 and 5.1; (2) in **this** change remove the unit-C blocks, each named: in `specs/chat-list/spec.md`: the words «Новый канал» from the requirement text and from the scenario "The menu lists the entries in order", the scenario "Open the channel dialog", and "three" becomes "two" in the requirement text and in the "Offline" and "connection drops" scenarios; in `specs/chat-creation/spec.md`: the whole MODIFIED blocks "Explicit confirmation before creating" (it exists only for "and channels") and "Participants come from known people" (it exists only for the channel variant), in "The dialog opens in the variant of its entry" the words naming a channel, and the requirements "Channel", "The channel's access is stated", "Channel results follow the group rules"; in `design.md` D8, D9, D10's unit C and the channel rows and risks; in `proposal.md` the unit C section, its Impact lines, Capabilities text about channels, decisions 6 and 7, O1-O3 and O7; (3) `openspec validate --all --strict` valid for both changes; then 5.1 archives this change with unit M only.
  - **Done when:** both changes validate strictly; the archived specs hold no channel requirement; `add-channel-creation` carries the evidence and is open (or closed by the user's decision).
