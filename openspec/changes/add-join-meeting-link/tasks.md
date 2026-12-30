# Tasks: add-join-meeting-link

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[needs-user]** = the user acts in the web client or the browser while the task observes; **[approval]** = needs the user's explicit yes first; **[static]** = public files and the repository only; **[unit P|J]** see "Merge units". All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the app's package is `blazing-telesram`); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file.

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity, no hunk exceptions (rule 1); every merge compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]`, no new `allow(` (rules 2, 3); a task not started locks nothing (rule 6). Behaviour tasks are **red first**. **No task of this change writes to the account and none adds a request**: the probe and the app read the chat list; the only thing that leaves the app is a URL handed to the system browser. Live tasks set `BT_WRITE_ONLY_CHAT` to an id that matches no chat and record key names, value types, booleans, histograms and counts only (no name, id, link, time or text: the repository is public). `openspec/changes/DEPENDENCIES.md` is **not** edited here: the Integrator adds the section and records merge hashes and live results.

## Contracts (fixed here)

- `WireChat.meeting: Option<String>` (`wire.rs`); in chat-core `ChatSummary.meeting: Option<MeetingLink>` (not serialised), `MeetingLink::parse`, and `meetings.rs` (the engine's memory of running meetings); selectors `active-call-bar`, `active-call-join` (design D1-D5). The tasks below keep the names of the first draft; there is no `meeting_link.rs`.

## Precondition: files held by other work

At the time of writing (2026-12-01) `add-call-events` (this change's sibling) extends `wire.rs`, `model.rs`, `yandex_backend.rs` and `tests.rs`; `restructure-chat-info-panel` holds `desktop.rs`, `info_panel.rs`, `tests.rs`; other open changes edit the chat-core and store files. **Unit P starts when no active claim holds `bin/bt-probe.rs`. Unit J starts after `add-call-events` unit C is merged or split off and when no active claim holds `wire.rs`, `tests/wire_fixtures.rs`, chat-core `model.rs` and `fixtures.rs`, desktop `yandex_backend.rs`, `desktop.rs`, `main.rs`, `tests.rs`; adding the field to `ChatSummary` touches every file that builds one, which `cargo check` lists: task 2.2 names them in its claim and each must be free.** The Integrator checks `.runtime/claims/*.md` at each start (rule 7). Tasks 0.1 and the notes start at once.

**Whole-file artifacts.** `design.md`, `tasks.md`, `proposal.md`, `specs/meeting-join/spec.md` are whole-file writers owned by one closing task at a time: **0.3**.

**Gate of the unit.** The last task of a unit, run in the VM `bt-vm` (own `~/bt/src-<name>`, `--locked --offline`): `cargo fmt --all --check`; `cargo build --workspace --all-targets` with 0 warnings; `cargo test --workspace` with 0 failures; `cargo clippy --workspace --all-targets` with no warning over the baseline; `openspec validate --all --strict`; a reviewer agent reviews the unit's whole diff against the spec and this file, findings are fixed and the approval recorded; then the Integrator merges (merge commit) and records the hash.

## Merge units

- **Unit P** = 1.1 (the probe command, merges alone: it is its own consumer).
- **Unit J** = 2.1-2.4, **one merge** (the wire read, the model field, the builder, the bar and the hand-off compile only together; design D7), then 3.1 live app check and the gate 3.2.
- A **no-go** at 0.3 removes unit J: the change is closed by 4.2 (no archive of a spec), not built.
- Order: P, 0.1, 0.2 (live), 0.3, J, 3.1, 3.2, 4.1.

## 0. Research (decides go or no-go)

- [x] 0.1 [static] How the web client joins
  - **Owns:** `research.md` (R2), nothing else.
  - **Depends:** none.
  - **Do:** from the public bundle (build 3.7.5; record the build and URL of each file read; cookie-less GETs; names and key paths only, no code copied): the handler of the active call bar's join button (`chat_active_call_bar`, `button_join`) and the action it runs; how the target is built from a chat's `MeetingInfo` (is the meeting entered by the Telemost link `https://<host>/j/<id>` with `<id>` the messenger `MeetingId`, or by another id or a call through the registry); which host an account uses (`telemostCommonUrl`, `isB2bUser`, `isTeam`); which `MeetingInfo.Status` values the bar treats as running (the enum in `main.js`); whether a personal 1:1 meeting has a bar and a joinable page; what the web client does when the user is not the meeting's member.
  - **Done when:** each is recorded as "bundle shows X (file, symbol)" or "not determined".

- [x] 0.2 [live, reads only, needs-user] What the account's chat entry holds while a meeting runs
  - **Owns:** `research.md` (R3 and "Amendments"), a sanitised fixture, nothing else.
  - **Depends:** 1.1 on `main`; 0.1; the live slot; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat. **The user** starts a throwaway group meeting in the web client in a chat of their choice (nothing from the app account is sent; the app never starts a meeting), keeps it running while the probe reads, then ends it.
  - **Do:** `bt-probe meeting-info`: whether the chat-list entry of that chat carries `MeetingInfo` while the meeting runs and not after it ends; the key paths and value kinds; the `Status` value while running and after the end (an enum value, counts only); the **length and character class** of `MeetingId` (never its value); whether the entry changes by a push (`listen`: the key names of the pushes that arrive when the meeting starts and ends) or only by a reload; the same for a personal 1:1 meeting if the user can make one (the user's choice; none is required). Nothing printed or recorded contains an id, name, link, time or text.
  - **Done when:** recorded, with an "Amendments" section naming what 0.3 must change in design D1-D5; the live slot is released; the sanitised fixture (sentinel id) is added for 2.1.
  - **Done (2026-12-30):** research R3 and Amendments.

- [x] 0.3 Close the research: go or no-go, fix the artifacts for unit J
  - **Owns:** `design.md` (D1-D5), `tasks.md` (2.x, the Contracts), `specs/meeting-join/spec.md`, `proposal.md` (decisions, open questions). **A whole-file writer: no other task of this change edits these files while it runs.**
  - **Depends:** 0.1, 0.2.
  - **Do:** **go** only if all of these hold: the link form and host are determined from the bundle **and** the observed id has the shape that fits it (0.1, 0.2); the chat entry carries a running state; the «running» status values are known. Then fix the id pattern, the host constant, the status values and the update path (push or reload) in the artifacts, the personal-meeting scope (O2) and the wording of the bar. **No-go** if the id-to-link mapping is "not determined" after both: the change is closed by 4.2 with a comment on #48 (the reason and what would settle it), and unit J is not built.
  - **Done when:** `openspec validate add-join-meeting-link --strict` is valid and 2.1 can be written from the text alone, or the no-go is recorded.
  - **Done (2026-12-30):** go; design, spec and proposal rewritten.

## 1. The probe [unit P]

- [x] 1.1 `bt-probe meeting-info`
  - **Owns:** `crates/yandex-proto/src/bin/bt-probe.rs`, `crates/yandex-proto/src/client.rs` (only if a raw chat-list reply is missing; `chats --keys` and `users_raw` are the precedent), `README.md` (the command line).
  - **Depends:** the Precondition.
  - **Tests (red first):** the argument parser (`meeting-info`; a bad form exits 2 with the usage); the report builder over a sanitised in-memory chat list: the number of entries that carry `MeetingInfo`, its key paths and value kinds, the `Status` histogram, the length and character class of `MeetingId`; **no id, name, link, time or text appears in the output** (a sentinel in every string field is asserted absent); the command is a read (`probe_write_guard` stays green).
  - **Done when:** green; merged alone (the probe is the consumer); then 0.2 runs.
  - **Done (2026-12-01, branch `join/p11`):** `bt-probe meeting-info` (no argument; any other form exits 2 with the usage) reads the chat list once (`Client::chat_list`, the entries' `raw`) and prints counts only, no connection banner: `meeting-info entries=<n> with-meeting=<m> infos=<k>`; `found at: <path>=<n> ...` (the key path of every `MeetingInfo` key in an entry, searched to depth 6, so a nested place is found too; map keys that are not plain field names print as `<key>`); `kind with-meeting: Private=<n> Group=<n> Channel=<n>`; one `path<TAB>k/infos<TAB>kinds` line per key path of the values; `Status: <word>=<n> ...` (`absent`, `number:<0..99>` or `string:<UPPER_NAME>`, else `<form>:<other>`); `Status/ParticipantsCount: <word>/<class>=<n> ...` (class `absent`, `zero`, `positive`, `<other>`, so the web client's «running» rule of research Q4 can be read off); `MeetingId shape: <class>/<length>=<n> ...` (class `digits`, `word`, `url-j-digits:common|legal|other` for exactly `https://<host>/j/<digits>`, `url-other`, `other`, `empty`, `absent`, `not-string:<kind>`; the length in characters, `999+` above that; the value never) and `ChatId equals the entry's id: <n> of <infos>`. These cover the two open points of research Q2 (does the id start with `https://`, and its host's class) for 0.2. No `client.rs` change was needed. Tests: 9 in `bt-probe` (`meeting_info_tests`, red first: the module did not compile, 25 errors) and 2 in `probe_write_guard` (not gated by `BT_WRITE_ONLY_CHAT`; usage errors exit 2 before a session or connection; the read test failed before the command existed). Gate in the VM: `cargo test -p yandex-proto` green (277 + 162 + 25 + 26), fmt green, `cargo build --workspace --all-targets` 0 warnings, clippy at the 9-warning baseline, none in `bt-probe.rs`. The live run is 0.2, not run here. `bt-probe.rs`, `probe_write_guard.rs` and `README.md` are released.
  - **Gate of unit P (2026-12-01, on `join/p11` rebased on `main` `eb779e9`, VM `bt-vm`, `--locked --offline`):** `cargo fmt --all --check` green; `cargo build --workspace --all-targets` 0 warnings; `cargo test --workspace` green, 1145 + 381 + 9 + 277 + 162 + 25 + 27 passed, 0 failed (desktop, chat-core, chat-core integration, yandex-proto lib, `bt-probe`, `probe_write_guard`, `wire_fixtures`); `cargo clippy --workspace --all-targets` 9 warnings, none in `bt-probe.rs`; `openspec validate --all --strict` 35 of 35. Reviewer approval: correct, no findings. Merged into `main` as `cb68396` (2026-12-01).

## 2. The bar and the hand-off [unit J: one merge, only after a go]

- [x] 2.1 Read the running meeting
  - **Owns:** `crates/yandex-proto/src/wire.rs` (`WireMeeting` on the chat entry), `tests/wire_fixtures.rs`, the fixture of 0.2; `crates/desktop/src/yandex_backend.rs` (the mapping to `ChatSummary.active_meeting`, its `#[cfg(test)]` tests).
  - **Depends:** 0.3 (go); 2.2 on the same branch (`MeetingId::parse`); `add-call-events` unit C merged or split off; the Precondition.
  - **Tests (red first):** the fixture of a running meeting yields the id and the status; no `MeetingInfo` yields none; a non-running or unknown status yields no active meeting; an id that fails `MeetingId::parse` yields none (hostile ids: a slash, `?`, `#`, `@`, `:`, `%`, `.`, whitespace, a non-ASCII letter, empty, over-long); nothing is logged about the entry at `debug`.
  - **Done when:** green with the rest of the unit.
  - **Done (2026-12-30):** `running_meeting` in `wire.rs`, the mapping in `yandex_backend.rs`, tests in `wire_fixtures.rs`.

- [x] 2.2 The model field
  - **Owns:** `crates/chat-core/src/model.rs` (`ChatSummary.active_meeting`, `ActiveMeeting`, `MeetingId` and `MeetingId::parse`, `#[serde(skip)]`), `fixtures.rs`, and every file that constructs a `ChatSummary` (the compiler lists them; each is named in the claim and must be free).
  - **Depends:** 0.3 (go).
  - **Tests (red first):** `MeetingId::parse` accepts the observed shape and refuses every hostile id (a slash, `?`, `#`, `@`, `:`, `%`, `.`, whitespace, a non-ASCII letter, empty, over-long); a summary round-trips through the cache without the field and loads with `None`; a newer chat entry replaces the field, an entry without a running meeting clears it; the summary's equality ignores nothing else.
  - **Done when:** green with the rest of the unit.
  - **Done (2026-12-30):** `MeetingLink`, `ChatSummary.meeting`, `meetings.rs`; tests in `model.rs`, `meetings.rs`, `client/tests/meetings.rs`.

- [x] 2.3 The builder and the bar
  - **Owns:** new `crates/desktop/src/meeting_link.rs` (`meeting_link` and the host constant), `crates/desktop/src/main.rs` (its module line), `crates/desktop/src/desktop.rs` (the bar under the header and the click; if the pin bar is drawn in another file, that file instead: name it in the claim).
  - **Depends:** 2.2 on the same branch.
  - **Tests (red first):** `meeting_link` of a valid id is exactly `https://<host>/j/<id>` and contains nothing else; the bar is drawn for an online chat with an active meeting and not drawn for none or for an offline or connecting client; it names «Активный звонок», «Откроется в браузере» and the button «Присоединиться» (`active-call-bar`, `active-call-join`); a click on the button calls `open_url` once with the built link (observed with `TestAppContext::opened_url()`) and nothing else happens: the fake backend's command log and write log are unchanged and the bar stays; Enter and Space on the focused button do the same; the bar disappears when the summary's meeting clears and stacks with the pin bar without overlapping it.
  - **Done when:** green with the rest of the unit.
  - **Done (2026-12-30):** the bar in `desktop.rs`; no builder (design D3), no keyboard focus (design D4).

- [x] 2.4 The tests that need the window
  - **Owns:** `crates/desktop/src/tests.rs` (a section `// ---- join a meeting (JOIN 2.4) ----`).
  - **Depends:** 2.3 on the same branch.
  - **Tests (red first):** a chat list update that adds a running meeting to the open chat shows the bar and one that clears it removes it; the bar is absent in the other chats; an offline client shows no bar and an online one shows it again; a restart from the cache shows none; the whole sequence sends **no request and no write** (the fake backend's logs are empty); a ringing push produces no command; at `debug` the log holds neither the id nor the link (a sentinel id).
  - **Done when:** green; the unit's gate is 3.2.
  - **Done (2026-12-30):** `desktop/src/tests/meeting_bar.rs`.

## 3. Live app check and gate

- [x] 3.1 [live, needs-user, approval] App check
  - **Owns:** `research.md` (section "App check"), nothing else.
  - **Depends:** unit J on the integration branch; the live slot; `BT_WRITE_ONLY_CHAT` set to an id that matches no chat; **the user's approval** of the check: they start a throwaway meeting in the web client (the app account sends nothing), open the link the app hands to the VM's browser, **and do not press the page's join control** (the check is that the page is that meeting's join screen, not a join).
  - **Do:** in the release app in the VM: the bar appears when the meeting starts and disappears when it ends (booleans, and how long it took: seconds, no more); choosing «Присоединиться» opens the VM's browser at a Telemost page; the user says whether it is the join screen of that meeting; no request or write was sent by the app (count of write methods in the log). The link is **not** recorded.
  - **Done when:** recorded; the live slot is released.
  - **Done (2026-12-30):** research "App check"; the bar at the start of a call while the app runs was fixed afterwards and is covered by a test only.

- [x] 3.2 Gate
  - **Owns:** `research.md` (section "Gate"), nothing else.
  - **Depends:** 3.1.
  - **Done when:** the gate of the unit (see above) is recorded and the Integrator merged unit J and recorded the hash.
  - **Done (2026-12-30):** research "Gate".

## 4. Close

- [x] 4.1 Archive
  - **Depends:** units P and J merged and their checks recorded.
  - **Owns:** none by this change; **the Integrator** adds the section to `DEPENDENCIES.md`, records merge hashes and live results, runs `openspec archive add-join-meeting-link` (the delta syncs into the new main spec `meeting-join`) and comments on #48 with the link.
  - **Done when:** `openspec validate --all --strict` is green.
  - **Done (2026-12-30):** archived by the Integrator; the comment on #48 is the user's.

- [ ] 4.2 Close after a no-go (only if 0.3 says no-go)
  - **Owns:** this change's directory (deleted or archived without a spec sync, the Integrator's choice) and a comment on #48.
  - **Depends:** the no-go of 0.3.
  - **Done when:** `openspec validate --all --strict` is green and #48 names the reason.

## Order

0.1 (static, at once), 1.1 (probe, when `bt-probe.rs` is free), 0.2 (live slot, needs the user), 0.3, then unit J (2.1-2.4, one merge, after `add-call-events` unit C), 3.1 (live, needs the user), 3.2, 4.1.
