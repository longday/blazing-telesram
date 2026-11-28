# Design

## Context

Three independent defects of the shipped desktop UI (`crates/desktop`), found by live checks of earlier changes and by the user. Evidence with file and line is in `research.md` (R1 pin bar, R2 names, R3 popover); this file only records the decisions. `gpui` is pinned `=0.2.2` from crates.io (`Cargo.toml` patches only `block`, `proc-macro-error2` and `xattr`), so a gpui fix is not an option; the fixes live in the app.

## Goals / Non-Goals

Goals: the three behaviours of the spec deltas, each with unit tests that fail on today's code; no new request, no wire or model change; zero build warnings, no `allow`.

Non-goals: see `proposal.md` (other `truncate()` sites, the context menu, a deleted-account flag, a flip above the anchor).

## Decisions

### D1. The pin bar line is a one-row `ClampedText`

The cause is gpui's first-measure cache for text that does not wrap (R1), so no style on the `StyledText` makes the ellipsis reliable: `truncate_line` needs a definite width at the first measurement and taffy does not offer one.

- **Chosen.** The text div keeps its place, size and colour and drops `.truncate()`; it gets `.overflow_hidden()` and its child is `fragment_lines(&text, 1)` (`timeline.rs:533`, a `ClampedText` of at most one row). `ClampedText` shapes at every offered width (no cache) and again at the real `bounds.size.width` in `paint` (`timeline.rs:637-699`), so the cut and the ellipsis always follow the bar's width, also after a resize (a window resize re-runs the layout of the same element tree; the text is re-shaped at the paint width on every frame).
- **A cap before shaping.** The text given to the bar is cut to its first 1000 characters (`BAR_LINE_CHARS`). Nothing beyond that is visible in a row of any window (a narrow glyph at 13 px is about 5 px), `clamp_rows` shapes the whole text, and the bar is rebuilt every frame. The cap is applied where the bar is built; `pinned_message_text` and the store keep the full text (their tests do not change). The cap is a `chars().take(...)`: a cut inside a grapheme sits far outside the visible row, and `clamp_rows` itself cuts and backs off by whole graphemes.
- **Layout hazard, pinned by a test.** If the text div were not stretched to the bar's inner width, `ClampedText` would take its natural width and the paint would not cut (R1, last row). The 4.5 test already shows the div's width is `bar - 32` at both window sizes; task 1.1 asserts that the painted width of the text is at most that width and that the painted text ends with "…" for a long text, and gives the div `w_full()` only if the assertion fails without it.
- **Test hook.** `BAR_LINE` and `bar_line` read the layout of a `StyledText`, which the bar no longer has: both are deleted (clean cutover, no shim). In their place `ClampedText::paint` appends `(text shown, bounds)` of what it painted to a `#[cfg(test)]` thread-local that `Desktop::chat_pane` clears at the start of a render, exactly where `BAR_LINE` was cleared (`desktop.rs:1691-1692`). The pin tests pick the entry whose bounds lie inside `pinned-message-text` (`tests.rs:9085-9088` `pin_shaped_text` is rewritten to that).
- **Alternatives.**
  - *`whitespace_normal` + `line_clamp(1)` + `text_ellipsis` on the same div.* It re-measures at a definite width (the cache key is the wrap width) and is one line of code; rejected as the primary fix because gpui's own clamp with an ellipsis "cuts by the width of all the text together, not by its wrapped rows, so a text of whole words that needs one row more than `max` would be shown without the ellipsis" (the comment on `clamp_rows`, `timeline.rs:544-547`, which is why TS-Q wrote `ClampedText`); the bar would swap one missing ellipsis for another. It stays the fallback only if `ClampedText` shows a layout surprise that the red test cannot tell from a real defect.
  - *`min_w_0`, `w_full`, `flex_1` on the old line.* 4.5 tried them: the first measure was `Definite(0)` or `MinContent`.
  - *Patching gpui.* Rejected: pinned crates.io version.
- **Word boundary.** `clamp_rows` with one row cuts where the second row would start, then backs off until the ellipsis fits. For text with spaces the visible text therefore ends at a word boundary, for one long word at the last grapheme that fits. The spec asks for "as much of the beginning as fits", which this satisfies to within one word; the spec's scenario is written for that (a word is not cut unless it is longer than the row).

### D2. A private chat is named by the looked-up partner name first

- **The rule.** In `summary()` (`yandex_backend.rs:1251-1257`) a chat that has a partner takes `partner.display_name` (the registry's), then the chat entry's own `title`, then «Без названия». A chat without a partner (a group or a channel) is unchanged: its title is `ChatInfo.Name`. A blank looked-up name counts as absent (the rest of `Users` treats `display_name` as an `Option`; task 2.1 makes a blank one fall through, with a test).
- **Why the lookup wins.** The registry's record is the source the user card, the member lists and the message authors already use (`research-r1.md` of UC Q9: `get_chat_members` and `get_users_data` agree on every compared field); the chat entry's `PartnerInfo.DisplayName` is what the server put in the chat list, and for at least two partners it is a generic "Unknown" (R2). The lookup is already requested for every partner of the list (`yandex_backend.rs:252-263`), so the change costs no request. When the lookup failed, `Users::load` leaves the cache as it was and the chat entry's name is used as before.
- **No special case for the string.** A filter on "Unknown" would be a patch on a symptom and would break for the next generic name; the rule is a precedence between two sources, and it fixes the dialog and the chat row together because both read `ChatSummary.title` (`new_chat.rs:144`).
- **Hide, label, resolve.** *Hide* was rejected: every person the dialog takes from a private chat already has a private chat with the account, so choosing one opens that chat and creates nothing (`new_chat.rs:173-179`; `chat-creation` "Chat already exists"); hiding removes a working shortcut to a chat the user has, and the user card's «no «Написать» for a deleted account» rule (`user-card` spec) is about *writing*, which this path never does. *Label* (a fixed «Без имени» in place of the server's string) needs the string match that was rejected above. *Resolve* costs one reordering.
- **What is not known** (R2, O2): whether the lookup holds a better name for those two. If it does not, nothing changes for them and the live check 4.2 records that; the main session then decides between leaving them and a label. The rule is correct either way: it never makes a name worse (the lookup's name is used only when it is non-blank).
- **Cached summaries** keep the old title until the next chat-list load replaces the cache (`ChatsReplaced`); no migration.
- **A risk to measure.** If the registry's `display_name` of ordinary partners differs from the chat entry's (for example a different spelling), every private chat row would change its name. UC Q9 showed equality for member records, not for chat entries. The live check 4.2 compares the names of the first private chats before and after (counts of rows whose name changed, no names written down); a large number stops the merge of unit N.

### D3. The popover is placed by a small element that knows the timeline area

- **Why `anchored()` cannot do it.** gpui's `Anchored` fits the box to the *window*: the margin of `snap_to_window_with_margin` is only subtracted once the box has already crossed the window edge (`if desired.bottom() > limits.bottom() { desired.origin.y -= desired.bottom() - limits.bottom() + edges.bottom }`, `anchored.rs:193-207`), so a large bottom margin (the composer's height) does nothing for a box that ends above the window's bottom. There is no limit other than the window, and no way to pass one (R3). So margins on the existing call cannot keep the list off the composer; the placement has to be ours.
- **Behaviour** (spec): the list is anchored at the point the menu opened at; the area it may occupy is the timeline (below the header and the pin bar, above the composer and its reply or edit bar) minus an 8 px margin; when the list at that anchor would end below the area it moves up just enough to end at the margin; a list taller than the area is capped to it and scrolls inside. A list that fits is drawn exactly at the anchor, as `tests.rs:7679-7689` requires today. Horizontally the rule is today's: inside the window with the 8 px margin.
- **Mechanism.**
  - **The area.** The bounds of the `timeline` element (`desktop.rs:1758`; between the header/pin bar and the composer by construction, R3). A `canvas` in that element, next to the two it already has, writes the bounds in its prepaint into a `Rc<Cell<Option<Bounds<Pixels>>>>` held by `Desktop` (`timeline_area`), the pattern of `texts` (`desktop.rs:1774-1776`).
  - **The element.** A new `crates/desktop/src/popover.rs` holds `Placed`, a small gpui `Element` modelled on `Anchored` (`anchored.rs:86-233`): `request_layout` lays the child out under an absolute flex box, `prepaint` reads the child's size with `window.layout_bounds`, asks the pure function `place(anchor, size, area, window, margin) -> Point<Pixels>` for the origin and prepaints the child at that offset (`window.with_element_offset`), `paint` paints it. `reactors_view` uses it in place of `anchored()`; the full-window `occlude` catcher around it stays as it is (the header click that closes the list, `tests.rs:7704`).
  - **Same frame.** The overlay is a later child of the root than the pane, and prepaint runs in tree order, so the canvas has written this frame's area before `Placed` reads it: no frame of lag for the position. Only the height cap is computed in render, from the previous frame's cell (`max_h = min(420, area.height - 2 * 8)`); the timeline has been on screen in earlier frames when the user opens the list, and the area changes only with the window or the composer, so a stale cap is invisible. With no area recorded `place` falls back to the window (today's limits).
  - **`place`.** `x`: the anchor's, moved left so the box ends 8 px inside the window, then right if it starts left of it (today's rule). `y`: the anchor's; if the box would end below `area.bottom - 8`, `area.bottom - 8 - height`; if that is above `area.top + 8`, `area.top + 8`. A box that fits is at the anchor exactly.
- **Alternatives.**
  - *Flip above the anchor.* Rejected: the spec anchors the list "where the menu was"; the clamp keeps the list covering that point, a flip puts it on the other side of it, away from the message.
  - *Per-edge margins on `anchored()`.* Does not work (first bullet).
  - *Move the popover into the timeline element* (so its bounds are the area) *and keep `anchored()`.* Rejected: `Anchored` still limits to the window; the outside-click catcher must stay full-window, so the popover would need `deferred` to paint above it.
  - *Compute the composer's height by arithmetic.* Rejected: it varies (reply bar, edit bar, multi-line input).
  - *Estimate the list's height and shift the anchor beforehand.* Rejected: a short list near the bottom would be moved although it fits (breaks "exactly at the anchor").
- **Layering** is not the cause (R3): the overlay is the last child of the root and paints over the pane by order; nothing changes there.
- **Small windows.** At the 850 × 560 minimum with a pin bar the area is about 400 px, so a long list is capped to about 384 px and scrolls (`reactors-scroll`); the list already scrolls inside its `max_h`.
- **The context menu** is not moved to `Placed` (O3); `place` is written so that it can be.

### D4. Merge units and files

Three independent units, each with the first consumer of everything it adds (rule 3): **P** (pin bar: `desktop.rs`, `timeline.rs` test record, `tests.rs`), **N** (names: `yandex_backend.rs`, its tests, `tests.rs` for the dialog), **R** (popover: `desktop.rs`, `reactors.rs`, `tests.rs`). P and R both edit `desktop.rs` and `tests.rs`, so R starts after P is merged (rule 1); N shares only `tests.rs` (a section each). Each unit is small enough to be one task with its tests; tasks.md orders them.

## Risks / Trade-offs

- A cut at a word boundary in the bar shows slightly less text than gpui's per-character truncation would (D1). Accepted; spec scenario written for it.
- The `ClampedText` layout hazard (D1) is covered by the red/green test at both window sizes.
- Unit N may change the name of every private chat whose registry name differs from the server's (D2 risk). Measured in 4.2, not assumed.
- One frame of stale area during a live window resize (D3). Not visible; stated.

## Open questions

- **O1.** Is the pin bar's clip seen only when the text is longer than the bar, as research R1 infers? Task 1.1's red test and the live check 4.2(a) answer it; if the live bar clips *and* the unit's test is green, the `ClampedText` layout hazard is real and `w_full` or the fallback of D1 applies.
- **O2.** Does the user lookup name the two «Unknown» people better than the server? Answered by 4.2(b) (booleans only). If not, the people stay as the server names them and the main session decides on a label (a new change); nothing in this change hides them.
- **O3.** Should the context menu get the same limits? It is the same pattern (`composer.rs:1096-1098`) and the helper of D3 fits it; no live observation exists for the menu, and it belongs to `message-editing`. Recommended: yes if 4.2(c) sees the menu cover the composer, as a follow-up change; not done here.
- **O4.** The cap of 1000 characters for the bar line (D1) is a judgement, not a measurement; any value above the widest visible row is equivalent.
