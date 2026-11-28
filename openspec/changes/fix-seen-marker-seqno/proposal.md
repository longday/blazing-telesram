# Proposal

## Why

The unread counter of a chat comes back after a reload although the user read the chat in the app: the app's read report never moves the server's read position. Live research (`openspec/changes/archive/2026-11-29-add-notifications-and-badge/research-seen.md`, task LiveSeen, 2026-11-29) found the cause: the app's `SeenMarker` carries `{ChatId, Timestamp}` and no `SeqNo`; the server answers it `status=8 DUPLICATE` and leaves `LastSeenByMeSeqNo` alone, while the same marker with `{ChatId, SeqNo, Timestamp}` (what the web client sends: the message's own seq and timestamp) answers `status=1 FULLY_COMMITTED` and moves it (unread 1 to 0). `yandex-proto` accepts `DUPLICATE` as success, so the app's `push` looked `ok` and nothing was ever reported. The finding surfaced as NB 7.2 finding 2 (the account's private chat showed 9 unread and badge 9 after being read in the app); the notifications and the badge are correct and only show what the server says, so the fix belongs to `read-markers`.

## What Changes

- The read report names the message by **timestamp and sequence number**: `WriteRequest::Seen { chat, timestamp, seq_no }`, encoded `{ChatId, SeqNo, Timestamp}`. A timestamp-only marker can no longer be built (it is a proven no-op).
- The domain `Message` carries the server's `seq` (`Option<i64>`, absent on rows cached before this change and on a just-sent own message until the next history or push copy). The seq travels with the message: `Command::MarkRead { chat, timestamp, seq }` and `Backend::mark_seen(chat, timestamp, seq)`; every caller and every `Backend` fake changes. The desktop reports only a message whose seq is known (a cached message without one is skipped, and is reported once a refreshed copy has it; design D3).
- **A `DUPLICATE` reply to a valid marker is a success** (measured by research 0.1, `research.md`, design D4 outcome A): the first marker at a higher message answers `FULLY_COMMITTED` and moves the position; a repeat of the same marker and a marker for an older message answer `DUPLICATE` and move nothing. `YandexBackend::mark_seen` returns `Ok` for both statuses and logs the `DUPLICATE` at `debug` (chat id and the two numbers, no text); no warning, no retry.
- The diagnostic probe commands of branch `diag/seen` (`911b3f0`) are adopted as a reviewed task: `bt-probe seen <chat> <micros> --seq <n>` (the probe's `seen` requires `--seq`), `chat-counters <chat>` (reads only, numbers and booleans), `delete <chat> <micros>` (write-guarded). The probe-only `WriteRequest::SeenAt` is **not** adopted: `Seen` itself carries the seq (design D6).
- A final live check (task 2.2, needs the live slot and the admin web client as the sender, the consented private chat only) confirms in the real app that reading a chat moves `LastSeenByMeSeqNo` and that a reload keeps the unread at 0.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `read-markers`: two requirements added: the read report names the message by timestamp and sequence number (and is not sent for a message whose seq is unknown); the read position the server holds is what the unread counter shows after a reload (a reload keeps a read chat read).
- `offline-cache`: one requirement added: a message cached before sequence numbers were kept loads without one.

## Impact

- `crates/yandex-proto`: `write.rs` (`Seen` gains `seq_no`; the exact-JSON test), `bin/bt-probe.rs` (`seen --seq`, `chat-counters`, `delete`; the probe's own `Seen` call), `tests/probe_write_guard.rs` (the write set gains `delete`; `seen` needs `--seq`).
- `crates/chat-core`: `model.rs` (`Message.seq`, `Command::MarkRead` gains `seq`), `backend.rs` (`mark_seen` gains `seq`), `client.rs` (`mark_read`, `read_deferred`, `send_read_marker`, the scripted backend and the `Message` literals), `fixtures.rs`, `client/tests/*.rs`.
- `crates/desktop`: `yandex_backend.rs` (`message()` fills `seq` from `wire.seq_no`; `mark_seen` builds the new `Seen`; the `DUPLICATE` handling of D4), `store.rs` (`mark_read`), `desktop/composer.rs` (`check_read` picks the newest visible message that has a seq), `tests.rs`, and every test `Message` literal (about 25 in 11 files; the compiler lists them).
- **File overlaps with open work** (design D7 and tasks.md "Merge units"): chat-core `model.rs`, `backend.rs`, `client.rs`, `fixtures.rs` and `yandex_backend.rs` with UC 2.1 / 3.1 (not started, hold nothing yet); `store.rs` with UC 4.1; `tests.rs` with every unit that appends a section; `write.rs` and `bin/bt-probe.rs` are free. The unit takes a file when it starts it and releases it when it merges (rule 6); the second change rebases.
- No new wire method, no change to the allowlist (`push` stays the only write method; `SeenMarker` stays in `CLIENT_MESSAGE_VARIANTS`).

## Non-goals

- Sending `ReadMarker` (the web client's per-message list; not needed for the counter, research section 1) or `Version`; `ClientSupportedFeatures` stays 0.
- Changing when the app reports (focus, visibility and "at most once per newer message" are as the main spec has them).
- The Allow-persistence part of NB 7.2 and the archive of `add-notifications-and-badge` (NB 7.3 waits for the main session's decision on finding 2; this change is that decision's implementation).
- Explaining how the position reached seq 62 before the research (not established there).

## Follow-ups

- Research 0.1 found that the server does not move the position backwards (an older valid marker is answered `DUPLICATE`, no effect); the design records it (D4) and no code change follows. Whether a `SeqNo` that is not the message's own is honoured is one data point only (`research.md` row e: `DUPLICATE`, no move) and is not relied on. If a later check finds a second cause of the unread counter coming back, a new change.
- `ReadMarker` and `Version` if a later check shows they matter to other clients' unread state.

## Decisions on the Open Questions

1. **Carry the seq or remember it in the adapter?** Decision: carry `seq` on the domain `Message` and pass it through `mark_seen(chat, timestamp, seq)`. Why: the boring one (research "Fix shape" 2): one source of truth, no hidden `(chat, timestamp) -> seq` map that can go stale; the cost is every `Message` literal and every `Backend` fake, which the compiler enumerates.
2. **A `DUPLICATE` reply to a valid marker.** Decision: **success, logged at `debug`** (design D4 outcome A). Why: research 0.1 measured it on the real account: a repeat and a marker for an older message are answered `DUPLICATE` and move nothing, a first higher valid marker is answered `FULLY_COMMITTED` and moves the position, and a first higher valid marker was never answered `DUPLICATE`; so `DUPLICATE` means "the position is already there or further", and a warning per repeat would be noise nobody can act on.
3. **Adopt the probe code?** Decision: adopt (task 1.2), minus `SeenAt`. Why: 2.2 needs `seen --seq`, `chat-counters` and `delete` on `main` (0.1 runs from the `diag/seen` build and does not wait), the cleanup of disposable messages needs `delete`, they are reads or `BT_WRITE_ONLY_CHAT`-guarded writes, and the diagnostic proved its worth; keeping the commands avoids a second throwaway branch next time.
4. **Cached messages without a seq.** Decision: skip the marker until a copy with a seq arrives; no extra fetch. Why: a history catch-up on opening the chat refreshes the newest rows, a live push carries the seq (fixture `live-push-message.json`), so the newest visible message has one within moments; a fetch path would be new code for a transient case.
5. **Live verification.** Decision: one live task (2.2) after the unit is merged, the admin web client as the sender, the private admin chat only, `BT_WRITE_ONLY_CHAT` set. Why: unit tests pin the JSON but only the server shows that the position moves.
