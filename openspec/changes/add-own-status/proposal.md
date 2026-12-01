# Proposal

## Why

The user showed the official web client's own-status selector and asked that, where the app lacks it, it be described in tasks (2026-11-30). The selector opens from a pill «● В сети» in the sidebar header: «В сети», «Нет на месте», «Отвечу позже», «Не беспокоить» (the last three with a submenu), «На встрече», the account's own emoji statuses and «Создать статус».

The app has none of it (`research.md` R1, 15 elements checked):

- The sidebar header is `[≡] [search] [🐞]`; there is no status control and nothing that says what the account's status is. The only indicator in the sidebar is the connection banner.
- The status is read in one place only: `whoami`'s custom status **text**, shown read-only in the profile when the profile is opened. Availability, the duration and the emoji are not parsed, and nothing follows the status live.
- Changing a status is **forbidden by the spec**: `message-sending` says the client «SHALL NOT send presence heartbeats or status changes», and the write set (`write.rs`) has four `ClientMessage` variants, none of them a status.
- Open issue #65 «Edit the profile and status» asks for the research and a proposal and has none; open issue #43 covers *other people's* status and presence and is not touched here.

The research needed to write this down was possible without the account: the public web client contains the whole status path (`research.md` R2-R5). **A status is one `push` carrying `ClientMessage.UserStatus {Availability, NotificationMode, Duration, CustomStatus}`**, so the wire method is already in the write set; what is new is one more variant, a read of the account's own status, and a write that other people see.

## What Changes

Three units, so that what is certain ships without waiting for what needs more research or an approval:

**Unit S, the status (certain).**
- A status control in the sidebar header showing the account's current status (a dot of the availability, its name; the custom emoji and text when one is set). Choosing it opens a menu with the four availabilities «В сети», «Нет на месте», «Отвечу позже», «Не беспокоить»; the last three open a duration choice (30 минут, 1 час, 4 часа, До конца дня, Пока не сменю). «Не беспокоить» also turns the account's notifications off (`NotificationMode` `DISABLED`), as the web client does (R2).
- The status is **read at start-up and after every reconnect** (`whoami`), **follows the server live** (own-guid `subscribe` and the pushed `UserStatus`, so a change from another device shows) and **expires on the client** when its duration has run out.
- The first **status write** of the app: one `push` per user choice, never automatic, never retried, refused offline and refused while `BT_WRITE_ONLY_CHAT` is set (design D4).
- `message-sending` «Writes only from user actions» is modified: a status change is allowed **as the user's own choice**; presence heartbeats stay forbidden, and no automatic status exists (no «away» by idle, no «на встрече»).

**Unit P, saved statuses, read and apply (needs research 0.3).**
- The account's saved statuses (the bucket `custom_user_statuses`, at most 5; the screenshot's emoji rows) are read with the registry's `get_buckets` and listed under the four availabilities; choosing one with a duration sets it. Applying a saved status writes **nothing but the status** (the web client also reorders the bucket by recency; the app does not, design D7).

**Unit E, create, change and remove a saved status (gated; may be split off).**
- «Создать статус» (emoji, text of at most 75 characters, a notifications switch), «Изменить» and «Удалить» on a saved status. These are `set_bucket` writes (a registry write, new to the app), need one real write on the account (task 3.2, `[approval]`) and a version-conflict rule. If the approval is refused or the live check fails, unit E is split off into a follow-up change (task 5.2), like `move-create-actions-to-menu` unit C.

**Research and gates.** Task 0.3 reads the bucket shapes (counts and key paths, never a status text); task 0.4 is the **one real status write** of the change `[approval]`: the user approves the exact status, its visibility to other people and the reset.

**Not built here** (non-goals below): «На встрече» (a call-time setting), others' statuses and presence (#43), the account's own presence heartbeat, the home button, the «+» button.

## Capabilities

### New Capabilities

- `own-status`: the status control and menu, the four availabilities and their durations, reading and following the account's own status, the confirmed (not optimistic) write, expiry, the guard and privacy rules, saved statuses (read, apply; create, change, remove in unit E).

### Modified Capabilities

- `message-sending`: «Writes only from user actions» allows a status change as a direct user choice (it is no longer forbidden); presence heartbeats stay forbidden.

`chat-members` «Current user's profile» is **not** modified: the profile view stays read-only and keeps showing the status text verbatim; the new control lives in the sidebar, so its scenario «no control that changes the name, avatar or status» stays true of the profile (design D8).

## Impact

- `crates/yandex-proto`: `write.rs` (a `ClientMessage` variant `UserStatus`, `CLIENT_MESSAGE_VARIANTS` gains it, the pinned frame test), `wire.rs` (own status parsed from `whoami`; a pushed `UserStatus` event, added with its adapter routing in `yandex_backend.rs`), `xiva.rs` (the event's log name), `request.rs` (an own-guid status `subscribe`; `get_buckets` joins `ALLOWED_METHODS`, 8 to 9, in research task 0.3, before unit S), `client.rs`, `bin/bt-probe.rs` (`status-set`, `status-watch`, `buckets`), `tests/wire_fixtures.rs` and sanitised live fixtures; unit E: `set_bucket` is a registry write in a new closed set (`bucket.rs`, with a shared mutation path in `registry.rs` and `lib.rs`, design D9).
- `crates/chat-core`: `model.rs` (`OwnStatus`), `backend.rs`, `client.rs` (a command, an event, load after online, the subscription), `fixtures.rs`.
- `crates/desktop`: `yandex_backend.rs` (the guarded write), `store.rs` (state, expiry), `desktop.rs` (the control and the menu), `tests.rs`; `docs/mockups/` is **not** edited (the mockup already draws the pill, O2).
- **File overlaps** (tasks "Precondition", lifted by 0.5): `move-create-actions-to-menu` unit C is merged into `main` (`c6d0591`) and that change is archived, so this change's app tasks no longer wait for it; rules 1 and 7 still apply, and the Integrator checks other changes' active claims and unmerged worktrees on `chat-core/client.rs`, `backend.rs`, `model.rs`, `fixtures.rs`, `store.rs`, `yandex_backend.rs`, `desktop.rs`, `new_chat.rs` and `tests.rs` when each app task starts. The protocol-only tasks touch none of those files and add no `PushEvent` variant, so the workspace compiles at every merge. This proposal does not edit `DEPENDENCIES.md`: the Integrator adds the section at the proposal's merge.
- The change adds one write the account's colleagues can see (a status shows in their client) and, in unit E, writes to the account's settings buckets. Both are `[approval]` live tasks; every other live task sets `BT_WRITE_ONLY_CHAT` to an id that matches no chat, which refuses them.
- The allowlist changes once, in research task 0.3 (`get_buckets`, a read, 8 to 9; merges before unit S); unit S adds only the own-guid `subscribe`, the existing method with another body. The exact-request tests are extended, not loosened (design D2).

## Non-goals

- **«На встрече»**: it is a settings menu (two switches stored in the `preferences` bucket) for the web client's calls, not a status (R4). The app has no calls. A GitHub issue is the follow-up (task 5.3).
- **Other people's status and presence** (the status line of a card, the dot on an avatar, the notice above a private composer): issue #43 and the user-card work; this change records the payloads (R2, R5) and sends no per-person `subscribe`.
- **The account's own presence** (heartbeats): not sent; the control says «В сети» for the chosen availability, which is **not** presence (open question O3). Issue #72 is not closed by this change.
- **The home button** (the web client's «Home hub» of calls and meetings) and **the «+» button** (open question O2): not built.
- **Editing the profile** (name, avatar) and the chat title and description of issue #65: only the status part of #65 is addressed; #65 stays open for the rest.
- **Showing the status in the chat list, in the info panel or on avatars.**
- **A vacation or absence status from the organisation's calendar** (`staff_proxy` gaps, the mockup's «В отпуске до 1 дек.» line): a different source (`add-user-profile-card` research-r2).

## Follow-ups

- Issue for «На встрече» (the two preferences), when the app has calls.
- Presence: whether the app should send `Heartbeat` (O3), after issue #72's check.
- `add-custom-status-presets`, if unit E is split off (task 5.2): it takes R3, design D7-D9, tasks 3.x as they stand.

## Decisions

Decided here, with the reason; the user may overturn any of them (see Open Questions).

1. **Confirmed, not optimistic.** The control changes when the server has acknowledged the write (the reply carries the new status's timestamp), and shows «sending» meanwhile. Why: the app caches nothing about the status, a rollback is state that has to be right in every failure, and a wrong «Не беспокоить» is worse than a short wait. The web client is optimistic (R2); the cost is a visible delay of one round trip.
2. **The same five durations as the web client.** Why: the user compares with the official client; they are the only ones the server's other clients show durations for (R2).
3. **The write is refused while `BT_WRITE_ONLY_CHAT` is set.** Why: the status has no chat to compare with, a test run on the real account must never change what colleagues see, and creation already follows this rule (design D4).
4. **No automatic status, no heartbeat, no bucket write on apply.** Why: the spec keeps «only direct results of user actions»; a heartbeat is a presence decision (O3); the recency reorder of saved statuses is bookkeeping with a conflict rule of its own (D7).
5. **Own-guid `subscribe` for the live feed**, as the web client does. Why: without it a status set on another device, or expiry on the server, is seen only at the next reconnect.
6. **Unit E is gated and split-ready** (task 5.2). Why: `set_bucket` is a new kind of write on a shared settings object with versioning; the status itself must not wait for it.
7. **One research file, one live write.** Why: the status is visible to other people; the single approved write (task 0.4) carries a short, self-expiring, reversible availability and a reset, in the manner of `move-create-actions-to-menu` task 2.2.

## Open Questions

For the user; the same numbers are used in `design.md`.

- **O1** Where does the status control sit? The header row has no room for a pill beside the search field (340 px sidebar: about 124 px of search is left). **Recommended:** a thin row **under the header row** (above the filters), left aligned: the «≡» menu panel keeps its coordinates and simply covers it while open. Alternatives: a «Статус» entry in the «≡» menu (hides the status behind two clicks and shows nothing at rest), or the web client's layout (the pill above the search; moves `move-create-actions-to-menu`'s panel and tests).
- **O2** The «+» button of the screenshot and the mockup versus `move-create-actions-to-menu` (creation in «≡»). **Recommended:** keep that decision; this change adds no «+» and does not touch the creation entries. If the user later wants a «+», it is a follow-up of the menu change (its O4), not of this one.
- **O3** Should the app send presence heartbeats? Today the account looks offline to others while the app runs **[INFERENCE]**. **Recommended:** no, not in this change; first run issue #72's check, then decide in its own change. The control's wording must not claim presence.
- **O4** Unit P (saved statuses, read and apply): in this change? **Recommended:** yes, read-only (`get_buckets` joins the allowlist). Unit E (create, change, remove) **recommended** to follow only if the user approves the write, else split (5.2).
- **O5** After applying a saved status, the web client moves it to the front of the list (a second write). **Recommended:** the app does not; the order seen in the web client may differ from the app's until the web client reorders it.
- **O6** The expiry «До конца дня»: the web client ends it one minute before the browser's local midnight (23:59). **Decided in 0.5 (design D6):** the app's next local midnight, so the status ends at 00:00 and not at 23:59; the user can flip it to parity with the web client.
- **O7** The approval for task 0.4 was given and the write was done (research R8): «Нет на месте» for 30 minutes, then a reset; the server accepted both. Still open: a custom status in the push was **not observed** (R8 sent none), so the first live apply of a custom status (text and emoji) is **unverified**. Task 2.5 stays read-only (the write guard is set; live writes are only in 0.4 and 3.2). If the user wants that check, it becomes a separate `[approval]` task outside 2.5, with the user's own words for the text; no such task is added now. Does the user want it, or is it taken on trust?

**What 0.5 left for the user:** O1 needs the user's word before 1.6 (1.3-1.5 do not depend on the placement); O7 is a question with no task gating it; O4's unit E stays gated on the approval of 3.2. O2, O3 and O5 stand on their recommended defaults. O6 stands as decided unless the user wants parity.
