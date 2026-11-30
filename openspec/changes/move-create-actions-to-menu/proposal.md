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
- The menu closes on Escape and on a click outside it (it closes on neither today, D5).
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

- `chat-list`: the requirement "New chat entry point" is renamed «Creation entries in the sidebar menu» and rewritten (the three entries in the «≡» menu, in order, online only, no button beside the search field); one requirement added: the menu closes on Escape and on a click outside.
- `chat-creation`: "Explicit confirmation before creating" says "groups and channels"; requirements added: the dialog opens in the variant of the entry and keeps it (no switching); a channel needs a non-blank title and nothing else; the dialog states the channel's access before «Создать»; a channel's creation follows the group rules for an unknown or unnamed result.

## Impact

- `crates/desktop/src/desktop.rs`: header (button deleted), the menu panel and its catcher, `open_new_chat(mode, person)`, `set_new_chat_mode` deleted, the menu's Escape arm in `dismiss` (`desktop/composer.rs`, one arm); unit C adds the `Channel` entry, `create_channel` handling.
- `crates/desktop/src/new_chat.rs`: tabs deleted, `Mode` kept (`Private`, `Group`; unit C adds `Channel`), the heading per variant, `NewChat::new(mode)`, the focus per variant.
- `crates/desktop/src/tests.rs`: migrated sections (the menu, the dialog, the group variant) and new ones; about twenty test sites name the removed button, the tabs or `open_new_chat` (research R4).
- Unit C only: `crates/yandex-proto/src/manage.rs`, `client.rs`, `bin/bt-probe.rs`, `tests/wire_fixtures.rs` and a sanitised live fixture; `crates/chat-core/src/backend.rs`, `client.rs`, `model.rs`, `fixtures.rs` (a command, a backend method, an engine path); `crates/desktop/src/store.rs`, `yandex_backend.rs`; `README.md` (the probe line).
- **File overlaps** (design D10, tasks "Precondition"): `desktop.rs`, `new_chat.rs`, `tests.rs` are the three files every unit M task edits. `DEPENDENCIES.md` (2026-11-30) lists no in-flight task holding them (the only open change, XP, has no code task left); the check is repeated when M starts. Unit C's desktop tasks wait for M's merge (rule 1).
- No change to the allowlist (`ALLOWED_METHODS`) or to `MANAGE_METHODS` (`create_chat` is already in it).

## Non-goals

- **Channel management** after creation (description, avatar, administrators, invite link, leave, delete): not representable in `ManageRequest` and stays so. A throwaway channel of the live check is removed by the user in the web client (research R1).
- **A channel description or avatar field**: the web client sends `description: ""` when nothing is typed; the dialog offers none (D8).
- **A people picker for channels**: the official flow adds subscribers by link (research R1). If the server turns out to need one, that is a new decision (open question O1), not an assumption of this change.
- **Posting to a channel**: whether the composer lets the creator write in a channel is not examined (research R2); not part of creating one.
- **The «+» button of the mockup** and its other entries (calls, folder): not built; the mockup `5-menus.svg` is not edited (open question O4).
- **Keyboard navigation inside the menu** (arrow keys, mnemonics): the menu is as pointer-only as it is today; Escape closes it (D5).
- **Renaming "account menu"** in `chat-members` and `user-card`: those specs call the «≡» menu "the account menu"; it stays the same menu and their wording is left alone (design D7).
- Any change to private-chat or group creation behaviour, the write guard, or the chat list.

## Follow-ups

- `add-channel-creation`, if unit C is split off (task 5.2): it takes `research.md` R1, R2, R5, design D8-D9, tasks 0.2-0.4 and 2.x-4.x as they stand.
- Whether the creator of a channel can post and read its members (research Q5), once a channel exists.
- The «+» menu of the mockup (calls, folder), if the user wants it.

## Decisions on the Open Questions

Decided here, with the reason; the user may overturn any of them (they are repeated as questions O1-O7 in the report).

1. **Order and separator.** «Новый чат», «Новая группа», «Новый канал», separator, «Профиль», «Выйти из аккаунта». Why: the user's order, the mockup's order (R3), the usual convention that "do something new" entries come before account entries. One separator, between the creation group and the account group; none before «Выйти» (not asked, not there today).
2. **Mode tabs: remove.** Why: two controls for one choice drift apart, a third tab «Канал» would show an unverified feature, and each entry now states its intent. Cost: a user who opened the wrong entry closes the dialog and uses another one (two clicks), and what was typed in one variant is not carried to another (today it is kept across tab switches). Alternative kept open in design D3.
3. **Offline: disabled, not hidden, same rule.** Why: a menu whose entries come and go with the connection moves under the pointer; the rule is the one the header button has (`new_chat_available`, online only).
4. **Escape and click outside close the menu.** Why: the menu now holds the primary actions; one that cannot be dismissed without choosing is worse than the account-only menu was.
5. **One change, two units.** Why: the menu move is small and certain, the channel is gated on the real server; separate merge units with their own gates let M ship alone, and the split into `add-channel-creation` is written down in advance (task 5.2) so a stuck gate does not block the archive of M.
6. **Channel without people, without description, access as the web wizard sends it, stated in the dialog.** Why: R1, R2. Provisional until 0.2 and 2.2; the spec delta is written for outcome A and task 2.3 rewrites it if the outcome is B (design D8).
7. **Live creation under an unset `BT_WRITE_ONLY_CHAT`, probe first, two writes, each approved.** Why: the guard cannot name a chat that does not exist (R2); the probe sends no read marker, the app run exercises the whole path (design D9).
