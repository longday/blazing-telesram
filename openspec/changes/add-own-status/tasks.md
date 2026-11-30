# Tasks: add-own-status

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[approval]** = needs the user's explicit yes first, to the named target and to the run itself; **[static]** = no account, public files and the repository only; **[unit S-proto / S-app / P / E]** see "Merge units". All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the packages are `yandex-proto`, `bt-chat-core` (directory `chat-core`) and `blazing-telesram` (directory `desktop`); `cargo test` takes **one** name filter, so a second filter is a second command); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file (never filtered in the stream).

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity, **no hunk exceptions** (rule 1); every merge to `main` compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]` and no new `allow(` (rules 2, 3); a task that is not started locks nothing (rule 6); claims per rule 7. Every behaviour task is **red first**: write the test, see it fail for the stated reason on today's code, then change the code. **Nothing is written to the real account except 0.4 and 3.2**, each only after the user's approval; every other live task sets `BT_WRITE_ONLY_CHAT` to an id that matches no chat (every write, a status included, is then refused and logged), **not** to the admin or self chat (the one write the guard allows is a read marker there).

**Who writes where.** `research.md` (R1-R6) is the proposal's own research and no task writes it again. Every file below has **one owner at a time, in the stated order** (rule 1, no hunk exceptions; a task that has not started locks nothing, rule 6):
- notes: `research-static.md` by 0.2; `research-live.md` by 0.3, then 0.4, then 1.8, then 2.5, then 3.2, then 3.6 (the order of the live slot, never in parallel); `research-gate.md` by 1.7, then 2.4, then 3.5, then 4.1.
- `yandex-proto/src/bin/bt-probe.rs`: 0.3, then 1.1, then 1.2, then 2.1, then 3.1. `request.rs`: 0.3, then 1.1 (module doc), then 1.2. `yandex-proto/src/client.rs`: 0.3, then 1.2, then 3.1. `README.md` and `tests/probe_write_guard.rs`: 1.1, then 3.1.
- `wire.rs`: 1.2, then 2.1, then 1.4 (file order only: if 2.1 has not started, 1.4 goes on; 2.1 is not a functional prerequisite of 1.4). `tests/wire_fixtures.rs`: 1.2, then 0.4, then 2.1, then 1.4, then 3.2. `xiva.rs`: 1.4. `registry.rs`, `lib.rs`: 3.1.

`openspec/changes/DEPENDENCIES.md` is **not** edited by this proposal: **the Integrator** adds the section for this change when the proposal is merged and is the only one who writes merge hashes and live results into it (1.9, 2.5, 3.7, 5.1).

**Live slot (rule 5).** 0.3, 1.8, 2.5 and 3.6 read only (the guard set to an id matching no chat); **0.4 and 3.2 write** (approval; the guard unset for that one command). One live task at a time, **in this order: 0.3, 0.4, 1.8, 2.5, 3.2, 3.6**; the slot is released in each task's "done" line. (3.2 depends on 1.9, which depends on 1.8, and on 2.5, so the order has no cycle.)

## Contracts (fixed here, so the units are independent)

- **Wire write (design D2):** `WriteRequest::SetStatus(StatusChange)`; `StatusChange { availability: Availability, notifications: Notifications, duration: Option<u32 seconds, nonzero>, custom: Option<CustomStatus { text, emoji }> }`; `Availability { Default, Away, Busy, DoNotDisturb }` (wire 0-3); `Notifications { Enabled, Disabled }` (wire 0, 1); `Notifications` is derived **for the four built-in entries only** (`DoNotDisturb` gives `Disabled`, the others `Enabled`); a saved status (unit P) sends **its own** mode. `CLIENT_MESSAGE_VARIANTS` becomes `["Plain", "SeenMarker", "Typing", "Reaction", "UserStatus"]`; `WRITE_METHODS` is unchanged.
- **Wire read (design D3):** `WireOwnStatus { availability, notifications, duration_secs, custom: Option<CustomStatus>, set_at_micros }`; `ReadRequest::SubscribeUserStatuses { guids: Vec<String> }` (method `subscribe`); `PushEvent::UserStatus { guid, at, status }` is added **with its adapter routing in 1.4** (not before, so no `PushEvent` match breaks): `LiveEvent::OwnStatus(OwnStatus)`.
- **chat-core:** `OwnStatus` (the domain value, no wire names), `Command::SetStatus(StatusChange)`, `Command::LoadOwnStatus` (issued by the engine on `Online` and after a reconnect), `ClientEvent::OwnStatus(Option<OwnStatus>)`, `ClientEvent::StatusSent(OwnStatus)`, `ClientEvent::StatusFailed { reason, offline }`, `LiveEvent::OwnStatus(OwnStatus)` (the feed); `Backend::own_status()`, `Backend::set_status(StatusChange)`.
- **desktop:** `StatusState { Unknown | Loading | Known(OwnStatus) | Sending { previous } }` in `ChatStore`; the pure `status_view(state, now_ms) -> StatusView`; `effective(status, now_server_ms) -> OwnStatus` (expiry); `next_local_midnight_secs(now) -> u32`; selectors `status-pill`, `status-menu`, `status-menu-default|away|busy|dnd`, `status-duration-30m|1h|4h|midnight|none`; unit P `status-menu-saved-<n>`; unit E `status-menu-create`, `status-form`, `status-form-text`, `status-form-save`.

## Precondition: files held by other work

`move-create-actions-to-menu` **unit C is open** (DEPENDENCIES, 2026-11-30): its 3.1 is merged into `integ/move-create-actions-to-menu-c` (`039d139`, files released) but **the unit does not compile before its 3.2 and does not merge to `main` before its 3.3**; 3.2 holds `desktop/src/yandex_backend.rs`, 3.3 `new_chat.rs`, `desktop.rs`, `tests.rs`. The unit's merged files `chat-core/src/backend.rs`, `client.rs`, `model.rs`, `fixtures.rs` and `desktop/src/store.rs` are edited by 1.3-1.6 too. **1.3-1.6, 2.2-2.3 and 3.3-3.4 wait for unit C's merge into `main`** (or for its split, task 5.2 of that change) and for the claims in `.runtime/claims/` to be clear (rules 1, 7); **the Integrator checks `git log main` and the open worktrees for these files when each of those tasks starts.** 0.2-0.5, 1.1, 1.2, 2.1 and 3.1 edit `yandex-proto` and notes only: none is held by unit C, and they may run at once, in the file order of "Who writes where". 1.4 edits `yandex_backend.rs` and the `yandex-proto` push decoder together on purpose (see "Merge units").

## Merge units

- **S-proto** = 1.1, 1.2 on `integ/add-own-status`: `yandex-proto` only, and **compile-safe by construction**: it adds no `PushEvent` variant, so the exhaustive `match` on `XivaEvent::Push(..)` in `yandex_backend.rs` and the other consumers are untouched; the probe is the consumer of every new item (a `lib` `pub` item is no `dead_code`).
- **0.4** (the live write) needs 1.1 and 1.2 merged into the integration branch (it uses the probe commands) and runs before 1.3.
- **S-app** = 1.3, 1.4, 1.5, 1.6 on the same branch, merged to `main` **together** after S-proto, 0.4, 0.5 and unit C of the menu change (rule 3: a command, a backend method or a store method with no sender is `dead_code`; the menu is the sender). **1.4 adds `PushEvent::UserStatus` (decoder, name mapping in `xiva.rs`) together with its real adapter routing in `yandex_backend.rs` (`LiveEvent::OwnStatus`)**, so every `PushEvent` consumer is updated in the same unit and no no-op arm exists (rule 2). 1.7 gate, 1.8 live check, 1.9 merge.
- **P** = 0.3 (the `get_buckets` read, `ALLOWED_METHODS` 8 to 9 and the probe's `buckets --keys`; it **merges alone before S**: the probe is its consumer, so unit S never changes the allowlist), 2.1 (parser and the probe's counts; merges alone, the probe is its consumer), then **P-app** = 2.2, 2.3 after S-app; 2.4 gate, 2.5 merge.
- **E** = 3.1 (request, registry path, probe) alone; 3.2 live write; 3.3, 3.4 (app) after P-app and 3.2; 3.5 gate, 3.6 live check, 3.7 merge. If 3.2 is refused or fails, **5.2** splits E off.
- Research 0.1 (done), 0.2, 0.5 merge as docs.

## 0. Research

- [x] 0.1 [static] The gap and the web client's status path
  - **Owns:** `research.md` (R1-R6; written with the proposal, closed).
  - **Done (2026-11-30, with the proposal):** R1 (15 elements: present / partial / missing / planned, with evidence), R2 (the status `push`, the body, the durations, the read, the own-guid `subscribe`, client-side expiry; build 3.7.5), R3 (saved statuses are the bucket `custom_user_statuses`, `get_buckets` / `set_bucket`), R4 («На встрече» is a two-switch preference, not a status), R5 (presence is the heartbeat, separate), R6 (what is still unknown). Nothing touched the account.

- [x] 0.2 [static] Compare the web client's `push` frame and reply with the repository's, field by field
  - **Owns:** `research-static.md` (new), nothing else.
  - **Depends:** none.
  - **Do:** read the repository's common `push` frame (`write.rs`: `Meta.Origin`, `ClientSupportedFeatures`, the `LogData` field if any, how a reply's `Status` / `MessageInfo` is read for the existing variants) against the web client's `buildInMessage` and `deserializePushResponse` (public bundle, the build `https://yandex.ru/chat/` names then; record its URL and size). Record: (a) every field the web client sends with `UserStatus` that the app's frame lacks or differs in; (b) the reply fields the app must read (`Status`, `MessageInfo.Timestamp`) and which `Status` values the web client treats as success; (c) what the web client does with `CustomStatus.Localizations` and `IconName` when it **writes** (R2 says only `Text` and `Emoji`); (d) the validation it applies to a custom text (R3: 75 characters, line breaks filtered) and to the durations. Mark each [checked] with file and symbol.
  - **Done when:** (a)-(d) are answered as "web client sends X" or "not determined"; 1.1 can be written from the text alone.
  - **Done (2026-11-30, `os/research`):** `research-static.md` (build 3.7.5, `app.js` 4 125 153 B, hashes recorded): (a)-(d) answered, each [checked] with its symbol. **Findings for 0.5 and 1.x** (section 7 of that file): «До конца дня» is the next local midnight **minus 60 s** (the web client's `uw`), zero or negative in its last minute, not the midnight R2/D5 assume; the web client sends `NotificationMode: 0` explicitly; the reply field is `MessageInfo.TimestampMcs`; success also includes `Status` 9 and an absent `Status`, a missing `MessageInfo` is a failure there; it rolls back and retries (3 attempts); `Localizations`/`IconName` are never written; the text rule is `trim` non-empty and untrimmed length at most 75. Nothing touched the account.

- [x] 0.3 [code] [live, reads only] `get_buckets` and the shapes of the own status and the saved statuses
  - **Owns:** `crates/yandex-proto/src/request.rs` (`ReadRequest::GetBuckets`, `ALLOWED_METHODS` 8 to 9 and the tests that pin them), `crates/yandex-proto/src/client.rs` (`buckets_raw`), `crates/yandex-proto/src/bin/bt-probe.rs` (`buckets --keys`, first of the file's chain), `research-live.md` (new; section "R7"). Merges **alone, before unit S** (P-proto; see "Merge units").
  - **Depends:** 0.2; the live slot free; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat.
  - **Tests (red first):** (a) `GetBuckets` has method `get_buckets` and the exact body of R3 (`version`, `versions`); (b) `ALLOWED_METHODS` has 9 names and still contains no `set_bucket`; it stays disjoint from `MANAGE_METHODS`; (c) the probe prints key paths and value kinds and **never a value** (a sentinel text in a scripted reply does not appear in the output; the pattern of `user-keys`); (d) the probe sends no write.
  - **Do:** as design D7 (the read only). Then with the probe, reads only: (1) `user-keys --whoami` on the account's own guid: the key paths of `UserStatusInfo` (`Timestamp`, `UserStatus` and below) as they are **today**; (2) `buckets --keys`: which buckets exist, whether `custom_user_statuses` and `preferences` are there, the number of saved statuses, the key paths and kinds of an entry (are `availability` and `notification_mode` numbers or strings), the bucket `version` kind; **no text, no emoji, no name**. Record booleans and counts only.
  - **Verify (VM):** `cargo test -p yandex-proto`, `cargo fmt --all --check`, `cargo build --workspace --all-targets` (0 warnings), `cargo clippy -p yandex-proto --all-targets` (no new warning).
  - **Done when:** the tests are green and red before; R6 items 4 and 5 are answered or marked not observable in `research-live.md`; the live slot is released.
  - **Done (2026-11-30, `os/p03`; code commit `6203971b6b`, merges alone as P-proto):** `ReadRequest::GetBuckets { version }` (registry, cookie only, body `{"version": <u64>, "versions": {}}`), `ALLOWED_METHODS` 8 to 9 (no `set_bucket`; disjoint from `MANAGE_METHODS`), `Client::buckets_raw`, `bt-probe buckets [--keys]` (counts, names, shapes of `custom_user_statuses` and `preferences` only; the usage text and README say it is a read and `BT_WRITE_ONLY_CHAT` does not apply). Red first (the 8-vs-9 pin, then the missing variant, `buckets_raw` and `buckets_report`); VM: `cargo test --workspace` green, `cargo fmt --all --check` clean, `cargo build --workspace --all-targets` 0 warnings, clippy 9 warnings (the baseline, none in the touched files). Live (reads only): `research-live.md` R7. The server accepted `version` 0 with `versions` `{}` and returned 11 buckets; the two records read below the name (`custom_user_statuses`, `preferences`) are `{bucket_name, bucket_value, version}` (**`bucket_value`**, not `data`); `custom_user_statuses` holds 4 entries `{text, emoji, availability: number, notification_mode: number}`; `preferences` has two bools; the other nine records' keys were **not observed**. The own `UserStatus` in `whoami` was an empty object (no status set), and `get_users_data` had no status key in that unset state (a populated state is not observed). R6 item 4 answered for those two buckets; item 5 **not observable** by the reads made (the first write decides). The shape of the bucket `status` was not read (named only). The live slot is released with the claim's awaiting-merge.

- [ ] 0.4 [live] [approval] The one real status write, through the probe
  - **Owns:** `research-live.md` (section "R8"), `crates/yandex-proto/tests/fixtures/live-own-status.json` (new, sanitised), `crates/yandex-proto/tests/wire_fixtures.rs` (its test, after 1.2 in the file order).
  - **Depends:** 1.1, 1.2 merged into the integration branch (the probe's `status-set` and `status-watch`); 0.3; **the user's approval**, asked with: the exact status (**recommended: «Нет на месте» for 30 minutes, no text, no emoji**; it ends by itself), **that colleagues will see it** and that «Нет на месте» does not turn notifications off, the exact command lines, the **reset** to «В сети» as a second write, and that the account's other devices (the web client open as the second observer) will show it; the live slot free (rule 5). A «Не беспокоить» or a custom text is **not** part of this task (a text is the user's own; see 3.2).
  - **Do (VM `bt-vm`, release probe):** (1) with `BT_WRITE_ONLY_CHAT` **set** run `status-set away --minutes 30 --confirm-status` and record that it is refused with exit 2 and **no request**; (2) start `status-watch` (a read: the own-guid `subscribe`; the push is **not decoded yet**, so the transport drops it as `Ignored` and the observation is **log-based**: the run's log file holds `push ignored` with its kind at `debug` and the raw body (`push frame`) at `trace`; this run sends **no text**, so the trace holds none; the key paths are read from that file with `jq` and no value is copied) in a second connection; (3) **unset the variable for this one command** and send the status once, never retried; record the reply (`Status`, the `MessageInfo` keys, no ids); (4) `user-keys --whoami` again: the populated `UserStatusInfo` key paths and value kinds, the `Duration` unit (seconds expected), whether `Timestamp` equals the reply's; (5) what `status-watch` printed (does the own push arrive; does the `subscribe` reply carry the status; does the web client, opened by the user, show it); (6) **reset**: `status-set default --confirm-status` once, then `whoami` shows no status (`{}` or a default) and the watcher saw the push; (7) answers to R6 items 1-3 and 6 (the server's treatment of `Duration`; the shape after the reset). Booleans, kinds and counts only; the fixture carries a sanitised shape with sentinel values.
  - **Done when:** each of R6 1-3 is answered or marked not observable; **the account is left with no status** (confirmed by a read); the live slot is released. **A refusal by the server is a result, not a blocker:** it routes to 0.5 (the design changes) and, for unit S, to a new decision of the user.

- [ ] 0.5 Close the research: fix the design and the tasks
  - **Owns:** `design.md` (D2, D3, D5), `tasks.md` (1.x wording), the deltas `specs/own-status/spec.md` and `specs/message-sending/spec.md` (if a rule changes), `proposal.md` (open questions).
  - **Depends:** 0.2, 0.3, 0.4.
  - **Do:** write "Result" under D2/D3 with what the server did (the exact wire values, the reply, the push and the subscribe reply); mark which of D5's rules the reply shape allows (the acknowledged timestamp); fix 1.3-1.6 for any difference; if the server refuses the status write from this account, **stop and ask the user** before 1.3 (the control would be read-only: a different, smaller change). Mark the open questions O1-O7 that need the user's word.
  - **Done when:** `openspec validate add-own-status --strict` is valid with the text the code will be written against.

## 1. The status [unit S-proto, then S-app]

- [x] 1.1 `WriteRequest::SetStatus` and `bt-probe status-set` (no app code)
  - **Owns:** `crates/yandex-proto/src/write.rs`, `crates/yandex-proto/src/bin/bt-probe.rs` (`status-set`), `crates/yandex-proto/tests/probe_write_guard.rs`, `crates/yandex-proto/src/request.rs` (the module doc line only: it lists what is not representable), `crates/yandex-proto/src/xiva.rs` and `crates/yandex-proto/src/client.rs` (`push_raw` only, added by the reply observation below), `README.md` (the probe lines).
  - **Depends:** 0.2 (the frame).
  - **Tests (red first; none compiles before the variant exists):** (a) the frame of `SetStatus` for each availability: method `push`, `ClientMessage` is exactly `{ "UserStatus": {...} }` with `Availability` 0-3 and `NotificationMode` **always present** (the web client sends it explicitly, `0` included: `research-static.md` sections 3 and 7): `1` for `DoNotDisturb`, `0` (the key present, not absent) for the other three; `Duration` in whole seconds and **absent** (not 0) when the status has no end (the type holds nonzero seconds, so the web client's `ceil(ms / 1000)` and its omission at exactly 0 are the caller's conversion, task 1.5, not this task's); `CustomStatus` absent without a custom status. The reply is not touched: `parse_commit` already reads `MessageInfo.TimestampMcs` (the field design D5 calls the reply's timestamp; the existing reply tests pin it); (b) `CLIENT_MESSAGE_VARIANTS` is the five names and the existing variant-list test passes with it; `WRITE_METHODS` is `["push"]`; no `Heartbeat` variant exists (the module doc and a test: a `Heartbeat` key is not in the list); (c) the frame's common part (`Meta`, features) is the one of the other variants; (d) `status-set <availability> [--minutes N | --until-midnight] --confirm-status`: without `--confirm-status` it prints what it would send and exits 2 with no request; with the guard `BT_WRITE_ONLY_CHAT` **set to anything** it is refused with exit 2 and no connection (the pattern of `create-channel`); (e) a sentinel `CustomStatus` text never appears in the probe's output or in `Debug` of the request.
  - **Do:** as design D2 and D4 (probe half). `custom` is accepted by the type for unit P but the probe offers no text option: the one real write of 0.4 sends none.
  - **Verify (VM):** `cargo test -p yandex-proto`, fmt, build 0 warnings, clippy no new warning.
  - **Done when:** the tests are green and (a), (b), (d) were red before; **no request was sent to any account**.
  - **Done (2026-12-01, `os/p11`; code commits `64152b1195` and `6a23b91a8f` (the reply observation), test (a) corrected first in `be0a843f79`):** `Availability`, `Notifications`, `CustomStatus` (its `Debug` names neither text nor emoji), `StatusChange::builtin` (`Disabled` for `DoNotDisturb` only), `WriteRequest::SetStatus`, kind `status`; the frame carries `NotificationMode` always (0 included), `Duration` only with an end (nonzero seconds, so the web client's `ceil(ms / 1000)` is the caller's, 1.5) and `CustomStatus` only when custom; `CLIENT_MESSAGE_VARIANTS` is the five names, `WRITE_METHODS` still `["push"]`, no `Heartbeat`. `bt-probe status-set` (`default|away|busy|dnd`, `--minutes N` at least 1, `--until-midnight` by the local offset of `date +%z` and never 0 s, the next midnight at exactly midnight, no text option): without `--confirm-status` the plan and exit 2, `BT_WRITE_ONLY_CHAT` set to anything (a status has no chat) refuses with exit 2 before the session and any connection. **Reply observation (main session's addition):** the shared `parse_commit` is unchanged (it still refuses an absent `Status` and `9`, which the web client takes for success: `research-static.md` section 4). `XivaHandle::push_raw` and `Client::push_raw` hand the raw acknowledgement over (`push` is now `parse_commit` of it); `status-set` classifies it itself and prints one line, `ack status=<absent|1|8|9|other> message-info=<true|false> timestamp-mcs=<true|false>`, no reply value; only `other` exits 1. So live 0.4 records what the server really sends and 0.5 decides the app's rule. Red first (VM `bt-vm`, `--locked --offline`): the `write.rs` and `bt-probe` test targets did not compile (`SetStatus`, `StatusChange`, `status_set_args` missing); `probe_write_guard`: `status_set_is_refused_whatever_the_limit_names` and `status_set_without_the_flag_prints_the_plan_and_sends_nothing` failed on the usage text; the observation tests (`ack_report` absent `Status`, `9`, missing `MessageInfo`, missing `TimestampMcs`; `push_raw` of the same acks) did not compile (`ack_report`, `push_raw` missing). Green: `cargo test -p yandex-proto` 258 + 130 + 19 + 25 passed (lib, bt-probe, `probe_write_guard`, `wire_fixtures`), `cargo fmt --all --check` clean, `cargo build --workspace --all-targets` 0 warnings, `cargo clippy -p yandex-proto --all-targets` 3 lib warnings (`wire.rs`, `ws.rs`, `xiva.rs:127`, in code this task did not touch: none new). No request was sent to any account.
  - **Integrator note (2026-12-01, merged as `54fce45`):** `status-set` uses `connect_silent` (no subscription id on stdout); untested at unit level: needs a connector seam.

- [ ] 1.2 Read the own status and subscribe to it on the wire; `bt-probe status-watch` (no push variant)
  - **Owns:** `crates/yandex-proto/src/wire.rs` (`WireOwnStatus`, `parse_own_status`), `crates/yandex-proto/src/request.rs` (`ReadRequest::SubscribeUserStatuses`), `crates/yandex-proto/src/client.rs` (`own_status`, the subscription call), `crates/yandex-proto/src/bin/bt-probe.rs` (`status-watch`, after 1.1), `crates/yandex-proto/tests/wire_fixtures.rs`, a **synthetic** fixture (its name says so; the live capture is 0.4's, a separate file).
  - **Depends:** 0.2; 1.1 (`bt-probe.rs` is serial: 0.3, 1.1, 1.2).
  - **Tests (red first):** (a) `parse_own_status` of `{ "UserStatusInfo": { "Timestamp": t, "UserStatus": {} }, "CurrentTime": c }` is "no status" (`Default`, no end, no custom); of a status with `Availability 1`, `Duration 1800`, `CustomStatus { Text, Emoji }` is exactly that; an `Availability` outside 0-3 or missing is `Default`; a blank `Text` is no custom status; `Duration` is seconds (1800 gives 30 minutes); (b) `SubscribeUserStatuses { guids }` has method `subscribe` (already allowed; `ALLOWED_METHODS` stays at the nine of 0.3) and the exact body of R2 (`ToGuids`, `TtlMcs`, `MessageBodyTypes: [26]`, `ClientSupportedFeatures`); an empty guid list is refused by the type, not sent; (c) the subscribe reply's `LastMessages[]` is read with the same reader; (d) a push carrying `UserStatus` is **still** `PushEvent::Ignored` here (the decoder gets its variant in 1.4); the existing heartbeat push fixture stays `Ignored`; (e) `status-watch [--seconds N]` is a read: the allowlist and write-set tests are unchanged; it subscribes the own guid, keeps the connection for N seconds and prints **only** the parsed subscribe reply as kinds and booleans (availability name, has duration, has custom status), **never** a status text (a sentinel in a scripted subscribe reply does not appear in its output); it prints no push, because `Ignored` pushes never leave the transport (`xiva.rs` logs them and does not emit them).
  - **Do:** as design D3 (read half). `PushEvent` is **not** touched: a new variant would break the exhaustive match in `yandex_backend.rs` (held by unit C) and could only be fixed there, with a no-op arm that rule 2 forbids.
  - **Verify (VM):** `cargo test -p yandex-proto`, fmt, build 0 warnings, clippy no new warning.
  - **Done when:** the tests are green and (a), (b) were red before; no write was sent; the workspace still compiles with no change outside `yandex-proto`.

- [ ] 1.3 chat-core: the status in the engine
  - **Owns:** `crates/chat-core/src/model.rs` (`OwnStatus`, `StatusChange`, the commands and events of the Contracts), `backend.rs` (two methods), `client.rs` (the engine path and the `Backend` test double), `fixtures.rs`.
  - **Depends:** 1.1, 1.2 merged; 0.5; **unit C of `move-create-actions-to-menu` merged** (Precondition). Merges only with 1.4-1.6 (rule 3).
  - **Tests (red first, with the fake backend of the creation tests):** (a) the engine becomes `Online` → exactly one `Backend::own_status()` call and `ClientEvent::OwnStatus(..)`; after a reconnect again; a failed read gives `OwnStatus(None)` and no retry loop; (b) `Command::SetStatus(c)` makes exactly one `Backend::set_status(c)` call; offline: `StatusFailed { offline: true }`, no call; (c) a second command while one is in flight is ignored; (d) a rejection gives `StatusFailed { reason }` and no resend; (e) an `Unknown` outcome gives `StatusFailed` and **one** `Backend::own_status()` re-read, no resend; (f) the acknowledged reply gives `StatusSent` carrying the sent status and the reply's timestamp; (g) the feed: a `LiveEvent::OwnStatus` gives `ClientEvent::OwnStatus(Some)`; the same status twice is one event; (h) nothing in the engine sends a status on its own: after start, reconnect and a feed event the fake saw **no** `set_status`.
  - **Do:** as design D3 and D5.
  - **Verify (VM):** `cargo test -p bt-chat-core`, fmt; the workspace compiles only with 1.4-1.6.
  - **Done when:** (a)-(h) green in the unit branch, (a)-(g) red before; no stub or `allow(dead_code)`.

- [ ] 1.4 `YandexBackend`: the guarded write and the reads
  - **Owns:** `crates/desktop/src/yandex_backend.rs` (the two methods, `status_guard`, the subscription start, **the `XivaEvent::Push(PushEvent::UserStatus{..})` routing arm**, tests), `crates/yandex-proto/src/wire.rs` (`PushEvent::UserStatus`, the push branch of `decode_push`), `crates/yandex-proto/src/xiva.rs` (the event's name in the log mapping), `crates/yandex-proto/tests/wire_fixtures.rs` and the live-capture fixture of 0.4 as input (file order in "Who writes where").
  - **Depends:** 1.3 (same unit); 0.4 (the live capture of the push).
  - **Tests (red first):** (a) `status_guard` is the first thing: with `BT_WRITE_ONLY_CHAT` set, `set_status` returns `Failed(Rejected { permanent: true })` with the reason of D4 and a scripted socket receives **no** request, the log holds the kind only; (b) unset: a scripted socket receives one `push` with the exact frame of 1.1 and the reply gives the acknowledged status; (c) a rejection `Rejected`, a dropped connection `Unknown`; (d) `own_status` maps `WireOwnStatus` to `OwnStatus` including the expiry fields; (e) with logging at **`debug`** the log lines of a write, of a read of the own status and of a routed push hold kind and outcome and **not** the text or the emoji (sentinel text, pattern of the creation log test); `trace` is the documented exception (design D10); (f) the own-guid `subscribe` is sent once per connection with the guid of the account and renewed at the subscription cadence; (g) **decoder:** a push whose `ClientMessage` holds `UserStatus` decodes to `PushEvent::UserStatus { guid, at, status }` (from the live fixture of 0.4 and a synthetic one with a status text); one without a sender stays `Ignored`; the heartbeat fixture stays `Ignored`; (h) **routing:** a scripted push from the own guid becomes `LiveEvent::OwnStatus` carrying the mapped status, one from another guid becomes **nothing** (no `LiveEvent`), and there is no `PushEvent` arm that is empty by construction: `cargo build` of the workspace is the check that the `match` is exhaustive; (i) `Debug` of `PushEvent::UserStatus` does not print the text; the probe's `{push:?}` line (`bt-probe.rs`) therefore carries none.
  - **Do:** as design D3 and D4.
  - **Verify (VM):** `cargo test -p blazing-telesram yandex_backend`, `cargo test -p yandex-proto`.
  - **Done when:** (a)-(i) green and (a), (b), (e), (g), (h) red before.

- [ ] 1.5 `ChatStore`: state, expiry, the pure view
  - **Owns:** `crates/desktop/src/store.rs` (`StatusState`, `set_status`, `status_view`, `effective`, `next_local_midnight_secs`, the expiry wake-up, and their tests in the file's test module).
  - **Depends:** 1.3 (same unit).
  - **Tests (red first):** (a) `status_view` for `Unknown`/`Loading`/failed read shows **no availability name and no «В сети»**; `Known(Away)` names «Нет на месте»; a custom emoji and text appear; `DoNotDisturb` or `Disabled` shows notifications off; `Sending` names the previous status and says it is being sent; (b) `effective`: `Duration 0` never expires; a 30-minute status is `Default` at `set_at + 30 min` exactly and not at one millisecond before; (c) `next_local_midnight_secs` at 15:00, 23:59:59, exactly 00:00 and across a DST change day; at least 1; (d) leaving `Online` makes the state `Unknown` (nothing from the earlier connection is kept); (e) the expiry wake-up changes the view and sends **no** command; (f) `StatusSent` replaces the status, `StatusFailed` keeps the previous one and exposes the reason; (g) `Debug` of the state never prints a sentinel text.
  - **Do:** as design D3, D5, D10.
  - **Verify (VM):** `cargo test -p blazing-telesram store`.
  - **Done when:** (a)-(g) green, (a)-(f) red before.

- [ ] 1.6 The pill, the menu, the durations
  - **Owns:** `crates/desktop/src/desktop.rs` (the pill row, the menu and duration panels, the handlers), `crates/desktop/src/desktop/composer.rs` (`dismiss`: the status menu's Escape arm, top-down), `crates/desktop/src/tests.rs` (a section "status").
  - **Depends:** 1.4, 1.5 (same unit); the answer to O1 (the placement; the tests read the pill's position from its selector, not from numbers).
  - **Tests (red first):** (a) `status-pill` is shown below the header row and above the filters, `menu-button` and `search` keep their selectors and bounds (the menu change's tests are unchanged and green); (b) offline or connecting: the pill opens the menu, every entry is drawn disabled and a click sends no command; (c) online: `status-menu` lists default, away, busy, dnd in that order; «В сети» sends one `Command::SetStatus` with `Default`, no duration and closes the menu; (d) «Нет на месте» opens the duration panel and sends nothing; each of the five durations sends one command with that duration (`1800`, `3600`, `14400`, the midnight value from an injected clock, none); «Не беспокоить» carries `Disabled` notifications, the others `Enabled`; (e) while `Sending` the pill names the previous status and says it is being sent, a second choice sends nothing; after `StatusSent` it shows the new status; after `StatusFailed` it keeps the previous one and shows the reason; (f) Escape closes the duration panel first, then the menu; a second press of the pill closes the menu; the «≡» menu and the status menu are never open together; (g) with the guard simulated by a failing backend the reason names the limit and nothing else changes; (h) nothing is sent when the app opens, reconnects or a timed status ends (the fake sees no `set_status`).
  - **Do:** as design D1, D6; the control says nothing about presence (no «online» wording anywhere).
  - **Verify (VM):** `cargo test -p blazing-telesram`, fmt, build 0 warnings, clippy no new warning.
  - **Done when:** (a)-(h) green and (a), (c), (d), (f) red before.

- [ ] 1.7 Gate on `integ/add-own-status`, S-proto and S-app merged into it
  - **Owns:** `research-gate.md` (new; section "Gate S").
  - **Depends:** 1.1-1.6.
  - **Do (VM `bt-vm`, own `~/bt/src-status`, `--locked --offline`):** `cargo fmt --all --check`; `cargo build --workspace --all-targets` (0 warnings); `cargo test --workspace`; `cargo clippy --workspace --all-targets` (not above the baseline in `DEPENDENCIES.md`, none in the touched files); `cargo xwin check --workspace --all-targets --target x86_64-pc-windows-msvc`; the Linux VM run; `openspec validate --all --strict`; no `allow(` added; `git diff <merge of 0.3>..HEAD -- crates/yandex-proto/src/request.rs` shows only the module doc and `SubscribeUserStatuses` (`ALLOWED_METHODS` is **the nine names 0.3 left**: unit S changes none, and `set_bucket` is not in it); `CLIENT_MESSAGE_VARIANTS` has exactly the five names.
  - **Done when:** each result is recorded with its totals; a failure is fixed in the owning task, not here.

- [ ] 1.8 [live, reads only] App check of the status control (the guard set)
  - **Owns:** `research-live.md` (section "App check S"), screenshots under `.runtime/vm/`.
  - **Depends:** 1.7; the slot free.
  - **Do:** release build of the integration branch in the VM, started with `BT_WRITE_ONLY_CHAT` set to an id that matches **no chat**. No account write. Record booleans and counts only (no name, no text): (a) the pill shows the account's status after start (what the 0.4 reset left: «В сети» or none) and is **not** «В сети» before the read answers; (b) the menu lists the four entries, screenshot; (c) «Нет на месте» → «На 1 час» shows the refusal naming the limit, the pill keeps its status, and the log has **no** `push` line of kind `set_status` sent (the log lists kind and outcome only); (d) the status changed in the web client by the user (needs-user, optional) appears in the pill without a restart; (e) the profile still opens and still shows no control that changes the status. Screenshots are deleted after reading (real names).
  - **Done when:** (a)-(c), (e) are recorded as true/false (d as true/false/not run); the live slot is released.

- [ ] 1.9 Merge unit S into `main` (the Integrator)
  - **Owns:** none.
  - **Depends:** 1.7, 1.8, 0.4, 0.5.
  - **Do:** merge `integ/add-own-status` into `main` `--no-ff`; the Integrator records the merge hash; rerun `cargo build --workspace --all-targets` and `cargo test --workspace` on `main` in the VM.
  - **Done when:** `main` carries unit S with a green run; **the status control has shipped** (the four availabilities with durations), whatever the state of P and E.

## 2. Saved statuses, read and apply [unit P]

- [ ] 2.1 Parse the saved statuses (`yandex-proto` only)
  - **Owns:** `crates/yandex-proto/src/wire.rs` (`WireSavedStatus`, `parse_saved_statuses`), `crates/yandex-proto/src/bin/bt-probe.rs` (`buckets --keys` prints the counts of parsed and skipped entries), `crates/yandex-proto/tests/wire_fixtures.rs`, a sanitised fixture.
  - **Depends:** 0.3 (the request and the shapes); 0.5; 1.2 (file order of `wire.rs`, `bt-probe.rs`).
  - **Tests (red first):** (a) a bucket reply with the bucket `custom_user_statuses` of two entries parses to exactly those (text, emoji, availability, notification mode); (b) an entry with a blank text, a missing emoji, an availability outside 0-3 or a sixth entry is dropped and counted in `skipped`; (c) a reply without that bucket, or with an empty `statuses`, is an empty list, not an error; (d) the other buckets (`preferences`) are not returned (a sentinel in them never appears); (e) the entry's enums are read in the form 0.3 observed (numbers or strings; if both occur both are accepted and the test covers both).
  - **Do:** as design D7; the fixture uses sentinel texts.
  - **Verify (VM):** `cargo test -p yandex-proto`, fmt, build 0 warnings, clippy no new warning.
  - **Done when:** green; (a), (b), (d) red before. Merges alone (P-proto): its consumer is the probe's `buckets`, which prints counts only, never a text.

- [ ] 2.2 chat-core, backend and store: the saved statuses
  - **Owns:** `crates/chat-core/src/model.rs`, `backend.rs`, `client.rs`, `fixtures.rs` (a `SavedStatus` value, `Backend::saved_statuses()`, the engine path), `crates/desktop/src/yandex_backend.rs`, `crates/desktop/src/store.rs`.
  - **Depends:** S-app on `main`; 2.1. Merges only with 2.3.
  - **Tests (red first):** (a) the engine reads the saved statuses with the own status on `Online` and after a reconnect; a failed read gives an empty list and no retry loop; (b) the store clears them when the connection leaves `Online` and never caches them (no row in the offline cache); (c) the backend maps entries to `SavedStatus` and logs a count, never a text (sentinel); (d) applying one is a `SetStatus` carrying `custom` and the entry's own notification mode (the engine sends **one** `set_status` and no bucket write, D7).
  - **Do:** as design D7.
  - **Verify (VM):** `cargo test -p bt-chat-core`, `cargo test -p blazing-telesram store`, `cargo test -p blazing-telesram yandex_backend` (one name filter per command).
  - **Done when:** green and (a)-(d) red before.

- [ ] 2.3 The saved statuses in the menu
  - **Owns:** `crates/desktop/src/desktop.rs`, `crates/desktop/src/tests.rs` (a section "saved statuses").
  - **Depends:** 2.2 (same unit).
  - **Tests (red first):** (a) with two saved statuses the menu lists them below a separator after the four availabilities, each with its emoji and text, in the server's order; with none, only the four; (b) choosing one opens the duration panel; a duration sends one command with that status's availability, notification mode, emoji and text; (c) exactly one request that changes state is sent (no bucket write); (d) offline they are disabled like the rest; (e) a saved status whose text is long is cut in the menu and complete in the command.
  - **Do:** as design D6, D7.
  - **Verify (VM):** `cargo test -p blazing-telesram`, fmt, build 0 warnings, clippy no new warning.
  - **Done when:** green and (a)-(c) red before.

- [ ] 2.4 Gate on the integration branch with P merged
  - **Owns:** `research-gate.md` (section "Gate P").
  - **Depends:** 2.1-2.3.
  - **Do:** the commands of 1.7; `ALLOWED_METHODS` has nine names, `get_buckets` is in it and `set_bucket` is not; `MANAGE_METHODS` unchanged; `CLIENT_MESSAGE_VARIANTS` unchanged since 1.7.
  - **Done when:** each result is recorded with its totals.

- [ ] 2.5 [live, reads only] App check of the saved statuses, then merge unit P into `main` (the Integrator)
  - **Owns:** `research-live.md` (section "App check P", after 1.8, before 3.2).
  - **Depends:** 2.4; 1.9 merged; the slot free; the guard set to an id matching no chat. **Do:** in the manner of 1.8: the menu lists the saved statuses as a count and a screenshot read and deleted, none applied (booleans and counts only).
  - **Done when:** `main` carries P with a green run.

## 3. Create, change, remove a saved status [unit E; gated]

- [ ] 3.1 `set_bucket` for the saved statuses and `bt-probe` (no app code)
  - **Owns:** a new `crates/yandex-proto/src/bucket.rs` (the closed set and `BucketWrite`), `crates/yandex-proto/src/registry.rs` (`RegistryClient::write_bucket(&BucketWrite)`: **`manage(&ManageRequest)` takes only `ManageRequest`, so the shared mutation path (CSRF token, multipart `request`, one send, `ManageError` classification) is factored out of `manage` into a private function both call**), `crates/yandex-proto/src/lib.rs` (`pub mod bucket;` and its re-exports), `crates/yandex-proto/src/client.rs` (a `Client` method), `bin/bt-probe.rs`, `tests/probe_write_guard.rs`, `README.md`.
  - **Depends:** 0.3, 0.5, 2.1 (the entry shape; the file order in "Who writes where").
  - **Tests (red first):** (a) `BucketWrite::CustomStatuses { statuses, version }` has method `set_bucket` and the exact body of R3 (`bucket_name: "custom_user_statuses"`, `bucket_value: { statuses }`, `version`); there is **no** variant that names another bucket (`preferences` is unrepresentable); (b) the closed write set is exactly `["set_bucket"]`, disjoint from `ALLOWED_METHODS` and from `MANAGE_METHODS`; (c) more than five entries, a blank or 76-character text and an unusable emoji are refused by the type, nothing sent; (d) the probe's `saved-status-set` needs `--confirm-bucket`; (d2) **the shared path:** `create_chat` through `manage` and `set_bucket` through `write_bucket` both send the CSRF header and the multipart `request` once, never retry, and classify identically (scripted registry; the existing `manage` tests stay green, unchanged); with the guard set it is refused with exit 2 and no connection; (e) the conflict rule of D9 as a pure function: any version mismatch is a "list changed" outcome and **no path resends** (neither the stale whole list nor the edit merged onto the fresh one).
  - **Do:** as design D9. No `Backend`, engine or UI code.
  - **Verify (VM):** `cargo test -p yandex-proto`, fmt, build 0 warnings, clippy no new warning.
  - **Done when:** green and red before; **no request was sent to any account**.

- [ ] 3.2 [live] [approval] One real saved-status write, through the probe
  - **Owns:** `research-live.md` (section "R9"), `crates/yandex-proto/tests/fixtures/live-set-bucket.json` (new, sanitised), `wire_fixtures.rs` (its test).
  - **Depends:** 3.1 merged; 1.9 (unit S on `main`); 2.5 (the live-slot order: it writes `research-live.md` before this task); **the user's approval**, asked with: the throwaway text and emoji **the user chooses** (it is their account's settings and other people do not see the saved list, but it can be applied and seen), the exact command lines, that **the user's own saved statuses are read first and the write adds one entry and then removes exactly that entry**, that a `version` conflict is shown, not retried, and the effect (a changed list on the account's settings, visible in the web client); the slot free.
  - **Do:** (1) guard set: `saved-status-set` is refused, no request; (2) read the bucket (`buckets --keys`): the count and the `version` kind; (3) unset the guard for this one command: add one entry; record the reply (keys, no ids), the new `version`, that the web client shows it; (4) remove exactly that entry with a second write and confirm by a read that the list is as before (count and key paths); (5) record whether the server stored the enums as sent (numbers) and how `object_version_is_mismatch` appears if it occurs.
  - **Done when:** R9 is recorded; the account's saved list is **as before** (confirmed by a read); the slot is released. A refusal or failure routes to 5.2.

- [ ] 3.3 chat-core, backend and store: create, change, remove
  - **Owns:** `crates/chat-core/src/model.rs`, `backend.rs`, `client.rs`, `fixtures.rs`, `crates/desktop/src/yandex_backend.rs`, `crates/desktop/src/store.rs`.
  - **Depends:** 2.5 (P merged); 3.2 passed. Merges only with 3.4.
  - **Tests (red first):** (a) `Command::SaveStatus { index: Option, status }` and `Command::RemoveStatus { index }` each make one `Backend` call; offline refuses; the guard refuses (the backend test: no request); (b) a version mismatch re-reads the saved statuses **once**, sends **nothing more** and gives `StatusFailed { reason: changed }`; the fresh list replaces the store's, the user's edit is dropped (scripted replies from 3.2's fixture); (c) the list in the store is replaced only from the acknowledged reply plus a re-read; (d) a sixth entry and a blank or too long text are refused before any call; (e) logs hold kind and outcome, never a text.
  - **Do:** as design D9.
  - **Verify (VM):** `cargo test -p bt-chat-core`, `cargo test -p blazing-telesram store`, `cargo test -p blazing-telesram yandex_backend` (one name filter per command).
  - **Done when:** green and red before.

- [ ] 3.4 The form, «Изменить», «Удалить»
  - **Owns:** `crates/desktop/src/desktop.rs`, a new `crates/desktop/src/status_form.rs` (if the form does not fit in `desktop.rs`), `crates/desktop/src/main.rs` (its module line), `crates/desktop/src/tests.rs` (a section "saved status form").
  - **Depends:** 3.3 (same unit); the answer to the emoji-source question (D9: a fixed list of the web client's default emoji recommended).
  - **Tests (red first):** (a) `status-menu-create` is offered with fewer than five, not with five; (b) the form has `status-form-text`, an emoji choice and a notifications switch; save is disabled for a blank text and for 76 characters, enabled for a usable one; (c) saving sends one `Command::SaveStatus` and then opens the duration panel for it; (d) «Изменить» opens the form filled and save replaces; (e) «Удалить» asks for confirmation; cancelling sends nothing; confirming sends one `RemoveStatus`; (f) Escape closes the form without saving and asks nothing; (g) offline and guarded: save does nothing and the reason is shown; (h) **conflict:** the form is open on a saved status; the list is then changed elsewhere with the same text and emoji but another availability or notification mode; saving gets the version mismatch, shows «список статусов изменился», sends **no second write**, and the menu then shows the fresh entry unchanged by the app's edit.
  - **Do:** as design D6, D9.
  - **Verify (VM):** `cargo test -p blazing-telesram`, fmt, build 0 warnings, clippy no new warning.
  - **Done when:** green and (a)-(f) and (h) red before.

- [ ] 3.5 Gate on the integration branch with E merged
  - **Owns:** `research-gate.md` (section "Gate E").
  - **Depends:** 3.3, 3.4.
  - **Do:** the commands of 1.7; the closed write set is exactly `["set_bucket"]` and names one bucket; `ALLOWED_METHODS` and `MANAGE_METHODS` unchanged since 2.4.
  - **Done when:** each result is recorded with its totals.

- [ ] 3.6 [live, reads only] App check of the form (the guard set)
  - **Owns:** `research-live.md` (section "App check E"), screenshots under `.runtime/vm/`.
  - **Depends:** 3.5; the slot free.
  - **Do:** the guard set to an id matching no chat: open «Создать статус», type a throwaway text, press save: the form shows the guard's reason and the log has **no** `set_bucket` request line; the list is unchanged. **No real save from the app.** Booleans and screenshot paths only.
  - **Done when:** recorded; the slot is released.

- [ ] 3.7 Merge unit E into `main` (the Integrator)
  - **Owns:** none.
  - **Depends:** 3.5, 3.6.
  - **Done when:** `main` carries E with a green run.

## 4. Verification

- [ ] 4.1 Final run on `main`, all merged units
  - **Owns:** `research-gate.md` (section "Final").
  - **Depends:** 1.9, 2.5, 3.7 (or the split of 5.2 done).
  - **Do:** fmt, build 0 warnings, `cargo test --workspace`, clippy not above the baseline, `openspec validate --all --strict`, in the VM, totals recorded.
  - **Done when:** every result is recorded; a failure is routed to the owning task.

## 5. Closing

- [ ] 5.1 `DEPENDENCIES.md` and archive (the Integrator)
  - **Owns:** `openspec/changes/DEPENDENCIES.md`, `openspec/specs/**` (by the archive command), the change directory.
  - **Depends:** 1.9, 2.5, 3.7 (or 5.2), 4.1.
  - **Do:** update `DEPENDENCIES.md` (units, hashes, live results); archive with `openspec archive add-own-status` (the new `own-status` is created from the delta and `message-sending` is modified); remove the integration branch and worktrees; hand the user the list of what is left for them (the status reset after 0.4, the saved-list check after 3.2, the issues of 5.3).
  - **Done when:** `openspec validate --all --strict` is green after the archive; the main specs carry exactly the requirements whose implementation is on `main`.

- [ ] 5.2 The split, only if unit E (or P) cannot finish (3.2 refused, failed or never approved; the user drops the saved statuses)
  - **Owns:** this change's artifacts, a new change directory `add-custom-status-presets/`.
  - **Depends:** the decision; nothing of the split unit merged into `main`.
  - **Do:** **before** the archive of S, so that no requirement or sentence about a split-off unit is published without its implementation. (1) `openspec new change add-custom-status-presets`, and move into it the items of the chosen case below with their live results. (2) Remove them from **this** change. (3) The new change's delta restates the removed requirements and the moved sentences. (4) Both changes validate strictly. **The two cases differ; do only the one that applies.**
    - **Case E only (P stays in this change).**
      - `specs/own-status/spec.md`: delete the requirements «Create a saved status» and «Change and remove a saved status». «Saved statuses» and «Applying a saved status changes nothing else» stay.
      - `research.md`: copy R3's paragraph on «Создать статус», editing and removing (and R4's note) into the new change; the rest of R3 stays.
      - `design.md`: move D9; remove `status-menu-create` from D6 and the `set_bucket` mention from D10 and from D11's E line; D7 stays.
      - `proposal.md`: move the «Unit E» paragraph; in Capabilities drop «create, change, remove in unit E»; in Impact drop the unit E clause (`set_bucket`, `bucket.rs`, `registry.rs`, `lib.rs`) and the «in unit E, writes to the account's settings buckets» clause; drop the `add-custom-status-presets` follow-up line (it is now a real change) and the unit E half of O4 and of O7. Unit P paragraph, Decision 4, O5 stay.
      - `tasks.md`: move 3.x; drop the unit E selectors (`status-menu-create`, `status-form*`) from Contracts, the E line of Merge units and the 3.x entries of Who writes where, and the 3.x mentions in 4.1, 5.1.
    - **Case P (then E too; no saved status stays).**
      - `specs/own-status/spec.md`: delete «Saved statuses», «Applying a saved status changes nothing else» and the two E requirements above. The clauses about saved statuses live inside «Saved statuses», so they go with it; «Do not disturb turns notifications off» and «Status text and emoji are not logged» mention none and stay.
      - `research.md`: move all of R3 and R4's note.
      - `design.md`: move D7 and D9; remove the saved-status entries of D6, the `set_bucket` mention of D10, the unit P/E clauses of D2 and D11.
      - `proposal.md`: move the «Unit P» and «Unit E» paragraphs; drop the saved-status words from Capabilities; drop the Impact lines and sentences for `get_buckets`, `set_bucket`, `bucket.rs`, `registry.rs`, `lib.rs`; drop the follow-up line, Decision 4's bucket sentence, O4, O5 and the saved-status half of O7.
      - `tasks.md`: move 2.x and 3.x; drop the saved-status parts of Contracts, Merge units and Who writes where. `StatusChange.custom` (tested in 1.1) and `OwnStatus`'s custom text for display stay in code; 0.3's merged `get_buckets` read and probe command stay, since they are already on `main`.
  - **Done when:** both changes validate strictly; a search of this change for `saved`, `preset`, `bucket`, `unit P`, `unit E` finds only what the chosen case deliberately kept; the archived `own-status` holds no requirement or clause without an implementation.

- [ ] 5.3 Hand the follow-ups to GitHub (the Integrator, with the user's word)
  - **Owns:** none (issues).
  - **Depends:** 5.1.
  - **Do:** open issues: «На встрече» (two preferences, when the app has calls); presence heartbeat (after issue #72's check); a comment on #65 that the status part is done by this change and the rest (profile name, avatar, chat title and description) stays; a comment on #43 with the per-person `subscribe` payloads of `research.md` R2 and R5.
  - **Done when:** the issues exist or the user declined them.
