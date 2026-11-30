# Design

## Context

See `proposal.md` for the request and `research.md` for the gap table (R1) and the static reading of the web client (R2). In short:

- The panel is `info_panel::render(chat, store, cx)`: a 320 px column, a 56 px header (title and kind line, «✕»), and below it the body chosen by the pure function `body(members_state, connection)` (loading, offline, failed, ready list). The list is a `uniform_list` of member rows; a private chat shows its partner as one row and sends no member request (`info_panel.rs:177-316`).
- The panel is opened and closed by `Desktop::toggle_info` / `close_info` (`desktop.rs:326`); the member request is sent when it opens.
- **Nothing about a chat's own rights is modelled.** `yandex-proto` parses no `Rights`, `Role` or `Version` of a chat-list entry (`wire.rs` has none; only member roles, `:71`). The tiles of units L and E need them (D5).
- The write set is closed: `WRITE_METHODS = ["push"]` with four `ClientMessage` variants (`write.rs:22-25`); `manage.rs` holds `create_chat`. The guard `write_guard(allowed, chat)` refuses a write to any chat other than `BT_WRITE_ONLY_CHAT` (`yandex_backend.rs:152`), `creation_guard` refuses creations (`:164`).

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

A new read model, parsed from the chat-list entry (research 0.5 and 0.6 fix the key names; the web client's own view model is `canLeaveChat`, `canOpenSettings`): `ChatRights { leave: bool, edit: bool }` (unit E adds `edit`, unit L adds `leave`) and the chat's `version` where the request needs it, added to `ChatSummary` with `#[serde(default)]`, so a cache written before loads with both false and tiles stay hidden until the next list refresh (the way `partner` and `pinned_message` were added, `model.rs:88-95`). Hidden is the safe default: no tile for unknown rights.

The version is **not** a cache field the app trusts: before sending `leave` or the edit, the backend re-reads the chat entry (the chat-list read it already has) and uses the version it gets (research 0.5 checks that a re-read exists inside the read allowlist; `get_chats_info` is outside it and stays so).

### D6. Writes and the guard

Each of S, L, E is one request, one backend method, one command, one store method. All go through `write_guard(allowed, chat)`: with `BT_WRITE_ONLY_CHAT` unset they pass, with it set they pass only for that chat, otherwise they return `Failed(Rejected { permanent: true })` with the Russian reason the other writes use, without a request. No write is retried by the engine (a lost reply is shown as unknown and the chat state is re-read, as creation does). Each logs kind and outcome only, never a title, a description or an id.

The `WRITE_METHODS` / `MANAGE_METHODS` tests that pin the exact list change by exactly the methods implemented (decided and named in the task that adds one).

### D7. Sound (unit S)

State comes from `ChatSummary.muted`, which already updates from the chat list and pushes. The tile shows «Звук» with «включён» or «выключен» below (the web client's i18n pair «Выключить звук» / «Включить звук» are its tooltips). A click sends one request for the opposite state and **does not flip the flag by itself**: the tile shows the new state when the chat list entry or a push carries it, or after the request's own reply if research 0.2 shows the reply carries it; while the request is in flight the tile is disabled. If neither arrives the app re-reads the list once. Why no optimistic flip: the same flag drives the badge and notifications (`dock-badge`, `incoming-notifications`); a wrong local value would silence a chat the server still delivers.

### D8. Leave (unit L)

Click opens a confirmation (the same dialog style as sign-out, `desktop.rs`): «Выйти из чата «<title>»?» (a channel: «Отписаться от канала «<title>»?»), «Выйти» and «Остаться». Only the confirmation sends. After success the chat disappears from the list when the server says so (push or list refresh), the panel closes, and if it was the open chat the chat pane returns to what it shows when no chat is open (task 4.4 checks what a chat removed by a push does today and follows it). A conflict (`409` in the web client) re-reads the entry and shows the confirmation again once; a second conflict is shown as an error. The request is never repeated by itself.

### D9. Settings (unit E)

Click opens a dialog (a variant of the new-chat dialog's styling, not its code): title field (prefilled), description field (prefilled when the entry carries one; research 0.4 says where it comes from), «Сохранить» (disabled until something changed and the title is non-blank and ≤ 250, the description ≤ 500), «Отмена». Enter does not save. After success the panel shows the new title from the next list entry or push.

### D10. Spec

`chat-members` gets the modified «Chat info panel» and «Viewing changes nothing», and four new requirements; nothing else is modified. The spec says what the user sees and what is confirmed, not wire names: the requests are fixed by research and live checks, so the spec promises nothing about them.

## Risks

- A write form that the server refuses for this account: the gate (live check) catches it before app code; the unit is then split off (task 5.2).
- Rights keys that exist in the web client's view model but are absent from this account's list entries: tiles stay hidden; nothing is invented (D5).
- The panel's tests name `info-members`, `info-count`, `info-partial` (`info_panel.rs:175-176`); after unit P they are drawn in the list view only, so tests that open the panel and read them must open the list first (tasks 1.2 lists the sections).
