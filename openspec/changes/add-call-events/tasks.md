# Tasks: add-call-events

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[static]** = public files and the repository only; **[unit P|C]** see "Merge units". All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the app's package is `blazing-telesram`); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file.

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity, no hunk exceptions (rule 1); every merge compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]`, no new `allow(` (rules 2, 3); a task not started locks nothing (rule 6). Behaviour tasks are **red first**. **No task of this change writes to the account and none adds a request**: the probe and the app only read history. Live tasks set `BT_WRITE_ONLY_CHAT` to an id that matches no chat and record key names, value types, booleans, histograms and counts only (no name, id, time or text: the repository is public). `openspec/changes/DEPENDENCIES.md` is **not** edited here: the Integrator adds the section and records merge hashes and live results.

## Contracts (fixed here)

- `WireBody::Call(WireCall)` with `WireCall::{Personal { reason: Option<i64>, duration_secs: Option<u64>, video: bool }, GroupStarted, GroupEnded}` (no `Legacy`: `CallInfo` is not decoded); `MessageBody::Call(CallEntry)` with `CallEntry::{Personal { video, outcome, duration_secs }, Group(GroupCall::{Started, Ended})}`, `CallOutcome::{Completed, Missed, Declined, Canceled, Unknown}` (no `Failed`), `CallEntry::text()`; desktop `call_row_text(entry, author)`; selector `msg-{ts}-call` (design D1, D2, D3). **Final after 0.3.**

## Precondition: files held by other work

Rule 1 and rule 7. **Unit P is merged** (`e4c6fdb`). **Unit C starts when no active claim and no unmerged unit holds the files in "Unit C: files and holders".** The Integrator checks `.runtime/claims/*.md` and the open integration branches at each start (rule 7). Research 0.1, 0.2 and 0.3 hold no code file.

### Unit C: files and holders

State at `main` `adefdcb` (2026-12-01); the holders are read from `.runtime/claims/` and from `openspec/changes/DEPENDENCIES.md`, and are rechecked at the start of each task.

| Task | Files it owns | Held now by | Free when |
|---|---|---|---|
| 2.1 | `crates/yandex-proto/src/wire.rs`, `crates/yandex-proto/tests/wire_fixtures.rs`, `crates/yandex-proto/src/bin/bt-probe.rs` (the `body_kind()` arm, see 2.1); reads `tests/fixtures/synthetic-history-calls.json` | `OS-1.2b` (`wire.rs`, `tests/wire_fixtures.rs`, and `bin/bt-probe.rs` for two test literals) | OS 1.2b merged |
| 2.2 | `crates/chat-core/src/model.rs`, `crates/chat-core/src/fixtures.rs`, `crates/chat-core/src/cache.rs` (only if a match needs an arm) | no active claim; recheck against the open integration branches (`integ/add-threads-read`) | at the start |
| 2.3 | `crates/desktop/src/yandex_backend.rs` | no active claim | at the start |
| 2.4 | `crates/desktop/src/timeline.rs`, `crates/desktop/src/format.rs`, `crates/desktop/src/selection.rs`, `crates/desktop/src/desktop/composer.rs`; `crates/desktop/src/desktop.rs` only if a filter there must exclude a call (then named in the claim) | **`ELL-1`** (`timeline.rs`, `desktop/composer.rs`, `desktop.rs`) and **THREADS 3.4** on `integ/add-threads-read` (`timeline.rs`, `desktop/composer.rs`, `desktop.rs`, `tests.rs`) | ELL unit E and the THREADS unit merged into `main` |
| 2.5 | `crates/desktop/src/tests.rs` (one section) | **`ELL-1`** (one section), THREADS 3.4 | the same |

**Unit C waits for the desktop files held by `ELL-1` (rule 1)**: 2.4 and 2.5 do not start while `ELL-1` is active; after it is merged the new row uses the one-line helper `fix-text-ellipsis` left on `main` (no raw `.truncate()`, the gate's clippy deny). Inside the unit (rule 1: a task stops holding its files once merged into `integ/add-call-events`) 2.1-2.3 may start earlier on the integration branch when their own files are free; nothing reaches `main` before 2.1-2.5 are all in and the gate has passed. No task of unit C edits `alerts.rs`, `store.rs` or `client.rs` (O2, O1: no direction and no kind in the notification path); `bin/bt-probe.rs` is edited **only** by 2.1, for the one new arm of its exhaustive `body_kind()` match (no wildcard: without the arm `cargo build --workspace --all-targets` does not compile).

**Whole-file artifacts.** `design.md`, `tasks.md`, `proposal.md`, `specs/call-events/spec.md` were whole-file writers owned by the closing task **0.3** (done); after it the owners of 2.1-3.2 only tick their own task and add its Done note.

**Gate of the unit.** The last task of a unit, run in the VM `bt-vm` (own `~/bt/src-<name>`, `--locked --offline`): `cargo fmt --all --check`; `cargo build --workspace --all-targets` with 0 warnings; `cargo test --workspace` with 0 failures; `cargo clippy --workspace --all-targets` with no warning over the baseline; `openspec validate --all --strict`; a reviewer agent reviews the unit's whole diff against the spec and this file, findings are fixed and the approval recorded; then the Integrator merges (merge commit) and records the hash.

## Merge units

- **Unit P** = 1.1 (the probe command, merges alone: it is its own consumer), **merged** `e4c6fdb`.
- **Unit C** = 2.1-2.5, **one merge** (the wire variant, the model variant, the adapter arm, the row and the exhaustive matches compile only together; design D7), then 3.1 live app check and the gate 3.2.
- Order: P, 0.2 (live), 0.3, C, 3.1, 3.2. `add-join-meeting-link` starts after C is merged or split off (shared files).

## 0. Research

- [x] 0.1 [static] The keys, enums and the web client's texts
  - **Owns:** `research.md` (R1).
  - **Done (2026-12-01):** R1 records the texts of `call.info_status.*` and the meeting `system_message_*` keys, build 3.7.5; the keys and enums are those of `add-user-card-actions/research-calls.md` R-signalling §5.

- [x] 0.2 [live, reads only] What the account's history holds
  - **Owns:** `research.md` (R2 and "Amendments"), a sanitised fixture, nothing else.
  - **Depends:** 1.1 on `main`; the live slot; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat.
  - **Do:** `bt-probe call-entries` over the newest pages of the account's chats (the VM's `.runtime`): per body kind (`CallInfo`, `MeetingStartedMessage`, `MeetingEndedMessage`, `PersonalMeetingEndedMessage`) the number of entries and of chats that hold them; per body the key paths and value kinds; per enum field (`Reason`, `Status`, `CallType`) the histogram of values and whether the value is a number or a name; whether `DurationSeconds` is present and its kind; whether the entry's author (`From`) is the account in some entries and another person in others, with counts (this is what decides direction, O1); how many started group-call entries have no later ended entry in the page. No value of an id, name, time or text is printed or recorded.
  - **Done when:** recorded, or "no call entry in the account's history" (then 0.3 decides how unit C is checked, see there); the live slot is released; the sanitised fixture (sentinel ids) is added for 2.1.
  - **Done (2026-12-01, branch `call/live02`, reads only, `BT_WRITE_ONLY_CHAT` set to an id that matches no chat, the live slot released):** `bt-probe call-entries` over the newest history page of all 119 chats (0 unreadable, 3572 messages): `CallInfo` 0 entries; `PersonalMeetingEndedMessage` 31 entries in 16 chats (author the account 19, another person 12); `MeetingStartedMessage` 75 in 19 chats (6 / 69), `unmatched=0 of 75`; `MeetingEndedMessage` 96 in 37 chats (15 / 81). Enums are numbers only; personal `Reason` absent 2, `1` 1, `2` 28, `CallType` `1` 31 of 31, `DurationSeconds` a number in 28 of 31; `Status` never present; one personal entry carries a sibling `IncrementUnreadCounter` bool. Results, the nine amendments for 0.3 (direction O1 not decided, the absent reason, `Legacy` droppable, the first-key `system_body` pitfall) and the fixture `tests/fixtures/synthetic-history-calls.json` (built from the key paths, not a capture) are in `research.md` R2 and "Amendments".

- [x] 0.3 Close the research: fix the artifacts for unit C
  - **Owns:** `design.md` (D1, D2), `tasks.md` (2.x, the Contracts), `specs/call-events/spec.md`, `proposal.md` (decisions, open questions). **A whole-file writer: no other task of this change edits these files while it runs.**
  - **Depends:** 0.2.
  - **Do:** apply the "Amendments" of 0.2: the enum form (number or name), the fields that really arrive, direction (O1: add «Входящий» / «Исходящий» to the texts and the spec only if the author is the caller in the observed entries), the legacy kind (drop `Legacy` from D1 and the spec if no account entry and no reason to expect one exists). The account's history holds call entries (202), so the «no call entry at all» branch does not apply.
  - **Done when:** `openspec validate add-call-events --strict` is valid and 2.1 can be written from the text alone.
  - **Done (2026-12-01, branch `call/03`, docs only):** the nine Amendments applied. (1) Enums are read as **numbers only**; a name is an unknown value. (2) **`Legacy`, `CallInfo`, `CallInfoStatus` and the status table are dropped** from D1, D2, the spec and these tasks (0 of 3572 messages); with them the outcome `Failed` and the «Ошибка соединения.» text, which had no other producer (rule 3); the spec scopes the supported entries to the three bodies and keeps the unsupported placeholder for `CallInfo` (a scenario), and adds one for a sibling field beside the body. (3) An absent personal `Reason` **stays `Unknown`** («Звонок»), recorded as O4 (user may override); `DECLINED 0`, `TIMEOUT 3`, `EMPTY 4`, `ABANDONED 5` keep their rows from the bundle and are marked not observed. (4) `video` is true for an absent `CallType` or the number `0`, false for the number `1` and for any other present value (another number, a string); the personal «absent is video» case is bundle-only. (5) `DurationSeconds` is `Some` for a non-negative integer, otherwise `None`; zero or `None` shows no duration. (6) **Direction is not decided** and not added to the texts or the spec (O1; a controlled call would be needed and is not part of this change). (7) Group entries stay unit variants. (8) The decoder picks the call branch by the presence of one of the three body keys, not by the first key (the `IncrementUnreadCounter` sibling); a scenario and a fixture test cover it. (9) 3.1 checks audio personal calls (completed, canceled, an absent reason) and the group start and end; declined, missed, a video personal call and `EMPTY` / `ABANDONED` are fixture-only and recorded as not observed. New open questions O4 (absent reason) and O5 (`CallInfo`). **Unit C's files and the work that holds them are listed above**; 2.4 and 2.5 wait for `ELL-1` and THREADS 3.4.

## 1. The probe [unit P]

- [x] 1.1 `bt-probe call-entries`
  - **Owns:** `crates/yandex-proto/src/bin/bt-probe.rs`, `crates/yandex-proto/src/client.rs` (only if the raw history reply is missing; `users_raw` and `whoami_raw` are the precedent), `README.md` (the command line).
  - **Depends:** the Precondition.
  - **Tests (red first):** the argument parser (`call-entries [--chats <n>]`, a bad form exits 2 with the usage); the report builder over a sanitised in-memory history: counts per kind, key paths and value kinds, an enum histogram, the author split, the unmatched started entries; **no value of an id, name, time or text appears in the output** (a test with a sentinel in every string field asserts the sentinel is absent); the command is a read (no write method is reachable from it; `probe_write_guard` stays green).
  - **Do:** as 0.2's "Do" describes it; reads only.
  - **Done when:** green; merged alone (the probe is the consumer); then 0.2 runs.
  - **Done (2026-12-01, branch `call/p11`):** `bt-probe call-entries [--chats <n>]` reads the newest history page of the first `n` chats of the list (default every chat) through `Client::history_raw` and prints counts only: `call-entries chats=<n> unreadable=<n> messages=<n>`; per kind of the four system bodies `entries`, `chats`, the author split (`own`, `other`, `none`: the row's `From.Guid` against the session's guid), one `kind<TAB>path<TAB>k/n<TAB>kinds` line per key path of the system message and one line per enum field (`Reason`, `Status`, `CallType`) of words `absent`, `number:<0..99>` or `string:<UPPER_NAME>` (anything else `<form>:<other>`), and for `MeetingStartedMessage` `unmatched=<n> of <m> no-id=<k>` (no `MeetingEndedMessage` with the same `MeetingId` and a later time in the same page; the times are compared inside the command and never printed). No `client.rs` change was needed (`history_raw` exists; the account's guid comes from the session). Tests: 11 in `bt-probe` (`call_entries_tests`, red first: 9 of 10 failed on `todo!()`; the start/end chronology test, added after review, failed first on the id-only match) and 2 in `probe_write_guard` (not gated by `BT_WRITE_ONLY_CHAT`, usage errors exit 2 before a session or connection). `bt-probe.rs` and `README.md` are released.

## 2. Showing the entries [unit C: one merge]

- [ ] 2.1 Decode the call bodies
  - **Owns:** `crates/yandex-proto/src/wire.rs` (`WireBody::Call`, `WireCall`, the branch before `system_body`), `crates/yandex-proto/tests/wire_fixtures.rs`, `crates/yandex-proto/src/bin/bt-probe.rs` (**one arm `WireBody::Call(_) => "call"` in `body_kind()`**, the exhaustive match over `WireBody` at its lines 349-363 on `main` `adefdcb`; nothing else of the probe changes), and any other exhaustive `match` over `WireBody` in `yandex-proto` that the compiler names; reads the fixture of 0.2 (`tests/fixtures/synthetic-history-calls.json`, synthetic: built from key paths, not captured).
  - **Depends:** 0.3; OS 1.2b merged (it holds `wire.rs`, `tests/wire_fixtures.rs` and, for two test literals, `bin/bt-probe.rs`).
  - **Tests (red first):** each of the three bodies decodes to its `WireCall` from the fixture (they decode as `System` today); the personal entry that carries the sibling `IncrementUnreadCounter` decodes as a call, not as `System { kind: "IncrementUnreadCounter" }` (design D1: branch by the presence of the key); `CallType` absent is video, the number `0` is video, the number `1` is not, and a present non-number or another number is not; `Reason` is `Some(n)` for a number, `None` when absent, a name or another form; `DurationSeconds` is `Some` for a non-negative integer, `None` when absent or not one; a body with a call key and nothing else still decodes; a `System` body with another key (`ParticipantsChangedDiffV2`, and `CallInfo`, which stays the unsupported placeholder: spec «An entry of the older call engine») decodes as before; **no id is read** (the type has no id field).
  - **Done when:** green with the rest of the unit.

- [ ] 2.2 The model and the one text function
  - **Owns:** `crates/chat-core/src/model.rs` (`MessageBody::Call`, `CallEntry`, `CallOutcome`, `text()`, `preview_text`), `crates/chat-core/src/fixtures.rs` and `cache.rs` only if an exhaustive match needs an arm.
  - **Depends:** 0.3; 2.1 on the same branch.
  - **Tests (red first):** `text()` for every outcome and the voice / video forms against the table of design D2; the group lines; `preview_text` equals `text()`; a `MessageBody::Call` round-trips through the cache's serialisation; a row cached as `Unsupported("PersonalMeetingEndedMessage")` or `Unsupported("IncrementUnreadCounter")` loads as it is, with no error (D5).
  - **Done when:** green with the rest of the unit.

- [ ] 2.3 The adapter
  - **Owns:** `crates/desktop/src/yandex_backend.rs` (`body()` arm, the reason mapping, its `#[cfg(test)]` tests).
  - **Depends:** 2.1, 2.2 on the same branch.
  - **Tests (red first):** the mapping table of design D2: `2` → Completed, `1` → Canceled, `0` → Declined, `3` → Missed, `4` and `5` → Completed, absent or any other number → Unknown; the chat summary's last-message preview of a call entry equals `text()` (the path at `preview_text` in `yandex_backend.rs`); a group-call entry maps to `Group(Started)` / `Group(Ended)`; nothing is logged about the body at `debug`.
  - **Done when:** green with the rest of the unit.

- [ ] 2.4 The row and the exhaustive matches
  - **Owns:** `crates/desktop/src/timeline.rs` (the call row, selector `msg-{ts}-call`, the branch before the bubble, and the right-click handler: the message menu is built there, `on_mouse_down(MouseButton::Right, ..)`), `crates/desktop/src/format.rs` (`call_row_text`, the duration helper), `crates/desktop/src/selection.rs` (`body_text` arm) and `crates/desktop/src/desktop/composer.rs` (the arms and the `content` filter: a call is treated like `Unsupported`). `desktop.rs` only if a `matches!(.., Deleted)` filter there (a read of it first) must exclude a call; then it is named in the claim.
  - **Depends:** 2.2 on the same branch; `ELL-1` and THREADS 3.4 merged (they hold `timeline.rs`, `desktop/composer.rs`, `desktop.rs`).
  - **Tests (red first), in `tests.rs` (2.5) and unit tests next to the code:** `call_row_text` (duration form `5 мин 12 с`, hours, seconds only, zero and `None` give no duration; the group-started line with and without a name); the row renders the text in the muted, centred form with the time and has none of author line, avatar, reactions, read marker; the row between two bubbles keeps their positions and the measured height is one line plus the gap (D3); the context menu on a call row opens nothing; reply, forward, copy, react, pin and importance start nothing for a call row (a test per match, D4).
  - **Done when:** green with the rest of the unit.

- [ ] 2.5 The tests that need the window
  - **Owns:** `crates/desktop/src/tests.rs` (a section `// ---- call events (CALL 2.5) ----`).
  - **Depends:** 2.3, 2.4 on the same branch; `ELL-1` and THREADS 3.4 merged (they hold `tests.rs`).
  - **Tests (red first):** the timeline of a chat with a completed call, a missed video call, a declined call, a group start and a group end shows five lines, none a placeholder and none a bubble; a personal call entry with no reason reads «Звонок»; a start and an end of one meeting are two lines, not merged; the chat list's last line of a chat whose last entry is a call reads the text, never `[…]`; a notification for a new call entry reads the same text (O2: unchanged path); selecting across a call line copies nothing for it; opening such a chat sends no request other than the usual history requests and **no write** (the fake backend's write log is empty); a ringing push is not turned into any command.
  - **Done when:** green; the unit's gate is 3.2.

## 3. Live app check and gate

- [ ] 3.1 [live, reads only] App check
  - **Owns:** `research.md` (section "App check"), nothing else.
  - **Depends:** unit C on the integration branch; the live slot; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat.
  - **Do:** in the release app in the VM, open the chats that 0.2 found to hold call entries: the lines read as the spec says for each kind seen (audio personal calls completed, canceled and with no reason; group start and end), no placeholder remains for a call, no write was sent (count of write methods in the log), the chat list's last line of such a chat is the text. A declined, a missed, a video personal call and an `EMPTY` or `ABANDONED` reason were not in the newest pages (0.2): record each as **not observed**, unless the page shows it now. Booleans and counts only.
  - **Done when:** recorded; the live slot is released.

- [ ] 3.2 Gate
  - **Owns:** `research.md` (section "Gate"), nothing else.
  - **Depends:** 3.1.
  - **Done when:** the gate of the unit (see above) is recorded and the Integrator merged unit C and recorded the hash.

## 4. Close

- [ ] 4.1 Archive
  - **Depends:** units P and C merged and their checks recorded.
  - **Owns:** none by this change; **the Integrator** adds the section to `DEPENDENCIES.md`, records merge hashes and live results, runs `openspec archive add-call-events` (the delta syncs into the new main spec `call-events`) and comments on #48 with the link.
  - **Done when:** `openspec validate --all --strict` is green.

## Order

0.1 (done), 1.1 (done), 0.2 (done), 0.3 (done), unit C (2.1-2.5, one merge: 2.1-2.3 on the integration branch when `OS-1.2b` has merged and their files are free; 2.4 and 2.5 after `ELL-1` and THREADS 3.4 are merged), 3.1 (live), 3.2, 4.1.
