# Research: close-viewer-on-backdrop, task 2.1

Code under test: `vc/viewer` at `4c0e7d5` (task 1.1: `viewer.rs`, `tests.rs`); the later commit on the branch changes `tasks.md` only. Date 2026-11-30. `[observed]` = seen in a run; `[inferred]` = read from code or derived, not run.

## Gate

Run in the Tart VMs from `~/bt/src-ViewerClose` (a copy of the worktree, `--locked --offline`, `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` on `bt-vm`), the full output of each command saved to a file in the VM and the totals read from that file.

| Command | `bt-vm` (macOS) | `bt-vm-linux` (Ubuntu aarch64) |
|---|---|---|
| `cargo fmt --all --check` | clean, rc 0 | not run |
| `cargo build --workspace --all-targets` | 0 warnings | 0 warnings |
| `cargo test --workspace` | all green: desktop 1087, chat-core 373 (the 67 s binary), then 9, 242, 72, 12, 24 passed; 0 failed | all green: desktop 1084 passed + 1 ignored, chat-core 373, then 12, 242, 72, 12, 24 passed; 0 failed |
| `cargo clippy --workspace --all-targets` | 9 warning places, none in `viewer.rs` or in the new section (the one `tests.rs` place is `tests.rs:626`, `explicit_auto_deref`, older than this change) | the same 9 |
| `cargo xwin check --workspace --all-targets --keep-going --target x86_64-pc-windows-msvc` | 0 warnings, finished | not applicable |
| `openspec validate --all --strict` | 28 of 28 passed (host) | not applicable |

- The 9 places: `yandex-proto` lib 3, `bt-chat-core` lib 2, `bt-chat-core` lib test 1, `yandex-proto` lib test 1, desktop bin 1 (`yandex_backend.rs:390`, `collapsible_if`), desktop bin test 1 (`tests.rs:626`): equal to the baseline of 9.
- The desktop count rises by the 8 new tests of the section `// ---- close the viewer on its free space (VC 1.1) ----` **[inferred: the count of `#[gpui::test]` functions in the section; the baseline run on `main` was not made]**.
- Linux: `TMPDIR=/dev/shm/ViewerClose`, `rm -rf target/debug/build/blazing-telesram*` before each run. The known flaky test `signin_wait::tests::a_rejected_verification_starts_no_helper_until_retry` did not fail in this run, so `--test-threads=1` was not needed.
- The diff of `crates/` against `origin/main` has no `allow(`.
- Red evidence (1.1): before the change 4 of the 10 tests of the section failed for the stated reason (the viewer stayed open): the free-space clicks (test 1), press and release on two different free points (test 3, last assertion), the ordinary click after a `click_count: 2` series (test 4, last assertion), the closing click over the chat (test 6). The other tests passed on the old code (guards against over-closing). All green after the change; design D2 held as read, no D2(c) fallback.

## Live check

Real window of the release build from `4c0e7d5` in `bt-vm`, the real account session of the VM, `BT_WRITE_ONLY_CHAT=00000000-0000-0000-0000-000000000000` (matches no chat). Chat used: a group chat with one message that holds a gallery of **3 pictures** (all loaded thumbnails). Window 1180 wide, screen 1440x900 at scale 1.

Method: the VM has no way to type a click, so mouse and key events were posted with `osascript` and CoreGraphics (`CGEventPost`; the `click_count` of every press and release is set by `kCGMouseEventClickState`, so the platform does not count clicks here, the script does). The state "viewer open or closed" was read from the colour of one pixel of a fresh screenshot (the dim overlay makes it near black), the position label and the download line from a crop of the label and the bottom bar only. Full screenshots were viewed only where a layout had to be read; each was deleted at once after viewing, and no screenshot is kept (none under `.runtime/vm/`). The first screenshots showed chat content of the account: nothing of it is recorded here.

| | Check | Result |
|---|---|---|
| (a) | click a thumbnail once | **[observed]** the viewer opens at `1 / 3` and is still open 2 s later |
| (b) | double-click a thumbnail (press, release with count 1, press, release with count 2, 50 ms apart) | **[observed]** open after it and 2 s later. On its own this does not tell the filter from its absence: the second click lands on the picture box, which keeps the viewer open anyway. So the discriminating variant was run too: |
| (b') | with the viewer just opened: a click with `click_count` 2 on the dim space, then an ordinary click on the same place | **[observed]** open after the count-2 click; closed after the count-1 click |
| (c) | after reopening each time: click the dim space beside the picture; the position label; the empty top bar; the empty bottom bar; the gap between the previous arrow and the picture | **[observed]** closed each of the 5 times (each reopened and seen open first). One of the dim-space clicks lay over a chat-list row beneath the overlay: that chat was not opened and the chat that was open stayed open **[observed]** |
| (d) | click the picture | **[observed]** open, still `1 / 3` |
| (d) | next arrow, then previous arrow (the arrows sit beside the picture box, so their x depends on the picture: 1134 px at `1 / 3`, 1160 px at `2 / 3`) | **[observed]** `1 / 3` to `2 / 3` and back, open |
| (d) | the previous arrow dimmed at `1 / 3` | **[observed]** open, still `1 / 3` |
| (d) | Download; then Cancel while it ran; then Download again to the end | **[observed]** open each time; «Отмена» during the transfer brought «Скачать» back, the viewer open; a finished download gave «Сохранено: …» with «Показать в Finder» and «Скачать ещё раз» |
| (d) | «Показать в Finder» (the reveal action) | **[observed]** open |
| (e) | press on the picture, move out, release on the dim space | **[observed]** open |
| (e) | press on the dim space, move, release on the picture; press on the dim space, release on the next arrow | **[observed]** open each time, still `1 / 3` |
| (e) | press on «Скачать», move out, release on the dim space | **[observed]** open, no download started (the button stayed «Скачать») |
| (f) | Escape; «Закрыть» (the macOS notification banners over the window's top right had to be dismissed first, they covered the button) | **[observed]** closed each time |
| (g) | no write method in the app log | see below |

(g) The app log of the run (`level` counts: 883 debug, 10 info, 7 warn) has HTTP methods `POST` 13, `GET` 6 and 60 `history` requests; the only write attempts were 3 `seen` (read marker) writes that opening a chat sends, each logged "write blocked by BT_WRITE_ONLY_CHAT" and answered "rejected"; there was no send, edit, delete, reaction or pin. None of the 3 comes from the viewer. Downloads are reads: 2 files were saved (about 1 MB each, `download saved` twice) in the VM's Downloads folder and were deleted afterwards; the third was cancelled.

Observations that the design predicts, seen by the way **[observed]**: a click on the status text of a finished download («Сохранено: …») closed the viewer (design D1: the status text is free space); a press and a release on two different free points closed it once, when a press meant for «Скачать» missed the button by 60 px (it is the same gesture as the unit test's last assertion of test 3). The status text while a download **runs** was not clicked live (the transfer ends in about a second); the unit test covers it.

Not observable here: the right-button scenario (the script posts the left button only; the unit test `a_right_click_on_the_free_space_leaves_the_viewer_open` covers it), the platforms other than macOS (Linux and Windows backends count clicks themselves: the risk of design "click_count on the platform" stays; Linux ran the unit tests, Windows only compiles), a real double-click timed by the system (here the script sets the count), and a message under the pointer being "chosen, selected or opened" by the closing click (observed only for a chat-list row beneath; the unit test `the_closing_click_does_not_reach_the_chat_and_the_composer_takes_the_focus` covers a timeline message).

Verdict: no click on the free space left the viewer open, no click on the picture or on a control closed it, and (b) did not close it: the change holds on the real window; the D2(c) fallback is not needed.
