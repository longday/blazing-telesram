# Proposal

## Why

The user asked (2026-11-30): «Новый чат, новая группа, новый канал нужно убрать в меню слева» — the creation actions belong in the menu on the left, the one the «≡» button opens.

Today they are not there:

- «Новый чат» is a text button in the sidebar header between the search field and the log button (`desktop.rs:1381-1403`); it opens the dialog, whose two tabs «Личный чат» / «Группа» (`new_chat.rs:532-561`) pick private or group.
- The «≡» menu (`desktop.rs:1505-1530`) holds only «Профиль» and «Выйти из аккаунта».
- **A channel cannot be created at all**: `ManageRequest::CreateChat` sends `channel: false` and nothing in the app builds the other value (`manage.rs:52-60`).

The official client and the project's own mockup keep the three actions together behind one control, in the order chat, group, channel (`docs/mockups/5-menus.svg`; research R3). The header button is also the only place that makes the search field narrower for an action used a few times a month.

## What Changes

Two units, so that the part that is certain ships without waiting for the part that needs the real server:

**Unit M — the menu move (private chat and group), no new request.**
- The «≡» menu lists, from the top: «Новый чат», «Новая группа», a separator, «Профиль», «Выйти из аккаунта» (unit C adds «Новый канал» after «Новая группа»). The header button «Новый чат» is deleted; the search field takes its width.
- Each creation entry closes the menu and opens the dialog **directly in its variant**. The variant is fixed for the dialog's life: the mode tabs are removed, the heading names the variant («Новый чат», «Новая группа»), the first field of the variant has the focus (design D3).
- The creation entries are enabled exactly as the header button is today: only while the client is online; offline they stay in the menu, drawn disabled, and do nothing (D4). «Профиль» and «Выйти из аккаунта» are unchanged.
- **Escape closes the menu** (it does not today, D5; task 1.3, separate from the move and not blocking its merge). A click outside is **not** added unless the user wants it (open question O6).
- No change to what the dialog creates, to the requests, the engine, the store, the wire or the write guard.

**Unit C — «Новый канал» (new feature, gated).**
- A third creation entry and a third dialog variant: a title, a «Создать» button, no people and no description (design D8, outcome A; the form is fixed by research 0.2 and the live check 2.2 before any UI is written).
- `ManageRequest` can express `create_chat` with `channel: true` (`manage.rs`), `bt-probe create-channel <title> --confirm-create` exercises it, and **one** real creation on the live account, with the user's approval, fixes the payload, the reply shape and the id of a channel (task 2.2). The app side (command, backend method, store, dialog) starts only after that check passed (the gate of `add-chat-members-and-creation` D4, applied the same way).
- The write guard is not changed: `BT_WRITE_ONLY_CHAT` set refuses every creation, a channel included; a live creation therefore runs with it unset, for that one run, with the user's approval (D9).
- If the live check is refused, never approved, or the server refuses a channel from this account, unit C is split off into a follow-up change `add-channel-creation` with its research, and unit M is archived alone (task 5.2); nothing of unit C reaches `main` before the check.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `chat-list`: the requirement "New chat entry point" is renamed «Creation entries in the sidebar menu» and rewritten (the three entries in the «≡» menu, in order, online only, no button beside the search field); one requirement added: the menu closes on Escape, on a second press of «≡» and on choosing an entry.
- `chat-creation`: "Explicit confirmation before creating" says "groups and channels"; "Participants come from known people" says the channel variant offers no people; requirements added: the dialog opens in the variant of the entry and keeps it (no switching); a channel needs a non-blank title and nothing else; the dialog states the channel's access before «Создать»; a channel's creation follows the group rules for an unknown or unnamed result. The Purpose line is updated by hand at archive (design D6).

## Impact

- `crates/desktop/src/desktop.rs`: header (button deleted), the menu panel, `open_new_chat(mode, person)`, `set_new_chat_mode` deleted; `crates/desktop/src/desktop/composer.rs`: the menu's Escape arm in `dismiss` (task 1.3, one arm); `crates/desktop/src/info_panel.rs`: the «Написать» call (`:158`) takes the mode; unit C adds the `Channel` entry, `create_channel` handling.
- `crates/desktop/src/new_chat.rs`: tabs deleted, `Mode` kept (`Private`, `Group`; unit C adds `Channel`), the heading per variant, `NewChat::new(mode)`, the focus per variant, the doc comment of `render` (`:288`, lists the tab selectors).
- `crates/desktop/src/tests.rs`: migrated sections (the menu, the dialog, the group variant) and new ones; about twenty test sites name the removed button, the tabs or `open_new_chat` (research R4).
- Unit C only: `crates/yandex-proto/src/manage.rs`, `client.rs`, `bin/bt-probe.rs`, `tests/wire_fixtures.rs` and a sanitised live fixture; `crates/chat-core/src/backend.rs`, `client.rs`, `model.rs`, `fixtures.rs` (a command, a backend method, an engine path); `crates/desktop/src/store.rs`, `yandex_backend.rs`; `README.md` (the probe line).
- **File overlaps** (design D10, tasks "Precondition"): `desktop.rs`, `info_panel.rs`, `new_chat.rs`, `tests.rs` are edited by the unit M tasks, and 1.3 adds `composer.rs`. `DEPENDENCIES.md` (2026-11-30) lists no in-flight task holding them (the only open change, XP, has no code task left); the check is repeated when M starts. Unit C's desktop tasks wait for M's merge (rule 1). This proposal does not edit `DEPENDENCIES.md`: the Integrator adds the section at the proposal's merge.
- No change to the allowlist (`ALLOWED_METHODS`) or to `MANAGE_METHODS` (`create_chat` is already in it).

## Non-goals

- **Channel management** after creation (description, avatar, administrators, invite link, leave, delete): not representable in `ManageRequest` and stays so. A throwaway channel of the live check is removed by the user in the web client (research R1).
- **A channel description or avatar field**: the web client sends `description: ""` when nothing is typed; the dialog offers none (D8).
- **A people picker for channels**: the official flow adds subscribers by link (research R1). If the server turns out to need one, that is a new decision (open question O1), not an assumption of this change.
- **Posting to a channel**: whether the composer lets the creator write in a channel is not examined (research R2); not part of creating one.
- **The «+» button of the mockup** and its other entries (calls, folder): not built; the mockup `5-menus.svg` is not edited (open question O4).
- **Keyboard navigation inside the menu** (arrow keys, mnemonics): the menu is as pointer-only as it is today; Escape closes it (D5). **Closing on a click outside** is not built by default (O6).
- **Renaming "account menu"** in `chat-members` and `user-card`: those specs call the «≡» menu "the account menu"; it stays the same menu and their wording is left alone (design D7).
- Any change to private-chat or group creation behaviour, the write guard, or the chat list.

## Follow-ups

- `add-channel-creation`, if unit C is split off (task 5.2): it takes `research.md` R1, R2, R5, `research-channel.md`, design D8-D9, tasks 0.2-0.4, 2.x and 3.x as they stand.
- Whether the creator of a channel can post and read its members (research Q5), once a channel exists.
- The «+» menu of the mockup (calls, folder), if the user wants it.

## Decisions

Decided here, with the reason; the user may overturn any of them (see Open Questions).

1. **Order and separator.** «Новый чат», «Новая группа», «Новый канал», separator, «Профиль», «Выйти из аккаунта». Why: the user's order, the mockup's order (R3), the usual convention that "do something new" entries come before account entries. One separator, between the creation group and the account group; none before «Выйти» (not asked, not there today).
2. **Mode tabs: remove.** Why: two controls for one choice drift apart, a third tab «Канал» would show an unverified feature, and each entry now states its intent. Cost: a user who opened the wrong entry closes the dialog and uses another one (two clicks), and what was typed in one variant is not carried to another (today it is kept across tab switches). Alternative kept open in design D3 (O5).
3. **Offline: disabled, not hidden, same rule.** Why: a menu whose entries come and go with the connection moves under the pointer; the rule is the one the header button has (`new_chat_available`, online only).
4. **Escape closes the menu; a click outside does not (yet).** Why: the menu now holds the primary actions and Escape is the one dismissal every other popup has; a click-outside layer swallows the first click window-wide, so it waits for the user's answer (O6). Task 1.3 is separate and does not block the merge of the move.
5. **One change, two units.** Why: the menu move is small and certain, the channel is gated on the real server; separate merge units with their own gates let M ship alone, and the split into `add-channel-creation` is written down in advance (task 5.2) so a stuck gate does not block the archive of M.
6. **Channel without people, without description, access as the web wizard sends it, stated in the dialog.** Why: R1, R2. Provisional until 0.2 and 2.2; the spec delta is written for outcome A and task 2.3 rewrites it if the outcome is B (design D8).
7. **One live creation, through the probe, under an unset `BT_WRITE_ONLY_CHAT` for that one command.** Why: the guard cannot name a chat that does not exist (R2) and gets no new switch; the probe sends no read marker. The app is not used for a real creation: 3.5 checks the refusal with the guard set, and the success path is covered by scripted tests on the 2.2 fixture (design D9).

## Open Questions

For the user; the same numbers are used in `design.md`.

- **O1** Does a channel need people (server requires at least one)? 0.2 (static): the web wizard offers an **optional** people step for a channel and creates with none, so the app's no-people dialog matches the web's own default path; asked of the user only if 2.2 shows the server refuses an empty list (outcome B), or if the user wants subscribers added at creation (a later change).
- **O2** Public or private channel by default, and the wording of the access line. 0.2/0.4: what the web wizard sends (`is_public: true`; no control changes it), stated in the dialog as «Публичный канал» (the web client's own string, which the bundle defines and does not display; what the service does for a public channel is unverified). The user confirms the value and the wording together with O3; the app never sends `false` in v1.
- **O3** Approval of the one live creation (2.2): the throwaway title and the `is_public` value in the approval request; the user leaves the channel in the web client afterwards.
- **O4** The mockup puts the entries behind a «+» button; this change follows «≡» and does not edit the mockup. Other mockup entries (calls, folder) are not built.
- **O5** Tabs removed (switching a variant = close and choose again; typed data is not carried); keep them instead?
- **O6** Menu dismissal: Escape only (default), or also a click outside the menu (swallows the click that closes it)?
- **O7** Channel description omitted in v1; wanted?
