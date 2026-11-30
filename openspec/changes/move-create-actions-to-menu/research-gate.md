# Research: final gate of move-create-actions-to-menu

## Gate

Final run on `main` `c6d0591` (2026-11-30, agent `IntegrateMenuFinal`): `integ/move-create-actions-to-menu-c` `3f022e7` (3.1 `039d139`, 3.2 `1cd1290`, 3.3 and 3.3b `203c2f3`, Gate C `9cee814`, App check C `f540916`) merged `--no-ff` into `main` `7e41415`, which already carried unit M (`104a4bf`), 1.3 (`afad166`), 2.1 (`c6c2744`), 2.2 (`4ab6cfe`) and 2.3 (`45235fc`). The merge was clean (no conflict). This is the run of 3.6 and of 4.1 (one run for both). Both VMs, own copy `~/bt/src-MenuFinal` (tracked and untracked files of the main checkout, no ignored ones; one unrelated uncommitted edit of `README.md` by another agent was in the copy, no code), `--locked --offline`, full output of every command saved to a file and the totals read from it; the copies (and `/dev/shm/MenuFinal`) are removed afterwards. Linux: `TMPDIR=/dev/shm/MenuFinal`, `target/debug/build/blazing-telesram*` removed first.

| Check | Where | Result |
|---|---|---|
| `cargo fmt --all --check` | `bt-vm` | clean (exit 0, no output) |
| `cargo build --workspace --all-targets` | `bt-vm` | 0 warnings (exit 0) |
| `cargo test --workspace` | `bt-vm` (macOS) | desktop 1119, chat-core 381, platform 9, yandex-proto lib 244, bt-probe 72, `probe_write_guard` 12, `wire_fixtures` 25 passed; 0 failed, 0 ignored (the doc-test targets run 0) |
| `cargo clippy --workspace --all-targets --locked --offline` | `bt-vm` | 9 warnings, the baseline places: `yandex-proto` `wire.rs:231`, `wire.rs:336`, `xiva.rs:127`, `ws.rs:130`; `bt-chat-core` `client.rs:72`, `client.rs:197`, `client.rs:5004`; `desktop` `yandex_backend.rs:407`, `tests.rs:626`. None in `new_chat.rs`, `desktop.rs`, `store.rs`, `manage.rs` |
| `cargo xwin check --workspace --all-targets --locked --keep-going --target x86_64-pc-windows-msvc` | `bt-vm` | 0 warnings, 0 errors (exit 0) |
| `cargo build --workspace --all-targets` | `bt-vm-linux` (Ubuntu aarch64) | 0 warnings (exit 0) |
| `cargo clippy --workspace --all-targets --locked --offline` | `bt-vm-linux` | 9 warnings, the same places as on macOS |
| `cargo test --workspace` | `bt-vm-linux` | desktop 1116 passed + 1 ignored (`notifier_linux::tests::live_notification`, needs a session bus), chat-core 381, `platform` 12 (the Linux-only tests), yandex-proto lib 244, bt-probe 72, `probe_write_guard` 12, `wire_fixtures` 25; 0 failed; no flake this run |
| `openspec validate --all --strict` | host, `main` `c6d0591` | 33 passed, 0 failed (28 items before, +5 proposals of CIP, CCL, UCA, OS, THREADS) |
| no `allow(` added | `git diff 7e41415 c6d0591 -- '*.rs'` read | 0 added lines with `allow(` |
| `git diff 7e41415 c6d0591 -- crates/yandex-proto/src/request.rs` | host | empty: the allowlist is untouched; `MANAGE_METHODS` unchanged (Gate C) |

Notes:

- Counts against the baseline of `main` `afad166` (macOS 1096 / 373 / 9 / 243 / 72 / 12 / 24, Linux 1093 + 1 ignored / 373 / 12 / 243 / 72 / 12 / 24): desktop +23 (1096 -> 1119; unit C's tests of 3.1 (store), 3.2 and 3.3), chat-core +8 (3.1), yandex-proto lib +1 (3.3b), `wire_fixtures` +1 (2.2's fixture test, `main` after the cut point of the baseline); the others unchanged. Linux desktop 1093 -> 1116, one ignored in both.
- The unit's whole-workspace build has 0 warnings: the `dead_code` warning that 3.1 and 3.2 had alone (no sender) is gone with 3.3 (the dialog is the sender).
- Live evidence for unit C is not repeated here: 2.2 (`research-channel.md` R8: one `create_chat` with `channel: true`, accepted, outcome A) and 3.5 (App check C: the refusal path with the guard set, no `create_chat` request line, writes sent 0).
