# Design

## Context

See `proposal.md` (Why, Decisions) and `specs/` for what is promised. Evidence: `research-seen.md` of the change `add-notifications-and-badge` (live task LiveSeen, 2026-11-29): on branch `diag/seen` (`911b3f0`, `0d910d5`) at `openspec/changes/add-notifications-and-badge/research-seen.md`, and after the integrator merges it and archives NB at `openspec/changes/archive/2026-11-29-add-notifications-and-badge/research-seen.md`; the numbers below are quoted from it. The grounding in code is at `main` `9a2567e`.

**Observed (research-seen.md, live, numbers only)**
- The app's marker `{ChatId, Timestamp}` is answered `status=8 DUPLICATE`; `LastSeenByMeSeqNo` stays (unread 1 stays 1). The same marker plus `SeqNo` (the message's own seq, `Timestamp` unchanged) is answered `status=1 FULLY_COMMITTED` with `seq_no` in the reply and moves `LastSeenByMeSeqNo` (unread 1 to 0). The web client sends `SeenMarker { ChatId, Timestamp, SeqNo, Version: 0 }` and a separate `ReadMarker { ChatId, Timestamps: [..] }`; `SeqNo` + `Timestamp` alone sufficed (no `Version`, no `ReadMarker`, `ClientSupportedFeatures` 0).
- `unread = LastSeqNo - LastSeenByMeSeqNo` (`wire.rs` `parse_chat`, lines 829-830). A send from the account also moves `LastSeenByMeSeqNo` to the new message.
- **Not tested** (and therefore not claimed anywhere in this change): a repeat of a valid marker, a valid marker at or below the current position (does the server refuse to move back), `SeqNo` without `Timestamp`, a `SeqNo` that is not the message's own, `Version`, `ReadMarker`.

**The path today (code)**
- `desktop/src/desktop/composer.rs` `check_read` picks the newest visible `Delivery::Sent` message of the open chat and calls `store.mark_read(chat, timestamp)` (line 854), once per newer message (`compose.marked`).
- `store.rs:669` `mark_read` sends `Command::MarkRead { chat, timestamp }`; `chat-core/src/client.rs` `mark_read` (2693) dedupes per chat by timestamp (`read_marks`), zeroes the cached unread at once, and either calls `send_read_marker` (2720, a spawned `backend.mark_seen(&chat, timestamp)`, an `Err` is logged at `warn` as "read marker failed") or keeps the newest in `read_deferred` for the reconnect (1186).
- `Backend::mark_seen(chat, timestamp)` (`backend.rs:177`); the one real implementation is `desktop/src/yandex_backend.rs:502`, `self.push(chat, WriteRequest::Seen { chat, timestamp })`; `push` (213) applies `BT_WRITE_ONLY_CHAT`, logs one content-free line and returns `Committed`.
- `yandex-proto/src/write.rs`: `WriteRequest::Seen { chat, timestamp }` encodes `{SeenMarker: {ChatId, Timestamp}}`; its doc comment says "`SeqNo` is optional" (the research disproves it). `parse_commit` accepts status 1 and 8 as success for **every** write (a resent `SendText` is legitimately `DUPLICATE`); `Committed::duplicate()` exposes the status.
- The seq is on the wire type (`WireMessage.seq_no: Option<i64>`, `wire.rs:261`, filled from `ServerMessageInfo.SeqNo` at 788) and is **dropped** by `yandex_backend.rs` `message()` (1437); the domain `Message` (`model.rs:319`) has no seq. A just-sent own message is built by `Engine::outgoing_message` (client.rs 1905, used at 2057 with `Delivery::Sent`) from the send reply's timestamp and has none either.
- The cache stores `Message` as serde JSON with `#[serde(default)]` on fields added later (`delivery`, `reactions`, `important`), so an added optional field loads as absent from an old row.
- `bin/bt-probe.rs` has `seen <chat> <micros>` (timestamp only; the test `probe_write_guard.rs` uses it at lines 194 and 230). Branch `diag/seen` `911b3f0` adds `seen --seq`, `chat-counters`, `delete` and a probe-only `WriteRequest::SeenAt`; that branch forked before `main` changed `write.rs` (`ReplyRef.quote` is `Option<String>` on `main`), so its hunks do not apply by `git cherry-pick` and are ported by hand.

## Goals / Non-Goals

**Goals:** the app's read report moves the server's read position, so a read chat stays read after a reload; one source of truth for the seq (the domain message); the decision about `DUPLICATE` made from a measurement, not a guess; the diagnostic tooling that found the cause kept and reviewed.

**Non-Goals:** `ReadMarker`, `Version`, any change to when the app reports (see `proposal.md` Non-goals); retrying a failed report; a UI for a failed report; fetching a missing seq with a new request.

## Decisions

### D1. The seq lives on the domain message
`chat-core::model::Message` gains `pub seq: Option<i64>` with `#[serde(default)]`: `Some` for a message the server numbered (history and push rows), `None` for a row cached before this change and for an own message built locally after a send until a history or push copy replaces it. The adapter `message()` sets `seq: wire.seq_no`. The cache needs no migration (serde default; spec `offline-cache` "Cached messages keep their sequence number"). Edits and deletions keep the message's seq on the wire rows seen in the fixtures (`research-history-page.json`: the edited and the deleted rows carry their own `SeqNo`), so a replaced copy keeps a seq. [INFERENCE: that a live edit keeps the same `SeqNo` is read from the fixture shape, not from a controlled live edit; live check 2.2 (e) measures it.]
*Alternative:* the adapter remembers `(chat, timestamp) -> seq_no` where it maps `WireMessage` and looks it up in `mark_seen`, falling back to a history read (research "Fix shape" 2, second way). Rejected by the main session: a hidden map that outlives the message list can disagree with it, needs eviction, and the fallback is a new request. The cost of D1 is every `Message { .. }` literal gaining `seq: None` (about 25, in 11 files, listed by the compiler).

### D2. The seq is a required argument from the command down
`Command::MarkRead { chat, timestamp, seq: i64 }` and `Backend::mark_seen(&ChatId, MessageTs, i64)`; `WriteRequest::Seen { chat, timestamp, seq_no: i64 }` encoded `{"SeenMarker": {"ChatId", "SeqNo", "Timestamp"}}`. The `Option` ends at the edge where the UI picks the message (D3): below it a marker without a seq is not expressible, which is the bug. The engine keeps `read_marks: HashMap<ChatId, MessageTs>` (dedupe by timestamp, as today) and `read_deferred: HashMap<ChatId, (MessageTs, i64)>` (the newest pair per chat, sent on the reconnect with its own seq). Every `Backend` fake records the seq it was called with (`client.rs` scripted backend `Call::MarkSeen`-style record, `fixtures.rs`, any desktop fake found with `lsp` references on the trait).
*Alternative:* `Command::MarkRead` keeps `{chat, timestamp}` and the engine reads the seq from the cache (`cache.message(chat, ts)`). Rejected: a cache read per report and a second place that can miss; the UI already holds the message it picked.

### D3. Which message the desktop reports; a cached message without a seq
`check_read` keeps its rule (newest visible `Sent` message, once per newer message) with one more filter: the message must have `seq.is_some()`. A visible newest message without a seq is skipped: nothing is reported for it, `compose.marked` is **not** advanced for it, so the report goes out for it when a copy with a seq replaces it and the timeline is checked again (a history catch-up on opening the chat refreshes the newest rows; a live push carries `SeqNo`, fixture `live-push-message.json`). If an older visible message has a seq, the report names that older message (harmless: it moves the position up to it, and the newer report follows). No new request is made for a missing seq. A just-sent own message has no seq and needs none: a send moves the position (research side finding), and the next incoming message carries its own numbers.
*Open to the implementer, recorded in the task:* whether `check_read` is re-run when only a message's copy changes (not its position or the scroll). If it is not, task 1.1 adds that trigger on the store event that upserts the open chat's messages and says so in its result; the spec scenario "A cached message without a sequence number" is the acceptance.
*Alternative:* fetch the seq with a one-message history read on demand. Rejected (decision 4 of the proposal): new request code for a case that heals within the history refresh that opening the chat already does.

### D4. What a `DUPLICATE` reply to a valid `Seen` means: decided by research 0.1, not here
Today `parse_commit` returns `Ok(Committed { status: 8, .. })` for every write and `YandexBackend::mark_seen` drops it (`.map(drop)`). Whether that is right for a valid marker is **unverified**: the research compared a marker without `SeqNo` (answered `DUPLICATE`, no move) with the first valid one (`FULLY_COMMITTED`, moved). An idempotent server may also answer `DUPLICATE` to a repeat of the same valid marker or to a marker at or below the current position. Research 0.1 measures exactly that (repeat with the same timestamp and seq; a lower seq; and whether `LastSeenByMeSeqNo`, `LastSeenByMeTsMcs` and the unread move each time). The handling is chosen from the result by task 0.2 and carried by task 1.3; **no implementation task (1.1 to 1.3) starts before 0.2 is closed**. The decision lives in one place, `YandexBackend::mark_seen` (it sees `Committed::duplicate()`); `parse_commit` and `push` stay as they are, because `DUPLICATE` is correct for a resent `SendText`.

| Outcome of 0.1 | Handling (recommended) | Why |
|---|---|---|
| **A.** A repeat and a lower seq answer `DUPLICATE` and move nothing (idempotent), a first higher valid marker answers `FULLY_COMMITTED` | `DUPLICATE` for a valid `Seen` is a **success**: `mark_seen` returns `Ok`, logs at `debug` (chat id and the two numbers, no text); no warning | The server is telling us the position is already there; a warning on every repeat (the app reports once per newer message, and a reconnect resends the deferred one) would be noise, and nothing can be done about it |
| **B.** A first, higher, valid marker answers `DUPLICATE` and does not move the position | It is a **failure**: `mark_seen` returns `Err(BackendError::Protocol(..))` naming the status (no text), so the engine's existing "read marker failed" `warn` line fires; no retry | A report that did not move the position is exactly the bug this change fixes; hiding it as success would repeat it |
| **C.** The server refuses to move the position back (a lower seq is `FULLY_COMMITTED` or `DUPLICATE` without effect) but never answers a first higher marker `DUPLICATE` | As A for the lower seq; document that `check_read`'s "older message with a seq" path (D3) may therefore be a no-op, no code change | Not a defect: the newer report follows |
| **D.** Anything else (e.g. a repeat moves the position backwards, or the statuses depend on `Version`) | Stop: record it in `research.md`, put the options here, ask the main session before 1.3 | Not predictable from the one finding |

**Recommendation to the main session while 0.1 is open:** return an *outcome*, not an exception, in cases A and C (success with a debug log), and an error only in B; do not add a `warn` for A. Whether the outcome is also shown as a type (`mark_seen -> Result<SeenOutcome, _>`) is not recommended: the engine would only log it, and the trait gains a type with one consumer. Result of 0.2 replaces this table row by the chosen one.

### D5. Error handling is unchanged
A failed report is still logged at `warn` by `send_read_marker` and not retried; the local unread is already zero (`mark_read`), and the next chat list load shows the server's truth. That is why the bug was silent; the live check (task 2.2) is the guard that the position actually moves.

### D6. The probe: adopt `seen --seq`, `chat-counters`, `delete`, drop `SeenAt`
Adopted as task 1.2, reviewed like any code (it is a reads-only command and two `BT_WRITE_ONLY_CHAT`-guarded writes, so the probe's write set and its tests change):
- `seen <chat> <micros> --seq <n>` builds the real `WriteRequest::Seen { .. }`. A bare `seen <chat> <micros>` is **removed** (a timestamp-only marker is a proven no-op; the probe prints the usage). The probe-only variant `SeenAt` of `diag/seen` is **not** adopted: `Seen` carries the seq (D2), a second variant would be a shim.
- `delete <chat> <micros>` (`WriteRequest::Delete` through the guarded `write_named`): needed to remove disposable test messages; same guard as every probe write.
- `chat-counters <chat>` (a read, outside `BT_WRITE_ONLY_CHAT` like other reads): prints the numeric and boolean keys of the chat's list entry and of `ChatInfo` / `PrivateChatInfo`, and for the 14 newest history rows `timestamp`, `seq` and the body kind; never a title, an id or a text. Reviewed points: the printing is a pure function with a test that a sentinel string value never appears; the body kind comes from the variant name only.
*Alternative:* drop the probe code and keep the research in `research-seen.md`. Rejected: 0.1 and 2.2 need the same three commands, the cleanup needs `delete`, and the next unread-counter question will too. Research 0.1 runs from the `diag/seen` build as it is (task 0.1), so it does not wait for 1.2.

### D7. One merge unit; files
Everything that changes a signature (`Seen`, `Message.seq`, `Command::MarkRead`, `Backend::mark_seen`) must compile together (rule 2), so task 1.1 is one compile-forced task that owns all the files it touches; 1.2 (probe) and 1.3 (the `DUPLICATE` handling) follow on the same integration branch `integ/fix-seen-marker-seqno`, and the unit merges to `main` once. The whole unit waits for research 0.2 (main-session decision). The files overlap with open work only as listed in `proposal.md` Impact; none is held by a started task at the time of writing (UC 2.1, 3.1, 4.1 are "startable" but not started), so rule 6 applies: whoever starts a file first holds it until its unit merges. The change adds no new public symbol with no caller: every new field and argument has its caller in 1.1.

## Risks / Trade-offs

- [`DUPLICATE` semantics differ from what D4 assumes] → the gate: no implementation task starts before 0.2; table rows A to D cover the four outcomes; the live check 2.2 is the end-to-end proof.
- [A message without a seq is never reported if nothing refreshes it and nothing re-runs `check_read`] → D3's trigger check in 1.1, the spec scenario, the unit test in 1.1 (a visible newest message without a seq, then the same message with one, gives exactly one `MarkRead` with that seq).
- [The seq is not the message's own after some server-side renumbering (not tested: a `SeqNo` that is not the message's own)] → the pair is taken from one `ServerMessageInfo` (`timestamp` and `SeqNo` of the same row) and never combined from two sources.
- [Rebase cost of the ~25 `Message` literals against UC/TS work that adds literals] → mechanical, listed by the compiler; the unit rebases on `main` before its final run, the later unit adds `seq: None` in its own literals.
- [The research hook, the probe and the live runs write to a real account] → only the private admin chat via `BT_WRITE_ONLY_CHAT`, disposable messages, deleted afterwards (`delete`), numbers only in the records.

## Migration Plan

No data migration (serde default on `Message.seq`; the cache keeps old rows without it). Rollback is a revert of the unit; the cache rows written with `seq` load into the old code unchanged (unknown JSON keys are ignored by serde's default for these structs) [INFERENCE: `Message` has no `deny_unknown_fields`; 1.1 checks it with a test that deserialises a row with an extra key, or notes the attribute if present].

## Open Questions

None that change the specs, the approach or the task breakdown. The DUPLICATE handling is decided by task 0.2 from measured numbers (D4), not left open.
