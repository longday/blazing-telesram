# Research: gate of unit M (move-create-actions-to-menu)

## Gate M

Run on branch `menu/m` (from `integ/move-create-actions-to-menu` `223ff45`; code commits `edc85f5` (1.1) and `86bcb4f` (1.2), tick commits after them), in the VMs, own copy `~/bt/src-MenuM`, `--locked --offline`, on 2026-11-30. 1.1 and 1.2 are on one branch here, so this is the gate of the merged state of unit M; the Integrator repeats it on the integration branch after the merge.

| Check | Where | Result |
|---|---|---|
| `cargo fmt --all --check` | `bt-vm` | clean (exit 0) |
| `cargo build --workspace --all-targets` | `bt-vm` | 0 warnings (exit 0) |
| `cargo test --workspace` | `bt-vm` (macOS) | desktop 1079, chat-core 373, 9, 238, 69, 10, 24 passed; 0 failed, 0 ignored. Baseline in `DEPENDENCIES.md`: desktop 1068, so +11 (13 tests added, 2 removed: the tab test and the old header-button test); the other crates are unchanged |
| `cargo test --workspace`, `TMPDIR=/dev/shm/MenuM`, `target/debug/build/blazing-telesram*` removed first | `bt-vm-linux` (Ubuntu aarch64) | desktop 1076 passed, 1 ignored (1065 + 1 ignored before: +11), chat-core 373, 12, 238, 69, 10, 24; 0 failed; no warnings |
| `cargo clippy --workspace --all-targets` | `bt-vm` | 9 warnings, all at the baseline places: `yandex-proto` `wire.rs:231`, `wire.rs:336`, `xiva.rs:127`, `ws.rs:130`; `bt-chat-core` `client.rs:72`, `client.rs:195`, `client.rs:4984`; `desktop` `yandex_backend.rs:390`, `tests.rs:626` (the old `tests.rs:625`, moved by the added `use`). None in `desktop.rs`, `new_chat.rs`, `info_panel.rs`; the one in `tests.rs` is the old one, unchanged |
| `cargo xwin check --workspace --all-targets --locked --keep-going --target x86_64-pc-windows-msvc` | `bt-vm` | 0 warnings, 0 errors (exit 0) |
| `openspec validate --all --strict` | host | 27 passed, 0 failed (including `change/move-create-actions-to-menu`) |
| no `allow(` added | `git diff 223ff45..HEAD -- '*.rs'` read | no added `allow(` / `#[allow`; the only `allow(` under `crates/` is the old `#[allow(clippy::too_many_arguments)]` in `timeline.rs` (untouched) |
| no `new-chat-button`, `new-chat-mode-`, `set_new_chat_mode` under `crates/` | grep | `set_new_chat_mode`: none. `new-chat-button`: one `!shown(...)` assertion (test (b) of 1.2). `new-chat-mode-`: two `!shown(...)` assertions (test (c) of 1.1, one per variant). They are the tests the tasks require (they name the selectors that must be absent); no source, doc comment or live use is left |

Notes:

- Tests 1.1: the heading, both variants without tabs, the first-field focus, a group takes no person, the cancel test of every variant; the old `the_group_variant_shows_the_title_field_and_leaves_the_private_one_intact` is replaced. Tests 1.2: the order, no header button, online entries, offline and connecting entries, the connection drop with the menu open, the pinned `menu_entry_style`, the 850 × 560 fit with the banner, the «≡» toggle.
- `debug_bounds` entries are never removed, so every "not shown" assertion runs in a window that never painted the element (one window per variant or per connection state).
- In (c) the only command a creation entry sends is the dialog's own `LoadProfile` (it reads the profile once); no creation command is sent. The old test asserted the same.
- Observation, not changed (the panel is not moved by this change) [INFERENCE from the layout, not measured]: with the connection banner shown the header is lower than the panel's fixed `top(52)`, so the open panel may cover part of «≡» and the search field and «≡» could not be pressed to close the menu (`the_menu_button_closes_an_open_menu` runs online, without the banner). Pre-existing for «Профиль» and «Выйти»; the creation entries make it more visible offline. Worth a look in 1.5.
