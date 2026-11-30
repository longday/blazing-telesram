# Proposal

## Why

The user showed the official web client's chat panel «Информация о чате» (2026-11-30) and asked that whatever the app lacks be described in tasks. Compared with it (`research.md` R1, rows 1-7) the app's panel (`info_panel.rs`) is only a member list under a title:

- no chat avatar in the header (`info_panel.rs:274-297`);
- the member list **is** the panel; the web client has a row «Участники» with the count that opens the list (`:228-259`);
- none of the three action buttons: **«Звук»** (mute the chat), **«Настройки»** (edit the chat's name and description) and **«Выйти»** (leave). The app only reads the mute flag (`ChatSummary.muted`, `model.rs:85`) and has no write for any of the three; the spec forbids them (`chat-members` «Viewing changes nothing»).

The three rows of the panel that open lists of messages («Поиск в чате», «Медиа, файлы и ссылки», «Важные сообщения») are the subject of the sibling change `add-chat-content-lists`; the person card's gaps are the subject of `add-user-card-actions`.

## What Changes

Four units, so that the part that needs no server knowledge ships first and each write ships only after the real server has shown what it accepts:

**Unit P: layout, read-only, no new request.**
- The panel's header shows the chat's avatar (or initials) beside the title; the kind line stays under the title.
- A group's panel opens on a first view that holds the row «Участники N ›». Choosing it opens the existing member list (rows, states, paging rules and «Написать» unchanged) inside the panel, with a «‹» control that returns to the first view. `N` is shown only from a loaded list: the number loaded, with «+» when the paging bound was hit; nothing while loading, failed or offline (no stale number).
- A private chat's panel is unchanged (the partner row, no member request).
- The first view has room for further rows; the rows of `add-chat-content-lists` and the tiles of units S, L, E are added by their own units (no placeholder, no disabled stub is drawn for a feature that does not exist, DEPENDENCIES rule 2).

**Unit S: «Звук» (gated).** A tile that shows whether notifications of the chat are on and switches them. One write request, fixed by research and one live check on a throwaway group before any app code is written. The result follows what the server confirms; the chat list's «🔇» marker and the badge rules follow the same flag as today.

**Unit L: «Выйти» (gated; takes the first slice of #64).** A tile, shown only when the server's rights say the account may leave; an explicit confirmation names the chat; one `leave` request; the chat leaves the list once the server says it is gone. No retry; a version conflict re-reads the chat state and asks again.

**Unit E: «Настройки» (gated).** A tile, shown only when the rights allow, that opens a small dialog to change the chat's **title** and **description** (title ≤ 250 and description ≤ 500 characters, the web client's limits). The avatar upload is out (open question O3).

The units merge in the order P, S, E, L. All writes of units S, E, L go through the same developer guard as a message: `BT_WRITE_ONLY_CHAT` set to another chat refuses them without a request (design D6).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `chat-members`: «Chat info panel» rewritten (avatar in the header, the «Участники» row and the list view with a way back); «Viewing changes nothing» narrowed to name the three allowed writes; requirements added: «Participants row», «Sound toggle», «Leaving a chat», «Chat settings».

## Impact

- Unit P: `crates/desktop/src/info_panel.rs` (header, first view, count text, back control), `crates/desktop/src/desktop.rs` (the panel's view state next to `toggle_info`, reset on chat change and close), `crates/desktop/src/tests.rs` (a new section; the existing info-panel sections keep their selectors, `info-members`, `info-count`, `info-partial` now live in the list view).
- Units S, L, E (after research): `crates/yandex-proto/src/manage.rs` or `write.rs` (which one is decided by 0.2, 0.4, 0.5), `client.rs`, `bin/bt-probe.rs`, `tests/probe_write_guard.rs`, `tests/wire_fixtures.rs`, sanitised live fixtures; `crates/chat-core/src/backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`; `crates/desktop/src/store.rs`, `yandex_backend.rs`, `info_panel.rs`, `desktop.rs`, `tests.rs`; `README.md` (probe lines). The allowlists and their exact-list tests grow only by the methods implemented, and each addition is made on purpose.
- **File overlaps** (tasks "Precondition"): `desktop.rs`, `info_panel.rs`, `tests.rs` are also edited by `move-create-actions-to-menu` (unit M merged on `main`; its unit C, active when this was written, holds `backend.rs`, `client.rs`, `model.rs`, `fixtures.rs`, `store.rs`, `manage.rs`, `bin/bt-probe.rs`). Unit P starts when no active claim holds `info_panel.rs`, `desktop.rs` or `tests.rs`; units S, L, E wait for the MENU unit C merge. This proposal does not edit `DEPENDENCIES.md`: the Integrator adds the section when it is merged.

## Non-goals

- A modal in place of the right-hand column (D1).
- **Adding, removing or promoting members, roles, invite links** (the rest of #64) and the chat's avatar upload.
- «Поиск в чате», «Медиа, файлы и ссылки», «Важные сообщения»: `add-chat-content-lists`.
- Per-chat notification rules beyond on/off, sound settings, themes (#49).
- Pin or mark-important writes (#62, #63), «Mark as unread» (#38), clearing or hiding a chat.
- Calls (#48) and the person card (`add-user-card-actions`).

## Follow-ups

- If a unit's live check is refused or the server refuses the write from this account, that unit is split off into its own change (`add-chat-mute`, `add-chat-leave`, `add-chat-settings`) with its research, and the others go on and are archived by task 5.1 when they are done (task 5.2 archives nothing).
- #71 (push on a mute change) is partly answered by 0.3.

## Decisions

Decided here, with the reason; the user may overturn any of them (see Open Questions).

1. **Column, not modal.** Why: the app's other side panels are columns, the timeline stays visible and keeps its scroll, nothing in the screenshots needs a modal. Cost: the web client's titled popup look is not copied.
2. **«Участники» is a row that opens a view inside the panel.** Why: it is the web client's structure, it makes room for the other rows without making the list scroll under them, and it keeps the existing list code. The list view is the old panel body, so no member behaviour changes.
3. **The count comes only from the loaded list.** Why: the server sends no total (spec `chat-members`, «Partial lists are never shown as complete»); the row would otherwise show a number the app cannot stand behind.
4. **Writes after research, one at a time.** Why: none of the three wire forms is known (research R2.4); the rule of the creation changes applies: a unit's app code starts after its live check passed.
5. **Disposable groups, one per target that a write destroys.** Why: no real conversation is touched. The user creates them in the web client (no app write) and approves each write by naming the group: G1 takes the sound and settings writes, G2 and G3 take the two leaves (leaving removes the target, so the probe's leave and the app's leave need separate groups, or a re-add by the user in the web client between them). «Выйти» runs last.
6. **The tile is absent, not disabled, when the rights do not allow it.** Why: the web client does the same (`canOpenSettings`, `canLeaveChat`); a disabled tile invites a click that can only fail. Offline, the tiles are drawn disabled, as the creation entries are (the connection returns without the layout moving).

## Open Questions

For the user; the same numbers are used in `design.md`.

- **O1** Column or modal (D1)? Default: column.
- **O2** «Звук»: on/off only (default), or also a duration («на час», «на день»)? The web client's panel has only the toggle.
- **O3** «Настройки» without the avatar upload (default). The upload is an HTTP multipart request with a file picker the app does not have; wanted later?
- **O4** Should a channel's panel get «Выйти» worded «Отписаться» (the web client's word)? Default: yes, same unit.
- **O5** May the live checks use disposable groups created in the web client (default: three, G1-G3 of `tasks.md`; or one group that the user re-adds the account to between the two leaves), or should the app create them (a write the user approves too)?
