# Design

## Context

See `proposal.md` (Why) and `research.md` (R1 mechanism, R2 sites, R3 the verified fix). What the code has today (`main` `039b5d0`):

- 20 `.truncate()` calls in `crates/desktop/src` (R2), one `line_clamp(n)` without an ellipsis (`search_results.rs` `Line`, R5), and `ClampedText` / `fragment_lines` / `clamp_rows` in `timeline.rs:532-732`, used by the pin bar, the user card (UCA 1.1c), reply fragments (3 rows) and the composer's fragment quote (2 rows). The `cfg(test)` record `timeline::painted::CLAMPED` exists only for `ClampedText`; gpui's own text records nothing.
- `format::one_line(text)` (`format.rs:317`) folds every whitespace run, line breaks included, to one space; the chat-row previews, the search row and the composer's reply-bar quote already use it.
- `widgets.rs` ("small shared elements": `avatar`, `button`, `icon`) holds no open task's file and has no test module yet. `search_results.rs` has an in-file `mod tests`; the other tests live in `tests.rs` (17.6 k lines, one owner at a time).
- The gate every unit runs includes `cargo clippy --workspace --all-targets`, at a baseline of 9 warnings (DEPENDENCIES "Ready now"). There is no CI. The workspace has no `clippy.toml` and `crates/desktop/Cargo.toml` has no `[lints]` table.
- The repo's own testing rule: a test pins consumer-visible behaviour; it never reads source text, pins an echo of a constant, or tests wiring.

## Goals / Non-Goals

**Goals:**

- Every single-line text of the crate follows one **room rule**, in these words in every spec and task: «When the text does not fit and its box is at least as wide as `…`, the text ends with `…` wholly inside the box. When the box is narrower than `…`, nothing is painted outside the box, the box does not grow and nothing overflows.» A text is cut again when its room changes and keeps its cut when the room does not; text that fits is untouched.
- One way to write it, and a new raw `.truncate()` cannot land unnoticed.
- The proof sits in tests that read what gpui painted, so a gpui upgrade that changes the cache condition fails a test.

**Non-goals:**

- Re-deciding what a surface shows or where its controls sit.
- Multi-row clamps (two rows of a search result, three rows of a quote): `ClampedText` stays as it is.
- A cost bound for very long texts beyond today's (D8).

## Decisions

### D1. `ellipsized()` = `text_ellipsis()` + `line_clamp(1)` (no `whitespace_nowrap`)

`Styled::truncate` is `overflow_hidden().whitespace_nowrap().text_ellipsis()` (`gpui styled.rs:123-125`). Dropping `whitespace_nowrap` makes `wrap_width` `Some(avail)` for a Definite measure (`elements/text.rs:347-354`), so the cache check at `:373-378` fails for a different Definite width and the line is cut again at the new width; a MinContent measure still returns `None` and changes nothing. `line_clamp(1)` implies `overflow_hidden` (`styled.rs:129-133`), keeps the text to one row (`shape_text`'s `max_lines`, `:400`) and bounds `truncate_width` to `avail * 1` (`:359-362`), so the cut ends the text with «…» inside one row. Scratch-verified at all 22 sites and four isolated structures (R3).

Alternatives rejected:

- *`ClampedText` everywhere* (the UCA 1.1c remedy): not cached, row-exact, but it replaces the text child at every site by a custom element that shapes the text twice per measure, needs `bar_text`'s per-frame cost cap and a `cfg(test)` record to be testable; 20 rows of a chat list would pay that on every frame. It stays for multi-row text, where nothing else works.
- *`whitespace_normal` + `text_ellipsis` without `line_clamp`*: the text wraps into as many rows as it needs and the row grows.
- *Giving the cells a fixed width / patching gpui*: a fixed `w(250) flex_none` cell is still CLIPPED (R2), and a gpui fork for a style choice is out of proportion.

### D2. The helper is a `Styled` extension in `widgets.rs`

```
pub trait Ellipsized: Styled + Sized { fn ellipsized(self) -> Self { self.text_ellipsis().line_clamp(1) } }
impl<T: Styled> Ellipsized for T {}
```

in `crates/desktop/src/widgets.rs`; a consumer file adds `use crate::widgets::Ellipsized;`. Each of the 20 sites changes one call (`.truncate()` → `.ellipsized()`) and keeps its own structure, `min_w_0` and children. A flex item that must shrink still needs `min_w_0()` as before; `overflow_hidden` (inside `line_clamp`) already gives it a zero automatic minimum. The text style is inherited by descendants, exactly as `truncate()`'s was; the sites' truncated divs have one text child each (checked when 1.3 and 1.4 are applied). A doc comment states the constraint the name does not carry (gpui 0.2.2 caches the first measure of a non-wrapping text; re-check the helper's tests when gpui changes), per the repo's rule to comment constraints, not behaviour.

`desktop.rs:2401` (the log line) moves too although it was not affected (R2): the ban has no exemption and an `#[allow]` is forbidden by DEPENDENCIES rule 3; the scratch run showed it ellipsis-ok at all widths with the new form.

### D3. Newlines: folded at the source, not by the helper

A `Styled` method cannot change its child, and gpui paints a text with `'\n'` as stacked rows with either form (R4). Folding is therefore the call site's, with the existing `one_line`:

- `timeline.rs:763` (`text.truncate().child(quote.text.clone())`, the whole-message reply quote) becomes `.ellipsized().child(one_line(&quote.text))`. This is the one site that carries message text verbatim (R4); a whole-message reply to a multi-line message showed several stacked rows.
- The chat-row previews, the search row and the reply-bar quote already call `one_line`; they stay.
- Names, titles and file names are single-line by construction and are not folded (an embedded `'\n` in a server-sent name would still paint as two rows, as today; not reported, not audited). The spec scenario for line breaks is stated for message and draft text only.

Alternative rejected: a text-taking `ellipsized_text(text)` that folds and cuts in one call: it forces every site to restructure around a child it does not own (labels, markers, selectors) for the sake of one site.

### D4. The guard is a lint, not a test over source text

`crates/desktop/clippy.toml`:

```
disallowed-methods = [{ path = "gpui::Styled::truncate", reason = "…use `.ellipsized()` (widgets.rs): `truncate()` keeps the first measure of a frame and clips with no ellipsis in a flex item" }]
```

and in `crates/desktop/Cargo.toml` `[lints.clippy] disallowed_methods = "deny"`. Clippy resolves the real method, so a rename, a reformat or a call through a macro cannot hide it, and there is no source text to pin. `cargo build` and `cargo test` ignore it; `cargo clippy --workspace --all-targets` (in every gate; there is no CI) fails with an error naming the call. The path form of a trait method is the one thing to verify first (task 1.2 records the exact string that clippy accepted and that it reports no unresolved path); the red-first evidence is the 20 errors it prints before the sites move.

`whitespace_nowrap` stays allowed: `user_card.rs:156` uses it on a label that must not wrap and shows no ellipsis, and the defect needs the combination with `text_ellipsis`, which only `truncate` makes.

Alternatives rejected: a unit test that reads the `.rs` files and greps `truncate()` (source-text test: forbidden by the repo's testing rule, breaks on formatting, matches comments and strings); a wrapper type that hides `truncate` (a trait method cannot be removed from a foreign type).

### D5. The user card, the pin bar and the fragment blocks keep `ClampedText`

`user_card.rs` (UCA 1.1c) already ends a long value and name with «…» inside the card, tested by eight tests that read `painted::CLAMPED`; `ClampedText` is needed for the rows of two (composer quote) and three (reply fragment) that nothing else cuts correctly (`timeline.rs:544-547`); and `user_card.rs` is a pending UCA unit's file. Moving the card's single rows to the helper would delete a working path and re-pin its tests for no behaviour. Two mechanisms remain for one reason each: the helper for a single row, `ClampedText` for several rows and for the bounded pin bar. If a later change wants one path it can move the card then; the card's tests would catch a regression either way.

### D6. Files, the open changes, and the order

One merge unit **E** (tasks 1.1-1.6), branch `ell/unit` from `main`, no integration branch (nothing else shares it). Files and who else wants them (tasks of the open changes, none started on them unless noted; active claims at the time of writing: `THREADS-2.1b`, probe files only, no overlap):

| File | ELL task | Pending tasks of other changes |
|---|---|---|
| `widgets.rs` | 1.1 | none |
| `crates/desktop/clippy.toml` (new), `crates/desktop/Cargo.toml` | 1.2 | none |
| `desktop.rs` | 1.3 | OS 1.6, 2.3, 3.4; THREADS 3.4, 4.2; CIP 2.4, 3.3, 4.3; CCL 1.2, 2.1, 3.2; UCA 2.3, 3.2, 4.1; JOIN 2.3; CALL 2.4 (maybe) |
| `info_panel.rs` | 1.3 | CIP 2.4, 3.3, 4.3; CCL 1.2, 2.1, 3.2, 4.1; UCA 4.1 |
| `new_chat.rs`, `reactors.rs` | 1.3 | none |
| `search_results.rs` | 1.3 | CCL 1.2 |
| `timeline.rs` | 1.4 | THREADS 3.4, 4.2; CALL 2.4 |
| `desktop/composer.rs` | 1.4 | THREADS 3.4; OS 1.6; CALL 2.4 |
| `tests.rs` | 1.4 (one section) | every unit that writes window tests |
| `user_card.rs`, `format.rs`, `main.rs` | none | UCA, THREADS, CCL (module lines) |

**Proposed order: unit E goes first of the desktop-file units, now.** Reasons: it is mechanical (about 25 one-line edits and a helper), so it holds the shared files for one short unit; every later unit that adds a text row then writes `.ellipsized()` from the start instead of a `truncate()` that the lint would reject and the gate would turn into rework; and a later start only grows the number of sites (CIP's list view, CCL's result lists, THREADS' rows, OS's status, CALL's and JOIN's rows all add some). The order recorded in DEPENDENCIES (OS S-app, THREADS unit A, CCL, UCA, CIP S/E/L) gains E in front. If another unit has already claimed one of E's files, E waits for that unit's merge (rule 1) and the lint then finds that unit's new sites too; a unit merged before E needs no edit by its owner. After E is on `main`, the owners of the pending units use `.ellipsized()` for a single-row text and `fragment_lines` for several rows; the Integrator says so in DEPENDENCIES (the other changes' artifacts are not edited here).

### D7. Tests read what gpui painted

The helper's shape tests live in `widgets.rs` (`#[cfg(test)] mod tests`, like `search_results.rs`), so `tests.rs` is held only for the one reply-quote section. A test window renders a shape whose text child is a `StyledText` (the same `TextLayout::layout` as a `&str` child) and keeps a clone of its `layout()`; after the frame and after each `simulate_resize` it reads `text()` (the kept string), `line_layout_for_index(0).width()` and the cell's `debug_bounds`. Shapes: a flex row with a `flex_1 min_w_0` cell; the chat-row shape (a column of a row of title and `flex_none` time); a fixed `w(250) flex_none` cell in a flex row (does not follow the window); a `flex_col items_center` `max_w_full` cell (a control that `truncate()` also passes); the reply-quote shape (a `max_w(300)` block that narrows with the window). Cases are stated against the **measured cell width**, not the window, and follow the room rule (Goals), over 1200 → 1100 → 800 → 560 → 400 → 1200 with a long and a short text. At each size: a text that does not fit a cell at least as wide as «…» ends with «…», starts with its own first characters, is one row and is not wider than the cell; a text that fits is `text()`-equal to itself without «…» (including after a widening makes it fit); in a cell narrower than «…» (down to 0 px) only no overflow and no growth of the cell or its parent are asserted, with no «…» or prefix required, and whatever gpui keeps there is clipped by `overflow_hidden`. Between two sizes the kept text is never longer if the cell narrowed, never shorter if it widened and unchanged if the cell did not change; equal prefixes across a width change are allowed (a short text that fits both ways, glyph-sized plateaus), and a strict change is required only for the long text between two sizes whose cell widths differ by at least 100 px (the stale cut of the reply-quote shape is caught by that). A text one character over the cell's width ends with «…». **Red first** is done by writing the helper body as `self.truncate()` for the first run (the flex shapes of R2 and the quote's narrowing fail, the control passes), then the real body.

What is not tested on purpose: that each production site calls the helper (wiring; the lint owns it) and the pixel position of the «…». The reply-quote test in `tests.rs` reads the quote block's bounds: a whole-message reply to `"short\nmore text"` is as tall as the same reply to `"short more text"`.

### D8. Cost

No new bound. `truncate()` and the helper both shape the full text once per frame at MinContent (R1); the helper adds at most one `truncate_line` per distinct Definite width. A text of any length costs what it cost, a chat title or a `one_line` preview. The 1000-code-point cap of the pin bar exists for `ClampedText`'s double shaping and is not needed here.

### D9. The search result's `Line`

`Line::into_element` (`search_results.rs:351-358`) uses `line_clamp(self.clamp)` with no ellipsis (R5). A `clamp` of 1 (`Line::muted`, `Line::accent`: the author or kind line) becomes `.ellipsized()`; a `clamp` of 2 (the message text) is left (proposal, question 5). The lint does not see `line_clamp`, so this one is covered by the live check and by the helper's tests, not by the guard.

### D10. Specs: one requirement per owning capability

The eight deltas state the room rule (Goals) in each surface's words, with scenarios that a window test or the live check can observe: a text ends with «…» in a box that can hold it, paints nothing outside a box that cannot, is cut again when its room changes and keeps its cut when the room does not; text that fits stays whole; controls beside the text keep their place; line breaks read as spaces where the text is a whole message. `message-pins` already has its own pair of requirements (`fix-ui-nits`); the user card has none yet and is UCA's. `diagnostic-log` is unchanged: the log line's behaviour does not change (D2).

## Risks / Trade-offs

- **A gpui upgrade changes the cache condition** (`elements/text.rs:373-378`) → the shape tests read the painted text and fail; the design note in the helper's doc says so.
- **The test text system differs per platform** (macOS and Linux shape text differently) → assertions are relative (painted ≤ box in a box that can hold «…», shorter when the cell narrowed), never absolute pixels; the Linux run of the new tests is part of the gate when `bt-vm-linux` is up.
- **`line_clamp(1)` cuts by the width of all the text, not at a word boundary** → the shown text is a prefix and may end mid-word before «…», as `truncate()` does when it works; it is one row, which is the contract.
- **A wrapped rounding edge**: a text exactly as wide as its cell might wrap and be cut one character early → the "one character over" and "just fits" cases of D7 pin the boundary; a one-character-early «…» is acceptable, a clip with no «…» is not.
- **gpui cuts by `char`, not by grapheme or shaped width** (`line_wrapper.rs`: `width_for_char` summed over `char_indices()`) → a combining sequence or a ZWJ emoji can be split before «…», as with `truncate()` today. This is a known limitation, not changed here: the specs and tests state the cut in the terms the primitive guarantees (the kept text is never longer after a narrowing, never shorter after a widening; a change is required only across at least 100 px), and no test pins a grapheme boundary.
- **The deny lint blocks a legitimate future `truncate()`** → none exists; the escape is `.ellipsized()`, or a documented `#[allow]` in a change that argues for it (DEPENDENCIES rule 3 discourages it).
- **Clippy is not CI** → a contributor who never runs it can push a raw `truncate()`; the gate runs it and the Integrator's merge checks the gate. Accepted: the repo has no CI by decision.
- **`line_clamp` is inherited by descendants** of the styled div → each site's styled div has one text child; the apply tasks check it per site.

## Migration Plan

One merge, one `--no-ff` merge commit into `main`; no stored data, no wire. The live check (1.5) runs on the branch's release build before the gate, so nothing reaches `main` unconfirmed; a surface that fails reopens 1.3 or 1.4. Rollback = revert the merge commit (the lint goes with it).

## Open Questions

- The exact clippy path string for the trait method and its resolution on the toolchain pinned in `rust-toolchain.toml` are settled by 1.2's first run (`gpui::Styled::truncate` first; `gpui::styled::Styled::truncate` is the fallback). Nothing in the specs depends on it.
