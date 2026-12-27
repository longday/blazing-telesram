# Proposal

## Why

A long chat name, preview, member name, file name or quote is cut at the edge of its box with no «…» in most places of the desktop app, so the user cannot tell that text is missing; a reply quote keeps a stale cut when the window narrows. The cause is one gpui 0.2.2 behaviour, not twenty layouts (`research.md` R1): a text that does not wrap (`Styled::truncate()` sets `whitespace_nowrap`) is measured once per frame and keeps the **first** measure, and taffy measures every flex item at MinContent first, so the full text is cached and painted clipped. Of the 22 `.truncate()` sites of the crate 21 are affected (R2); UCA 1.1c fixed the two of the user card with `ClampedText`, which is why the other 20 (19 affected) are still open. The pin bar (`fix-ui-nits` 1.1) was the first report of it. Every new row that a pending change adds (the info-panel lists, thread rows, status, call and meeting rows) would copy the same `truncate()` unless the app has one right way to do it.

## What Changes

- **One element, one method.** `EllipsisLine` (`widgets.rs`) shows one row of text and cuts it with `LineWrapper::truncate_line` on runs built for the cut text at every measure and at paint, keeping no state between measures, so it is cut again for each width and never shaped with runs that do not belong to it (design D1, D11). `Ellipsis::ellipsis(text)` on a `Styled` + `ParentElement` replaces `.ellipsized().child(text)` at the 20 `.truncate()` sites and the one-row `Line` of the search results (design D2, D9). A first form (a `Styled` extension, `text_ellipsis()` + `line_clamp(1)`) was built and failed the live check: gpui's text shrinks its runs in place and aborts the app on multi-byte text (`research.md` R7); it is replaced before anything merges, and `Ellipsized` is deleted.
- **A hard line break is folded by the element.** `EllipsisLine` shows one row: a text with a line break reads as one line through `format::one_line` (design D3); `timeline.rs:763` (the whole-message reply quote) needs no fold of its own.
- **A guard against the raw calls.** `disallowed-methods` on `gpui::Styled::truncate` and `gpui::Styled::text_ellipsis` in `crates/desktop/clippy.toml` and `disallowed_methods = "deny"` in the crate's `[lints.clippy]`: `cargo clippy` (part of every gate) fails on either. Not a test over source text (design D4).
- **Tests.** The element's shape tests (a flex row, the chat-row shape, a fixed-width cell in a flex row, a centred column, the narrowing reply-quote box, the search row, the quote bar; each over a window resize and with a text that fits), read from the element's own test record, plus order-independence, multi-byte and line-break checks; a reply-bar test and a search-row test in their production trees (design D7).
- **A live check** of the chat list, the panel, the dialog, search, the timeline and the reply bar on the real account (reads only, booleans only).
- **Specs.** One requirement per owning capability (eight), all with one **room rule**: «When the text does not fit and its box is at least as wide as `…`, the text ends with `…` wholly inside the box. When the box is narrower than `…`, nothing is painted outside the box, the box does not grow and nothing overflows.» A text is cut again when its room changes; text that fits stays whole; multi-line message text reads as one line on the whole-message surfaces.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

Each adds one requirement that states the room rule above for its surface (the text of the bullet names what it covers):

- `chat-list`: a row's name, typing line, draft preview and last-message preview end with «…» when they do not fit.
- `chat-members`: a member's name and the panel's title end with «…» when they do not fit.
- `chat-creation`: a name in the dialog's lists, the chosen participant and the group's member rows end with «…» when they do not fit.
- `reaction-list`: a reactor's name ends with «…» when it does not fit.
- `message-search`: a result's title and one-row author line end with «…» when they do not fit.
- `message-quotes`: the author and the one-line text of a reply quote and the reply bar's title and one-line text end with «…»; a multi-line original reads as one line.
- `attachment-download`: a file card's name and status line end with «…» when they do not fit.
- `media-playback`: a video card's name and status line end with «…» when they do not fit.

## Impact

Line numbers are those of `main` `039b5d0`; the apply task finds the sites by the lint, not by number.

- `crates/desktop/src/widgets.rs`: `EllipsisLine`, `Ellipsis` and their tests (task 1.1); `Ellipsized` is deleted (1.4).
- `crates/desktop/clippy.toml` (new) and `crates/desktop/Cargo.toml` (`[lints.clippy]`): the guard (1.2).
- `crates/desktop/src/desktop.rs` (`:1652`, `:2180`, `:2190`, `:2192`, `:2401`), `info_panel.rs` (`:177`, `:427`), `new_chat.rs` (`:325`, `:450`, `:484`), `reactors.rs` (`:220`), `search_results.rs` (`:300`, `Line::into_element` `:356`, one test): 1.3.
- `crates/desktop/src/timeline.rs` (`:749`, `:763`, `:1109`, `:1255`, `:1264`, `:1722`), `desktop/composer.rs` (`:988`, `:1002`): 1.4, with the reply-quote and reply-bar tests in `tests.rs`.
- No wire change, no request, no model or store change, no new dependency; `user_card.rs`, `format.rs`, `main.rs` are not touched.
- **File overlaps with open work** (design D6): every pending desktop-file unit edits one of these files. This change is short, mechanical and goes first.

## Non-goals

- The user card (`user_card.rs`), the pin bar and the fragment blocks keep `ClampedText` (design D5): they are tested and `ClampedText` is the only row-aware cut for two and three rows.
- The two-row message text of a search result (`Line` with `clamp: 2`) is not changed (open question 5).
- A text with a line break in a name, title or file name is folded to one row by the element, with no scenario of its own (design D3).
- Nothing is upgraded or patched in gpui; no `ClampedText` for single rows; the new element has no alignment, selection or hit-testing (design D11).
- No change to what text a surface shows, to markers, controls or layout other than the cut.

## Decisions on the Open Questions

Autonomous run: the recommended default is taken and recorded; the user may override any of them.

1. **The helper: a `Styled` extension, or a text-taking element?** Decision (revised after the live check, user decision on the fix): an own element `EllipsisLine`, written at each site as `.ellipsis(text)` (an extension trait that adds `overflow_hidden()` and the one child to the site's styled div). The first answer, a style-only `Ellipsized` extension, cannot cut safely in gpui 0.2.2 (`research.md` R7). Why this shape: the sites differ in what carries the text (a `flex_1` cell, a column child, a `max_w` box); the method keeps each site's structure and replaces two calls with one (design D1, D2).
2. **Does the user card's `ClampedText` move to the helper?** Decision: no. Why: it is merged and tested (UCA 1.1c, eight tests), `user_card.rs` belongs to the pending UCA units, and `ClampedText` stays for rows of two and three, so nothing is removed by moving (design D5).
3. **Which guard: a test over the sources, or a lint?** Decision: the clippy `disallowed_methods` deny. Why: a test that reads source text breaks with every reformat and pins wording, not behaviour; the lint resolves the real method and is checked by the gate every unit already runs (design D4).
4. **Fold newlines in the helper or at the call site?** Decision (revised with the element): in the element, `EllipsisLine` folds a text that contains a line break with `format::one_line` before it cuts. Why: `shape_line` takes one line only, and a call-site fold would leave a stray `'\n'` in a server-sent name to reach it; `timeline.rs:763` needs no fold of its own (design D3).
5. **The search result's two-row text and `line_clamp` without ellipsis.** Decision: the one-row `Line`s (author, kind) move to the helper; the two-row text (`clamp: 2`) is left as it is. Why: a two-row clamp needs the row-aware `ClampedText` (`fragment_lines(text, 2)`), a layout decision nobody reported; an owner who wants it takes it as its own change.
6. **Where does the live check run: before or after the merge to `main`?** Decision: before the gate, on the release build of the unit's branch, as every unit does (UCA, `fix-ui-nits`); nothing reaches `main` until it passes. Why: the mechanism is proven in test windows only (`research.md` R6), so the real chat list is the confirmation. Cost: the unit holds its files until the live slot is free; the user may instead take the live check after the merge (fix forward) to release the shared files sooner.
7. **One change or one per surface?** Decision: one change, one merge unit. Why: the cause and the guard are shared; the deny lint cannot pass until the last site moves.
8. **Specs: a new capability or a requirement per owner?** Decision: one requirement in each of the eight owning specs. Why: the behaviour is checked per surface and a reader of `chat-list` must find it there; each is short and states the same contract in the surface's own words.
