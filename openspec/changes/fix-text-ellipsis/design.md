# Design

## Context

See `proposal.md` (Why) and `research.md` (R1 mechanism, R2 sites, R3 the first fix, R7 why it failed live). What the code has today (`main` `039b5d0`):

- 20 `.truncate()` calls in `crates/desktop/src` (R2), one `line_clamp(n)` without an ellipsis (`search_results.rs` `Line`, R5), and `ClampedText` / `fragment_lines` / `clamp_rows` in `timeline.rs:532-732`, used by the pin bar, the user card (UCA 1.1c), reply fragments (3 rows) and the composer's fragment quote (2 rows). `ClampedText` is a precedent for an own `Element` with a measure closure and a `cfg(test)` record (`timeline::painted::CLAMPED`); gpui's own text records nothing.
- `format::one_line(text)` (`format.rs:317`) folds every whitespace run, line breaks included, to one space; the chat-row previews, the search row and the composer's reply-bar quote already use it.
- `widgets.rs` ("small shared elements": `avatar`, `button`, `icon`) holds no open task's file. `search_results.rs` has an in-file `mod tests`; the other tests live in `tests.rs` (17.6 k lines, one owner at a time).
- The gate every unit runs includes `cargo clippy --workspace --all-targets`, at a baseline of 9 warnings (DEPENDENCIES "Ready now"). There is no CI. The workspace had no `clippy.toml` and `crates/desktop/Cargo.toml` no `[lints]` table before this change.
- The repo's own testing rule: a test pins consumer-visible behaviour; it never reads source text, pins an echo of a constant, or tests wiring.
- **State of branch `ell/unit` (`aad11a7`): the first form is implemented and failed the live check (tasks 1.5, R7).** A `Styled` extension `Ellipsized` (`text_ellipsis()` + `line_clamp(1)`), the guard, and the moves of all 22 sites exist. On the real account the app aborted in the search results and in the reply bar: gpui 0.2.2's text element re-cuts with runs that an earlier cut already shrank. D1 replaces the first form by an own element (user decision, option B); D2, D3, D4, D7-D9 follow from it; D11 is the element's contract. The shape tests and the sites are redone, not patched.

## Goals / Non-Goals

**Goals:**

- Every single-line text of the crate follows one **room rule**, in these words in every spec and task: «When the text does not fit and its box is at least as wide as `…`, the text ends with `…` wholly inside the box. When the box is narrower than `…`, nothing is painted outside the box, the box does not grow and nothing overflows.» A text is cut again when its room changes and keeps its cut when the room does not; text that fits is untouched.
- A text is never shaped with runs that do not belong to it: no panic in the platform text system, no lost tail (R7).
- One way to write it, and a new raw `.truncate()` or `.text_ellipsis()` cannot land unnoticed.
- The proof sits in tests that read what the element painted, on every measure and at paint, so a gpui upgrade that changes the primitives fails the build or a test.

**Non-goals:**

- Re-deciding what a surface shows or where its controls sit.
- Multi-row clamps (two rows of a search result, three rows of a quote): `ClampedText` stays as it is.
- A cost bound for very long texts beyond today's (D8).
- Patching or upgrading gpui; text selection, alignment or hit-testing in the new element (D11).

## Decisions

### D1. An own element, `EllipsisLine`, cuts with `LineWrapper` on fresh runs at every measure and at paint

**Why the first form fails (R7).** gpui 0.2.2's text element builds `runs` once per frame (`elements/text.rs:337-341`) and its measure closure passes them to `LineWrapper::truncate_line`, which shrinks them **in place** to the cut length plus the suffix (`line_wrapper.rs:132-164`, `update_runs_after_truncation` `:227-238`). `Styled::truncate` is safe only because `whitespace_nowrap` makes every measure after the first a cache hit (`:373-378`); without it (`text_ellipsis()` + `line_clamp(1)`) the closure runs again for each definite width, and the real flex tree measures a `flex_1 min_w_0` text at width 0 first and then wider. The second cut then starts from runs already shrunk to «…»: the text is shaped with runs shorter than itself, which panics in `MacTextSystem` on a slice inside a multi-byte character, or loses the tail with no «…». No combination of gpui's own text styles has both properties (re-cut per width, and runs rebuilt per cut).

**Decision.** `widgets.rs` gets an element `EllipsisLine` (a private `Element`, one text) that never keeps cut state: at each measure and at paint it cuts the original text with `LineWrapper::truncate_line` for the width it is given and shapes the result with runs built for that result (D11). No gpui fork, no upgrade (the maintainers' tree already stops mutating the runs, `research.md` R7, but there is no release to take).

Alternatives rejected:

- *The first form* (`text_ellipsis()` + `line_clamp(1)` through a `Styled` extension): the live failure above.
- *`truncate()` as it was*: the first measure of a frame wins; clipped with no «…» (R1, R2).
- *`ClampedText` everywhere* (the UCA 1.1c remedy): row-aware for several rows and not cached, but it shapes the text twice per measure, needs `bar_text`'s per-frame cost cap and wraps the text for rows no site wants; 20 rows of a chat list would pay it on every frame. It stays for multi-row text, where nothing else works.
- *A fork or patch of gpui, or waiting for the next release*: out of proportion (user decision).
- *A fresh `StyledText` per frame with its own runs*: the measure closure still runs several times per frame, and the shrinking happens between those runs.

### D2. The API: `Ellipsis::ellipsis(text)` replaces `.ellipsized()` and the text child at the 22 sites

```
pub trait Ellipsis: Styled + ParentElement + Sized {
    fn ellipsis(self, text: impl Into<SharedString>) -> Self { self.overflow_hidden().child(EllipsisLine::new(text)) }
}
impl<T: Styled + ParentElement> Ellipsis for T {}
```

in `crates/desktop/src/widgets.rs`; a consumer file adds `use crate::widgets::Ellipsis;`. The shape of every site stays: `div().flex_1().min_w_0().text_color(..).ellipsized().child(text)` becomes `div().flex_1().min_w_0().text_color(..).ellipsis(text)`. The styled div keeps its structure, selectors, `min_w_0`, text colour and size (the element reads the inherited text style, as `ClampedText` does); the method adds `overflow_hidden()` (the zero automatic minimum a flex item needs, and the clip) and the one child. The element is private to `widgets.rs`; the trait is the one way to write a single-row ellipsis text, like `fragment_lines` for rows. Nothing is inherited by descendants any more: the first form's `line_clamp` leaked into the styled div's children and had to be checked per site.

**What happens to `Ellipsized`.** It is deleted with its `use`s and its tests once the last site has moved (the end of task 1.4): no alias, no re-export, no shim. Until then it exists only so that the branch compiles between tasks; it is never merged (rules 2, 3).

`desktop.rs:2401` (the log line) moves too although it was not affected (R2): the ban has no exemption and an `#[allow]` is forbidden by DEPENDENCIES rule 3. A site whose styled div has other children than the text is not found today (checked in 1.3 and 1.4); such a site would put the text in its own `div().ellipsis(text)`.

### D3. Newlines: the element shows one row, a break reads as a space

`shape_line` takes one line only (`text_system.rs:365`, a `debug_assert` against `'\n'`), and gpui paints a text with `'\n'` as stacked rows (R4). The element therefore folds a text that contains `'\n'` or `'\r'` with the existing `format::one_line` before it cuts (a borrowed `Cow` when it has none, so the common case does not allocate). Consequences:

- `timeline.rs:763` (the whole-message reply quote) passes `quote.text.clone()` verbatim to `.ellipsis(..)`; the `one_line(&quote.text)` that task 1.4 of the first form added is removed (one owner of the fold). The chat-row previews, the search row and the reply-bar quote keep their own `one_line` (they build `author: text` strings; no change).
- A name, title or file name with an embedded line break now reads as one line too (it painted as two rows, or would panic in a debug build); not reported, no scenario of its own. The specs say «a line break in these texts reads as a space» (`message-quotes`) and «a message or draft» (`chat-list`).
- A fragment quote (`fragment_lines`, several rows) is not touched and keeps its lines.

Alternative rejected: folding at the call sites only (the first form): a stray `'\n'` in a server-sent name would reach `shape_line`.

### D4. The guard is a lint, not a test over source text

`crates/desktop/clippy.toml`:

```
disallowed-methods = [
  { path = "gpui::Styled::truncate", reason = "use `.ellipsis(text)` (widgets.rs): `truncate()` keeps the first measure of a frame and clips with no ellipsis in a flex item" },
  { path = "gpui::Styled::text_ellipsis", reason = "use `.ellipsis(text)` (widgets.rs): gpui's text cuts again with the runs its previous cut shrank, which aborts the app on multi-byte text" },
]
```

and in `crates/desktop/Cargo.toml` `[lints.clippy] disallowed_methods = "deny"`. Clippy resolves the real method, so a rename, a reformat or a call through a macro cannot hide it, and there is no source text to pin. `cargo build` and `cargo test` ignore it; `cargo clippy --workspace --all-targets` (in every gate; there is no CI) fails with an error naming the call. `gpui::Styled::truncate` is accepted by clippy (task 1.2, recorded); `gpui::Styled::text_ellipsis` is verified the same way. `text_ellipsis` is denied because it is the other half of the defect: with it gpui's text re-cuts per width; the only caller left after this change would be a new one. `line_clamp(1)` alone is harmless (no cut) and `whitespace_nowrap` stays allowed (`user_card.rs:156` uses it on a label that must not wrap). `LineWrapper::truncate_line` is not denied: `EllipsisLine` is its one correct caller and a second is a review matter.

The red evidence of the amendment is one error: the `text_ellipsis()` call in the body of the old `Ellipsized`, which task 1.4 deletes.

Alternatives rejected: a unit test that reads the `.rs` files and greps (source-text test: forbidden by the repo's testing rule, breaks on formatting, matches comments and strings); a wrapper type that hides `truncate` (a trait method cannot be removed from a foreign type).

### D5. The user card, the pin bar and the fragment blocks keep `ClampedText`

`user_card.rs` (UCA 1.1c) already ends a long value and name with «…» inside the card, tested by eight tests that read `painted::CLAMPED`; `ClampedText` is needed for the rows of two (composer quote) and three (reply fragment) that nothing else cuts correctly (`timeline.rs:544-547`); and `user_card.rs` is a pending UCA unit's file. Moving the card's single rows to `EllipsisLine` would delete a working path and re-pin its tests for no behaviour. Two mechanisms remain for one reason each: `EllipsisLine` for a single row, `ClampedText` for several rows and for the bounded pin bar. If a later change wants one path it can move the card then.

### D6. Files, the open changes, and the order

One merge unit **E** (tasks 1.1-1.6), branch `ell/unit` from `main`, no integration branch (nothing else shares it). Files and who else wants them (tasks of the open changes, none started on them unless noted; active claims at the time of writing: `THREADS-2.1b`, probe files only, no overlap):

| File | ELL task | Pending tasks of other changes |
|---|---|---|
| `widgets.rs` | 1.1 (element, trait, tests), 1.4 (deletes `Ellipsized`) | none |
| `crates/desktop/clippy.toml` (new), `crates/desktop/Cargo.toml` | 1.2 | none |
| `desktop.rs` | 1.3 | OS 1.6, 2.3, 3.4; THREADS 3.4, 4.2; CIP 2.4, 3.3, 4.3; CCL 1.2, 2.1, 3.2; UCA 2.3, 3.2, 4.1; JOIN 2.3; CALL 2.4 (maybe) |
| `info_panel.rs` | 1.3 | CIP 2.4, 3.3, 4.3; CCL 1.2, 2.1, 3.2, 4.1; UCA 4.1 |
| `new_chat.rs`, `reactors.rs` | 1.3 | none |
| `search_results.rs` | 1.3 (sites and one test) | CCL 1.2 |
| `timeline.rs` | 1.4 | THREADS 3.4, 4.2; CALL 2.4 |
| `desktop/composer.rs` | 1.4 | THREADS 3.4; OS 1.6; CALL 2.4 |
| `tests.rs` | 1.4 (one section: the reply quote and the reply bar) | every unit that writes window tests |
| `user_card.rs`, `format.rs`, `main.rs` | none | UCA, THREADS, CCL (module lines) |

The sites are touched twice on the branch (first form, then this one), but the unit is **one merge**: `main` never sees the first form. **Proposed order: unit E goes first of the desktop-file units, now.** Reasons: it is mechanical (about 25 one-line edits, an element and a helper), so it holds the shared files for one short unit; every later unit that adds a text row then writes `.ellipsis(text)` from the start instead of a `truncate()` that the lint would reject and the gate would turn into rework; and a later start only grows the number of sites (CIP's list view, CCL's result lists, THREADS' rows, OS's status, CALL's and JOIN's rows all add some). The order recorded in DEPENDENCIES (OS S-app, THREADS unit A, CCL, UCA, CIP S/E/L) gains E in front. If another unit has already claimed one of E's files, E waits for that unit's merge (rule 1) and the lint then finds that unit's new sites too; a unit merged before E needs no edit by its owner. After E is on `main`, the owners of the pending units use `.ellipsis(text)` for a single-row text and `fragment_lines` for several rows; the Integrator says so in DEPENDENCIES (the other changes' artifacts are not edited here).

### D7. Tests read what the element painted

The element records what it did in test builds (D11): at each measure, the width asked (`None` for a content measure), the text kept and the byte length of the runs handed to the shaper; at each paint, the text kept, the box and the painted width. A test picks the entries of the text it asks about (each fixture text is distinct; production sites are found by the box lying inside the element asked about, as with `painted::CLAMPED`). The record is cleared by the test before the frame it reads.

The shape tests live in `widgets.rs` (`#[cfg(test)] mod tests`), so `tests.rs` is held only for the one section of task 1.4, and `search_results.rs` for one test. A test window renders a shape whose cell is `.ellipsis(text)` and reads the record, the cell's `debug_bounds`, and, for reference widths, the layouts of two unclipped `StyledText`s (the full text and `…`). Shapes: a flex row with a `flex_1 min_w_0` cell; the chat-row shape (a column of a row of title and `flex_none` time); a fixed `w(250) flex_none` cell in a flex row (does not follow the window); a `flex_col items_center` `max_w_full` cell; the reply-quote shape (a `max_w(300)` block in a row that narrows with the window); the search row (a title row and a second ellipsis line under it); the quote bar (a `flex_1 min_w_0` column with a title and a quote beside a close box). Four groups of assertions:

1. **The room rule**, as in the first form, stated against the **measured cell width**, never the window, over 1200 → 1100 → 800 → 560 → 400 → 1200 with a ~265-character newline-free text and a short one: a text that does not fit a cell at least as wide as «…» ends with «…», starts with its own first characters, is one row and is not wider than the cell; a text that fits is equal to itself without «…» (also after a widening makes it fit); in a cell narrower than «…» (down to 0 px) only no overflow and no growth of the cell or its parent are asserted. Between two sizes the kept text is never longer if the cell narrowed, never shorter if it widened and unchanged if the cell did not change; a strict change is required only for the long text between two sizes whose cell widths differ by at least 100 px. A text one character longer than what fits ends with «…», the longest that fits is whole. Assertions are relative, never absolute pixels (the test text system is `NoopTextSystem`, 0.6 em per character).
2. **A cut does not depend on an earlier measure** (replaces the red probe `aad11a7`, which pinned gpui's measure order, not the cut). Every `Measured` entry of a text at a definite width `w` is compared with an independent **reference cut** for that `w`: the `kept` of a lone frame in which the same text sits alone in a block cell of exactly `w` px (one definite measure, nothing before it; `w = 0` included), taken once per text and width. Equality with the reference is what rules out a stale implementation: one that returns `…` at `w` after a zero-width measure differs from the reference, although its text is a valid prefix, its length is non-decreasing and its runs agree with it. Besides: `kept` is the text or a prefix of it plus «…»; sorted by the width asked the kept length never decreases and equals for equal widths; for every measure and every paint `runs_len` equals the kept text's byte length, where `runs_len` is summed from the very runs slice handed to `shape_line` (not recomputed from the kept text). The suite asserts its own premise: at least one text of one shape is measured at two different definite widths in one frame, the first narrower (the search row's second text was measured at `[0, w]`), otherwise group 2 would pass without exercising the repeated measure.
3. **Multi-byte and line breaks**: a fixture of one-, two-, three- and four-byte characters (Latin, Cyrillic, CJK, an emoji, a combining mark) in the flex shape at 24 cell widths from 0 to the text's full width: no panic, the runs' length equals the kept text's, the kept text is whole or ends with «…»; `"short\nmore text"` keeps `short more text`, no `'\n'`, one row high.
4. **A box narrower than «…»** (the first form's test, re-pointed at the record): nothing grows, nothing is painted outside (the clip is the cell's `overflow_hidden`).
5. **Fractional and sub-pixel boxes** (the regression of `truncate_line`'s floor): the test platform's 7.8 px per character at 13 px makes `ab` 15.6 px; in a cell of 15 px `truncate_line(…, 15)` alone returns `ab` whole (floor 15) and the clip would hide the overhang without «…». Fixed-width cells at fractional widths (a character count × 7.8 px, one px under it, 0.3 px over it, 15.0 px for `ab`, and widths with a fractional part from 8 to 60 px) over a short and a long text: whenever the shaped whole text is wider than the cell and the cell is at least as wide as «…», the kept text ends with «…» and its painted width is not above the cell (no tolerance); whenever the whole text fits by its shaped width, it is kept whole (never cut early by the sum of character widths).

What is not tested on purpose: that each production site calls the helper (wiring; the lint owns the raw calls) and the pixel position of the «…». The platform abort itself cannot occur on the test platform (it ignores runs); group 2's runs-length equality pins its cause, and the live check (1.5) confirms that the app no longer aborts. The production-tree tests: `tests.rs`, the reply bar over a long multi-byte quote and author at the window sizes of the bar (R2: the bar's line measured at 749 → 109 → 0), and the whole-message reply quote of `"short\nmore text"` as tall as `"short more text"`; `search_results.rs`, a row with a long multi-byte title and author line. Each asserts the runs' length, the «…» and the box on the entries inside the element asked about, and that its own premise (two definite widths in one frame) held.

**Red first** is done by writing `fit` (D11) first in two stale forms, one after the other, then the real body. **Stale runs** (the cause of the panic as data): the element keeps one runs `Vec` built at `request_layout`, hands it to `truncate_line` (which shrinks it in place) and to `shape_line`, as gpui 0.2.2 does; group 2 fails at the second measure of the search row's second text with `runs_len` below `kept.len()`. **Stale text** (it cuts from the text kept by the previous measure): group 2 fails against the reference cut at the `[0, w]` pair (`…` at `w`). Group 5 is red for a `fit` that trusts `truncate_line` alone.

### D8. Cost

No new bound beyond today's. A definite measure and the paint each shape the whole text once (gpui's line layout cache serves the repeat, and a content measure needs the same shaping, as `truncate()` did), and a text that does not fit also pays for `truncate_line` (it stops at the first overflow, so it costs the capacity of the box, not the length of the text; the per-character width cache is pooled by `line_wrapper()`) and for the shaping of the kept text, plus at most a few retries of the cut (D11). A chat title or a `one_line` preview costs what it cost. The 1000-code-point cap of the pin bar exists for `ClampedText`'s double shaping and is not needed here.

### D9. The search result's `Line`

`Line::into_element` (`search_results.rs:351-363`) uses `line_clamp(self.clamp)` with no ellipsis (R5). A `clamp` of 1 (`Line::muted`, `Line::accent`: the author or kind line) becomes `line.ellipsis(self.text)`; a `clamp` of 2 (the message text) stays `line.line_clamp(2).child(self.text)` (proposal, question 5). The lint does not see `line_clamp`, so the one-row line is covered by the helper's tests, the `search_results.rs` test and the live check, not by the guard. The search row's title and its second line are the two texts of one row that the first form's measure aborted on; the row test of task 1.3 is the production-tree proof.

### D10. Specs: one requirement per owning capability

The eight deltas state the room rule (Goals) in each surface's words, with scenarios that a window test or the live check can observe: a text ends with «…» in a box that can hold it, paints nothing outside a box that cannot, is cut again when its room changes and keeps its cut when the room does not; text that fits stays whole; controls beside the text keep their place; line breaks read as spaces (D3). They say nothing of the mechanism, so the move to an own element changes one sentence: `message-quotes` («a line break in these texts reads as a space», no longer «only in whole-message texts»). `message-pins` already has its own pair of requirements (`fix-ui-nits`); the user card has none yet and is UCA's. `diagnostic-log` is unchanged: the log line's behaviour does not change (D2).

### D11. The element's contract

`EllipsisLine { text: SharedString }`, `Element` with `RequestLayoutState = ()`, `PrepaintState = ()`, no id.

- **No state across calls.** `request_layout` reads the inherited text style (`window.text_style()`), the font size and the line height, and moves copies with the text into the measure closure. Nothing is written back from the closure and nothing is kept between two measures, a measure and the paint, or two frames: there is no cache to go stale (gpui's text keeps `size` and `wrap_width` and trusts them).
- **`fit(window, text, style, width: Option<Pixels>)`** is the one function both the closure and `paint` call; the shaped width is the judge, never the sum of character widths. For `None` it shapes the whole text. For `Some(w)` it first shapes the whole text with `shape_line(text, size, &[style.to_run(text.len())], None)`; if that width is at most `w`, the original is the result (a text that fits is never cut, whatever `truncate_line` would sum). Otherwise it cuts: with a scratch `vec![style.to_run(text.len())]` (the signature of `truncate_line` demands a `&mut Vec<TextRun>`; the scratch is dropped, never shaped with) it calls `line_wrapper(font, size).truncate_line(text, t, "…", &mut scratch)` starting at `t = w`, shapes the result with `shape_line(kept, size, &[style.to_run(kept.len())], None)`, and while the result is the whole text again (`truncate_line` lets a text less than 1 px over stay whole) or the shaped kept text is wider than `w` (kerning against the sum), lowers `t` by the overshoot, at least 1 px, and cuts again from the **original** text; at `t <= 0` the result is `…` alone, which is wider than `w` only in a box narrower than «…» (the room rule's second sentence; the parent's clip applies). It returns the shaped line, the kept text and the runs' byte length (for the test record).
- **Measure.** Width = `known.width`, else the definite available width, else `None` (MinContent, MaxContent). Size = `known.width` or the shaped width rounded up, never above the definite width asked; height = `known.height` or one line height. One row always; a cut is never taller.
- **Layout contribution.** A content measure returns the natural width of the whole text, as gpui's text did in the first form; a definite measure returns the cut width. So the element contributes to its parent's sizing exactly as `.ellipsized()` text did, and the layouts that passed the first form's shape tests and 1.5 (chat list, panels, dialog) do not move. Flex items keep `min_w_0`, `flex_1`, fixed widths and `max_w_full` as they are; `overflow_hidden` from `.ellipsis()` gives the zero automatic minimum. The text is a block child of the styled div, which stretches it to the div's inner width, so a stretched child is measured with a known width [INFERENCE: taffy's block layout; the shape tests carry the proof].
- **Prepaint** does nothing. **Paint** calls `fit` with `bounds.size.width`, the box the layout finally gave, not any width measured earlier, and paints the line at `bounds.origin` with the line height (`ShapedLine::paint`). The clip is the styled div's `overflow_hidden`.
- **Multi-byte safety**, three things: the cut index comes from `char_indices` (a character boundary); the runs given to the shaper are built from the kept text's own length after the cut, never from a list shared with another measure; `shape_line` receives no `'\n'` (D3). The platform shaper therefore never sees runs that disagree with its text.
- **Rounding**: the retries of `fit` make the room rule exact: a cut text is never wider than the box (when the box is at least as wide as «…»), a text that fits by its shaped width is whole, and the size returned is still clamped to the width asked. The clip of the styled div is the guard for a box narrower than «…» only, not for an overhang by a fraction of a pixel. `truncate_line` still cuts by `char` and sums per-character widths; a cut may stop one character early (accepted, never without «…»).
- **Not supported**: alignment (left only; no site of the 22 aligns), selection and hit-testing (labels only), decoration backgrounds beyond what the style's run carries.
- **Doc comment** on the trait: why the element exists and the constraint the name does not carry (gpui 0.2.2's text re-cuts with the runs its previous cut shrank, R7); re-check `widgets` tests when gpui is upgraded.
- **Test record** (`#[cfg(test)] pub(crate) mod painted`, a thread-local `Vec` of entries, as `ClampedText`): `Measured { of: String, width: Option<Pixels>, kept: String, runs_len: usize }` and `Painted { of, bounds, kept, width, runs_len }`; `of` is the full text so a test can tell the texts of one frame apart; `runs_len` is the sum of the lengths in the runs slice passed to `shape_line`, so a `fit` that shapes with stale runs shows it.

## Risks / Trade-offs

- **A gpui upgrade changes `truncate_line`, `shape_line` or `TextStyle::to_run`** → the signature changes fail the build (Zed's tree already returns the runs instead of mutating them); a changed cut or width rule fails the shape tests. The doc comment says so.
- **The test text system differs per platform** (macOS and Linux shape text differently in the app; the test platform is `NoopTextSystem` on both) → assertions are relative (painted ≤ box in a box that can hold «…», shorter when the cell narrowed), never absolute pixels; the Linux run of the new tests is part of the gate when `bt-vm-linux` is up.
- **The abort cannot be reproduced on the test platform** (it ignores runs) → the tests pin its cause (the runs' length equals the kept text's, on every measure and paint, in the production trees of the two surfaces that aborted) and 1.5 runs the real app on both. Accepted: nothing else reaches the macOS shaper.
- **`line_clamp(1)` is gone; the cut is by the width of the whole text, not at a word boundary** → the shown text is a prefix and may end mid-word before «…», as `truncate()` does when it works; it is one row, which is the contract.
- **A rounding edge**: a text exactly as wide as its cell stays whole; a text over it by any part of a pixel is cut and ends with «…» inside the box (D11 retries; group 5 of D7 pins it, including a cell of 15 px for a 15.6 px text); a one-character-early «…» is acceptable, a clip with no «…» is not.
- **gpui cuts by `char`, not by grapheme or shaped width** (`line_wrapper.rs`: `width_for_char` summed over `char_indices()`) → a combining sequence or a ZWJ emoji can be split before «…», as with `truncate()` today. A known limitation: the specs and tests state the cut in the terms the primitive guarantees (the kept text is never longer after a narrowing, never shorter after a widening; a change is required only across at least 100 px), and no test pins a grapheme boundary.
- **Features of gpui's text the element lacks** (alignment, selection, background spans) → none of the 22 sites uses them; a later site that needs one uses `StyledText` or `ClampedText`, which the lint does not forbid.
- **The deny lint blocks a legitimate future `truncate()` or `text_ellipsis()`** → none exists; the escape is `.ellipsis(text)`, or a documented `#[allow]` in a change that argues for it (DEPENDENCIES rule 3 discourages it).
- **Clippy is not CI** → a contributor who never runs it can push a raw call; the gate runs it and the Integrator's merge checks the gate. Accepted: the repo has no CI by decision.

## Migration Plan

One merge, one `--no-ff` merge commit into `main`; no stored data, no wire. The first form is replaced on the branch before anything is merged, so `main` never holds it. The live check (1.5) runs again on the branch's release build before the gate, so nothing reaches `main` unconfirmed; a surface that fails reopens 1.3 or 1.4. Rollback = revert the merge commit (the lint goes with it).

## Open Questions

- Whether `gpui::Styled::text_ellipsis` resolves as a clippy path is settled by task 1.2's run (`gpui::styled::Styled::text_ellipsis` is the fallback, as for `truncate`). Nothing in the specs depends on it.
- Whether the test platform's taffy measures the reply bar's quote at two different definite widths in one frame (the live tree did: R2, R7) is settled by the premise assertion of D7; if it does not, the reply-bar test is built from a row that does.
