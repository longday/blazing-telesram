# Design

## Context

See `proposal.md` (the request, the three units, decisions 1-7, open questions O1-O7) and `research.md` (R1 the gap table, R2 the status write and payloads, R3 saved statuses, R4 «На встрече», R5 presence, R6 what is unknown). In short:

- The app has **no** status control and sends **no** status; it reads only the custom-status text of `whoami` for the profile. The spec forbids a status change today.
- The web client's whole path is in its public bundle: the write is a `push` with `ClientMessage.UserStatus`, the read is `whoami` plus an own-guid `subscribe`, expiry is computed on the client, saved statuses are a registry bucket (R2, R3).
- Every write the app makes is a closed, tested variant behind a guard that `BT_WRITE_ONLY_CHAT` can refuse; creation follows a rule for writes that have no chat (`creation_guard`). The status follows the same discipline.

## Goals / Non-Goals

**Goals:** the user can see their status and set one of the four availabilities with a duration from the sidebar; the status follows the server; nothing is sent that the user did not choose; saved statuses can be read and applied, and (unit E) created, changed and removed once the real server has shown what it accepts.

**Non-Goals:** see `proposal.md` («На встрече», others' status and presence, own presence, the home button, «+», profile editing, status on avatars and in the chat list, absence from the calendar).

## Decisions

### D1. Where the control sits (O1)

The header row `[≡] [search] [🐞]` (`desktop.rs`, `sidebar()`) has no room: with 340 px (`SIDEBAR_WIDTH`), 16 px padding, two 40 px buttons and 8 px gaps a pill of about 110 px leaves the search about 124 px. **The control is a thin row under the header row and above the filters**, left aligned, a pill of the availability's dot and name (and the emoji and a short text). The «≡» panel (`top 52`, anchored to the sidebar body) keeps its coordinates and covers the row while open, which is what a popup does. Why: no change to the menu change's coordinates, its tests (`menu-button`, the panel's bounds) or the search field. Alternatives kept open (O1): an entry «Статус» in the «≡» menu (nothing at rest; hides a state that should be seen), or the web layout (the pill above the search, which moves the panel and its tests). Selector: `status-pill`.

The pill is drawn from a pure function `status_view(state, now) -> StatusView { dot, title, emoji, text, notifications_off, pending }`, so its states are unit-testable without a window.

### D2. The write: one `ClientMessage` variant

`WriteRequest::SetStatus(StatusChange)` in `write.rs`, a `push` frame whose `ClientMessage` is `{ "UserStatus": { "Availability": 0-3, "NotificationMode": 0|1, "Duration": <whole seconds, key absent when no end>, "CustomStatus": { "Text", "Emoji" } (absent unless a saved status) } }` (R2). `StatusChange { availability: Availability, notifications: Notifications, duration: Option<NonZeroU32 seconds>, custom: Option<CustomStatus> }`; the enums are closed (`Default | Away | Busy | DoNotDisturb`, `Enabled | Disabled`). `Notifications` is **derived**, not chosen by the caller: `Disabled` for `DoNotDisturb`, `Enabled` otherwise, unless a saved status carries its own mode (unit P). `CLIENT_MESSAGE_VARIANTS` grows from four to five (`"UserStatus"`), `WRITE_METHODS` stays `["push"]`; **the exact-frame test and the variant-list test are extended, not loosened**. The frame carries `Meta.Origin` and the other fields exactly as the existing variants (`write.rs` builds the common part once). Presence `Heartbeat` stays unrepresentable. The probe command `status-set` is the first consumer (rule 3).

### D3. Reading and following the status

- **Read:** `whoami` already returns `UserStatusInfo` and `CurrentTime`; `parse_profile` is extended (or a sibling `parse_own_status`) to `WireOwnStatus { availability, notifications, duration_secs, custom: Option<{text, emoji}>, set_at_micros }` with tolerant defaults: a missing or unknown `Availability` is `Default`, `{}` is "no status" (the only live shape seen). It is requested **when the connection becomes online and after every reconnect** as a read of the engine (`Command::LoadOwnStatus` issued by the engine, not by the UI), and it is **never cached** (like `Profile`): the profile's one-shot `LoadProfile` stays as it is.
- **Follow:** `ReadRequest::SubscribeUserStatuses { guids }` (method `subscribe`, body `{ ToGuids, TtlMcs, MessageBodyTypes: [26], ClientSupportedFeatures }`, R2), with the **own guid only** (no per-person form is exposed to the app: #43 will extend the variant's callers, not this change). Renewed with the existing subscription cadence. A pushed `ClientMessage.UserStatus` becomes `PushEvent::UserStatus { guid, at, status }`; the adapter routes the own guid's to `LiveEvent::OwnStatus` and drops one from another guid (nothing subscribes to others). **The variant is added together with that routing (task 1.4), not in the proto-only unit**: `yandex_backend.rs` matches `XivaEvent::Push(..)` exhaustively, so a variant added earlier would break the workspace and could only be repaired there with an empty arm, which rule 2 forbids. Until 1.4 the push is still `Ignored`, and the transport logs an `Ignored` push without emitting it, so the probe receives nothing for it: `status-watch` (task 1.2) observes it **through the log only** (`push ignored` with its kind at `debug`, the `push frame` body at `trace`) in a run that sends no text, and itself prints only the parsed subscribe reply. The reply of the `subscribe` (`LastMessages[]`) is parsed with the same reader.
- **Expiry:** a pure function `effective(status, now_server_ms)`: a status with `duration > 0` and `now >= set_at/1000 + duration*1000` is `Default`. `now_server_ms` is the local clock corrected by the last `CurrentTime` (the web client's rule). The store schedules one wake-up for the remaining time while a timed status is shown; it **sends nothing** when it fires (spec «The status follows the server»).
- **Staleness:** the status of an earlier connection is dropped when the connection leaves `Online`, and the control shows the "not known" state until the read answers (spec: it never shows «В сети» for an unknown status).

### D4. The guard (decision 3)

`YandexBackend::set_status` calls a guard **first**: `BT_WRITE_ONLY_CHAT` set (to anything, even an id that matches no chat) refuses the change with the reason «изменение статуса запрещено BT_WRITE_ONLY_CHAT», as `creation_guard` does for creation; nothing is sent and the log line holds the kind only. The probe's `status-set` follows the same rule (exit 2, no connection). Why: a status is visible to colleagues; the variable exists so that test runs on the real account change nothing; a status has no chat that could "match". The only live status write is the approved task 0.4, which unsets the variable for that one command.

### D5. Confirmed, not optimistic (decision 1)

`Command::SetStatus(StatusChange)` → the engine sends once, never retries (a second command while one is in flight is ignored), offline gives `StatusFailed { offline: true }` without a call, a rejection `StatusFailed { reason }`, an `Unknown` outcome (the connection dropped mid-write) is **not** retried and re-reads the status (`LoadOwnStatus`) so the control shows what the server holds. On the acknowledged reply the store takes the status of the **command** with the reply's `MessageInfo.Timestamp` as `set_at` (the web client does the same, R2), and the feed's echo of the same status is idempotent (same timestamp, same status). `StatusState { Unknown | Loading | Known(OwnStatus) | Sending { previous: Option<OwnStatus> } }` in the store; the pill shows `Sending` with the previous name.

### D6. The menu

The panel is a second absolutely placed element in `sidebar()`, like the «≡» panel, below the pill. Entries: `status-menu-default`, `-away`, `-busy`, `-dnd` (+ unit P: a separator and `status-menu-saved-<n>`; unit E: `status-menu-create`). The duration choice is a **second panel to the right of the pressed entry**, opened **by click** (the «≡» menu is pointer-only and has no hover logic; a hover submenu is a layer of timing rules nobody asked for); the entries' arrow `›` marks it. Entries `status-duration-30m|1h|4h|midnight|none`. Escape closes the **topmost** layer (the duration panel, then the status menu), as the «≡» menu's Escape does (`composer.rs` `dismiss`, top-down); a second press of the pill closes the menu; no click-outside layer (the menu change's O6 answer was "no", the same rule). Offline and connecting: the entries are drawn disabled and do nothing (the rule of `new_chat_available`), the pill itself still opens the menu so the user sees why. Only one of the «≡» menu and the status menu is open at a time (opening one closes the other).

«До конца дня» is `next_local_midnight(now) - now` in whole seconds rounded up (the web client's `uw(now) - now` and `ceil(ms / 1000)`), at least 1 (a choice made at exactly midnight must not send 0, which means "no end": it means the following midnight): **a pure function with a clock argument**, tested at the boundaries (23:59:59, exactly midnight, a DST change day).

### D7. Saved statuses (unit P): read and apply, no reorder (decision 4)

`ReadRequest::GetBuckets { version }` (registry `get_buckets`, `{ version, versions }` as the web client sends it, R3) joins `ALLOWED_METHODS` (8 to 9; its exact-list test and the disjointness test with `MANAGE_METHODS` are extended, not loosened). The reply is parsed tolerantly for the bucket `custom_user_statuses` only; `preferences` and every other bucket are read and **dropped** (never stored). `data.statuses[]` entries `{ text, emoji, availability, notification_mode }` with the numeric enums (R3); an entry with a blank text, a missing emoji, an availability outside 0-3, or more than five entries is dropped and counted (`skipped`), never shown half-parsed. They are held in memory only (never cached, text is user data), loaded with the status, cleared when the connection leaves `Online`.

Applying a saved status sends **one** `SetStatus` (with its `custom`). The web client afterwards writes the bucket to move that status to the front (R3); **the app does not** (O5): that write needs unit E's conflict rule and has no effect on the status. Cost: the order of the list in the web client can lag behind the app's use.

### D8. Profile and `chat-members`

`profile.rs` is unchanged: its view stays read-only («Read-only: no control that changes the name, avatar or status» remains true of the profile) and shows the status **text** from its own one-shot `whoami`. The new status lives in the sidebar. Two sources for one text are acceptable because both are the server's current reply; if they ever disagree for a moment (the profile was loaded before a change), the profile's «Profile unavailable» and reload rules already say what to trust. The requirement «Current user's profile» says the text is shown «without interpretation as availability or presence»: the **profile** still does not interpret it; the interpretation lives in `own-status`. No delta for `chat-members`.

### D9. Unit E: `set_bucket` (create, change, remove)

A saved-status edit is a registry `set_bucket { bucket_name: "custom_user_statuses", bucket_value: { statuses: [...] }, version }` with the **version the app last read** (R3). The web client on `object_version_is_mismatch` re-reads the bucket and retries with the new `version`, i.e. it **overwrites** the newer list with its own copy of the whole array; the spec forbids that («SHALL NOT overwrite the newer content»). The app therefore **never retries a write after a version mismatch**: the mismatch (and any other sign that the list differs from the one the edit was based on) re-reads the saved statuses, refreshes the menu and shows «список статусов изменился, повторите», the user's edit is dropped. Merging the single edit onto the fresh list was considered and rejected: matching by position, text and emoji would overwrite a concurrent change of another field (availability, notification mode), and a merge rule that is complete needs the whole entry compared, which in practice means the list is unchanged, i.e. no conflict. The cost is a rare repeat by the user; the web client's own reorder-on-apply (R3) bumps the version, so a mismatch is expected after the user applied a status there. `RegistryClient::manage` takes `&ManageRequest` only, so the shared mutation path (CSRF token, multipart `request`, one send, the `ManageError` classification) is **factored into a private function** that `manage` and a new `write_bucket(&BucketWrite)` both call (task 3.1 owns `registry.rs` and `lib.rs`). `set_bucket` joins a **new closed write set** (`SET_BUCKET_METHODS: ["set_bucket"]`, a sibling of `MANAGE_METHODS`, **disjoint from `ALLOWED_METHODS`**; its own exact-list test); the bucket name is not a parameter of the type: `WriteRequest`-style `BucketWrite::CustomStatuses { statuses, version }` is the only variant, so `preferences` (and with it «На встрече») is **unrepresentable**. The guard is the same as D4. Limits (R3): text 1-75 characters not blank, at most five entries, emoji one grapheme (the web client's picker; the app's emoji input is open question for task 3.3 — a fixed list of the web client's default emoji is the recommended v1, since a platform emoji picker is not a GPUI widget).

Whether the server stores the numeric enums unchanged, and what `set_bucket` replies, is observed once by the sibling of task 0.4 (task 3.1, `[approval]`, a real write to the account's settings; the user may refuse it, then unit E is split off, 5.2).

### D10. Privacy and logs

Status text and emoji are user data: never in the log (spec «Status text and emoji are not logged»), never in a fixture (fixtures use a sentinel text, the pattern of `bt-probe.rs`'s `SENTINEL` and `wire_fixtures.rs`), never in `research.md`. A write is logged as kind (`set_status`, `set_bucket`) and outcome. **At `debug` and above** the app's own lines (the write, the read of the own status, a routed push, the saved-statuses read) carry kind, result and count only, and a test per path pins it with a sentinel. **`trace` is the documented exception**, as for every read (`user-card` «Trace level is not covered»): the transport records raw push, reply and registry bodies there (`xiva.rs` push/reply frame lines, `registry.rs` reply body), and `diagnostic-log` already says «Message text and raw frame bodies SHALL appear only at `trace`». The change adds no transport redaction and no delta to `diagnostic-log`: the spec states the carve-out, and the outgoing request bodies are not traced at all. The `Debug` of `StatusChange`/`OwnStatus` must not print the text (a test pins it: a sentinel text never appears in the formatted value).

### D11. Merge units and file owners

Rule 3 forbids a command or a store method with no sender, so:

- **S-proto** = 1.1, 1.2 on `integ/add-own-status`: `yandex-proto` only; its consumer is the probe (`status-set`, `status-watch`); compile-safe because it adds no `PushEvent` variant. Touches **no** file of `move-create-actions-to-menu` unit C. May start at once.
- **S-app** = 1.3, 1.4, 1.5, 1.6 (chat-core, `yandex_backend.rs` with the `PushEvent::UserStatus` decoder and its routing, `store.rs`, `desktop.rs`, `tests.rs`) with 1.7: merge **together**, after S-proto and **after `move-create-actions-to-menu` unit C is on `main`** (it holds `client.rs`, `backend.rs`, `model.rs`, `fixtures.rs`, `store.rs`, `yandex_backend.rs`, `desktop.rs`, `tests.rs`, rule 1). If unit C is split off by its own task 5.2, the files are free earlier; the Integrator checks `git log main` and `.runtime/claims` at the start.
- **P-proto** = 0.3 (`get_buckets`, 8 to 9 in `ALLOWED_METHODS`, merges alone **before S**, so S never changes the allowlist) and 2.1 (parser; the probe is the consumer); **P-app** = 2.2, 2.3 after S-app. Source files have one owner at a time in the order stated in `tasks.md` «Who writes where».
- **E** = 3.x after P-app and its approval.

### D12. What the mockup says

`docs/mockups/5-menus.svg` draws a «Статус» menu with a dated vacation line («В отпуске до 1 дек.», an absence from the organisation's calendar, not a user status) and «Свой статус…». It is **not** edited (as in `move-create-actions-to-menu` O4); this change follows the web client's menu (R2, R3) where the two differ.

## Risks / Trade-offs

- **Colleagues see the status.** A wrong write is visible to other people; mitigated by the guard (D4), confirmation (D5), one reviewed approved live write (0.4) and a reset.
- **The wire values of the populated status are read from the bundle, not observed** (R6): the first write is the observation; a refused `Duration` or `NotificationMode` shows in 0.4 before the app code depends on it (S-app starts after 0.4).
- **The client-side expiry may disagree with the server** (a skewed clock): the effective status is a presentation; the next read corrects it. The server-time correction from `CurrentTime` is the web client's own rule.
- **Presence is not set**: to the people the account talks to it may look offline although its status says «В сети» (O3); the wording must not promise otherwise (spec «The control does not claim presence»).
- **Feature flags** (`enableUserStatuses`, `…Duration`, `…CustomUserStatuses`, R1 #15) are per account and cannot be read by the app: a refused write is shown with the server's reason; the control is always drawn. Alternative: hide it until the first successful read of a status (the read of an account without statuses may still answer `{}`); rejected, `{}` is also the shape of "no status".
- **A second status source for the same account** (the web client) can change a status in the moment between the app's read and write: the write is a whole replacement, last write wins, as in the web client.

## Open Questions

O1-O7 of `proposal.md`, and for the tasks: the emoji source for unit E (D9), the exact `Duration` the server accepts at the edges (task 0.4 observes one value; longer values stay unobserved).
