# Design

## Context

See `proposal.md` for the request and `research.md` for the gap table (R1) and the static reading of the web client (R2). In short:

- The panel is `info_panel::render(chat, store, cx)`: a 320 px column, a 56 px header (title and kind line, «✕»), and below it the body chosen by the pure function `body(members_state, connection)` (loading, offline, failed, ready list). The list is a `uniform_list` of member rows; a private chat shows its partner as one row and sends no member request (`info_panel.rs:177-316`).
- The panel is opened and closed by `Desktop::toggle_info` / `close_info` (`desktop.rs:326`); the member request is sent when it opens.
- **Nothing about a chat's own rights is modelled.** `yandex-proto` parses no `Rights`, `Role` or `Version` of a chat-list entry (`wire.rs` has none; only member roles, `:71`). The tiles of units L and E need them (D5).
- The write set is closed: `WRITE_METHODS = ["push"]` with four `ClientMessage` variants (`write.rs:22-25`); `manage.rs` holds `create_chat` and `create_private_chat` (`MANAGE_METHODS`). The read allowlist has nine names, `get_buckets` among them (`add-own-status` 0.3). The guard `write_guard(allowed, chat)` refuses a write to any chat other than `BT_WRITE_ONLY_CHAT` (`yandex_backend.rs:152`), `creation_guard` refuses creations (`:164`).

## Goals / Non-Goals

**Goals:** the panel looks and is structured like the web client's chat panel for the rows and tiles the app can honour; every write is explicit, confirmed where it destroys something, guarded and never retried; the panel never shows a control that cannot work.

**Non-Goals:** see `proposal.md`.

## Decisions

### D1. Column stays

The panel keeps its place right of the chat pane and its width. The header gets an avatar (the existing `widgets::avatar`, 56 px, the chat's `avatar` or the initials of its title) to the left of the title; the kind line stays below the title. Selector additions: `info-avatar`, `info-title`.

### D2. Two views, one state

`Desktop` gets `info_view: InfoView` with `Root` and `Members`, held next to the panel's open state, set to `Root` whenever the panel opens, closes or the chat changes (a list view must not survive into another chat). `render` draws the same header in both views; the body is `root(...)` or the existing list body. In `Members` the header shows a «‹» control (`info-back`) at the left; «✕» still closes the whole panel. A pure function `root_rows(kind, members_state, connection) -> Vec<RootRow>` decides the first view's rows (D3), so the test needs no window.

A private chat has no first view of its own: its body is the existing partner row (spec «Private chats need no member request»), so `InfoView` is ignored for it.

### D3. The first view of a group

Rows from the top: **tiles** (units S, L, E add them, in the web client's order «Звук», «Настройки», «Выйти»; none exists in unit P), then the **rows**: `info-row-members` «Участники» with the count, then the rows of `add-chat-content-lists`. A row is a 52 px line: icon-less in unit P (the app has no icon set; a text glyph would be a second convention), label at the left, the count and «›» at the right.

The count text is a pure function `members_count_text(state) -> Option<String>`: `Some("N")` for a loaded complete list, `Some("N+")` when `partial`, `None` in every other state. The row is shown in every state, because the member request is sent when the panel opens and the row is how the user reaches the loading, error and offline states of the list.

Why the request still goes at opening and not at the row's click: the count needs it, and the web client does the same. The cost is the same one request the panel sent before.

### D4. Tiles (units S, L, E)

A tile is a 3-column cell of the first view, a label under a text glyph (no icon set), a selector `info-tile-sound`, `info-tile-settings`, `info-tile-leave`. A tile exists only when its feature is implemented **and** the chat's rights allow it (D5); offline it is drawn disabled and ignores the click (the rule of the creation entries, `move-create-actions-to-menu` D4). The tiles are in one row of at most three; the row is absent when there are none.

### D5. Rights and version

**Result (0.7, from the static research 0.4 and 0.5 and the live reads 0.6; the bit names are from the web bundle).** The chat-list entry carries both values on every chat kind (118 of 118 entries on 2026-12-01). The rights are the integer bit mask `MyRole.Rights`: `leave` is bit 1 (value 2) and `change` is bit 4 (value 16) in the bundle's right list; the counts of 0.6 agree with it (`leave` on 70 of 71 groups and 3 of 3 channels, `change` on 33 groups and 1 channel, neither on a private or own chat) but do not prove the names: only an accepted or a refused write of 3.2 and 4.2 can. The version is `ChatInfo.Version` of a group or a channel (74 of 74). `MyRole.Version` is another number (it differs from `ChatInfo.Version` for one of three channels) and `MyRole.Role` is absent from two of three channels whose rights exist: neither is used. The description is `ChatInfo.Description`, present only when non-blank (absent means empty). **`ChatInfo.IsPublic` and `ChatInfo.Alias` are in no entry of any kind** (D9).

`yandex-proto` parses them from the entry into `WireChat`: `rights: Option<u64>` (the raw integer, `None` when `MyRole.Rights` is absent), `version: Option<i64>` and `description: Option<String>`, with the two bit values as named constants. `chat-core` gets `ChatSummary.rights: ChatRights { edit, leave }` with `#[serde(default)]` (unit E introduces the field with `edit` and, for the dialog's prefill, `ChatSummary.description: String`; unit L adds `leave`: a field that no unit reads is a `dead_code` warning), so a cache written before loads with both false and tiles stay hidden until the next list refresh (the way `partner` and `pinned_message` were added, `model.rs:88-95`). **The bits decide**: no per-kind special case and no check of `Role`; an absent `MyRole` or `Rights` is false. Hidden is the safe default: no tile for unknown rights, and a group without the bit (1 of 71 has no `leave`) draws no tile instead of a failing one.

The version is **not** a cache field the app trusts and `ChatSummary` has no `version`: before sending `set_chat_info` or `leave`, the backend re-reads the chat list (the read it already has, inside the allowlist; `get_chats_info` is outside it and stays so), takes that chat's fresh entry and its `ChatInfo.Version`, and refuses without a request when the entry is missing, has no `ChatInfo.Version` or its rights no longer allow the action. **Not observed** (nothing acted while 0.6 read): whether `ChatInfo.Version` is current after a foreign change and whether a write bumps it; 3.2 and 4.2 record both.

### D6. Writes and the guard

Each of S, L, E is one request, one backend method, one command, one store method. **The three requests (Result of 0.2, 0.4, 0.5):** S is the registry `set_bucket` on the bucket `chat_mutings`, preceded by a read of the bucket's version and current value with `get_buckets { version: 0 }`, the read the allowlist already has (so **no read method is added and `ALLOWED_METHODS` stays at nine names**; the reply holds all 11 buckets, the reader keeps `chat_mutings` and drops the rest unread; **the guarantee that the other buckets are not logged holds at `debug` and above, as in `add-own-status` D10**: the transport's `trace` line of a whole reply is the one place they can appear, and this change does not alter it); E is the registry `set_chat_info`; L is the registry `leave`. All three are CSRF-guarded registry mutations. E and L are `ManageRequest` variants in `manage.rs`, and `MANAGE_METHODS` gains `set_chat_info` and `leave` (its exact-list tests and `deferred_management_methods_are_not_representable` change by exactly these two names). S is **not** in `MANAGE_METHODS`: it is a variant `BucketWrite::ChatMuting` of the closed bucket write that `add-own-status` D9 designs (`bucket.rs`, `RegistryClient::write_bucket`, the mutation path of `manage` factored out so both call it), whose type fixes the bucket name, so no other bucket is writable; whichever of the two changes reaches `main` first creates the module, the other adds its variant and adapts the first one's exact-list tests (rule 1 serialises the files, task 2.1 says how).

All go through `write_guard(allowed, chat)`: with `BT_WRITE_ONLY_CHAT` unset they pass, with it set they pass only for that chat, otherwise they return `Failed(Rejected { permanent: true })` with the Russian reason the other writes use, without a request. **No write is retried by the engine, also not after a refusal that looks like a version conflict:** the web client retries once on an HTTP 409 (and on a failure without a response, which is not copied), but the registry layer names no HTTP status for a rejected call and no error code was ever observed for a chat write, so a retry would key on a guess. A refusal is shown with its reason, the chat list is re-read once (a read), and the user decides whether to ask again; a lost reply is shown as unknown and the chat state is re-read, as creation does. Each logs kind and outcome only, never a title, a description or an id.

The exact-list tests (`WRITE_METHODS`, `MANAGE_METHODS`, the bucket write's own list) change by exactly the methods implemented, named in the task that adds one.

### D7. Sound (unit S)

State comes from `ChatSummary.muted`, which already updates from the chat list entry's `Muted` and pushes. The tile shows «Звук» with «включён» or «выключен» below (the web client's i18n pair «Выключить звук» / «Включить звук» are its tooltips). A click sends one request for the opposite state and **does not flip the flag by itself**: the tile shows the new state when the chat list entry carries it; while the request is in flight the tile is disabled. Why no optimistic flip: the same flag drives the badge and notifications (`dock-badge`, `incoming-notifications`); a wrong local value would silence a chat the server still delivers.

**Result (0.7, from 0.2; 0.3 was not run).** The request is `set_bucket { bucket_name: "chat_mutings", bucket_value: { <chat id>: { mute, mute_mentions } }, version }`. The version and the chat's current `mute_mentions` come from the preceding read of the bucket (D6); the body carries **only that chat's key** and **keeps the chat's existing `mute_mentions`** (a chat with no entry yet gets `false`), so a mention-only mute set in another session is not cleared; a mention-only mute is not a feature here. The reply is expected to carry the bucket with its new version (the web client feeds its store from the reply; the raw reply was not captured, 2.2 records its keys). After a successful reply the app re-reads the chat list once and the tile follows the entry. A refused request (`Rejected`) leaves the state and shows its reason; a request whose reply was lost (`ManageError::Unknown`: it may have reached the server) is shown as unknown, **never as a refusal**, as D6 says; in both cases the list is re-read once and nothing is sent again. A `StateSync` push of type `user_bucket` names no chat and its encoding is not determined, so **no push is decoded in this change** (the same holds for `chat_info_changed` and `you_removed`, D8, D9): a mute made in another session shows at the next list refresh. A version mismatch (the web client reads `object_version_is_mismatch` from `data.code`) is shown as a refusal and not retried (D6). The server's by-key merge of `bucket_value` is inferred from the web client's habit of sending only changed keys; **2.2 confirms it with counts only** (the key count before and after the write is equal) and stops if the count drops. **Gate:** that the entry's `Muted` follows a `set_bucket` is also inferred, not seen (0.3, which would observe it, was not run): if after the write and a re-read it does not, D7 cannot be built as written and unit S is split off (5.2).

### D8. Leave (unit L)

Click opens a confirmation (the same dialog style as sign-out, `desktop.rs`): «Выйти из чата «<title>»?» (a channel: «Отписаться от канала «<title>»?»), «Выйти» («Отписаться») and «Остаться». Only the confirmation sends. After success the panel closes and, if it was the open chat, the chat pane returns to what it shows when no chat is open (task 4.4 checks what a chat removed by a push does today and follows it).

**Result (0.7, from 0.5 and 0.6).** The request is `leave { chat_id, version }` with `ChatInfo.Version` of the fresh entry (D5). The reply is a **relation** (`rights` as names, `role`, `version`), not a chat, so **the app does not remove the chat itself**: after a success it re-reads the chat list once and the chat leaves the list when the server's list no longer has it (the web client keeps a chat whose new rights still include `join` or `read`; what the server lists after a leave is a live question of 4.2 and 4.5). The tile follows the bit `leave` (D5) and is worded «Отписаться» for a channel; the web client's confirmation titles are «Выйти из чата?» and «Отписаться от канала?», the app adds the chat's name. `you_removed`, the push to the account's other sessions, is not decoded (D7). **A refusal** is shown with its reason and the chat list is re-read once; the confirmation does not reopen by itself and the user may leave again with a new confirmation and a fresh version (D6). Not determined: the `disableChatLeave` page flag (the rights bit is the gate) and the error code of a refusal. A channel's leave is the same request; the live checks run on groups, so it is checked live only if the user makes G3 a disposable channel (4.5).

### D9. Settings (unit E)

Click opens a dialog (a variant of the new-chat dialog's styling, not its code): title field (prefilled), description field (prefilled), «Сохранить» (disabled until something changed and the title is non-blank and ≤ 250, the description ≤ 500), «Отмена». Enter does not save. After success the panel shows the new title from the next list entry.

**Result (0.7, from 0.4 and 0.6; option (a) of the access-flag question, decided by the main session on 2026-12-01).** The request is `set_chat_info` with `chat_id`, `version` (`ChatInfo.Version` of the fresh entry), `name`, `description` and `channel: false`. **Both text fields are always sent**, the unchanged one repeated (a body with one of them may blank the other). The command carries only the fields the user **changed** (`Option`s; `None` is unchanged), and the backend builds every other field at send time from the **fresh entry**, never from the cache or the dialog's initial values; when no changed field differs from the fresh entry no request is sent. **The access flag and the alias are not sent**: the entry has neither, and the web client's body carries the flag (`public` for a group, `is_public` for a channel). Whether the server keeps a group's access when the flag is omitted is decided by **3.2 on G1 as the arbiter**: the user looks at the group's access in the web client before and after, and **unit E is split off (5.2) if the server changed it** or blanked another field; option (b), reading the flag through `get_chats_info`, is not taken (the method is outside the allowlist and this change adds none). **Group chats only**: a channel's body differs (`is_public`), the three channels seen carry no description and no live check exists, so a channel gets no «Настройки» (the tile needs the group kind and the bit `change`). Avatar, alias, access and members are out. A refusal keeps the dialog and its values, shows the reason and re-reads the chat list once; a second «Сохранить» builds a new body from the fresh entry (the web client's repeat swaps only the version into the stale body, which silently overwrites another writer's change, and is not copied). The save's reply is the full new chat; `chat_info_changed`, the push to other sessions, is not decoded (D7).

### D10. Spec

`chat-members` gets the modified «Chat info panel» and «Viewing changes nothing», and four new requirements; nothing else is modified. The spec says what the user sees and what is confirmed, not wire names: the requests are fixed by research and live checks, so the spec promises nothing about them. **Result (0.7):** «Leaving a chat» says that the chat leaves the list when the server's list no longer has it and that a refusal is shown and not repeated; «Chat settings» is for group chats, takes the unchanged field from the server's current data and has a refusal scenario.

### D11. Go or split, per unit (0.7, 2026-12-01)

Unit P is merged. **No unit is split off now**; the proposal and the delta keep all four requirements.

- **S: go.** The request, the body and the version rule are fixed (D6, D7). Task 2.1 (request and probe, no live use) needs nothing more. **2.2 and 2.5 depend on 0.3** (the main session's decision: 0.3 needs G1 and the user and was not run by 0.7), so 2.3 and 2.4 wait for 2.2. Split off (5.2) if the server refuses `set_bucket` from this account, the key count drops after a write (the server replaces the bucket), or the entry's `Muted` does not follow the write.
- **E: go, group chats only, no access flag in the body.** Split off if 3.2 shows the server changed the group's access or another field, or refuses the body; unit L's 4.1 then introduces `ChatRights` itself.
- **L: go.** Groups and channels by the bit `leave`. The probe's leave (4.2) and the app's (4.5) each need their own group.

0.3 not run leaves open: the real bytes of `StateSync.Data` (not needed, no push is decoded), the delay and whether the entry's `Muted` follows the bucket (now a gate of 2.2).

## Risks

- A write form that the server refuses for this account: the gate (live check) catches it before app code; the unit is then split off (task 5.2).
- Rights keys that exist in the web client's view model but are absent from this account's list entries: tiles stay hidden; nothing is invented (D5). The bit **names** (1 `leave`, 4 `change`) are the bundle's, not proven by the counts: a wrong name shows as a tile that appears where the write is refused, so 3.2 and 4.2 each record the acceptance.
- The server may replace the whole `chat_mutings` bucket instead of merging by key, or keep the chat-list `Muted` apart from it: 2.2 stops on a dropped key count and records whether `Muted` follows (D7); the unit is split off otherwise.
- A settings save without the access flag may reset it: 3.2 on G1 is the arbiter (D9).
- `get_buckets` returns all 11 buckets, among them the saved statuses and preferences: the mute reader keeps only `chat_mutings`; the rest is not stored, and **at `debug` and above** not logged (a test with a sentinel pins it). The transport's `trace` line of a whole reply is outside that guarantee (D6; `add-own-status` D10).
- `add-own-status` unit E designs another `set_bucket` writer: the two share `bucket.rs` and the mutation path (D6); the later one adapts, and the Integrator orders them.
- The panel's tests name `info-members`, `info-count`, `info-partial` (`info_panel.rs:175-176`); after unit P they are drawn in the list view only, so tests that open the panel and read them must open the list first (done in task 1.1).
