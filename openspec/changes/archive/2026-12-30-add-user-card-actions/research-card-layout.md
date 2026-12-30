# Research: the card's layout (add-user-card-actions)

## R-rows (4.2, 2026-12-28)

Guarded macOS release of `integ/add-user-card-actions` (`5688ea6`), fresh cache, two private chats. Only interface labels and aggregate counts were recorded.

- Both rows shown on both loaded cards: yes. Media above Important: yes.
- Media closed the card and opened the panel with Files: yes, twice, one media-list request per chat.
- Reopening the card over Files and choosing Important closed the card and replaced the panel with the important list: yes (empty state).
- Account writes observed: no. Two read markers blocked locally. No original requested.

GPUI tests also cover the jump from a group member to a different chat, absence of the rows without a private chat, for self and for deleted accounts, and reachability in a short window. CardGate approved 4.1. Both VMs passed fmt, build (zero warnings), workspace tests (2,294 passed each; one ignored on Linux) and Clippy (nine baseline warnings). Windows xwin check passed. Unit C is integrated here, not merged to `main` ahead of R and G.

Combined check (`409c8a5`): the guarded macOS release showed last seen and a group count. Selecting a group closed the card and loaded history. On a different card, scrolling past the groups reached Media and Important while the header and actions stayed visible. Media opened Files; reopening the card and choosing Important replaced Files with Important. Three card openings, three common-group reads, two blocked writes, no outgoing push or chat creation observed. No live presence push was observed; 2.5 is still open.

CombinedGate28 approved. Both VMs passed formatting, all-target builds and 2325 tests each (one ignored on Linux); nine baseline Clippy warnings, Windows xwin passed. Release to `main` still follows R → G → C.

## R-app (UCA task 1.2, 2026-11-30 and 2026-12-01)

Release build of `main` `35d39da` (tree identical to `fda63db` apart from docs) in `bt-vm` (own `~/bt/src-UcaApp12`, `--locked --offline`, removed afterwards), real account, `BT_LOG=debug`, `BT_WRITE_ONLY_CHAT=uca12-matches-no-chat` (an id that matches no chat). Reads only. Input by CGEvents (`osascript`), window size by System Events, screenshots read and deleted at once (none committed). Booleans and counts only; no name, id or value is recorded.

### The gate on `main` `35d39da` (own run; the 1.1 gate on `fda63db` is the baseline, not a substitute)

- `cargo fmt --all --check`: OK.
- `cargo build --workspace --all-targets --locked --offline`: **0 warnings**.
- `cargo test --workspace --locked --offline`: **1135 + 381 + 9 + 253 + 87 + 16 + 25** passed (desktop, chat-core, platform, yandex-proto lib, bt-probe, `probe_write_guard`, `wire_fixtures`), 0 failed.
- `cargo clippy --workspace --all-targets --locked --offline`: **9 warnings**, the baseline (5 `large size difference between variants`, 2 `deref which would be done by auto-deref`, 1 `Err`-variant too large, 1 collapsible `if`; `tests.rs:626` and `client.rs:5004` only moved down since the earlier gates).
- `openspec validate --all --strict`: **34 of 34** valid.
- `cargo build --release -p blazing-telesram`: OK (the binary of the live check below).

### The live check

Sample: 6 persons' cards looked at in the screenshots, **28 openings** in all (the debug log has 28 `user card mapped` and 28 `user card loaded` lines, every one `found: true`, no failure, no not-found). Opened from the avatar of a message in a group chat (window 1180 wide) and from the header avatar of 18 private chats (to find the kinds); the line counts per opening were 2 (2 openings), 4 (7), 5 (15), 6 (4).

| Check | Result |
|-------|--------|
| (a) the card has a header with the text «Пользователь» and a close control «✕» | **true**, on every card looked at (colleague, colleague without avatar, the admin account, a person with no detail line, the account itself) |
| (b) a colleague's card: position, department, email, «Копировать почту», «Копировать ID», «Написать», «Закрыть» | **true** |
| (c) a person with no department (a card with the name and the avatar only: no position, no department, no email): no department line, no label, no placeholder, no «Копировать почту», the header and the three actions are there, no scroll bar | **true** (1 person; the only card with two lines among the 18 private chats scanned) |
| (d) the current user's card: header, position, department, email, «Копировать почту», the nickname line, «Копировать ID», «Закрыть», **no «Написать»** | **true** |
| (e) the label of the department line reads «Подразделение» (the old «Отдел» is gone) | **true as a text, false as a layout: the label breaks inside the word** («Подразделе» on the first line, «ние» on the second) on **every** card that shows the line (5 of 5 cards, in both window sizes). See the finding below |
| (f) «✕», «Закрыть» and Escape close the card (1180 wide: ✕ true, «Закрыть» true, Escape true; the minimum window below: ✕ true, Escape true); the chat under the card is unchanged | **true** (5 of 5 closings) |
| (g) the short window: the window was set to its minimum, 850 wide and 592 high with the title bar (the app's `window_min_size` is 850 x 560): the tallest card (the account's own: four detail lines, «Копировать почту», the nickname line; **about 460 px high**) **fits in the 496 px that the window leaves it**: header and the action row are both on screen, nothing is cut | **true** |
| (h) the body **scrolls** while the header stays | **not exercised live**: no card of the sample is taller than the minimum window allows (the window cannot be made shorter than 560, and a loaded card has at most four detail lines, one action under the email and the three actions). The overflow case is the unit test of 1.1 (850 x 300 window, `user_card.rs` / `tests.rs` `// ---- user card layout (UCA 1.1) ----`) |
| (i) writes | the card sent **no write**; `create_` in the log: **0**; the only write-class lines are the app's own `seen` markers for the chats opened (18 `write blocked by BT_WRITE_ONLY_CHAT`, none reached the server) and their 18 `read marker failed` WARN lines (the pre-existing read-marker logging); 1 `media fetch failed` WARN (unrelated); no WARN or ERROR line comes from the card |

### Finding (defect of unit A, 1.1)

**The label «Подразделение» wraps in the middle of the word** in the release app. The cause is in `user_card.rs` `line()`: the label column is a fixed `w(px(88.))` with `flex_none`, and the word «Подразделение» is wider than 88 px at the card's text size, so the text breaks to «Подразделе» / «ние» and the line grows to two rows (the other labels, «Должность», «Почта», «Ник», fit). The 1.1 tests check that the label is present and what it reads (`a_record_shows_exactly_its_lines`, the label text), not its measured bounds, so they were green **[INFERENCE: the test platform's text measurement was not examined]**. A fix is a wider label column (about 112 px, so «Подразделение» fits on one line; with the 12-px gap the 380-px panel and its 20-px side padding still leave the value about 216 px), or `whitespace_nowrap` and a column sized by the widest label, with a test that measures the label's bounds (its height equals one line). This note records the finding; the code is not changed here (`user_card.rs` is not owned by this task) and the decision on a follow-up task in unit A is the Integrator's.

### Not run

- A card of a deleted account and a card with an error, an offline notice or a not-found state: none of those states is the layout question of 1.2 (the 1.1 tests and UC 7.2 cover them); not observed here.
- The info-panel member row as the opening surface: UC 7.2 covers it; here the card was opened from the timeline avatar and from the private-chat header avatar.

### Recheck after the fix 1.1b (Integrator, 2026-12-01)

Release build of `main` `9a29ca3` (the merge of `uca/u11b` `cdeb064`; the gate on it in `bt-vm`, own `~/bt/src-IntegrateUcaA`, `--locked --offline`: fmt OK, build 0 warnings, tests 1137 + 381 + 9 + 253 + 87 + 16 + 25, clippy 9, `openspec validate --all --strict` 34 of 34; the directory is removed). Real account, `BT_LOG=debug`, `BT_WRITE_ONLY_CHAT=ucaa-matches-no-chat` (an id that matches no chat). Reads only. Input by CGEvents, window size by System Events, screenshots read and deleted at once. Booleans and counts only; no name, id or value is recorded.

Sample: 2 persons, both with a department line, **4 openings** (the card of each person in the 1180-px window and in the minimum window, 850 px wide; the debug log has 4 `user card mapped` and 4 `user card loaded` lines, every one `found: true`, 5 fields).

| Check | Result |
|-------|--------|
| (e) the label «Подразделение» is whole on one line | **true on 4 of 4 openings**, in the wide window and in the minimum one (the label broke into «Подразделе» / «ние» on 5 of 5 cards before the fix) |
| (e2) the values of «Должность», «Подразделение» and «Почта» start at one x, to the right of the widest label | **true on 4 of 4 openings** |
| (e3) the other rows are unchanged: the header «Пользователь» with ✕, «Копировать почту», «Копировать ID», «Написать», «Закрыть» all present; Escape closes the card | **true** |
| (i) writes | the card sent **no write**; `create_` in the log: **0**; 2 `write blocked by BT_WRITE_ONLY_CHAT` (the `seen` markers of the 2 chats opened, none reached the server) and their 2 `read marker failed` WARN lines, 1 `media fetch failed` WARN; no WARN or ERROR line comes from the card |

Observed, not part of 1.1b: a long position value (one of the two persons') is cut at the card's right edge without an ellipsis in both window sizes (`user_card.rs` `line()` gives the value column `.truncate()`; 1.1b did not touch it).
