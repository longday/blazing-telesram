# Research: layout of the chat info panel (unit P, task 1.2)

## Gate (from the Integrator's records; not re-run here)

Unit P is `cip/p1` (`b1935a1` + `70d2088`), merged into `main` directly as `66524bb` (no integration branch was cut). The gate was run by the Integrator on the merged `main` in `bt-vm` (`DEPENDENCIES.md` "Update 2" and the 1.1 Done line of `tasks.md`):

| Check | Result |
|---|---|
| `cargo fmt --all --check` | green |
| `cargo build --workspace --all-targets` | 0 warnings |
| `cargo test --workspace` | 1131 + 381 + 9 + 253 + 87 + 16 + 25 passed (desktop, chat-core, platform, yandex-proto lib, bt-probe, `probe_write_guard`, `wire_fixtures`), 0 failed |
| `cargo clippy --workspace --all-targets` | 9 warnings (the baseline) |
| `openspec validate --all --strict` | 34/34 |

Review: `ReviewCipP1` approved `b1935a1`. `70d2088` (the 56 px avatar with its bounds test, and the `chat-members` delta edit «group chat or a channel» plus the scenario "A channel whose member list is refused") is named in those records with no separate review verdict; the Integrator decides whether one is needed. Nothing in this note changes the gate.

## App check P (task 1.2, live, reads only)

Live app check, reads only, 2026-11-30 (VM clock), agent `CipApp12`, branch `cip/app12` from `main` `687b1d2`. `687b1d2` differs from the merge `66524bb` only in docs (`git diff 66524bb 687b1d2 -- crates` is empty), so this is the code of unit P. Release build of `blazing-telesram` in `bt-vm` (`~/bt/src-CipApp12`, `--locked --offline`, 1 min 17 s, exit 0, 0 warnings), run from `target/release/blazing-telesram` with `BT_LOG=debug`, `BT_RUNTIME_DIR=$HOME/bt/.runtime` and **`BT_WRITE_ONLY_CHAT=00000000-0000-0000-0000-000000000000`** (matches no chat), the VM's signed-in session. The window was about 1180 x 795 pt on a 1440 x 900 screen; clicks by the VM's `click.js`. **No account write was made.** Names, texts and ids are not recorded here. The chats opened were: two groups, one channel, one private chat with another person, the account's own chat.

| | Check | Result |
|---|---|---|
| (a) | the header avatar and title | **true** in all four kinds: a round avatar of about 56 px (image or initials) beside the title and the kind line («Группа», «Канал», «Личный чат»), the close «✕» at the right; the panel header is taller than the chat header |
| (b) | the row and its number for a small group | **true**: a group of 3 shows «Участники» with `3` and «›»; a group of 28 shows `28` (no «+»: the list was not partial) |
| (c) | the list opens and the back control returns | **true** for both groups: a click on the row opens the list (the line «Участников: N», one row per person, the administrator marker on one row, «Написать» on the others) with a «‹» control left of the avatar; a click on «‹» shows the first view again with the same number. **The back and the row click sent no request:** between the panel opening (one `get_chat_members`) and the next chat change there was no further registry exchange |
| (d) | a channel shows the notice, not an empty list | **true**: the first view's row has no number (the load had failed); the list view says «Не удалось загрузить участников» and under it «список участников недоступен для этой учётной записи» with «Повторить»; no «Участников: 0» and no «Нет данных об участниках» line. The log has one `members load failed` (`kind: rejected`) and one `get_chat_members` with HTTP status 403. «Повторить» was not pressed. The back control returned to the first view (the row still without a number) |
| (e) | a private chat is as before | **true** for another person's chat and for the account's own chat: no first view, no «‹», no row «Участники»; the list is shown at once with «Участников: 1» and the one row (the partner with «Написать»; for the own chat the account's row without «Написать»). Neither opening logged a `get_chat_members` request |
| (f) | no state-changing request was sent | **true**: see the log counts below |

Extra, from 1.1's test (e): with the list view open in one chat, a click on another chat closes the panel; reopening it there shows the first view. With the list view open, «✕» and a new click on the chat header show the first view again. Both **true**.

Log counts (the whole run, 977 lines at the end): `socket request` `history` 28, `whoami` 1; `registry exchange` `get_users_data` 13 (11 with status 200, 2 with 404), `get_chat_members` 5 (4 with 200, 1 with 403); `media exchange` GET 13. **Writes attempted: 5, all the read marker (`seen`) that the app sends when a chat is opened (five chat opens)**; each was refused by the guard (5 `write blocked by BT_WRITE_ONLY_CHAT` WARN lines with `kind: seen`, 5 `read marker failed` WARN lines). **Writes sent: 0**: no `send`, `edit`, `delete`, `push`, `create_chat`, `set_*` or any other write method line, no registry call other than the two reads. Other `WARN` lines: 3 `media fetch failed` and the one `members load failed` of (d).

Notes:

- The macOS «Software Update Available» banner of the VM covered the right end of the chat header for a while and hid the panel's title in the first frames; it was dismissed with its close button and is not part of the app.
- The «‹» glyph is small (a thin chevron in a 32 px round hit area) but a click on its centre worked every time.
- The README screenshot `docs/screenshots/chat-info.png` was **not** touched; task 1.2 does not ask for it. Old screenshot kept: a live frame shows real chats; it needs a synthetic or anonymised frame.
- Screenshots were read and **deleted at once** (they show real names and chat texts: the standing rule); none is kept anywhere in the repository or under `.runtime/vm/`. The VM copy `~/bt/src-CipApp12`, its build output and `~/bt/app-CipApp12.out` were removed; the app was stopped. The VM's own log of the run stays in the VM's `~/bt/.runtime/logs/`.
- The live slot is released (claim `CIP-1.2`).

## Amendments

None for `design.md`, `tasks.md`, `proposal.md` or the delta spec: (a)-(f) hold as specified.
