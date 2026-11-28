# Tasks: fix-ui-nits

Legend: **[live]** = needs the real account (the one live slot, DEPENDENCIES rule 5; reads only, no account writes); **[approval]** = needs the user's yes first. Nothing here is [approval]. Branches: `nits/p`, `nits/n`, `nits/r`, each off `main` and merged `--no-ff` after its own gate. All cargo, `bt-probe` and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-<name>`, `--locked --offline`); the host runs git and `openspec` only.

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity (rule 1); every merge compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]` and no new `allow(` (rule 3); a task that is not started locks nothing (rule 6). `tests.rs` is appended to by every unit: one section per unit, nothing else in the file touched. Every behaviour task is **red first**: write the test, see it fail for the stated reason on today's code, then change the code.

## Contracts (fixed here, so the units are independent)

- `timeline::ClampedText` / `fragment_lines(text, 1)` / `clamp_rows` are used as they are; the only change in `timeline.rs` is a `cfg(test)` record (1.1).
- `yandex_backend::summary(chat, users)` keeps its signature and `ChatSummary` is unchanged (2.1).
- `popover::place(anchor: Point<Pixels>, size: Size<Pixels>, area: Bounds<Pixels>, window: Bounds<Pixels>, margin: Pixels) -> Point<Pixels>` is pure; `popover::Placed` is the element; `Desktop.timeline_area: Rc<Cell<Option<Bounds<Pixels>>>>` is written by a canvas in the timeline element and read by `reactors_view` (3.1, 3.2).

## Merge units

- **P** (1.1) pin bar. Files: `desktop.rs`, `timeline.rs`, `tests.rs`.
- **N** (2.1, 2.2) names. Files: `yandex_backend.rs`, `tests.rs`.
- **R** (3.1, 3.2) popover. Files: `popover.rs` (new), `main.rs` (module line), `reactors.rs`, `desktop.rs`, `tests.rs`.
- Order: **P first, then R** (both edit `desktop.rs` and `tests.rs`, rule 1); **N** is independent and may merge before, between or after (it shares only `tests.rs`, a section each: whoever merges second rebases). Each unit is its own gate (below, a subset: fmt, build 0 warnings, test of the crate, clippy not above baseline); the full gate is 4.1.
- File overlap with open work: `add-cross-platform-support` owns `desktop.rs` (2.5), `timeline.rs` (2.4), `main.rs` (several) and `tests.rs` (2.1, 2.4); none of its tasks is merged or started on `main` (rule 6), so whoever starts a file first keeps it until its unit merges. This change does not edit `openspec/changes/DEPENDENCIES.md`: the Integrator does (4.3).

## 1. Pin bar line [unit P]

- [ ] 1.1 The bar's line is a one-row `ClampedText`, capped at 1000 characters
  - **Owns:** `crates/desktop/src/desktop.rs` (the pin bar block `1694-1732`, `bar_line` `1971`, `BAR_LINE` `1978-1983`, its clearing at `1691-1692`), `crates/desktop/src/timeline.rs` (a `cfg(test)` record in `ClampedText::paint`), `crates/desktop/src/tests.rs` (the pins section `9085-9173`).
  - **Depends:** none.
  - **Tests (red first, each fails today on the missing ellipsis or the missing hook):** for both `PIN_WINDOWS` ((1200, 1400) and (850, 560)) and the 4.5 harness (`pin_text_after_push`): (a) a long text: the painted text ends with `…`, starts with the author prefix where there is one, and its painted width is at most the line width (`bar - 32`); (b) a text that fits: painted whole, no `…`; (c) a text of 5000 characters: the painted text ends with `…`, one row, the bar's height equals the height with a short text; (d) a resize narrower then wider: the painted text is shorter at the narrow width and longer at the wide width, `…` at both; (e) a single word longer than the line is cut inside the word, a text of words is cut at a word boundary; (f) the existing 4.5 tests (`starts_with`, private chat without author, the cache after resize) keep their meaning and read the new record. A pure test of the 1000-character cap (a helper next to `pinned_message_text`'s call site): text of 999, 1000, 1001 characters, multi-byte characters not split.
  - **Do:** replace `.truncate()` + `bar_line(text)` by `.overflow_hidden()` + `fragment_lines(&capped, 1)`; delete `bar_line` and `BAR_LINE` (clean cutover); add the `cfg(test)` thread-local that `ClampedText::paint` appends `(shown text, bounds)` to and `chat_pane` clears where `BAR_LINE` was cleared; rewrite `pin_shaped_text` to pick the entry inside the bounds of `pinned-message-text`. If test (a) shows the painted width equals the full text width (the leaf is not stretched), give the text div `w_full()` and keep the test; if the red test passes on the unchanged line, stop and report (research R1 is then wrong, design O1).
  - **Verify (VM):** `cargo test -p desktop pin` (the pins section), `cargo fmt --all --check`, `cargo build -p desktop --all-targets` (0 warnings).
  - **Done when:** the tests above are green and were red before; no `BAR_LINE` or `bar_line` is left (`rg` in the VM copy); the bar's selectors and sizes asserted by the 4.5 tests are unchanged.

## 2. Chat names [unit N]

- [ ] 2.1 `summary()` names a private chat by the looked-up name first
  - **Owns:** `crates/desktop/src/yandex_backend.rs` (`summary()` `1251-1257` and its test module), `crates/desktop/src/tests.rs` (a section for the dialog).
  - **Depends:** none.
  - **Tests (red first):** (a) a private chat whose entry title is "Unknown" and whose partner the registry names «Иван Петров»: the summary title is «Иван Петров»; (b) the registry has no record for the partner: the entry's title; (c) the registry name is blank or whitespace: the entry's title; (d) both absent: «Без названия»; (e) a group chat (no partner): the group's name, whatever the registry holds; (f) end to end in the adapter's scripted-server tests (the pattern of the `users_reply` tests): `chat_list()` with the two replies gives the registry name; a failed lookup gives the entry's name (as today); (g) the dialog: `candidates` over summaries produced as in (a) offers «Иван Петров» and the person is still offered for (d); choosing a person with an existing chat still opens it and sends no create request (the existing test, kept).
  - **Do:** change the order in `summary()` to registry `display_name` (non-blank), `chat.title`, «Без названия»; nothing else in the adapter, the dialog, `ChatSummary` or the wire changes. No string is compared with "Unknown".
  - **Verify (VM):** `cargo test -p desktop yandex_backend`, `cargo test -p desktop new_chat`, `cargo fmt --all --check`, `cargo build --workspace --all-targets` (0 warnings).
  - **Done when:** the tests are green and (a) was red before; a grep of the diff shows no "Unknown" literal added.

- [ ] 2.2 Update the fixtures that encoded the old order (only if a test fails after 2.1)
  - **Owns:** the failing tests' files, nothing else (state which in the commit).
  - **Depends:** 2.1.
  - **Do:** a test that expected the entry's title over the registry's is changed to the new rule, one by one, each named in the commit message; a test that fails for another reason is a defect of 2.1, not changed here.
  - **Done when:** `cargo test --workspace` is green in the VM. Skipped (nothing to do) if 2.1 breaks no test; say so.

## 3. Popover placement [unit R, after P is merged]

- [ ] 3.1 `place` and `Placed`
  - **Owns:** `crates/desktop/src/popover.rs` (new), `crates/desktop/src/main.rs` (the `mod popover;` line only), `crates/desktop/src/tests.rs` (the section for `place`).
  - **Depends:** unit P merged (rule 1 for `tests.rs`); 3.2 is its first consumer and is in the same unit, so the unit merges only with both.
  - **Tests (pure, red first as they do not compile before the function exists):** `place` with `area` = (0,56)-(1000,500), `window` = (0,0)-(1000,560), margin 8: (a) a list that fits below the anchor is exactly at the anchor; (b) an anchor near the area's bottom: the list's bottom is at `area.bottom - 8`, the anchor's x is kept; (c) a list exactly as tall as the area minus 16 starts at `area.top + 8`; (d) a list taller than that is at `area.top + 8` (the caller caps it); (e) an anchor right of the window's right edge minus the width: x is `window.right - width - 8`; an anchor left of the window's left edge: `window.left + 8`; (f) an anchor above the area's top (the click on the header cannot open it, but the function is total): y is `area.top + 8`; (g) `area` equal to the window gives the old window-only behaviour.
  - **Do:** `Placed` is a gpui `Element` modelled on `Anchored` (`gpui-0.2.2/src/elements/anchored.rs:86-233`): `request_layout` (absolute flex box over the child), `prepaint` (child size from `window.layout_bounds`, the origin from `place`, the child prepainted with `with_element_offset`), `paint`. It takes the anchor, a `Rc<Cell<Option<Bounds<Pixels>>>>` for the area (the window bounds when `None`) and the child.
  - **Verify (VM):** `cargo test -p desktop popover`, `cargo build -p desktop --all-targets` (0 warnings; `Placed` is used by 3.2 in the same unit, so no `dead_code`).
  - **Done when:** the pure tests are green.

- [ ] 3.2 The reactors overlay uses `Placed`, the area is recorded, the list is capped to the area
  - **Owns:** `crates/desktop/src/desktop.rs` (`reactors_view` `419-452`, the timeline element `1758-1783`, the `Desktop` field and its construction), `crates/desktop/src/reactors.rs` (`MAX_HEIGHT` use at `367-371`: the list takes its maximum height as a parameter), `crates/desktop/src/tests.rs` (the popover section `7650-7720` plus new tests).
  - **Depends:** 3.1.
  - **Tests (red first, window harness of the existing popover tests; the composer's and the timeline's bounds are read through `debug_selector`, `composer` and `timeline`):** (a) a message at the bottom of the timeline: the open list's bottom is at most `composer.top - 8` and it overlaps no part of `composer`; (b) at 850 × 560 with a pinned message bar and a list of 20 reactors: the list's height is at most `timeline.height - 16`, its top is at least the timeline's top + 8 (so below the pin bar), its bottom at most the composer's top - 8, and `reactors-scroll` can scroll; (c) a composer taller by a reply bar: the list ends above the taller composer; (d) the list at the exact anchor `(300, 200)` when it fits: origin (300, 200) (the existing test, unchanged); (e) the existing tests: it covers the point the menu opened at, Escape closes, a click on `chat-header` closes, a click inside does not (unchanged, kept green); (f) a click on the composer and on the sidebar closes it; (g) the same list opened twice leaves the same place (no stale area); (h) the context menu is unchanged: its origin for an anchor near the bottom is what it was (a regression test pinning the non-goal, O3).
  - **Resize test (i), red first:** open the list for a tall list (20 reactors) in a large window (for example 1200 × 1400, where the full 420 px fit), then `simulate_resize` to 850 × 560 with the list still open and let the frames settle (`run_until_parked` / `draw`): the list's height is at most the new `timeline.height - 16`, its bottom is at most the new `composer.top - 8`, its top is at least the new `timeline.top + 8`; and back to the large size: the list is again its natural height at the anchor. Also (j): when the recorded area does not change between two frames nothing is scheduled (the cell is compared before the write), so a steady open list causes no redraw loop (assert the number of draws does not grow while idle).
  - **Do:** a canvas in the `timeline` element compares its bounds with `Desktop.timeline_area` in prepaint; if they differ it stores them and defers (`cx.defer`) a `notify` of the `Desktop` entity (`window.refresh()` is a no-op during a draw, `window.rs:1367-1372`; equal bounds: no write, no notify); `reactors_view` gives the list `max_h = min(MAX_HEIGHT, area.height - 16)` from the cell (no area: `MAX_HEIGHT`) and wraps it in `Placed` in place of `anchored().position(..).snap_to_window_with_margin(..)`; the full-window `occlude` + `on_any_mouse_down` catcher around it stays as it is. The message menu is not touched.
  - **Verify (VM):** `cargo test -p desktop reactors`, `cargo test -p desktop popover`, `cargo fmt --all --check`, `cargo build --workspace --all-targets` (0 warnings), `cargo clippy -p desktop --all-targets` (no new warning).
  - **Done when:** (a) to (c) and (i) were red on today's code (the list covered the composer in (a), exceeded the area in (b) and after the resize in (i)) and are green; (d) to (h) and (j) are green; `AnchoredFitMode` and `snap_to_window_with_margin` are no longer used for the list.

## 4. Verification and closing

- [ ] 4.1 Final gate, all units merged
  - **Owns:** none (a verification).
  - **Depends:** 1.1, 2.1 (2.2 if it was needed), 3.1, 3.2, all merged on `main`.
  - **Do (VM `bt-vm`, own `~/bt/src-nits`, `--locked --offline`, full output of each command saved to a file in the VM and the totals read from that file):** `cargo fmt --all --check`; `cargo build --workspace --all-targets` (0 warnings); `cargo test --workspace`; `cargo clippy --workspace --all-targets` (not above the baseline of 9 warnings; none in the files this change touched); `openspec validate --all --strict` (every spec and change valid; this change adds one to the count of the last archived run); no `allow(` added by the diff of the change (`git diff main~N -- '*.rs'` read for it).
  - **Done when:** each command's result is recorded in `research.md` under "Gate" with its totals.

- [ ] 4.2 [live] One read-only check of the three on the real account (the live slot, rule 5)
  - **Owns:** `research.md` (the "Live check" section) and the screenshots under `.runtime/vm/` (paths reported).
  - **Depends:** 4.1; the slot free.
  - **Do:** the release app on the VM display, `BT_WRITE_ONLY_CHAT` set to the admin chat (or an id that matches no chat) so that every write is refused; **no account write is made**: no message, reaction, pin, edit, create or delete; opening a chat may send the read marker, which the guard refuses and logs (record that as before). Booleans and counts only in the notes: no name, no text, no id. Screenshots of the three are saved to files and their paths reported.
    - **(a) Pin bar.** Open a chat with a pinned message whose text is longer than the bar at some window size (use the window's minimum width, the info panel opened and the sidebar as they are to make the line shorter; nothing is pinned or edited for the check). Record: the line ends with `…`; the same at the largest window; the bar's height unchanged. If no pinned text in the account is long enough at any size, say so (the unit tests carry the proof).
    - **(b) Dialog.** Open «Новый чат». Record: the count of people named "Unknown" (expected 0 if the lookup names them) and of «Без названия»; for each that remains, run `bt-probe user-keys --partner <chat>` (read-only, prints shapes) and record `account_deleted` / `employee_info.deleted` / `is_robot` present or not; the count of private chat rows whose name changed against the build before unit N (open the previous release build first and note the row count only), as the D2 risk check; a large share stops the merge of unit N (design D2). Record the answer to O2: does the lookup name those people better than the server.
    - **(c) Popover.** In a chat with a message that has reactions (the account's existing data), scroll so that the message is the last visible one, open the menu and «Кто отреагировал». Record: the list's bottom is above the composer's top; the same at the minimum window with a pin bar if one is available; the list scrolls when long; a click on the composer closes it. Open the message menu at the same place and record whether it covers the composer (the evidence for O3).
  - **Done when:** the three results and the screenshot paths are in `research.md`; every claim of the spec deltas is observed or marked not observable.

- [ ] 4.3 DEPENDENCIES.md and archive (the Integrator)
  - **Owns:** `openspec/changes/DEPENDENCIES.md`, `openspec/specs/**` (by the archive command), the change directory.
  - **Depends:** 4.1, 4.2.
  - **Do:** record the change in DEPENDENCIES.md (units merged, files released, live slot free); sync the four spec deltas to the main specs (`message-pins`, `chat-list`, `chat-creation`, `reaction-list`) and archive the change; open questions O1 to O4 go to the archive's `research.md` with their answers (O3 as a follow-up proposal if 4.2(c) saw the menu cover the composer).
  - **Done when:** `openspec validate --all --strict` is green after the archive and the four main specs carry the new requirements.
