# Tasks: close-viewer-on-backdrop

Legend: **[live]** = needs the real account (the one live slot, DEPENDENCIES rule 5; reads only, no account writes). Nothing here is [approval]. One branch `vc/viewer`, cut from `main` **after MENU 1.6** (see Ordering), merged `--no-ff` after the gate and the live check; no integration branch. All cargo and app runs only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-vc`, `--locked --offline`; the package is `blazing-telesram`, so `cargo test -p blazing-telesram ...`); the host runs git and `openspec` only. Every behaviour task is **red first**: write the test, see it fail for the stated reason on today's code, then change the code.

Rules (DEPENDENCIES.md): one owner per file at task granularity, no hunk exceptions (rule 1); every merge compiles with no stubs and 0 build warnings, no `allow(` (rules 2, 3); a task that is not started locks nothing (rule 6). This change does not edit `openspec/changes/DEPENDENCIES.md`: **the Integrator writes the VC section and the Archived row when the proposal is merged into `main` (as for MENU), and updates them at 3.1.**

## Contracts (fixed here)

- `Desktop::close_viewer(&mut self, cx)` (`desktop.rs:1016`) is used as it is; `viewer.rs` reaches it through `cx.listener`. `Viewer`, `Frame`, `frame`, `picture_box`, `step`, `action_line` and every selector (`viewer`, `viewer-image`, `viewer-close`, `viewer-prev`, `viewer-next`, `viewer-download` / `-cancel` / ..., `viewer-reveal`, `viewer-pos-*`, `viewer-status`, `viewer-saved`) keep their names and places.
- No file other than `crates/desktop/src/viewer.rs` and `crates/desktop/src/tests.rs` changes (the `openspec` files of this change and the archive aside).

## Ordering and ownership

- `viewer.rs`: held by no open change (2026-11-30: a search of `openspec/changes/` for "viewer" finds MENU's Escape note and XP's 2.4 reveal-label text; XP is merged and 2.4's hunk is on `main`).
- `tests.rs`: held by **MENU** (`move-create-actions-to-menu`): units M (1.1, 1.2, 1.4; until 1.6 merges `integ/move-create-actions-to-menu` into `main`), 1.3 (`composer.rs`, `tests.rs`, after 1.6) and 3.3 (`new_chat.rs`, `desktop.rs`, `tests.rs`, after 1.6 and the cut of `integ/move-create-actions-to-menu-c`). 1.3b only if the user answers O6.
- **Proposed serialised slot: MENU 1.6, then VC 1.1, then MENU 1.3, then MENU 3.3.** VC starts when 1.6 is on `main` and no MENU task that holds `tests.rs` has started; it holds `viewer.rs` and `tests.rs` until it is merged into `main` and then releases both. MENU 1.3 and 3.3 start after VC's merge. Reasons: VC needs only `tests.rs` of MENU's files (`desktop.rs`, `composer.rs`, `new_chat.rs`, `info_panel.rs` are untouched, so 1.3's `composer.rs` hunk and VC share only `tests.rs`); VC is one small unit with one gate and one short live check, so MENU 1.3 waits little; 3.3 is gated on the user's approval of 2.2 and starts last in any order. Rule 6: if 1.3 has already started when VC is ready, VC waits for 1.3's merge instead; either order satisfies rule 1. VC must **not** start before 1.6: unit M holds `tests.rs` until it is on `main`, and a VC merge into `main` first would make M's merge conflict on the same file (the tail of `tests.rs`, where both append).
- Live slot (rule 5): 2.1 reads only, needs the free slot; with `BT_WRITE_ONLY_CHAT` set to an id that matches no chat.

## 1. Close on the free space

- [ ] 1.1 The viewer closes on a click on its free space
  - **Owns:** `crates/desktop/src/viewer.rs` (`render`: a first child `div().id("viewer-backdrop").absolute().size_full().on_click(..)` behind the bands, `.occlude()` on the picture box, on «Закрыть», on the reveal button and on the action button, enabled or inert; `arrow`: `.occlude()` on the button in both branches; `render` keeps returning `Div`), `crates/desktop/src/tests.rs` (one section appended at the tail: `// ---- close the viewer on its free space (VC 1.1) ----`). **Not** `desktop.rs`.
  - **Depends:** MENU 1.6 merged into `main`; `vc/viewer` cut from that `main` (Ordering).
  - **Tests (red first; design D7):**
    **Every (re)open is at index 0** and the position label is `viewer-pos-1-4` (`debug_bounds` keeps a stale `viewer-pos-*` of an earlier index after a reopen).
    1. A click on each free place closes the viewer (`viewer_at == None`, `blocked == false`): the dim space left of the picture band, the gap between `viewer-prev` and `viewer-image`, the band above and below a small picture box, the empty part of the top bar, the empty part of the bottom bar, the position label `viewer-pos-1-4`, and the status text `viewer-status` while a download runs. **Red today: the viewer stays open.**
    2. A click on `viewer-image`, `viewer-next`, `viewer-prev` (dimmed at index 0: index and viewer unchanged), `viewer-download` (one `Download` command, viewer open), `viewer-download` offline (inert: no command), `viewer-reveal` keeps it open; «Закрыть» closes it (green from the start).
    3. Gestures: press on the picture and release on the free space; press on `viewer-download` and release on the free space (no download); press on the free space and release on the picture; press on the free space and release on a control: the viewer stays open each time (green from the start; these decide design D2: a failure means `.occlude()` does not behave as read, use the D2(c) fallback); press and release on two different free points **closes it (red today)**.
    4. The opening click: a click on a grid cell and on the single image opens the viewer and it is still open after `run_until_parked` (green from the start); with it open, a `MouseDownEvent` and a `MouseUpEvent` with `click_count: 2` on the free space leave it open (green), the next click with `click_count: 1` **closes it (red today)**.
    5. A right-button press and release on the free space leaves it open.
    6. After the closing click no `Command` was sent and no message mode started, and the composer takes the focus (the assertions of `escape_and_the_close_control_close_the_viewer`, plus `h.commands()` empty). **Red today** (it needs the close).
    7. Voice and video have no viewer (the delta scenario): a chat with a voice message and a video: `open_viewer` on each leaves `viewer_at == None` and a click on their cards opens none (green from the start).
  - **Do:** after the tests are red for the right reason: add the backdrop child as the first child of the root, its `on_click` closing the viewer for a `ClickEvent::Mouse` with `event.click_count() == 1` (`this.close_viewer(cx)`), and `.occlude()` on the listed elements. Nothing else in `viewer.rs`; no change to `desktop.rs`, `composer.rs`, `main.rs`. If the backdrop's `on_click` also fires for a click that a control consumed (test 2 or 3 fails), use the fallback of design D2(c) for that element only and say so in the commit.
  - **Verify (VM, `bt-vm`):** `cargo test -p blazing-telesram viewer`, then `cargo fmt --all --check` and `cargo build -p blazing-telesram --all-targets` (0 warnings).
  - **Done when:** tests 1, 3 (last assertion), 4 (last assertion) and 6 were red before the change and all seven are green; the existing viewer tests (Escape, arrows, smallest window, download, reveal) are unchanged and green; the diff touches `viewer.rs` and `tests.rs` only; no `allow(` added.

## 2. Verification

- [ ] 2.1 Gate and a short **[live]** hand check on the real window
  - **Owns:** `research.md` of this change (new; sections "Gate" and "Live check").
  - **Depends:** 1.1; the live slot free for the second half.
  - **Gate (VM `bt-vm`, own `~/bt/src-vc`, `--locked --offline`, the full output of each command saved to a file in the VM and the totals read from that file):** `cargo fmt --all --check`; `cargo build --workspace --all-targets` (0 warnings); `cargo test --workspace` (totals recorded; the baseline per DEPENDENCIES is on `main` at the time; the desktop count rises by the new tests); `cargo clippy --workspace --all-targets` (not above the baseline of 9 warnings at the time; none in `viewer.rs` or the new section); `openspec validate --all --strict`; the diff against `main` read for `allow(` (none).
  - **Live check (reads only; the app started with `BT_WRITE_ONLY_CHAT` set to an id that matches no chat, never the admin or self chat; booleans and counts in the notes, no name, text or id; screenshots under `.runtime/vm/`, paths reported):** with a real chat that holds a picture and, if one exists, a gallery of several: (a) click a thumbnail once: the viewer opens and stays; (b) double-click a thumbnail quickly: the viewer is open after it; (c) click the dim space beside the picture, then the position label, then the empty part of the bottom bar, each after reopening: closes each time; (d) click the picture, the Download action (a download is a read; cancel it or let it end), an arrow: stays open; (e) press on the picture, move out, release on the dim space: stays open; (f) Escape and «Закрыть» still close; (g) no write method in the app log. If a click on the free space does not close, or a click on a control closes, or (b) closes it: the change is not done; record which and stop (the fallback of design D2(c), or the `click_count` rule, is then reconsidered by the main session).
  - **Done when:** the gate totals and (a)-(g) are in `research.md`; each claim of the spec delta is observed or marked not observable (the right-button scenario and the platforms other than macOS are not observable here: say so).

## 3. Closing

- [ ] 3.1 DEPENDENCIES.md and archive (the Integrator)
  - **Owns:** `openspec/changes/DEPENDENCIES.md`, `openspec/specs/**` (by the archive command), the change directory.
  - **Depends:** 1.1, 2.1.
  - **Do:** merge `vc/viewer` into `main` `--no-ff` (after 2.1 passed; record the hash); update the VC section and the Archived row the Integrator wrote at the proposal's merge (release `viewer.rs` and `tests.rs` for MENU 1.3 and 3.3, say which started); `openspec archive close-viewer-on-backdrop` (the delta syncs into `message-history`: "Image viewer" replaced, three requirements added); remove the branch and worktree; `README.md` line 11 says only "a viewer", so it needs no edit.
  - **Done when:** `openspec validate --all --strict` is green after the archive.
