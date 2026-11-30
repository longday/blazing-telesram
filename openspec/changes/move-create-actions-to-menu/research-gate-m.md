# Research: gate of unit M (move-create-actions-to-menu)

## Gate M

Run on branch `menu/m` (from `integ/move-create-actions-to-menu` `223ff45`; code commits `edc85f5` (1.1), `86bcb4f` (1.2) and `ec7706b` (review fixes: visible separator, the panel below the banner), tick and docs commits between), in the VMs, own copy `~/bt/src-MenuM`, `--locked --offline`, on 2026-11-30. All rows below were run **again on the state after `ec7706b`** (code-identical to the final branch head; later commits touch `.md` only); the first run, before the review fixes, gave the same totals. 1.1 and 1.2 are on one branch here, so this is the gate of the merged state of unit M; the Integrator repeats it on the integration branch after the merge.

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
- Review fix [checked]: with the connection banner shown the header sits lower than the panel's old fixed `top(52)` and the panel covered «≡», so the button could not close the menu. The test `the_menu_button_closes_an_open_menu_with_or_without_the_connection_banner` (online, offline, connecting; also asserts `menu-new-chat` starts below «≡») failed on the old code (offline) and passes now. Fix: the sidebar's body is a `relative` container below the banner and holds the panel (design D1). The separator is `DIVIDER` (`ROW_HOVER` on `FIELD` is about 1.03:1). The `!shown` assertions that name `new-chat-button` / `new-chat-mode-*` are excluded from the grep by the wording of 1.1, 1.2 and 1.4.
- Not measured (no screenshot): how the separator and the panel look; that is task 1.5.

## App check M (task 1.5)

Live app check, reads only, 2026-11-30, agent `MenuLive` (branch `menu/live` from `integ/move-create-actions-to-menu` `49681ed`). Release build of `49681ed` in `bt-vm` (`~/bt/src-MenuLive`, `--locked --offline`, 1 min 31 s, exit 0), run from `target/release/blazing-telesram` with `BT_LOG=debug`, `BT_RUNTIME_DIR=$HOME/bt/.runtime` and **`BT_WRITE_ONLY_CHAT=00000000-0000-0000-0000-000000000000`** (matches no chat), the VM's signed-in session. The window was about 1180 x 795 pt on a 1440 x 900 screen. Clicks by the VM's `click.js`. **No account write was made.** Names, texts and ids are not recorded here.

| | Check | Result |
|---|---|---|
| (a) | «≡» opens a menu with «Новый чат», «Новая группа», one separator, «Профиль», «Выйти из аккаунта», in that order (screenshot read) | **true**; the separator is a visible thin `DIVIDER` line between «Новая группа» and «Профиль» (**true**, seen online and with the banner); no channel entry |
| (b) | no button beside the search field | **true**: only the search field and the existing log (bug) icon at the right; no «Новый чат» button |
| (c) | «Новый чат» opens a dialog headed «Новый чат», no tabs, the caret in the search field; «Новая группа» opens a dialog headed «Новая группа», no tabs, the caret in the title field, the people search below it | **true** for both (screenshots read) |
| (d) | «≡» closes the open menu | **true** (online) |
| (e) | group dialog: a title, one person selected, «Создать» pressed | **true**: the dialog stays open and shows the guard's reason «создание чатов запрещено BT_WRITE_ONLY_CHAT» (red line above the buttons); the log has the one `WARN` line `creation blocked by BT_WRITE_ONLY_CHAT` (`kind: create_chat`) and one `chat creation failed` (`kind: group`, `error: rejected`); **no `create_chat` request line** (the only `create_chat` occurrence in the log is that warning) |
| (f) | «Профиль» opens the profile card with a «Закрыть» button | **true** |
| (g) | with the connection banner shown the panel starts below «≡» and a second press of «≡» closes it | **true**: the network was switched off in the VM (`networksetup`, 75 s; the banner «Подключение…» appeared and the header moved down by the banner's height, about 31 pt); the menu opened below «≡» (it does not cover it), «Новый чат» and «Новая группа» are dimmed (disabled), «Профиль» and «Выйти» are not; the second press of «≡» closed the menu. The network was switched back on at once (`curl` to `https://yandex.ru` returned 302 afterwards) |

Both dialogs were closed with «Отмена» and the profile with «Закрыть»; nothing was created.

Log counts (the whole run, 551 lines at the end, including the offline minute): `socket request` `history` 25, `whoami` 2; `registry exchange` `get_users_data` 12; **writes attempted: 1 (the group creation, refused by the guard), writes sent: 0** (no `send`, `edit`, `delete`, `seen`, `create_chat` or any other write method line); writes refused by `BT_WRITE_ONLY_CHAT`: 1. Other `WARN` lines: one `media fetch failed` (HTTP 400 for an avatar).

Notes:

- Offline was forced here with `networksetup` for about a minute; the first attempt (25 s) showed no banner yet, the banner came within 75 s and the session recovered after the network came back. The behaviour of the entries offline and connecting is also carried by the unit tests of 1.2 (d), (e), (h).
- Screenshots were read and **deleted at once** (they show real names and chat texts: the standing rule); none is kept under `.runtime/vm/`. They were `menu-live-0` to `menu-live-11` (menu, closed menu, the two dialogs, the guard's refusal, the profile, the banner with the menu open and closed).
- The live slot is released; the app was stopped and `~/bt/src-MenuLive` removed.
