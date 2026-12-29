# Gates: add-threads-read

## Gate A

Task 3.6, unit A on `integ/add-threads-read`, Integrator (2026-12-02). Tree gated: integ `c8f75db` (it is `9215b2a`, the merge of `threads/u34` `9d20030` into the sync `3c6cbb1`, plus the 3.5 tick; the tick changes `tasks.md` only). Run in `bt-vm` (macOS) and `bt-vm-linux` (Ubuntu 24.04 aarch64) from a copy of the tree (`git ls-files -co --exclude-standard`) in `~/bt/src-Threads`, `--locked --offline`, `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0`; on Linux `cargo test` ran with `TMPDIR=/dev/shm/Threads` (the durable-write tests of `bt-chat-core`, `docs/vm.md` section 5). Full output of each command was saved to a file in the VM and the totals read from it; the copies are removed.

| Check | macOS (`bt-vm`) | Linux (`bt-vm-linux`) |
|---|---|---|
| `cargo fmt --all --check` | clean | clean |
| `cargo build --workspace --all-targets` | 0 warnings | 0 warnings |
| `cargo test --workspace` (desktop / chat-core / platform / yandex-proto lib / `bt-probe` / `probe_write_guard` / `wire_fixtures`) | **1223 / 429 / 9 / 334 / 183 / 30 / 38**, 0 failed | **1220 (1 ignored) / 429 / 12 / 334 / 183 / 30 / 38**, 0 failed |
| `cargo clippy --workspace --all-targets` | 0 errors, **9 warnings** | 0 errors, **9 warnings** |
| `cargo xwin check --workspace --all-targets --locked --keep-going --target x86_64-pc-windows-msvc` | 0 errors, 0 warnings | not run (macOS only, as listed) |

Against the sync commit `3c6cbb1` (macOS 1187 / 423 / 9 / 334 / 183 / 30 / 38, `DEPENDENCIES.md` Update 12): desktop +36 (the tests of 3.4), chat-core +6 (3.4's engine round), the proto suites unchanged, nothing failed. The Linux run has the same suites with the platform-specific differences earlier Linux gates showed (platform 12, one desktop test ignored).

**Clippy:** 9 warnings, the baseline's 9 kinds and places (5 `large size difference between variants`: `wire.rs:234` and `:380`, `xiva.rs:127`, `client.rs:72` and `:197`; 2 `deref which would be done by auto-deref`: `client.rs:5335` (a test, was 5309) and `tests.rs:628`; 1 `Err` variant very large: `ws.rs:130`; 1 collapsible `if`: `yandex_backend.rs:408`); only line numbers moved. **Criterion (task 3.6, amended 2026-12-02 by the main session's decision): none on a line this unit wrote (`git blame` against the `main` commit integ was last synced with, `11127a5`); the 9 baseline warnings in files the unit touched predate it and are out of its scope.** The earlier wording, "none in touched files", cannot be met by any unit, because the baseline's warnings sit in files every unit touches. Met: `git blame` of each of the nine warning lines gives a commit that is an ancestor of `11127a5` (`b7eb7cc`, `06b63f9`, `fa69f42`), none from unit A; the new `threads.rs` and `tests/threads_read.rs` and every other line unit A wrote produce no warning. The two `dead_code` warnings 3.3 allowed are gone.

**Static checks (host, on the tree; the thread-path grep also on both VM copies):**

- `openspec validate --all --strict`: **35 passed, 0 failed**.
- No `allow(` added: `git diff 11127a5 HEAD -- crates` has no added line with `allow(`; no `#[allow(dead_code)]`.
- `ALLOWED_METHODS` equals the one on `main` `11127a5` (the commit integ was last synced with): `request.rs` is byte-identical to `11127a5:crates/yandex-proto/src/request.rs`, and so are `xiva.rs`, `write.rs` and `manage.rs` (empty diff); the set is `request_user`, `get_users_data`, `history`, `subscribe`, `search`, `whoami`, `get_chat_members`, `list_reactions`, `get_buckets`, `get_media_messages` (10 names, an exact diff of the two arrays is empty). THREADS added none: both thread requests send `history`.
- No thread-write or push path: `join_to_thread`, `leave_thread` and `ThreadsChanged` occur nowhere under `crates` (grep of the host tree and of both VM copies: 0 lines each); `xiva.rs` and `request.rs` are untouched; the only `PushEvent` text in the diff is an import and a pre-existing decoder used by a test of `MessageUpserted`.
- No `Incoming` produced for a thread id: 3.2 (d) (`client::tests::threads`) is in the green chat-core suite; no thread-write path reachable: 3.4 (m), (n) (`tests::threads_read`) are in the green desktop suite.

**Result:** every line is green on both platforms. 3.7 (live app check) is next, after UCA 0.3 releases the live slot.

## Gate A, repeated after the live check (2026-12-29)

Main session. Tree gated: integ `1af973e` (`main` `54ee083` is merged in, `7ef8feb`; the number fix `46d298a`; the review fixes `2a0c623` and `1af973e`). A `git archive` of that commit in `~/bt/src-Thr30`, the same commands and environment as above.

| Check | macOS (`bt-vm`) | Linux (`bt-vm-linux`) |
|---|---|---|
| fmt, build | clean, 0 warnings | clean, 0 warnings |
| `cargo test --workspace` (desktop / chat-core / platform / yandex-proto lib / `bt-probe` / `probe_write_guard` / `wire_fixtures`) | **1330 / 465 / 9 / 385 / 192 / 33 / 49** = 2463, 0 failed | **1327 (1 ignored) / 465 / 12 / 385 / 192 / 33 / 49** = 2463, 0 failed |
| clippy | 0 errors, the 9 baseline warnings | 0 errors, 9 warnings |
| `cargo xwin check` | 0 errors, 0 warnings | not run (macOS only) |

Static: `openspec validate --all --strict` 34 passed; no `allow(` added; `ALLOWED_METHODS` equals `main`'s; `join_to_thread`, `leave_thread` and `ThreadsChanged` occur nowhere under `crates`.

**Review** (`ThreadsGate30`, `origin/main...46d298a`): incorrect, five findings; correct at `1af973e`. Each fix has a test that failed before it:

1. A failed history read logged the id of a thread: for a thread neither the id nor the error text is logged.
2. A thread closed with no chat selected stayed open in the engine (watched, reloaded, exempt from pruning): `CloseThread`.
3. Global search could offer a thread as a chat, or a message by a thread's id: both are filtered.
4. The open reactors list of a reply ignored a live reaction change and a deletion.
5. A thread-shaped chat row of the cache was shown at start-up.

The log test checks the values handed to the log line, not the written log. `2a0c623` does not compile (two hunks were left out); `1af973e` completes it. **Not repeated live:** the five fixes were made after App check A, fourth run (`46d298a` was the last build run on the account).

## Gate B (2026-12-30)

Task 4.3, main session. Tree gated: `integ/add-threads-read-b` `ea93b1f` (from `main` `12c89b5`). A `git archive` of that commit in `~/bt/src-Thr30`, the same commands and environment as Gate A.

| Check | macOS (`bt-vm`) | Linux (`bt-vm-linux`) |
|---|---|---|
| fmt, build | clean, 0 warnings | clean, 0 warnings |
| `cargo test --workspace` (desktop / chat-core / platform / yandex-proto lib / `bt-probe` / `probe_write_guard` / `wire_fixtures`) | **1343 / 474 / 9 / 386 / 192 / 33 / 49** = 2486, 0 failed | **1340 (1 ignored) / 474 / 12 / 386 / 192 / 33 / 49** = 2486, 0 failed |
| clippy | 0 errors, the 9 baseline warnings | 0 errors, 9 warnings |
| `cargo xwin check` | 0 errors, 0 warnings | not run (macOS only) |

Static: `openspec validate --all --strict` 34 passed; no `allow(` added; `request.rs`, `write.rs`, `manage.rs` and `xiva.rs` are untouched; no `join_to_thread`, `leave_thread` or `ThreadsChanged` added.

**Review** (`ThreadsGateB`, from `e95a1db`): correct at `ea93b1f` after four rounds of fixes. Each behaviour fix but the typing one has a test shown to fail without it:

1. A late reply raised a parent whose thread row already counted it: the count starts from the later of the message and the row.
2. Deleting the parent of an open unlisted thread took away its header and its reactors list and left its voice playing; a new reply stopped that voice.
3. A raised count was sent as a whole message and ended the author's typing notice: it is now `ThreadBriefChanged`, without a body (the test pins the new event; the old path is gone).
4. A history answer that drops the parent from its chat took it from the open thread: the last known copy stands in, is merged into on an edit and is forgotten when the thread is left.

Accepted: while the dropped parent is not read again, its count and reactions stand still and its reactors list cannot be read (design D7).

**Not repeated live:** the fixes were made after App check B (`e95a1db` was the last build run on the account).
