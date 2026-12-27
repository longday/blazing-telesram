# Research: `.truncate()` clips text without «…»

Static source reading and GPUI test windows only; no account, no network. Survey `TruncateSurvey` (2026-12-01, scratch branch `survey/truncate`, never merged, removed), gpui 0.2.2, measured in `bt-vm`. Each site rendered a ~265-character newline-free text; the window went 1200 (initial) → 1100 → 800 → 560 → 400 → 1200. What gpui painted was read from its own `TextLayout` (`text()`: the kept string; `line_layout_for_index(0).width()`: the painted width) and compared with the box's debug bounds. File references below are in `gpui-0.2.2/src` (`~/.cargo/registry/src/*/gpui-0.2.2`).

## R1. Mechanism

* `Styled::truncate()` is `overflow_hidden().whitespace_nowrap().text_ellipsis()` (`styled.rs:123-125`); `line_clamp(n)` sets the text style's `line_clamp` and `overflow_hidden()` (`styled.rs:129-133`); `text_ellipsis()` sets `text_overflow` (`styled.rs:83-88`).
* A text element's `TextLayout` is `Rc<RefCell<Option<..>>>`, created per element per frame (`elements/text.rs:38`, `:104`, `:162`); `Window::draw` clears the taffy tree every frame (`window.rs:1935`, `taffy.rs:49`). A layout is **never reused across frames or resizes**; a resize is irrelevant by itself.
* Reuse happens inside one frame's `compute_layout` (`taffy.rs:152-227`): taffy calls a leaf's measure closure several times (MinContent, MaxContent, Definite(w)). The closure (`elements/text.rs:346-432`) returns the cached size at `:373-378` when `size.is_some() && (wrap_width.is_none() || wrap_width == cached.wrap_width)`.
* `whitespace_nowrap` makes `wrap_width` always `None` (`:347-354`), so **the first measure of the frame wins**, for the size and for the stored lines that `paint` draws (`:459-478`). The ellipsis width (`truncate_width`, `:356-371`) is the Definite width of that first measure, or `None`:
  * first measure MinContent / MaxContent → no `truncate_width` → the full text is shaped and cached, never cut; painted whole, clipped by `overflow_hidden`, **no «…»** (CLIPPED_NO_ELLIPSIS);
  * first measure Definite(w1) ≠ the final width → cut at w1 and never recomputed; in a narrower final box the text overhangs, clipped mid-glyph, with a stale «…» outside the box (ELLIPSIS_STALE_TOO_WIDE).
* Confirmed with a patched gpui that logged every measure call: in a block parent the first call is `Definite(w)` and the cut is right; **in any flex item** (even `min_w_0`, even a fixed `w(250)` + `flex_none`) the first call is `MinContent` (flex automatic minimum / base size), a cache miss, so the full text is cached and the later `Definite(w)` call is a cache hit with the full text. A reply quote (`max_w(300)` box): first call `Definite(290)`, the later `Definite(154)` and `Definite(0)` are cache hits, so the cut made at 290 stays.
* The user card was affected for this reason: its name is a `max_w_full().truncate()` cell in a flex column, its detail values are `flex_1 min_w_0 truncate` cells in a flex row.

## R2. Per site (long text; the same at every window size)

`parent_w` is the truncate box's width, `text_w` the width of the text gpui painted. Line numbers are those of `main` at the survey; the proposal's Impact lists them again.

| Site | What | parent_w | text_w | Result |
|---|---|---|---|---|
| desktop.rs:1652 | chat row title | 217 | 2385 | AFFECTED (flex item) |
| desktop.rs:2180 / 2190 / 2192 | chat row typing line / draft preview / last-message preview | 259 / 179 / 259 | 2310 / 2226 / 2226 | AFFECTED |
| desktop.rs:2401 | log line (`uniform_list` item) | 1032..312 | = box | NOT AFFECTED: the item is its own block root, the first measure is Definite |
| info_panel.rs:177 / 427 | member name / info title | 153 / 183 | 2226 | AFFECTED |
| new_chat.rs:325 / 450 / 484 | candidate name / participant / group member | 312 / 338 / 307 | 2226 | AFFECTED |
| reactors.rs:220 | reactor name | 177 | 2226 | AFFECTED |
| search_results.rs:300 | search row title | 259 | 2385 | AFFECTED |
| timeline.rs:749 / 763 | reply-quote author / text | 289 → 154 → 0 | 288.6 | AFFECTED on narrowing (fine at ≥ 800 px) |
| timeline.rs:1109 / 1255 | file card name / video card name | 246 | 2226 | AFFECTED |
| timeline.rs:1264 | video card status «Загрузка для просмотра: 1,5 КБ из 10 МБ» (loading) | 246 | 280.8 | AFFECTED (the idle status, 86 px, fits) |
| timeline.rs:1722 | file saved-status | 0 | 2016 | AFFECTED structurally; the box is 0 wide next to the two buttons, so nothing shows either way |
| desktop/composer.rs:988 / 1002 | reply-bar title / quote | 749 → 109 → 0 | 1908 / 1440 | AFFECTED |
| user_card.rs:207 / 164 | card name / position | 340 / 218 | 3180 / 2226 | AFFECTED (reproduces UCA 1.1c; fixed there with `ClampedText`, merged `2d67597`) |

No site was "not determined". Text that already fits is untouched in every site.

Isolated structures (same text): OK are a plain block cell, a block in `w(300)` / `max_w(300)`, a fixed `w(250)` block cell, a `flex_col items_center` `max_w_full` cell; CLIPPED are `flex_1 min_w_0` in a row, `min_w_0` only, `flex_1` without `min_w_0`, a title inside a `flex_1` column, the full chat-row shape and a fixed `w(250) flex_none` cell in a flex row. `overflow_hidden` without `truncate` fits (a plain clip, no ellipsis wanted).

## R3. The fix, verified in scratch

Replacing every `.truncate()` at all 22 sites with `.overflow_hidden().text_ellipsis().line_clamp(1)` (that is, dropping `whitespace_nowrap`) made every site `ellipsis_ok` as the survey scored it at every window size (painted width `text_w ≤ parent_w`, and the text ends with «…» where the box can hold it): the quote sites narrowed to 154 / 0, the reply bar, the card, the loading status (`text_w` 244.8 in 246). What gpui keeps in a box narrower than «…» was not recorded; task 1.1 records it, and the spec's room rule asks only for containment there. The four `clamp1_*` isolated structures (flex row, chat-row shape, fixed width in a flex row, centred column) were ok at 1200…400.

Why it works: without nowrap, `wrap_width = Some(avail)` for a Definite measure, so the early-return check `wrap_width == cached.wrap_width` fails for a different Definite width and the line is cut again; a MinContent measure still returns `wrap_width = None`, which changes nothing. `line_clamp(1)` implies `overflow_hidden` and bounds `truncate_width` to `avail * 1` (`:359-362`).

**Superseded by R7:** this form passes the survey's test windows and aborts the real app (the shrunk runs of R7); the own element replaces it.

## R4. Newlines (qualification)

`TextSystem::shape_text` splits the text on `'\n'` and lays out each piece as its own `WrappedLine`; `line_clamp` counts wrap boundaries inside a piece only, never hard lines. `truncate_line` adds up the width of the whole string (the `'\n'` is one more character) and cuts at the first overflow. A text with a hard line break therefore paints as several stacked lines with `truncate()` and with the `line_clamp(1)` form alike. [INFERENCE: from source reading, not run; task 1.1 runs it.]

`timeline.rs:763` passes `quote.text.clone()` verbatim (the whole-message reply to a multi-line message). `desktop.rs` 2180 / 2190 / 2192 (`one_line`), `search_results.rs:300` (`one_line` at the row builder) and the reply-bar quote (`one_line` at `composer.rs:1005`) are already one line; names and titles are single-line by construction (not audited for an embedded `'\n'`).

## R5. Beyond the survey: `line_clamp` alone

`search_results.rs` `Line::into_element` uses `.line_clamp(n)` without `text_ellipsis()` (`:356`): by the source above `line_clamp` alone sets no `text_overflow`, so `truncate_width` stays `None` and the rows past `n` are dropped with no «…». For `n = 1` (the author or kind line) this is the same silent cut, in a different place; for `n = 2` (the message text) gpui's width-based cut is not row-aware (`timeline.rs:544-547`). [INFERENCE: source reading, not run; task 1.1 shows it.] The survey did not list it because it is not a `.truncate()` site.

## R6. Caveats

* The results come from GPUI test windows, not from a live account; task 1.5 confirms them on the real chat list.
* The own element (design D1, D11) depends on `LineWrapper::truncate_line`, `TextSystem::shape_line` and `TextStyle::to_run` of gpui 0.2.2 (R7); the shape tests are the re-check when gpui is upgraded.
* The scratch sweep used a newline-free string (R4).

## R7. Why the first form fails live, and what an own element can use (gpui 0.2.2, read from the source)

* The text element builds `runs` once per frame in `TextLayout::layout` (`elements/text.rs:337-341`) and its measure closure passes them to `LineWrapper::truncate_line` at `:380-390`. `truncate_line` shrinks the runs in place to the cut length plus the suffix (`text_system/line_wrapper.rs:132-164`, `update_runs_after_truncation` `:227-238`). Only `whitespace_nowrap` makes a second measure a cache hit (`:373-378`); the first form has none, so each measure at another definite width cuts again with the already shrunk runs.
* The real flex tree measures a `flex_1 min_w_0` text at width 0 first and then wider (observed live: the search results and the reply bar). The second cut shapes the text with runs shorter than it: on macOS a slice inside a multi-byte character panics in `platform/mac/text_system.rs` («end byte index is not a char boundary»), elsewhere the tail is lost with no «…». `truncate()` never reached it (cache hit); the first form's shape tests missed it because the test platform's text system ignores runs (`NoopTextSystem`, `platform/test/platform.rs:105`), so the abort cannot be reproduced there, only its cause (runs shorter than the text) can be read.
* Public pieces an own element can use: `TextSystem::line_wrapper(font, size)` (`text_system.rs:292`), `LineWrapper::truncate_line` (cuts at a `char_indices` boundary; cuts when `width.floor() > truncate_width`), `TextSystem::shape_line(text, size, runs, force_width)` (`:365`; one line, a `debug_assert` against `'\n'`) and `ShapedLine::paint(origin, line_height, window, cx)` (`text_system/line.rs:63`), `TextStyle::to_run(len)`. `ClampedText` (`timeline.rs`) is the in-repo precedent for an `Element` that measures with `request_measured_layout` and paints with `window.text_style()`.
* Zed's `main` already has `truncate_line` return the kept text and the runs without mutating the input; no release carries it (0.2.2 is the latest on crates.io). The user decided on an own element over a fork or an upgrade.
* The red probe of the first attempt (a stand-in leaf that logs the widths taffy measures it at) found the second text of the search row measured at `[0, w]`; the other six shapes were not measured out of order, and the reply bar's tree, deeper than its model, was not reproduced. The second form's tests read the element's own record instead (design D7).
