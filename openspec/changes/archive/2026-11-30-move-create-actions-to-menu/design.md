# Design

## Context

See `proposal.md` for the request and `research.md` for what was read (R1 public help, R2 repository, R3 mockup, R4 present UI, R5 open facts). In short:

- The sidebar header is `[≡] [search] [«Новый чат»] [🐞]`; the «≡» menu is two buttons; the dialog has two tabs; creation of a channel does not exist (`research.md` R2, R4).
- Creation is already guarded end to end: the dialog enables «Создать» by rule, the store allows one creation in flight, the engine never retries, `YandexBackend::create_*` calls `creation_guard` first (`BT_WRITE_ONLY_CHAT` set refuses every creation) and logs kind and outcome only. This change moves the entry points and adds one more kind of creation; it adds no path around any of those rules.

## Goals / Non-Goals

**Goals:** the three creation actions are entries of the «≡» menu; the header button is gone; each entry opens the dialog in its variant; the menu can be dismissed; a channel can be created through the same confirmed, guarded, never-retried path as a group, once the real server has shown what it accepts.

**Non-Goals:** see `proposal.md` (channel management, description or avatar, people for channels, posting, the «+» button, menu keyboard navigation).

## Decisions

### D1. The menu: order, separator, entries

The panel (`desktop.rs`, absolute, 220 px, `top 52`, `left 8`) is anchored to the sidebar's body, a `relative` container that holds the header row, the filters and the list and starts **below the connection banner** (the banner stays outside it). So the panel sits just under the header row whether or not the banner is shown, and never covers «≡», which stays clickable to close the menu; with the old anchor (the whole sidebar) the banner pushed the header down by its own height while the panel stayed at `top 52`, over «≡». The panel stays inside `sidebar()` as its last child. It gets, in this order: `menu-new-chat` «Новый чат», `menu-new-group` «Новая группа», [unit C: `menu-new-channel` «Новый канал»], a 1 px `menu-separator` (`DIVIDER` colour, 6 px vertical margin; `ROW_HOVER` on the panel's `FIELD` is about 1.03:1 and not visible), `menu-profile` «Профиль», `menu-sign-out` «Выйти из аккаунта». The order is the user's, the mockup's (`research.md` R3) and the convention that creation comes before account entries. Height: five 33 px rows, a separator and the 12 px padding, about 190 px, inside the smallest window (850 × 560, the size the existing tests use); a test asserts the panel's bottom is inside the window.

An entry is a small local helper `menu_entry(id, label, enabled)` returning the row; it replaces `widgets::button` for the creation rows only, because a disabled row must lose the hover and the pointer cursor, which `button` always applies. «Профиль» and «Выйти из аккаунта» keep `button` and their handlers as they are.

Alternative: a submenu «Создать ▸» with the three entries. Rejected: it hides the three most used entries behind a second click for the sake of one separator, and nothing asked for it.

### D2. The header

The `new-chat-button` block (`desktop.rs:1381-1403`) is deleted with its `online` local; nothing else in the header changes, the search field is already `flex_1` and takes the freed width. `new_chat_available` stays (the menu entries and the «Написать» callers use it). The connection test `connection_indicator_follows_state` reads `menu-button`'s y and is untouched.

### D3. The dialog opens in its variant; the tabs are removed

`NewChat::new(mode, cx)` and `Desktop::open_new_chat(mode, person, cx)` take the variant. The menu calls it with `Mode::Private` / `Mode::Group`; «Написать» (member row, user card) keeps its behaviour and passes `Mode::Private`. `set_new_chat_mode`, the `modes` element and the selectors `new-chat-mode-private` / `new-chat-mode-group` are deleted (clean cutover; no hidden tab strip). The heading is the variant's name: «Новый чат» (private), «Новая группа» (group), «Новый канал» (unit C). `NewChat` keeps `chosen` (private) and `members` (group); nothing is shared between variants because a dialog now has one. The focus at opening goes to the first field of the variant: the search field for a private chat, the title field for a group (`place_focus`, `desktop.rs:308-322`, asks the dialog for its first field instead of always the search field); today the group title gets the focus only after a tab click (`desktop.rs:721-725`).

Callers of `open_new_chat` to migrate (grep): `desktop.rs:560`, the header button `desktop.rs:1397` (deleted in 1.2) and **`info_panel.rs:158`** («Написать» on a member row), so `info_panel.rs` is part of task 1.1. The doc comment of `new_chat::render` (`new_chat.rs:288`) lists `new-chat-mode-private` / `new-chat-mode-group`; it is rewritten with the code (a stale selector list is a defect of 1.1).

Why remove the tabs: with the menu the choice is made before the dialog exists; a tab strip would be a second control for the same choice that can disagree with the heading, it would need a third «Канал» tab (showing an unverified feature to every user), and keeping what was typed across variants is state nobody asked for. What is lost: switching without closing (two clicks instead of one) and the "kept across a switch" behaviour of `chosen` and `members`; no spec requires either (`chat-creation` has no scenario about switching; the tests that pin it are rewritten, tasks 1.1).

Alternative: keep the tabs and let the menu preselect one. Rejected for the reasons above; if the user prefers it, 1.1 shrinks to passing the mode in and 1.2 is unchanged.

Spec: a new requirement of `chat-creation` states "opens in the variant of the entry, no control to switch it" (delta `specs/chat-creation/spec.md`).

### D4. Offline: the rule of today, applied at the entry

The three creation entries are enabled exactly when `ConnectionState::Online` (`new_chat_available`, `desktop.rs:594-596`): `Connecting` and `Offline` disable them, as they disable the header button today. The row is rendered from the connection read in `sidebar()` (the local `connection` it already has), so an open menu follows a drop or a reconnect at the next frame. A disabled entry stays in the menu, muted (`MUTED`), without hover, pointer cursor or handler. The enabled entry's handler checks `new_chat_available` again (a click in the frame of a drop does nothing) and then closes the menu and calls `open_new_chat`. `open_new_chat` itself is not changed to check the connection: «Написать» reaches it from loaded data, and the dialog's own offline refusal (spec "No duplicate creation", scenario "Offline") stays the second line of defence. «Профиль» and «Выйти из аккаунта» do not depend on the connection (the profile view says it is offline; signing out is local).

Alternative: hide the entries offline. Rejected: a menu that changes shape with the connection moves entries under the pointer.

### D5. Dismissal: Escape (default); click outside only if the user wants it (O6)

Today the menu closes only by the «≡» toggle, by choosing an entry and by the sign-out dialog's Cancel; Escape does nothing to it (`Desktop::dismiss`, `composer.rs:640-671`, has an arm for `ConfirmSignOut` only; research R4). Default of this change: **Escape closes it**, the toggle and choosing an entry keep working. Not added by default: a click outside. A catcher that swallows the first click makes every click outside the menu fail once, window-wide, for a menu that was already usable without it; the user decides (O6).

- **Escape (task 1.3).** One arm in `dismiss`, **after** the reactors popover and the message menu and **before** the text selection, the info panel and the reply or edit mode: `else if self.menu == AccountMenu::Open { self.menu = Closed; cx.notify() }`. Escape closes the topmost layer first. Every modal (log, delete confirmation, sign-out confirmation, viewer, profile, user card, dialog, session dialogs) closes before it. The message menu and the reactor list can be open **together** with the sidebar menu: a right click passes through the sidebar panel, which covers only the sidebar, and `open_menu` / `open_reactors` do not close `self.menu`; those popups are drawn above the panel, so the first Escape closes the popup and keeps the menu open, the second closes the menu. The other direction cannot happen: the popups have a full-window layer that swallows a click, so a click on «≡» only closes the popup instead of opening the sidebar menu. The profile, the user card and the dialog already set `AccountMenu::Closed` when they open (`desktop.rs:468, 504, 619`); the delete confirmation, the viewer and the log do not, and can also coexist with an open menu, which is why their arms stay above it. The panel stays where it is, inside `sidebar()` (task 1.2 does not move it).
- **Click outside (only if O6 is answered "yes"; task 1.3b, not in the delta now).** The layer is built **at the window root**, as a sibling of `reactors_view` in `render` (`desktop.rs:2126-2165`), and **not** inside `sidebar()`: a layer inside the sidebar would cover only the sidebar. It is window-sized and transparent (`absolute`, `inset_0`, `occlude`, `on_any_mouse_down` closing the menu) and holds the panel, moved out of `sidebar()` to the same place on screen: `left 8` and, since the sidebar is the first child of the root, which is `relative` and starts at the window origin (`desktop.rs:2130-2154`), a `top` of 52 plus the height of the connection banner when it is shown (D1 anchors the panel under the header row, which the banner pushes down; the layer must keep that, or the panel covers «≡» again). A test pins the bounds with and without the banner. The click that closes the menu is swallowed, as the reactors popover's is. If chosen, the requirement of `specs/chat-list/spec.md` gets "and on a click outside it, which SHALL NOT also act on what lies under it" and the scenario "A click outside closes the menu" (a click on a chat row, the timeline or the composer closes the menu and does not open the chat, act on the message or move the focus).

No keyboard navigation inside the menu (arrows, mnemonics): out of scope (proposal), the menu stays pointer-driven as it is.

### D6. How the deltas are laid out, and the split

`specs/chat-list/spec.md`: RENAMED + MODIFIED "New chat entry point" → "Creation entries in the sidebar menu" (the end state, three entries), ADDED "The sidebar menu closes without a choice". `specs/chat-creation/spec.md`: MODIFIED "Explicit confirmation before creating" (one word: groups **and channels**), MODIFIED "Participants come from known people" (the channel variant offers no people; the other variants unchanged), ADDED "The dialog opens in the variant of its entry" (unit M) and the channel requirements (unit C: "Channel", "The channel's access is stated", "Channel results follow the group rules"). The **Purpose** line of `chat-creation` ("a private chat or a group chat") is not part of a delta; task 5.1 edits it to name channels by hand when unit C is archived. The unit-C text is all in whole requirements and scenarios, so the split of task 5.2 is a deletion of named blocks, listed there, never an edit inside a unit-M requirement except the words named in 5.2.

### D7. Names

`chat-members` ("Current user's profile") and `user-card` ("Account menu unchanged") call the «≡» menu "the account menu". The menu keeps that identity (it still holds the account entries); the new `chat-list` requirement says "the menu of the «≡» button". Not renamed in the other two specs: no behaviour there changes, and the scenario "Account menu unchanged" stays true and tested (`the_account_menu_still_opens_the_profile`, `tests.rs:15351`).

### D8. The channel: request, dialog, backend (decided: outcome A, by 0.2/0.4 and the live creation 2.2/2.3)

The facts known before any run are in `research.md` R2; the unknowns in R5. The design was written for **outcome A** and the table says what would have changed otherwise; 2.2 confirmed A ("Live result" below).

- **Request.** A new `ManageRequest::CreateChannel { title }` (not a `channel: bool` on `CreateChat`: a channel with participants stays unrepresentable until observed). Wire method `create_chat` (so `MANAGE_METHODS` and the "disjoint from the allowlist" tests are unchanged), body `{"name": title, "description": "", "permissions": {"users": []}, "group_refs": [], "department_refs": [], "channel": true, "is_public": <Q2>}` in the flag-on form `CreateChat` uses. `<Q2>` is what the web client's channel path sends (0.2); provisionally `true`, the value its wizard starts with (CM D4). Tests pin the exact body, that the method is `create_chat`, and that a `CreateChat` body still has `channel: false`.
- **Dialog (`Mode::Channel`).** Heading «Новый канал»; the title field (placeholder «Название канала», limit `MAX_CHAT_TITLE`, same `title_ok`); a one-line access note under it stating what the request will send («Публичный канал» or the wording 2.2 justifies; Q2, O2); no search field, no list, no participants, no description; «Отмена» / «Создать»; the same notices (`Sending`, `Failed`, `Unknown`, `Unverified`). «Создать» is enabled for `title_ok` and no creation in flight (`can_create_channel`). Enter in the title field never creates (the field is single-line and Enter is not handled, as in the group variant).
- **Backend and engine.** `Backend::create_channel(title) -> Result<Option<ChatId>, CreateError>`; `YandexBackend::create_channel` = `creation_guard` first (`KIND = "create_chat"`, the same log line), then `channel_request_check` (blank or over-long title is a permanent `Rejected`, nothing sent), then `Client::create_channel`; the log line carries the kind and the outcome, never the title. `Command::CreateChannel { title }` → `Creation::Channel`, handled like `Creation::Group`: one at a time, refused offline without a request, success refreshes the list and emits `ChatCreated` with the reply's id; `Unknown` refreshes and ends `CreationFailed { unknown: true }` or `CreationUnverified`; no person to look for in the list, so nothing is "opened after all". `ChatStore::create_channel(title)` = `start_creation(Command::CreateChannel { title }, None)`; the created channel is selected when the list holds the id the reply named, a reply without an id selects nothing and the dialog says it will appear in the list (`new_chat_created(unopened)`), exactly as for a group.

| Outcome of 0.2 and 2.2 | What changes |
|---|---|
| **A** (default; **the result of 2.2, decided by 2.3**): the server accepts `channel: true` with no users | as written above |
| **B**: it requires at least one user, or the web wizard asks for people for a channel | the user decides (O1): either the channel dialog gets the group's people picker (`CreateChannel { title, users }`, spec "Channel" rewritten by task 2.3 before any UI) or the feature is dropped (5.2) |
| **C**: the account may not create channels (org rights, a server refusal of `channel: true`) | unit C is split off (5.2); the research stays in the follow-up change |
| **A, with `is_public` choosable** | the default is the user's answer to O2; the dialog still states the value, no control is added |

**Static result (0.2, 0.4; `research-channel.md` R6, bundle telemessenger 3.7.4, read 2026-11-30; no account was touched).** The evidence points to **row A**:
- The web client's channel body is the group's body with `channel: true`, nothing else channel-only: `{name, description, permissions: {users}, group_refs: [], department_refs: [], channel: true, is_public: true}` (flag-on form; `enableImprovementsFederations` is `true` on the page today). With no member picked `users` is `[]`: exactly the body above. `is_public` starts as `true` and no control in the wizard or in the info panel changes it for a channel. **The body of D8 is fixed as written: `users: []`, `description: ""`, `is_public: true`.**
- The wizard's second step offers people (users, groups, departments) for a channel, but «Создать канал» is enabled with none and `onCreate` does not check: the offer is **optional**, so row B's "the wizard asks for people" is read as "requires", and is not met. The people step is therefore a feature the app leaves out, not a precondition (O1 is an information item for the user, not a block; the server's acceptance of an empty list is still 2.2's).
- The web wizard also has an optional description (500 characters) and an optional avatar; v1 omits both (O7; the avatar needs a separate `upload_avatar` call). The name is sent raw by the web; the app sends the trimmed title (`title_ok` already rejects a blank one).
- Access: the web wizard shows no access wording at all. Its dictionary holds `channel.public_channel` «Публичный канал» and `channel.public_info` «Публичные каналы могут попасть в блоки рекомендаций Мессенджера, и их сможет найти каждый. Сообщения в них модерируются по правилам сервиса.», but **no code of the bundle uses them** (the info panel has no switch for a channel either). So the meaning of `is_public: true` for a channel is not shown by code. **Provisional (the user confirms, O2/O3): the access line for `is_public: true` is «Публичный канал» (the web client's own string)**, stated next to the title; O2 asks the user to confirm the value and the wording at the approval of 2.2 (O3). The app never sends `false` in v1; whether the server accepts `false` is unobserved, and 2.2 sends only the value the web client sends.
- Create right: no channel-specific right in the client; the single «new chat» entry is gated by `CAN_CREATE_CHAT` (bit 0 of the organisation's `Rights`) only for guests of a non-default organisation; the account's fixture holds `Rights: 3` and a group was created live. Row C is not indicated; 2.2 decides.
- Differences the code cannot settle, left to 2.2: the reply's shape (the bundle reads `{errors, chat}`, a live group answered `data.chat_id`; the parser takes both), the creator's role (the web sets `ADMIN` itself), and whether a channel made without the web client's `X-Ya-Organization-Id` header is org-less like the live group.

**Live result (2.2, 2.3; `research-channel.md` R8, run 2026-11-30, one real `bt-probe create-channel`).** The outcome is **A**; rows B and C are not met, and nothing of D8's text changes:
- **Accepted.** `channel: true`, `users: []`, `group_refs: []`, `department_refs: []`, `is_public: true`, no organisation header: HTTP 200, `status: ok`, no `errors`. The body of D8 is confirmed as written; an empty people list is accepted, so `CreateChannel { title }` stays without `users` (row B not met, O1 closed). No rule refused the account (row C not met).
- **Reply.** `data.chat_id` in namespace 1 (`1/0/<uuid>`), `data.channel: true`, `public: true`, an `invite_hash`, `role: admin`, `members_count: 1`, `rights` that include `write`; no `errors`, no `is_public`, no `organization_ids`. The id sits where a group's reply carries it, so `parse_created_chat`, `Client::create_channel` and the engine path need no change, and the "reply names no chat" case (spec scenario "The reply names no channel") remains a defensive path, not the expected one. The sanitised reply is `tests/fixtures/live-create-channel.json` (`live_create_channel_fixture`): 3.2 scripts it as the one reply shape.
- **The list.** The first read, about a minute after the reply, held the channel (kind `Channel`, newest row, no `OrganizationIds`). How soon it appears is not observed, so the engine keeps the group rule: refresh after the reply, select the id once the list holds it.
- **Access.** `is_public: true` yielded a public channel with an invite link at once: «Публичный канал» states what the request produces. `false` was never sent and stays unobserved; the app never sends it (v1). The default stays `true`; the user may overturn it (O2).
- **The creator.** Admin; `bt-probe members` worked for them; history holds one `System { ChatCreatedInfo }` row without text, which the app's history already has a kind for. Nothing to add for any of it. That the creator may post rests on `write` in `rights` and was not tried; it is not part of creating a channel (non-goal).
- **Unverified, none blocks 3.x:** `is_public: false`, the list latency in seconds, the creator's first post, the «Внешние чаты» placement, the organisation `Rights`.

### D9. Live verification and the write guard

`creation_guard` refuses **every** creation while `BT_WRITE_ONLY_CHAT` is set, because the variable limits writes to one existing chat and a chat that does not exist yet cannot be named (`research.md` R2; README line 83). That is kept: no new switch, no "allow creation of kind X" variable (a second knob is one more thing to forget). It has two consequences, both written into the tasks:

1. **A live creation runs with the variable unset**, for that one command only, with the user's explicit approval of the target title and of the run (DEPENDENCIES rule 5, `[approval]`); every other live task of this change runs with it set to an id that matches no chat, as `fix-ui-nits` 4.2 did.
2. **One real creation, through the probe.** `bt-probe create-channel <title> --confirm-create` (task 2.2) with the variable unset for exactly that command is the **only** real creation of this change: no read marker, no other write, one request, never retried; it fixes the payload, the reply shape, the id's namespace and what the account's own list and member read show afterwards, and its sanitised reply becomes a fixture. The approval request for it states the title, the command line and the `is_public` value it will send. Only after it passed is the app code written (3.1-3.3). The app is **not** used for a real creation: task 3.5 checks only the refusal path (guard set; the dialog shows the guard's reason and the log has no `create_chat` request line), and the successful in-app path is covered by the scripted tests of 3.1-3.3 running on the 2.2 fixture. The cost: the success path of the dialog is never exercised live end to end (a risk listed below); the gain: one permanent channel on the account instead of two. The channel is a visible, permanent object of the user's account until the user leaves it in the web client; the throwaway title is the user's to choose.

The probe's own `creation_guard` and the README line already cover `create-chat`; `create-channel` calls the same function first (tested like `creation_is_refused_whenever_a_limit_is_set`).

### D10. Units, files, order

- **Unit M** (tasks 1.1, 1.2, 1.4-1.6; 1.3 is separate, below), branch `menu/m`: `desktop.rs`, `info_panel.rs` (one call), `new_chat.rs`, `tests.rs`. It merges as a unit (inside it, 1.1 alone would leave group creation unreachable between tasks, so the tasks merge into `integ/move-create-actions-to-menu` and the unit into `main`). **It needs no research and no live write**; its live part is a read-only app check (1.5).
- **Task 1.3 (Escape)** touches `desktop/composer.rs` and `tests.rs`; it does **not** block 1.4-1.6 (M ships without it) and, because of `tests.rs`, it is serialised with 3.3 (whichever starts second waits for the other's merge). The delta publishes its requirement, so 5.1 waits for 1.3, or for the user dropping it (O6), in which case 5.1 removes the requirement "The sidebar menu closes without a choice" from the delta first.
- **Unit C** (research 0.x, 2.1 alone on `main`, 2.2 live, 3.1-3.3 as one unit): `manage.rs`, `client.rs`, `bin/bt-probe.rs`, `tests/wire_fixtures.rs`, chat-core `backend.rs` / `client.rs` / `model.rs` / `fixtures.rs`, desktop `store.rs`, `yandex_backend.rs`, `new_chat.rs`, `desktop.rs`, `tests.rs`. Its desktop tasks depend on unit M merged (same files, rule 1). 2.1 touches no file of M and may merge before M.
- `openspec/changes/DEPENDENCIES.md` is not edited by this proposal commit: the Integrator adds the section for this change when the proposal is merged (as for the earlier changes) and writes every merge hash into it (1.6, 3.6, 5.1). Overlap with other work: none in-flight in that file on 2026-11-30 for the files of M; a session working on CM follow-ups was running when this was written and its files were not visible, so the check is repeated when 1.1 starts.

## Risks / Trade-offs

- [The menu is one more click away than the header button was] → asked for by the user; the entries are the first things in the menu.
- [Escape and a click outside: the menu is dismissable by Escape only] → deliberate (D5); the click-outside layer is a window-wide swallowed click and is offered as O6, not built by default.
- [About twenty test sites name the removed button, the tabs or `open_new_chat`, and a few more the menu (research R4)] → every one is migrated by a named task (1.1, 1.2), each task red first; a test that passed before and fails after for another reason is a defect of the task, not rewritten.
- [Unit M cannot be checked against the server because it sends nothing new] → by design; its live part is a read-only look (1.5) with `BT_WRITE_ONLY_CHAT` set to an id matching no chat.
- [The channel path was unobserved: payload, reply, rights] → observed once by 2.2 (outcome A, D8 "Live result"); the app code is written against the fixture; the fallback is the split (5.2) only if 3.x fails for another reason.
- [A real channel is created on the user's account and the app cannot delete it] → one probe run, approved, throwaway title, the user leaves the channel in the web client (research R1 says the last subscriber leaving deletes it).
- [The successful in-app creation is never run live] → scripted tests on the real 2.2 fixture cover the engine, the backend and the dialog; 3.5 proves the guard path live; accepted to avoid a second permanent channel (D9).
- [`is_public: true` makes the channel public with an invite link (R8)] → the dialog states it (spec "The channel's access is stated"); the user may choose the other value (O2); `false` is not guessed.

## Migration Plan

Additive for data: no schema, cache or wire change in unit M; unit C adds one request shape. Rollback is reverting the merge. The header button's selector `new-chat-button` and the tab selectors disappear; nothing outside `tests.rs` uses them (grep, research R4).

## Open Questions

Numbered as in `proposal.md` (same numbers, same meaning).

- **O1** Channel participants: **closed by 2.2/2.3** (the server accepts an empty list; the dialog offers no people; a later change may add them).
- **O2** Public or private by default for a channel, and the wording of the access line (D8): `true` was observed to produce a public channel with an invite link; default `true`, line «Публичный канал»; the user may overturn it.
- **O3** Approval of the one live creation (2.2): **done** (the run was made with the title and the `is_public` value approved).
- **O4** The «+» menu of the mockup (calls, folder; other mockup entries): not built here.
- **O5** Whether the user wants the tabs kept (D3).
- **O6** Menu dismissal: Escape (default) and, only if wanted, also a click outside (D5, task 1.3b).
- **O7** Channel description: omitted in v1 (D8).
