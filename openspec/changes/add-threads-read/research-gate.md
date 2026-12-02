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

**Clippy:** 9 warnings, the baseline's 9 kinds and places (5 `large size difference between variants`: `wire.rs:234` and `:380`, `xiva.rs:127`, `client.rs:72` and `:197`; 2 `deref which would be done by auto-deref`: `client.rs:5335` (a test, was 5309) and `tests.rs:628`; 1 `Err` variant very large: `ws.rs:130`; 1 collapsible `if`: `yandex_backend.rs:408`); only line numbers moved. **"None in touched files", read as the earlier gates read it: no warning on a line this unit wrote.** Taken literally it cannot hold, because four files THREADS touched (`wire.rs`, `client.rs`, `yandex_backend.rs`, `tests.rs`) carry baseline warnings. Checked with `git blame` on each of the nine warning lines: every one was last changed by a commit that is an ancestor of `main` `11127a5` (`b7eb7cc`, `06b63f9`, `fa69f42`), none by unit A; the new `threads.rs`, `tests/threads_read.rs` and the other lines of the touched files produce no warning. The two `dead_code` warnings 3.3 allowed are gone. If the literal reading is wanted, 3.6 fails on this line only and the baseline would have to be fixed first; the Integrator reports the reading to the main session.

**Static checks (host, on the tree; the thread-path grep also on both VM copies):**

- `openspec validate --all --strict`: **35 passed, 0 failed**.
- No `allow(` added: `git diff 11127a5 HEAD -- crates` has no added line with `allow(`; no `#[allow(dead_code)]`.
- `ALLOWED_METHODS` equals the one on `main` `11127a5` (the commit integ was last synced with): `request.rs` is byte-identical to `11127a5:crates/yandex-proto/src/request.rs`, and so are `xiva.rs`, `write.rs` and `manage.rs` (empty diff); the set is `request_user`, `get_users_data`, `history`, `subscribe`, `search`, `whoami`, `get_chat_members`, `list_reactions`, `get_buckets`, `get_media_messages` (10 names, an exact diff of the two arrays is empty). THREADS added none: both thread requests send `history`.
- No thread-write or push path: `join_to_thread`, `leave_thread` and `ThreadsChanged` occur nowhere under `crates` (grep of the host tree and of both VM copies: 0 lines each); `xiva.rs` and `request.rs` are untouched; the only `PushEvent` text in the diff is an import and a pre-existing decoder used by a test of `MessageUpserted`.
- No `Incoming` produced for a thread id: 3.2 (d) (`client::tests::threads`) is in the green chat-core suite; no thread-write path reachable: 3.4 (m), (n) (`tests::threads_read`) are in the green desktop suite.

**Result:** every line is green on both platforms. 3.7 (live app check) is next, after UCA 0.3 releases the live slot.
