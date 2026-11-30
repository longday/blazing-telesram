# Tasks: fix-text-ellipsis

Legend: **[live]** = needs the signed-in session in the VM's `.runtime` (the one live slot, DEPENDENCIES rule 5); **[static]** = no account, the repository only; **[unit E]** see "Merge units". All cargo and app runs happen only in the Tart VM `bt-vm` per `docs/vm.md` (own `~/bt/src-ell`, `--locked --offline`, `$HOME/.cargo/bin` in `PATH`; the app's package is `blazing-telesram`, so `cargo test -p blazing-telesram <filter>`); the host runs git and `openspec` only. Full output of every command is saved to a file and the totals read from that file.

Rules every task follows (DEPENDENCIES.md): one owner per file at task granularity (rule 1; inside the unit's branch the claim covers all of its files until the merge); every merge compiles with no stubs, 0 build warnings, no `#[allow(dead_code)]`, no new `allow(` (rules 2, 3); a task not started locks nothing (rule 6); the unit's claim is `.runtime/claims/ELL-1.md` (rule 7). Behaviour tasks are **red first**. **No task of this change writes to the account**: the live task (1.5) is reads only, with `BT_WRITE_ONLY_CHAT` set to an id that matches no chat. Notes record booleans and counts only: no name, no text, no id, no account data; screenshots are looked at and deleted, never kept or committed. `openspec/changes/DEPENDENCIES.md` is **not** edited here: the Integrator adds the section and records the merge hash and the live result.

## Contracts (fixed here)

- `widgets::Ellipsized` (trait, blanket `impl<T: Styled> Ellipsized for T {}`) with `fn ellipsized(self) -> Self` = `self.text_ellipsis().line_clamp(1)`: no `whitespace_nowrap`. A consumer file adds `use crate::widgets::Ellipsized;` (design D1, D2).
- `crates/desktop/clippy.toml`: `disallowed-methods = [{ path = "gpui::Styled::truncate", reason = ".." }]`; `crates/desktop/Cargo.toml`: `[lints.clippy] disallowed_methods = "deny"` (design D4). `whitespace_nowrap` stays allowed.
- `format::one_line` is unchanged. No selector, no store, no model, no wire change.

## Precondition: files held by other work

At the time of writing (2026-12-01) the only active claim is `THREADS-2.1b` (probe files, no overlap). **Unit E starts when no active claim holds any file it owns** (listed in each task; design D6 has the table against the pending tasks of the open changes). If a unit that edits one of them claims first, E waits for that unit's merge (rule 1) and the lint then finds its new `.truncate()` sites too. **Whole-file artifacts:** `tests.rs` is held for task 1.4's one new section only; the helper's tests are in `widgets.rs`. The Integrator checks `.runtime/claims/*.md` at the start (rule 7).

**Gate of the unit.** Task 1.6, run in the VM `bt-vm`: `cargo fmt --all --check`; `cargo build --workspace --all-targets` with 0 warnings; `cargo test --workspace` with 0 failures; `cargo clippy --workspace --all-targets` with **no error** (the deny lint) and no warning over the baseline; `openspec validate --all --strict`; a reviewer agent reviews the unit's whole diff against the spec and this file, findings fixed and the approval recorded; then the Integrator merges (merge commit) and records the hash. The live check (1.5) runs before the gate, as for every unit.

## Merge units

- **Unit E** = 1.1 (helper and shape tests), 1.2 (the guard), 1.3 (list, panel, dialog, search sites), 1.4 (timeline and composer sites, newline fold, reply-quote test), 1.5 (live app check), 1.6 (gate), **one merge**: the deny lint is red until the last site has moved, so the guard cannot merge before 1.3 and 1.4, and the helper has no consumer before them (rules 2, 3). Branch `ell/unit` from `main`, no integration branch. Tasks run in the order written; one worker.
- **Live slot (rule 5):** 1.5, one at a time with every other live task.

## 1. Helper, guard, sites

- [ ] 1.1 [static] The helper and its shape tests
  - **Owns:** `crates/desktop/src/widgets.rs` (the trait and a new `#[cfg(test)] mod tests`).
  - **Depends:** the unit's claim; `main` at or after `039b5d0`.
  - **Tests (red first):** in `widgets.rs`, `#[gpui::test]` windows (the pattern of `search_results.rs`'s tests and of `card_value_painted` in `tests.rs`: `cx.simulate_resize(size(..))`, `debug_selector` bounds). A test view renders one shape whose text child is a `StyledText::new(text)`, keeps `styled.layout().clone()`, and after each frame reads `TextLayout::text()` (the kept string), `line_layout_for_index(0).width()` and the cell's bounds. Shapes: (1) a flex row (`w_full`, a 36 px `flex_none` avatar, a `flex_1 min_w_0` cell); (2) the chat-row shape (a `flex_1 min_w_0 flex_col` of a row of a `flex_1 min_w_0` title and a `flex_none` time); (3) a `w(250) flex_none` cell in a flex row; (4) a `flex_col items_center` column with a `max_w_full` cell; (5) the reply-quote shape: a `max_w(300)` block in a column that narrows with the window, down to a 0-wide box. Cases per shape: a ~265-character newline-free text, windows 1200 → 1100 → 800 → 560 → 400 → 1200: at every size `text()` ends with `…`, starts with the text's own first characters, has no `'\n'`, and the painted width is not above the cell's width (0.5 px allowed); `text()` at 400 is shorter than at 1200 and equal to it after the return to 1200; a text that fits the cell is `text()`-equal to itself with no `…` at every size where it fits; a text one character longer than what fits ends with `…`. Assertions are relative, never absolute pixels (the Linux text system differs). First write the helper body as `self.truncate()`: shapes 1-3 and 5 fail at the first frame (no `…`) and shape 4 and the narrowing of 5 fail as in `research.md` R2 (paste the failing assertions into the notes); then the real body: all green. Also run once in a scratch test the line-break case (`"short\nmore text"` in the helper): record whether it paints two rows (`research.md` R4 expects yes) and whether the search `Line`'s `line_clamp(1)` alone paints no `…` (R5); notes only, nothing pinned.
  - **Do:** add the trait and the blanket impl after `button` in `widgets.rs` with a doc comment that states the constraint (gpui 0.2.2 keeps the first measure of a non-wrapping text and a flex item is measured MinContent first, so `truncate()` clips with no `…`; this form has no `whitespace_nowrap`; re-check the tests when gpui is upgraded). The helper has no consumer until 1.3, so its use in the tests is the unit's only reference until then (the branch is not merged before 1.3 and 1.4).
  - **Verify (VM):** `cargo test -p blazing-telesram widgets` green.
  - **Done when:** the red run's failing assertions and the green run are in the notes.

- [ ] 1.2 [static] The guard (red evidence for 1.3 and 1.4)
  - **Owns:** `crates/desktop/clippy.toml` (new), `crates/desktop/Cargo.toml` (`[lints.clippy]` only).
  - **Depends:** 1.1.
  - **Tests (red first):** after adding the files, `cargo clippy -p blazing-telesram --all-targets` **fails** with `disallowed_methods` errors at the 20 `.truncate()` sites (`desktop.rs` ×5, `info_panel.rs` ×2, `new_chat.rs` ×3, `reactors.rs` ×1, `search_results.rs` ×1, `timeline.rs` ×6, `desktop/composer.rs` ×2) and **no** warning that the configured path is unresolved. Save the list; if the path does not resolve, the fallback is `gpui::styled::Styled::truncate`; record the string that clippy accepted.
  - **Do:** `clippy.toml` with the one entry and the reason «use `.ellipsized()` (widgets.rs): `truncate()` clips with no ellipsis in a flex item»; `[lints.clippy] disallowed_methods = "deny"` in `crates/desktop/Cargo.toml`. No `allow`.
  - **Verify (VM):** the clippy run above; `cargo build -p blazing-telesram` still 0 warnings (the lint is clippy's only).
  - **Done when:** the 20 sites are the exact list of errors (any other site found is added to 1.3 or 1.4 and noted in `research.md` R2).

- [ ] 1.3 [static] The list, panel, dialog, reaction and search sites
  - **Owns:** `crates/desktop/src/desktop.rs`, `info_panel.rs`, `new_chat.rs`, `reactors.rs`, `search_results.rs`.
  - **Depends:** 1.2.
  - **Tests (red first):** the red evidence is 1.2's error list for these files; the behaviour is proven by 1.1's shapes (the shape of every one of these sites is among them) and by 1.5. No per-site wiring test.
  - **Do:** `desktop.rs` (chat row title, typing line, draft preview text, last-message preview, log line), `info_panel.rs` (member name, panel title), `new_chat.rs` (candidate, chosen participant, group member), `reactors.rs` (reactor name), `search_results.rs` (title): `.truncate()` → `.ellipsized()` with the `use`, nothing else changed (keep `min_w_0`, `flex_1`, children, selectors); check that each styled div has one text child. `search_results.rs` `Line::into_element`: `.ellipsized()` when `clamp == 1`, the existing `.line_clamp(2)` otherwise (design D9; the two-row text is not changed).
  - **Verify (VM):** `cargo test -p blazing-telesram` green; clippy lists only the 8 sites of 1.4 (`timeline.rs`, `composer.rs`) as errors.
  - **Done when:** green; the clippy error list is exactly 1.4's sites.

- [ ] 1.4 [static] The timeline and composer sites, the newline fold, the reply-quote test
  - **Owns:** `crates/desktop/src/timeline.rs`, `crates/desktop/src/desktop/composer.rs`, `crates/desktop/src/tests.rs` (one new section, "text ellipsis").
  - **Depends:** 1.3.
  - **Tests (red first):** in `tests.rs`, new section "text ellipsis", on the pattern of `a_fragment_reply_shows_up_to_three_lines_and_a_whole_reply_one` with `reply_with(i, quote, partial = false)`: (a) a whole-message reply whose quote is `"short\nmore text"` has a `msg-{ts}-reply` block as tall as the one for `"short more text"` (±1 px), and as tall as the same block at a window narrowed so that the block shrinks (one author row plus one text row at every size); red before this task (two text rows, `research.md` R4; record the heights); (b) a long quote and a long author at the narrowed and the wide window keep the block at one author row plus one text row (no wrap) and the block no wider than its `max_w`; (c) a short original is one row. What the text itself paints (`…`, width) is proven by 1.1's shapes: gpui's own text records nothing a production-site test could read, and a test must not read source text.
  - **Do:** `timeline.rs` (reply-quote author, reply-quote text, file card name, video card name, video status, file saved-status) and `composer.rs` (reply-bar title and one-line quote): `.truncate()` → `.ellipsized()`; `timeline.rs:763` becomes `text.ellipsized().child(one_line(&quote.text))` (the fold, design D3; import `one_line` if not in scope). The fragment blocks (`fragment_lines`) are not touched.
  - **Verify (VM):** `cargo test -p blazing-telesram` green; `cargo clippy -p blazing-telesram --all-targets` with **0 errors** (the guard is green) and the baseline warnings only.
  - **Done when:** green; clippy has 0 `disallowed_methods` errors.

- [ ] 1.5 [live] The app check on the real account (reads only)
  - **Owns:** the notes in this file under this task (booleans and counts only) and `.runtime/vm/` screenshots (deleted after reading).
  - **Depends:** 1.4; the live slot free.
  - **Do:** build the release app from `ell/unit` in `~/bt/src-ell` and start it with `BT_WRITE_ONLY_CHAT` set to **an id that matches no chat** (not the admin or self chat: opening it sends a read marker, which the guard refuses and logs; record that). No message, reaction, pin, edit, creation, deletion and no download is made. For each surface at two window sizes (the minimum and a wide one) and one narrowing and one widening resize, record booleans: a long text that does not fit ends with `…` inside its box (and shows more text when widened); a text that fits is whole with no `…`; the controls beside it are in place. Surfaces: the chat list (a row's name, its last-message preview, a draft or typing line if one exists), the info panel (a member row, the title), «Новый чат» (a candidate row; in a group, a member row), «Кто отреагировал» (a name), the search results (a title and, if present, an author line), the timeline (a file card's name, a video card's name, a reply to a long message, and a reply to a multi-line message if one exists), the reply bar (open «Ответить» on a message with a long text, which is local state; close it). If an account has no long text for a surface, say so (the shape tests carry the proof); the file saved-status and the video loading status need a download and are **not observed live** (said so, tests only). Delete every screenshot after reading it and confirm none is left in `.runtime/vm/`; the log shows no write.
  - **Done when:** a boolean per observable surface and size, the refused read-marker count, and «screenshots deleted: true» are in the notes; a surface that fails reopens 1.3 or 1.4 (the unit is fixed before the gate).

- [ ] 1.6 [static] Gate of the unit
  - **Owns:** none (a verification); the notes in this file.
  - **Depends:** 1.1-1.5.
  - **Do:** the gate of "Precondition" in the VM: fmt; build 0 warnings; `cargo test --workspace` (totals recorded against the `main` baseline); `cargo clippy --workspace --all-targets` with 0 errors and the baseline's warnings only; the Linux run of `cargo test -p blazing-telesram widgets` and the reply-quote test when `bt-vm-linux` is up (otherwise «not run»); `openspec validate --all --strict`; confirm that no `allow(` was added and that `git diff` of the unit touches only the files of this change's Impact; a reviewer agent reviews the whole diff against `specs/*` and this file until it says correct, the rounds recorded.
  - **Done when:** every command's result is recorded with its totals; the reviewer's approval is recorded; the unit is ready for the Integrator.

## 2. Closing

- [ ] 2.1 DEPENDENCIES.md and archive (the Integrator)
  - **Owns:** `openspec/changes/DEPENDENCIES.md`, `openspec/specs/**` (by the archive command), the change directory, the claim file.
  - **Depends:** 1.6.
  - **Do:** merge `ell/unit` into `main` `--no-ff` and record the hash; add the section «fix-text-ellipsis (ELL)» to DEPENDENCIES (the unit's state, the file ownership, the order «E first of the desktop-file units», the live slot task 1.5, and the rule for the pending units: a new single-row text uses `.ellipsized()`, several rows use `fragment_lines`; a raw `.truncate()` fails the clippy gate); move the claim to `done/`; `openspec archive fix-text-ellipsis` (the eight deltas are added to the main specs); the baseline of «Ready now» is unchanged (clippy 9) unless 1.6 recorded otherwise.
  - **Done when:** `openspec validate --all --strict` is green after the archive; the main specs carry the eight requirements; DEPENDENCIES names the merge hash.
