# Tasks: restructure-chat-info-panel

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[approval]** = needs the user's explicit yes first, to the named target and to the run itself; **[needs-user]** = the user acts in the web client while the task observes; **[static]** = no account, public files and the repository only; **[unit P]**, **[unit S]**, **[unit E]**, **[unit L]** see "Merge units". All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the app's package is `blazing-telesram`, so `cargo test -p blazing-telesram ...`); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file (never filtered in the stream).

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity, **no hunk exceptions** (rule 1); every merge to `main` compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]` and no new `allow(` (rules 2, 3); a task that is not started locks nothing (rule 6). Every behaviour task is **red first**: write the test, see it fail for the stated reason on today's code, then change the code. **Nothing is written to the real account except by 2.2, 2.5, 3.2, 3.5, 4.2 and 4.5**, each only after the user's approval and only into the disposable group named in "Throwaway groups"; every other live task sets `BT_WRITE_ONLY_CHAT` to an id that matches no chat (so every write is refused and logged), **not** to the admin or self chat.

**Who writes where.** The research notes are written only by their research tasks, one writer chain each: `research.md` (R1, R2; closed with the proposal; R2.3 corrected once by 0.7), `research-mute.md` (0.2, 0.3, then 2.2, 2.5), `research-settings.md` (0.4, then 3.2, 3.5), `research-leave.md` (0.5, 0.6, then 4.2, 4.5), `research-layout.md` (1.2). **The artifacts `design.md`, `tasks.md`, `proposal.md` and `specs/chat-members/spec.md` are whole-file writers owned by one task at a time: 0.7 edited them during research and is done; afterwards they are edited only by 5.2 (a split, inside the window of the decision that triggered it) and by 0.3 (the amendments its observation produces for design D7 and tasks 2.3 and 2.4, nothing else); research and live tasks list amendments in their own note under "Amendments".** `openspec/changes/DEPENDENCIES.md` is **not** edited by this proposal: **the Integrator** adds the section when the proposal is merged and is the only one who writes merge hashes and live results into it.

## Throwaway groups

The user creates, in the web client (no app write), up to three **disposable group chats** with only the account in them (or the account and the user's second account), and names each to the agent in the approval (open question O5; the ids are never written into the repository):

- **G1**: the target of the sound and the settings writes (2.2, 2.5, 3.2, 3.5), and of the observation 0.3.
- **G2**: the target of the probe's leave (4.2). **G3**: the target of the app's leave (4.5). Leaving removes the account from the group, so each leave needs its own group. If the user prefers one group, the user re-adds the account in the web client between 4.2 and 4.5 (a web action the user approves; the agent never re-invites).

Each write has its own approval naming the group and the run; the guard `BT_WRITE_ONLY_CHAT` is set to **that group's id** for the run (it allows exactly it).

## Contracts (fixed here, so the units are independent)

- `InfoView` is `{ Root, Members }`, a field of `Desktop`; pure functions `members_count_text(state: Option<&MembersState>, connection) -> Option<String>` and `root_rows(kind: ChatKind, state, connection) -> Vec<RootRow>` live in `info_panel.rs`. New selectors (unit P): `info-avatar`, `info-title`, `info-row-members`, `info-row-members-count`, `info-back`; existing selectors keep their names (`info-members`, `info-count`, `info-partial`, `info-empty`, `info-loading`, `info-offline`, `info-error`, `info-retry`, `info-close`, `info-panel`).
- Units S, E, L (shapes final, 0.7; names fixed now): `Command::SetChatMuted { chat, muted }`, `Command::EditChatInfo { chat, title: Option<String>, description: Option<String> }` (`None` is a field the user did not change), `Command::LeaveChat { chat }`; the same names on `Backend` (`set_chat_muted`, `edit_chat_info`, `leave_chat`) and on `ChatStore`. In `yandex-proto` (task 3.1, or 4.1 if unit E is split off): `WireChat.rights: Option<u64>` (the integer `MyRole.Rights`, `None` when absent), `WireChat.version: Option<i64>` (`ChatInfo.Version`), `WireChat.description: Option<String>` (`ChatInfo.Description`) and the bit values `leave` = 1 << 1, `change` = 1 << 4. In `chat-core`: `ChatSummary.rights: ChatRights` with `#[serde(default)]`: unit E introduces it with `edit` (a false default and the `change` bit), unit L adds `leave` (the `leave` bit; it introduces the whole struct if E is split off); `ChatSummary.description: String` with `#[serde(default)]` (unit E, the dialog's prefill; absent is empty); **no `version` in `ChatSummary`**: the backend takes `ChatInfo.Version` from a fresh chat-list read at send time (design D5). Tile selectors `info-tile-sound`, `info-tile-settings`, `info-tile-leave`; dialog selectors `leave-confirm`, `leave-confirm-yes`, `leave-confirm-no`, `chat-settings`, `chat-settings-title`, `chat-settings-description`, `chat-settings-save`, `chat-settings-cancel`.

## Precondition: files held by other work

At the time of writing (2026-11-30) `DEPENDENCIES.md` has one open change, `move-create-actions-to-menu`: its unit M is on `main`; its unit C (claims `MENU-3.x`) holds `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `store.rs`, and later `manage.rs`, `client.rs` (proto), `bin/bt-probe.rs`, `desktop.rs`, `info_panel.rs`, `tests.rs`. **Unit P starts when no active claim holds `info_panel.rs`, `desktop.rs` or `tests.rs`; units S, E, L start after the MENU unit C is merged.** The Integrator checks `.runtime/claims/*.md` and `git log main` for those files at each start (rule 7). The sibling changes `add-chat-content-lists` and `add-user-card-actions` also edit `info_panel.rs`, `desktop.rs`, `tests.rs`, `store.rs`, the chat-core files and `lib.rs`/`wire.rs`/`xiva.rs` of `yandex-proto`: **the three changes are serialised by the order in "Order"; none starts a task on a file another one holds** (rule 1).

## Merge units

The order of the write units is **S, then E, then L** everywhere in this change: sound needs no rights, settings introduces `ChatRights`, leave reuses it and removes its target last. No task of an earlier unit waits for a later one.

**Refusal and split-off.** A unit that the server refuses (0.7's decision, or a refused live write 2.2, 3.2, 4.2) is split off by 5.2 **at that moment**; every dependency on a split-off unit is dropped: "merged" reads "merged or split off", and the order S, E, L simply skips it. If unit E is split off, unit L's 4.1 introduces `ChatRights` itself (with `leave`, and `version` where needed); if unit S is split off nothing else changes.

- **Unit P** (layout) = 1.1 on `integ/restructure-chat-info-panel`, then 1.2 (the gate, the live app check on reads only, review, merge into `main`). Needs no research and sends no new request. Files: `info_panel.rs`, `desktop.rs`, `tests.rs`.
- **Research** 0.1-0.2 and 0.4-0.7 are done; **0.3 was not run by 0.7** (main-session decision, 2026-12-01: it needs G1 and the user) and stays open as a `[needs-user]` task that **2.2 and 2.5 depend on**. Notes merge as docs; 0.3 needs the live slot and the user.
- **Unit S** (sound) = 2.1 (the closed bucket write, the bucket read and the probe; merges **alone**, the probe is its consumer, it needs neither 0.3 nor the live slot), **2.2 live write (after 0.3)**, 2.3 + 2.4 (the app side; merge **together**: a command, a backend method and a store method with no sender are `dead_code`), 2.5 live app check (after 0.3), 2.6 gate and merge.
- **Unit E** (settings) = 3.1 alone, 3.2 live write, 3.3 + 3.4 together, 3.5 live app check, 3.6 gate and merge. **Unit L** (leave) = 4.1 alone, 4.2 live write, 4.3 + 4.4 together, 4.5 live app check, 4.6 gate and merge.
- S, E, L share `store.rs`, `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `yandex_backend.rs`, `info_panel.rs`, `desktop.rs`, `tests.rs`, `bin/bt-probe.rs`, and in the proto crate `manage.rs` (E, L), `bucket.rs`, `registry.rs`, `lib.rs` (S) and `wire.rs` (E, then L): **they merge one after the other** (rule 1) in the order S, E, L (a unit refused by the server is split off, 5.2, and the others go on).
- **Live slot** (rule 5): 0.3, 0.6, 1.2 (its live part), 2.2, 2.5, 3.2, 3.5, 4.2 and 4.5 each take the one live slot, one at a time.

## 0. Research (gates units S, E, L; not unit P)

- [x] 0.1 [static] The gap table and the web client's buttons
  - **Owns:** `research.md` (R1, R2; written with the proposal, closed).
  - **Done (2026-11-30, with the proposal):** R1 (23 elements of the two screens against code, specs and issues), R2 (the buttons, the «Ещё» menu, what the lists call, the leave request, calls). Nothing touched the account.

- [x] 0.2 [static] The request that mutes a chat
  - **Owns:** `research-mute.md` (new, section "R3 web bundle"), nothing else.
  - **Depends:** none.
  - **Do:** as `add-user-profile-card` 0.3 did: public, cookie-less GETs of the static files of the current build (record the build and URL of each file); find the call that the chat list's context menu and the panel's «Звук» toggle make (the sidebar chunk's menu has the per-chat notification entry; the panel's `onMuteChange` handler is in `info-panel.chunk.js`); record the wire method, the body keys and their value kinds, whether the reply carries the new state, and whether a push tells other sessions. Also read `docs/protocol-research.md` of the public `yandex-messenger-mcp` reference the earlier changes used. Names and key paths only, no code copied. R2.4 already found that no `update_*` or `*mute*` registry request exists: the answer may be a `push` `ClientMessage` variant or a chat-info field.
  - **Done when:** `research-mute.md` says "the web client sends X" (file and symbol) or "not determined" and, if determined, whether the request is a registry call (`manage.rs`) or a `push` variant (`write.rs`); an "Amendments" section lists what 0.7 must change in the artifacts.
  - **Done (2026-12-01, `cip/research`, merged by the Integrator):** `research-mute.md` R3 and its "Amendments from R3" (for 0.7). The web client mutes by the registry call `set_bucket` on the bucket `chat_mutings` (a read `get_bucket` first for the version), so 2.1 is `ManageRequest::SetChatMuted` in `manage.rs` plus a read method in `request.rs` (`ALLOWED_METHODS` 8 to 9). Nothing touched the account.

- [ ] 0.3 [live, reads only, needs-user] The mute flag as the server shows it, before and after a toggle
  - **Status (0.7, 2026-12-01):** **not run** (main-session decision: it needs G1 and the user); kept open. **2.2, 2.5 and so 2.3, 2.4, 2.6 depend on it**; 2.1 does not.
  - **Owns:** `research-mute.md` (section "R4 live reads") and, only for the amendments its result produces, design D7 and tasks 2.3 and 2.4 (see "Who writes where").
  - **Depends:** 0.2 (the keys to look for; it also orders the writes to the file); the live slot free; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat; the user's group G1 (O5).
  - **Do:** with `bt-probe chats --keys` (key names and value kinds only, as NB 0.2 and UC 0.1 did) read G1's entry; the user turns notifications off and on in the web client; read the entry again and watch the push channel (the part of #71 about mute changes): (a) whether the entry's `Muted` follows the toggle, as a boolean for each state (the gate of design D7), (b) the delay, (c) whether a `StateSync` push arrives and the shape of its `Data` (names and kinds). Booleans and key paths only: no name, id or text. Nothing is written by the app.
  - **Done when:** `research-mute.md` records (a)-(c) or "not observable", plus its "Amendments", **applied by this task to D7 and to 2.3 and 2.4 where they change**; the live slot is released. #71 gets a comment with the result.

- [x] 0.4 [static] The request that changes a chat's title and description, and the right that allows it
  - **Owns:** `research-settings.md` (new), nothing else.
  - **Depends:** none.
  - **Do:** as 0.2, for the edit dialog «Редактировать информацию о чате»: the wire method, the body keys (title, description, `version`), the reply, the push for other sessions; where the web client takes the description from (a `get_chats_info` field, a chat-list key); the right that `canOpenSettings` is derived from. R2.4 found `update_chat_settings` (member rights) and `update_chat_organizations`, not the title; also note why `update_chat` is on this repository's forbidden list (`request.rs:429`). The limits 250 / 500 are the page config's `maxChatTitle`, `maxChatDescription`.
  - **Done when:** `research-settings.md` says which request saves a title and a description, or "not determined", plus its "Amendments".
  - **Done (2026-12-01, `cip/research`, merged by the Integrator):** `research-settings.md` "Findings" and "Amendments (for 0.7; not applied)". The request is the registry call `set_chat_info` (not `update_chat`), always with both fields; the right is `MyRole.Rights` bit `change`. Nothing touched the account.

- [x] 0.5 [static] Leave: the request, the rights and the version (bundle only)
  - **Owns:** `research-leave.md` (new, section "R-bundle"), nothing else.
  - **Depends:** none.
  - **Do:** from the public bundle (cookie-less GETs; record build and URL): the chat-list entry keys that `canLeaveChat` and `canOpenSettings` are computed from (names and kinds), the version value `leave` needs and where it comes from, the reply and the push (`info_left`, `chat.leave` system message), and whether a re-read of the entry on a 409 exists inside this repository's read allowlist (the chat-list read) or only through `get_chats_info` (outside it). No account is used.
  - **Done when:** each fact is written as "checked in the bundle (file, symbol)" or "not determined".
  - **Done (2026-12-01, `cip/research`, merged by the Integrator):** `research-leave.md` "R-bundle" and "Amendments (for 0.7; not applied)". `leave` is a registry call `{chat_id, version}` with the version from `ChatInfo.Version`; the rights come from `MyRole.Rights` bits (`leave`, `change`). Nothing touched the account.

- [x] 0.6 [live, reads only] Do the chat-list entries carry the rights and a version?
  - **Owns:** `research-leave.md` (section "R-live"), nothing else.
  - **Depends:** 0.5 (the key names to look for); the live slot free; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat.
  - **Do:** with `bt-probe chats --keys` (key paths and kinds only) on a group, a private chat, a channel and the account's own chat: whether the entries carry the rights keys 0.5 named and a version, as booleans per chat kind. Nothing is written; nothing printed contains a name, id or text.
  - **Done when:** `research-leave.md` records the booleans and its "Amendments"; the live slot is released.
  - **Done (2026-12-01, `cip/live06` `964f870`, merged by the Integrator):** `research-leave.md` "R-live" and its "Amendments (for 0.7; not applied)". Reads only (118 entries: 71 groups, 3 channels, 43 private, 1 own): `MyRole.Rights` is an integer on every entry; bit 1 (`leave`) is set on 70 of 71 groups and all 3 channels and on no private or own chat, bit 4 (`change`) on 33 groups and 1 channel; `ChatInfo.Version` is present on all 74 groups and channels (private and own chats carry `PrivateChatInfo.Version`); `MyRole.Version` is a separate number; **`IsPublic` and `Alias` are in no entry**, so 0.7 decides the access-flag question. The live slot is released.

- [x] 0.7 Close the research: fix the artifacts
  - **Owns:** `design.md` (D5-D11: «Result» paragraphs), `tasks.md`, `specs/chat-members/spec.md`, `proposal.md`, and `research.md` R2.3 only (with the two lines that repeated it, rows 10 and R3). **The only task that edited these during research.**
  - **Depends:** 0.2-0.6 (0.3 and 0.6 if they ran; 0.3 did not).
  - **Do:** apply every "Amendments" section; decide, per unit, "go" or "split off"; fix each unit's request body and reply shape from the notes; remove a unit's tasks and requirement if it is split off.
  - **Done when:** `openspec validate restructure-chat-info-panel --strict` is valid and each of 2.1, 3.1, 4.1 can be written from the text alone.
  - **Done (2026-12-01, `cip/close07`):** the Amendments of 0.2, 0.4, 0.5 and 0.6 are in design D5-D11, the tasks, the spec and the proposal (decisions 7-10, O6); **S, E and L go, none is split off** (design D11); the access-flag question is option (a) (3.2 on G1 is the arbiter, E is split off if the server changed the access), settings are for group chats only; **0.3 was not run** (main-session decision) and stays open, 2.2 and 2.5 depend on it. Corrections to the amendments, each with its reason in design D6-D9: (1) **no `get_bucket` and no allowlist change**: `main` has `get_buckets` since `add-own-status` 0.3 (`ALLOWED_METHODS` is nine names, the reply holds all 11 buckets, `chat_mutings` among them), so 2.1 reads the bucket with it and `request.rs` leaves 2.1's files; (2) the mute write is a variant of the closed bucket write that `add-own-status` D9 designs (`bucket.rs`, `write_bucket`), not a `manage.rs` entry, so `MANAGE_METHODS` gains only `set_chat_info` (3.1) and `leave` (4.1); the later of 2.1 and OS 3.1 adds its variant to the first one's module; (3) **no automatic retry on a conflict**: the registry layer names no HTTP status for a rejection and no code of a chat write was observed, so a refusal is shown, the list re-read once and the user asks again from a fresh read (the spec's conflict sentence is replaced by a «Refused» scenario in «Leaving a chat» and «Chat settings»); (4) **no push is decoded** (`user_bucket`, `chat_info_changed`, `you_removed`: the encoding is not determined and 0.3 did not run); (5) `ChatSummary` has no `version`, the command carries `Option`s for the changed fields; (6) the success of a leave closes the panel and re-reads the list, the app does not remove the chat itself. `research.md` R2.3 now says the important list is `get_media_messages` with `types: ["important"]` (`add-chat-content-lists/research-search.md`, `research-media.md`).

## 1. Layout [unit P]

- [x] 1.1 The header shows the avatar; the panel has a first view and a list view
  - **Owns:** `crates/desktop/src/info_panel.rs` (header, `render`, `root_rows`, `members_count_text`), `crates/desktop/src/desktop.rs` (the `info_view` field, set to `Root` in `toggle_info`, `close_info` and every chat change; the `info-back` handler), `crates/desktop/src/tests.rs` (the info-panel sections and a new section `// ---- chat info layout (CIP 1.1) ----`).
  - **Depends:** the Precondition.
  - **Tests (red first; each fails today for the stated reason):** (a) opening the panel of a group shows `info-avatar` and `info-row-members` and **not** `info-members` (today the list is drawn at once); (b) `members_count_text` is `Some("3")` for three loaded users, `Some("50+")` for a partial list of fifty, `None` while loading, failed, or offline (does not compile before); (c) the row shows no number in those three states and is still shown; (d) clicking `info-row-members` shows `info-members` and `info-back`, and `info-back` shows the first view again with the list state unchanged (the request count did not grow); (e) changing the open chat, closing and reopening put the panel back on the first view; (f) a private chat's panel shows the partner row, no `info-row-members` and sends no member request (guard: green before); (g) `info-avatar` shows the chat's initials when the chat has no avatar.
  - **Do:** as design D1-D3. The list body is the existing `body()` code moved under the `Members` view; the first view is `root_rows`.
  - **Verify (VM):** `cargo test -p blazing-telesram info`, `cargo test -p blazing-telesram` for the touched sections, `cargo fmt --all --check`, `cargo build --workspace --all-targets` (0 warnings).
  - **Done when:** the tests above are green and (a), (c), (d) were red before; the old info-panel tests that read `info-count`, `info-partial`, `info-members` open the list first (migrated, not deleted).
  - **Done (2026-12-01, `cip/p1` `b1935a1` + `70d2088`, merged into `main` by the Integrator as `66524bb`; ReviewCipP1 approved `b1935a1`):** header avatar (56 px, header 72 px, a test reads the avatar's bounds), first view with the row «Участники» and its count, list view with `info-back`, `info_view` reset on chat change, close and reopen; the old info-panel tests open the list first. `70d2088` also changed the `chat-members` delta: «Chat info panel» and «Participants row» say «group chat or a channel», and the scenario "A channel whose member list is refused" is added. Gate on the merged `main` in `bt-vm`: fmt green, build 0 warnings, `cargo test --workspace` 1131 + 381 + 9 + 253 + 87 + 16 + 25 passed, 0 failed, clippy 9 warnings (the baseline), `openspec validate --all --strict` 34/34. **1.2 (live app check on reads only, and the unit's record in `research-layout.md`) is still open: 1.1 went to `main` directly, not through an integration branch.**

- [x] 1.2 Unit P gate, live app check and merge
  - **Owns:** `research-layout.md` (new), nothing else.
  - **Depends:** 1.1 merged into `integ/restructure-chat-info-panel`; the live slot free for the check.
  - **Do:** (gate, VM) `cargo fmt --all --check`; `cargo build --workspace --all-targets` with 0 warnings; `cargo test --workspace` with 0 failures; `cargo clippy --workspace --all-targets` with no warning over the baseline; `openspec validate --all --strict`; a reviewer agent reviews the unit's whole diff against the spec and this file, findings are fixed and the approval is recorded. (live, reads only, `BT_WRITE_ONLY_CHAT` set to an id that matches no chat) in the release app: open a group, a channel, a private chat and the account's own chat: (a) the header avatar and title, (b) the row and its number for a small group, (c) the list opens and the back control returns, (d) a channel shows the notice that the member list is not available and not an empty list, (e) a private chat is as before, (f) no request that changes state was sent (the log). Booleans only, no name or id.
  - **Done when:** `research-layout.md` records the gate totals, the review verdict and (a)-(f); the Integrator merged unit P into `main` (merge commit) and recorded the hash.
  - **Done (2026-11-30, `cip/app12` `eb19f1f`, live app check on `main` `687b1d2`, reads only):** (a)–(f) true; 5 `seen` writes refused by the guard, 0 sent; no screenshot kept (the old `docs/screenshots/chat-info.png` stays: a live frame shows real chats, so a synthetic or anonymised frame is needed); `research-layout.md`. Merged into `main` as `141aa7f`; the gate of the unit is the one recorded under 1.1.

## 2. Sound [unit S, gated by 0.2, 0.3, 0.7]

- [ ] 2.1 The closed bucket write, the bucket read and the probe (no app code)
  - **Owns:** `crates/yandex-proto/src/bucket.rs` (new; if `add-own-status` 3.1 is already on `main` the file exists and gets one variant), `registry.rs` (`write_bucket`; the mutation path of `manage` factored out so both call it, unless OS 3.1 did it), `lib.rs` (module line and re-exports), `client.rs` (`Client::set_chat_muted(chat, muted)` over the bucket read), `bin/bt-probe.rs` (`mute <chat> on|off --confirm-write`, which refuses without the flag and under a non-matching `BT_WRITE_ONLY_CHAT`), `tests/probe_write_guard.rs`, `tests/wire_fixtures.rs`, a sanitised fixture of a `get_buckets` reply with a `chat_mutings` record, `README.md` (the probe line). **Not** `request.rs` and **not** `manage.rs`: `ALLOWED_METHODS` stays nine names, `get_buckets` is the read, and `MANAGE_METHODS` is unchanged.
  - **Depends:** 0.7 (go for S); MENU unit C merged (done); no active claim on the proto files above (the probe-file chain, DEPENDENCIES "Ready next"). **Coordination with `add-own-status` 3.1**, which designs the same module: whichever merges first creates `bucket.rs`, `write_bucket` and the shared mutation path; the other adds its variant and adapts the first one's exact-list tests (OS 3.1's test «no variant names another bucket» reads «the buckets of the variants are exactly …»). The Integrator orders the two by rule 1.
  - **Tests (red first):** (a) the body of `BucketWrite::ChatMuting { chat, muted, mute_mentions, version }` is `{"method":"set_bucket","params":{"bucket_name":"chat_mutings","bucket_value":{<chat>:{"mute":<muted>,"mute_mentions":<kept>}},"version":<n>}}` for on, off, an existing `mute_mentions: true` kept, and a chat with no entry yet written with `false`; only that chat's key is in `bucket_value`; (b) no variant takes a bucket name, the closed write list is exactly `["set_bucket"]` and disjoint from `ALLOWED_METHODS` and `MANAGE_METHODS`, and **`ALLOWED_METHODS` still has nine names and `MANAGE_METHODS` is unchanged**; (c) the reader of a `get_buckets` reply returns the record named `chat_mutings` (`bucket_value`, `version`) and **nothing of the other buckets** (a sentinel in a scripted reply appears in no output or field, and **in no log line at `debug` and above**: the transport's `trace` line of the whole reply is outside the guarantee, as in `add-own-status` D10); a reply without that record is an error and **nothing is written**; (d) `Client::set_chat_muted` sends one read and then one write, in that order, takes the version and the chat's `mute_mentions` from the read, and **never repeats the write**: a rejection (a scripted `object_version_is_mismatch`) is returned as `Rejected`, no second write, no second read; (e) the probe refuses without `--confirm-write` and for a chat other than the allowed one, and prints counts and booleans only (never an id, a key or a value).
  - **Do:** `Client::set_chat_muted(chat, muted)`: read with `get_buckets { version: 0 }`, pick `chat_mutings`, build the body (design D7), `write_bucket` once; nothing in the app.
  - **Done when:** tests green; merged alone after the gate list of 2.6 (fmt, build 0 warnings, workspace tests, clippy baseline, `openspec validate --all --strict`, reviewer approval).
  - **Done (not merged yet; `cip/s21`, on `main` `b6cf6ca`; the tick, the review verdict and the merge hash are the Integrator's):** `bucket.rs` holds `BucketWrite::ChatMuting` (no variant takes a bucket name), `SET_BUCKET_METHODS = ["set_bucket"]`, `parse_chat_mutings` and `ChatMutings` (`Debug` shows the version and the entry count only); `RegistryClient::write_bucket` and `manage` share one private `mutate` path; `Client::chat_mutings` (one `get_buckets` read) and `Client::set_chat_muted` (one read, one write, never repeated, a failed or unusable read is `NotSent`; it returns `MuteWritten`: the snapshot the write was built from and the reply, so the probe's report compares the write with that snapshot and does not read twice before it); `bt-probe mute <chat> on|off [--confirm-write]` (`off` is the sound off, so it **mutes**; `on` unmutes; so 2.2's `off` then `on` mutes then restores; one read, one write, one read). `ALLOWED_METHODS` is still nine names and `MANAGE_METHODS` is unchanged; no `allow(`, no app code. The fixture is **synthetic** (`synthetic-buckets-chat-mutings.json`): the live record of `chat_mutings` was never read, and the reply of `set_bucket` was never captured, so the probe reports any reply shape and 2.2 records it. Gate in `bt-vm` on the worktree: fmt green, build 0 warnings, `cargo test --workspace` 1145 + 381 + 9 + 292 + 166 + 29 + 28 passed, 0 failed, clippy 9 warnings (the baseline, none in these files), `openspec validate --all --strict` 35 of 35. No live part (2.2 is the live write).

- [ ] 2.2 [live, approval] One real mute and unmute of G1, through the probe
  - **Owns:** `research-mute.md` (section "R5 write check"), nothing else.
  - **Depends:** 2.1 on `main`; **0.3** (its record, and the user's G1); the user's approval of G1 and of the two writes; the live slot; `BT_WRITE_ONLY_CHAT` set to **G1's id** (the guard allows exactly it).
  - **Do:** `bt-probe mute <G1> off --confirm-write`, read the bucket and the entry, `mute <G1> on --confirm-write`, read again. Record **counts and booleans only** (no id, no value): the key count of `chat_mutings` before and after each write (**equal**: the by-key merge; **if it drops, stop and report, 5.2 splits S off, a different request would be needed**), the one key's `mute` before and after, the top-level keys of the reply and whether it carries the bucket's new version, **whether the chat-list entry's `Muted` follows the write after a re-read** (G1's entry carries `Muted` only when true; absent is false), the push the user sees in the web client. No other chat.
  - **Done when:** `research-mute.md` records both outcomes; a refusal, a dropped key count or an entry whose `Muted` does not follow is recorded and 5.2 applies.

- [ ] 2.3 The app side of «Звук»: command, backend, engine, store
  - **Owns:** `crates/chat-core/src/backend.rs`, `client.rs` (+ `client/tests/`), `model.rs`, `fixtures.rs`, `crates/desktop/src/store.rs`, `yandex_backend.rs` (`write_guard`, one log line).
  - **Depends:** 2.2 passed (and so 0.3); the previous unit merged or split off.
  - **Tests (red first):** the engine sends one request per command and never retries (a rejection, also a version mismatch, is reported as `Rejected` and sends nothing more); **a lost reply (`ManageError::Unknown`) is reported as unknown, not as `Rejected`, the list is re-read once and nothing is sent again; a refresh whose list no longer has the chat is plain `ChatsReplaced` handling (selection cleared, panel closed)**; `muted` changes only from the chat list entry (design D7): after a successful reply the engine re-reads the list once and the store follows the entry, never the command; a refusal leaves `muted` unchanged and re-reads the list once; the guard refuses another chat without a request; a command offline is refused without a request; no value of the other buckets reaches the store or any log line at `debug` and above (a sentinel).
  - **Done when:** green; nothing here has a visible effect until 2.4, so 2.3 and 2.4 merge together (rule 3).

- [ ] 2.4 The tile and its tests
  - **Owns:** `info_panel.rs` (the tile row and `info-tile-sound`), `desktop.rs` (the handler), `tests.rs` (section `// ---- chat sound (CIP 2.4) ----`).
  - **Depends:** 2.3.
  - **Tests (red first):** the tile shows the state; a click sends one command and the tile is disabled until the state arrives; a refused change keeps the old state and shows that it was not applied; **a lost reply (unknown outcome) shows its own message («результат неизвестен», not «не применено»), refreshes the list once, sends nothing again, and the tile takes the state of the refreshed entry**; offline the tile is disabled and sends nothing; the tile follows a chat-list entry that changes `muted` (no push is decoded, design D7).
  - **Done when:** green; 2.3 and 2.4 form one merge unit.

- [ ] 2.5 [live, approval] App check of «Звук» against G1
  - **Owns:** `research-mute.md` (section "R6 app check"), nothing else.
  - **Depends:** 2.3 and 2.4 on the integration branch (built in the VM); **0.3**; the live slot; the user's approval of the run (writes into G1 only; `BT_WRITE_ONLY_CHAT` = G1's id).
  - **Do:** in the release app toggle «Звук» twice; the chat list's «🔇» follows; the web client shows the same; the badge total follows (the muted group does not count). Record booleans.
  - **Done when:** recorded.

- [ ] 2.6 Unit S gate and merge
  - **Owns:** none (a gate record in `research-mute.md`, section "R7 gate", by the gate's author; the Integrator merges).
  - **Depends:** 2.3, 2.4, 2.5.
  - **Do:** in the VM: `cargo fmt --all --check`; `cargo build --workspace --all-targets` with 0 warnings; `cargo test --workspace` with 0 failures; `cargo clippy --workspace --all-targets` with no warning over the baseline; `openspec validate --all --strict`; a reviewer agent reviews the unit's whole diff against the spec and this file, findings fixed, approval recorded.
  - **Done when:** the totals and the verdict are recorded; the Integrator merged the unit (merge commit) and recorded the hash.

## 3. Settings [unit E, gated by 0.4, 0.5, 0.6, 0.7; after unit S]

- [ ] 3.1 The request, the rights and the probe (no app code)
  - **Owns:** `crates/yandex-proto/src/manage.rs` (`ManageRequest::SetChatInfo { chat, version, name, description }`, `MAX_CHAT_DESCRIPTION` = 500 next to `MAX_CHAT_TITLE`, `MANAGE_METHODS` gains `set_chat_info`, the module doc and `deferred_management_methods_are_not_representable` lose the name), `wire.rs` (`WireChat.rights`, `version`, `description` and the two bit values, contract above), `client.rs` (`Client::edit_chat_info(chat, title: Option<&str>, description: Option<&str>)`), `bin/bt-probe.rs` (`edit-chat <chat> [--title T] [--description D] --confirm-write`), `tests/probe_write_guard.rs`, `tests/wire_fixtures.rs`, a sanitised fixture of group, channel, private and own entries (with and without `MyRole`; one entry whose `MyRole.Version` differs from `ChatInfo.Version`), `README.md`.
  - **Depends:** 0.7 (go for E); unit S merged or split off (files).
  - **Tests (red first):** (a) the entry parser yields `rights` from the integer `MyRole.Rights` and `None` without it, `version` from `ChatInfo.Version` (never `MyRole.Version`, never `PrivateChatInfo.Version`), `description` from `ChatInfo.Description` (`None` when absent), and the two bit values pick bits 1 and 4; (b) the body is exactly `{chat_id, version, name, description, channel: false}`: **no `public`, `is_public` or `alias`**; a title-only change repeats the fresh entry's description (absent is `""`), a description-only change repeats the fresh title, both changed sends both; (c) a blank or over-250 title and an over-500 description are refused before any request (characters, not bytes); (d) no request when neither changed field differs from the fresh entry; (e) no request when the fresh entry is missing, has no version, lacks the `change` bit, or is a channel or a private chat; (f) **stale-overwrite race:** the entry read at send time has another description and version than the one the caller saw: the request carries the user's title and the **fresh** description and version, and a rejection is returned as it is, **never repeated**; (g) the exact-list tests: `MANAGE_METHODS` is `["create_chat", "create_private_chat", "set_chat_info"]`, disjoint from `ALLOWED_METHODS`; the probe refuses without `--confirm-write` and for a chat other than the allowed one.
  - **Do:** `Client::edit_chat_info`: read the chat list, take the chat's fresh entry, check (e), build the body (design D9), `manage` once.
  - **Done when:** green; merged alone after the gate list of 2.6.

- [ ] 3.2 [live, approval] One real edit of G1's title and description, and the arbiter of the access flag
  - **Owns:** `research-settings.md` (section "R-write"), nothing else.
  - **Depends:** 3.1 on `main`; the user's approval naming G1 and the writes; the live slot; `BT_WRITE_ONLY_CHAT` = G1's id; G1 is a group in which the account has the `change` bit (the entry shows it) and whose **access setting the user notes in the web client before the run**.
  - **Do:** change the title only, read the entry, change it back; the same for the description only; record the reply's keys, the entry's `ChatInfo.Version` before and after (does a write bump it: a boolean) and whether `ChatInfo.Name` / `Description` follow after a re-read. **The arbiter (design D9):** after each write the user looks at G1 in the web client and says (a) the access setting is **unchanged**, (b) the other text field is **not blanked**, (c) the new text shows. Also whether the accepted write confirms the name of bit 4 (it is accepted for a chat that carries it; a refusal for a chat without it is not provoked).
  - **Done when:** recorded; a refusal, a changed access setting or a blanked field is recorded and 5.2 splits unit E off.

- [ ] 3.3 The app side of «Настройки»: command, backend, engine, store, dialog, tile
  - **Owns:** `backend.rs`, `client.rs`, `model.rs` (`ChatRights { edit }`, `ChatSummary.rights`, `ChatSummary.description`), `fixtures.rs`, `store.rs`, `yandex_backend.rs` (the `ChatSummary` mapping from `WireChat`), `info_panel.rs` (the tile; the dialog is a new `chat_settings.rs`), `desktop.rs`, `main.rs` (module line), `tests.rs`.
  - **Depends:** 3.2 passed.
  - **Tests (red first):** the tile is absent without `rights.edit`, for a channel, a private and the own chat; the dialog is prefilled with the title and the description; «Сохранить» is disabled until a valid change; Enter does not save; one command per save, carrying `Some` only for the changed fields; a confirmed save closes the dialog and the title shows after the entry changes; a refusal keeps the dialog and its values, shows the reason, re-reads the list once and sends nothing by itself; **a lost reply (unknown outcome) shows «результат неизвестен», re-reads the list once, sends nothing by itself, keeps the dialog open with the user's typed values and «Сохранить» enabled again, and does not write the refreshed entry's values into the fields; a refused or unknown save whose refreshed list no longer has the chat closes the panel and the dialog by the ordinary `ChatsReplaced` handling and sends nothing**; a second «Сохранить» sends a new command; offline refuses without a request; the guard refuses another chat; a cache written without `rights` and `description` loads with the tile hidden.
  - **Done when:** green; merged with 3.4.

- [ ] 3.4 Settings: a test per scenario
  - **Owns:** `tests.rs`, nothing else.
  - **Depends:** 3.3.
  - **Do:** a test per scenario of the requirement "Chat settings" that 3.3 did not name; delete nothing.
  - **Done when:** every scenario has a test.

- [ ] 3.5 [live, approval] App check of «Настройки» against G1
  - **Owns:** `research-settings.md` (section "R-app"), nothing else.
  - **Depends:** 3.3 and 3.4 on the integration branch; the live slot; the user's approval of the run (G1 only).
  - **Done when:** booleans recorded.

- [ ] 3.6 Unit E gate and merge
  - **Owns:** none (a gate record in `research-settings.md`, section "R-gate"; the Integrator merges).
  - **Depends:** 3.3, 3.4, 3.5.
  - **Do and Done when:** as 2.6 (fmt, build 0 warnings, workspace tests, clippy baseline, `openspec validate --all --strict`, reviewer approval; the Integrator merges and records the hash).

## 4. Leave [unit L, gated by 0.5, 0.6, 0.7; after unit E]

- [ ] 4.1 The request, the leave right and the probe (no app code)
  - **Owns:** `crates/yandex-proto/src/manage.rs` (`ManageRequest::Leave { chat, version }`, `MANAGE_METHODS` gains `leave`, the module doc and the deferred-list test lose the name), `wire.rs` (**only if unit E was split off**: `WireChat.rights`, `version` and the bit values, as 3.1; otherwise they exist), `client.rs` (`Client::leave_chat(chat)`), `bin/bt-probe.rs` (`leave <chat> --confirm-leave`), `tests/probe_write_guard.rs`, `tests/wire_fixtures.rs`, a sanitised fixture (the group without the `leave` bit, a channel whose `MyRole.Version` differs from `ChatInfo.Version`), `README.md`.
  - **Depends:** 0.7 (go for L); unit E merged or split off (files; `ChatRights` and the `WireChat` fields exist only if E merged, otherwise this task introduces them).
  - **Tests (red first):** the body is exactly `{chat_id, version}` with `ChatInfo.Version` (the fixture where `MyRole.Version` differs proves which); no request when the fresh entry is missing, has no version or lacks the `leave` bit (a private chat, the one group without it); the reply is read as a relation (`rights` as a list of names, `role`, `version`) and **any** `status: ok` reply is a success; a rejection is returned as it is and **never repeated**; the exact-list tests (`MANAGE_METHODS` gains exactly `leave`); the probe refuses without `--confirm-leave` and for a chat other than the allowed one.
  - **Done when:** green; merged alone after the gate list of 2.6.

- [ ] 4.2 [live, approval] One real leave of G2, through the probe
  - **Owns:** `research-leave.md` (section "R-write"), nothing else.
  - **Depends:** 4.1 on `main`; the user's approval naming G2; the live slot; `BT_WRITE_ONLY_CHAT` = G2's id; G2 is a group whose entry carries the `leave` bit.
  - **Do:** `bt-probe leave <G2> --confirm-leave`; record the reply's keys, whether the entry is gone from a re-read list (**boolean: the app must not assume it**), whether the account's other sessions saw it (the user watches), whether the write is accepted for a chat carrying bit 1 (the name of the bit), and the error code if a refusal happens by itself (never provoked: a 409 only if it appears by itself).
  - **Done when:** recorded; a refusal is recorded and 5.2 applies.

- [ ] 4.3 The app side of «Выйти»: command, backend, engine, store, confirmation, tile
  - **Owns:** `backend.rs`, `client.rs`, `model.rs` (`ChatRights.leave`; the whole struct if E was split off), `fixtures.rs`, `store.rs`, `yandex_backend.rs`, `info_panel.rs`, `desktop.rs` (the confirmation, as sign-out does), `tests.rs`.
  - **Depends:** 4.2 passed; unit E merged or split off.
  - **Tests (red first):** the tile is absent when `rights.leave` is false and for an unknown right (cache without `rights`); a click opens the confirmation naming the chat and sends nothing; «Остаться» and Escape send nothing; the confirmation sends exactly one command; **a confirmed success closes the panel**, then the list is re-read once, and the chat leaves the list **only when the server's list no longer has it** (a list that still holds it keeps it); a refusal shows the reason, re-reads the list once, sends nothing again, keeps the panel open while the refreshed list still has the chat, and does not reopen the confirmation; **an unknown result shows «результат неизвестен», refreshes the list once, sends nothing again, keeps the panel open while the refreshed list still has the chat, and does not reopen the confirmation; «reply lost, refreshed list has no chat»: the ordinary `ChatsReplaced` handling applies (selection cleared, panel closed, chat state cleaned up), nothing is sent again and no refusal is shown**; offline the tile is disabled; the guard refuses another chat; a channel is worded «Отписаться».
  - **Done when:** green; merged with 4.4.

- [ ] 4.4 Leave of the open chat: the composer state and the draft
  - **Owns:** `tests.rs`, `store.rs` only if 4.3's tests show a leak.
  - **Depends:** 4.3.
  - **Do:** the leave of the open chat while a draft or a quote exists: the chat pane returns to what it shows when no chat is open, the draft of that chat is dropped with the chat (check what the app does for a chat removed by a push today and follow it).
  - **Done when:** the test is green and states the rule it follows.

- [ ] 4.5 [live, approval] App check of «Выйти» against G3 (the last write)
  - **Owns:** `research-leave.md` (section "R-app"), nothing else.
  - **Depends:** 4.3 and 4.4 on the integration branch; the live slot; the user's approval naming G3 (a group that was not left by 4.2, or the re-added one; **or a disposable channel, if the user chooses it, open question O6**); `BT_WRITE_ONLY_CHAT` = G3's id.
  - **Done when:** booleans recorded (the confirmation names the chat, one request, the chat leaves the list when the server's list no longer has it and the web client agrees); **if G3 is a group, the record says that a channel's leave («Отписаться») was checked by tests only.**

- [ ] 4.6 Unit L gate and merge
  - **Owns:** none (a gate record in `research-leave.md`, section "R-gate"; the Integrator merges).
  - **Depends:** 4.3, 4.4, 4.5.
  - **Do and Done when:** as 2.6.

## 5. Close

- [ ] 5.1 Update `DEPENDENCIES.md` and archive
  - **Depends:** every surviving unit (P and whichever of S, E, L were not split off) merged and its live checks recorded; a unit split off by 5.2 is not waited for and is not archived here.
  - **Owns:** none by this change; **the Integrator** writes the section, the merge hashes and the live results, then `openspec archive restructure-chat-info-panel` (the delta syncs into `chat-members`; its Purpose line is checked by hand).
  - **Done when:** `openspec validate --all --strict` is green; the archived spec has the requirements of the surviving units (the modified «Chat info panel» and «Viewing changes nothing», «Participants row», and the sound, settings and leave requirements that were not split off); #64 gets a comment that «Покинуть чат» is done (or why not), and #71 the mute result.

- [ ] 5.2 Split off a refused unit (runs at the moment of the decision, never queued behind later work)
  - **Owns:** `design.md`, `tasks.md`, `proposal.md`, `specs/chat-members/spec.md` **inside the exclusive window of the task that triggered it** (0.7; or a refused live write 2.2, 3.2, 4.2, when no closing task is open: 0.7 is done by then) and the new change's directory.
  - **Depends:** only the decision that triggered it. **Not** any later research, unit merge or live task.
  - **Do:** move the unit's research, design paragraph, tasks and requirement into `add-chat-mute`, `add-chat-settings` or `add-chat-leave`, delete them here, rewrite the "merged or split off" dependencies of the remaining units. **The split ends there: it archives nothing.** The surviving units are unfinished; archival is only task 5.1, after they finish.
  - **Done when:** `openspec validate --all --strict` is green and no remaining task waits for the split-off unit.

## Order

Research 0.2, 0.4, 0.5 (static, in parallel) → 0.3 (live, needs the user) and 0.6 (live; one slot, one at a time) → 0.7. Unit P (1.1, 1.2) can start at once when its files are free and **does not wait for research**. Then S, E, L one after the other (L's live leaves last). The sibling changes: `restructure-chat-info-panel` unit P first (the others add rows and tiles to its first view), then `add-chat-content-lists`, then `add-user-card-actions`; units S, E, L of this change may interleave with them only where no file is shared.
