# Proposal

## Why

Three small defects of the shipped UI are known from live checks and from the first user session; none changes data, all are visible every day:

1. **The pin bar clips its line without an ellipsis.** A pinned text longer than the bar is cut at the bar's edge, the user cannot tell that more text exists. The archived `add-pins-and-importance-view` task 4.5 found it and left it: "a text longer than the bar is clipped at its edge without an ellipsis (gpui measures the line at `MinContent` first and keeps that)". Root cause (`research.md` R1): the bar line is a `truncate()` div around a bare `StyledText` (`crates/desktop/src/desktop.rs:1723-1728`); gpui 0.2.2 shapes a text that does not wrap once, with the first width taffy offers, and returns that cached size for every later call (`gpui-0.2.2/src/elements/text.rs:373-378`); the first width is not the bar's, so `truncate_line` (`text.rs:381-387`) never runs and the paint is clipped by `overflow_hidden`. This is the same family of defect as the fragment quote that TS-Q fixed with `ClampedText` / `clamp_rows` (`timeline.rs:532-700`), which shapes at the real paint width and is not cached.
2. **«Новый чат» lists two people as «Unknown».** The names come from the chat titles of the account's private chats (`new_chat.rs:141-147`), and a private chat's title is the server's `PartnerInfo.DisplayName` (`wire.rs:840-844`) which wins over the name the client looks up for the same person (`yandex_backend.rs:1251-1257`). No app code produces the string "Unknown" (R2), so the server sends it; the user lookup that the client already runs for exactly these partners (`yandex_backend.rs:252-263`) may know the real name, and is ignored. The archived `add-chat-members-and-creation` live check 5.3 saw it (two "Unknown" and two "Без названия") and called it "what the server sends".
3. **The reactors popover can cover the composer.** The popover is anchored where the context menu was and kept inside the *window* (`desktop.rs:441-443`, `snap_to_window_with_margin(px(8.))`; gpui's `Anchored` only knows the window, `anchored.rs:152-207`). The composer is inside the window, so a message near the bottom of the timeline puts the list over it. The archived `add-reaction-list` live check recorded it as a cosmetic finding (`research.md` Findings 4: "a popover anchored at a message near the bottom of the chat covers part of the composer").

## What Changes

- **Pin bar line (`message-pins`).** The bar's text line is painted with the existing `ClampedText` (one row, `fragment_lines(text, 1)`), so the cut and the ellipsis are decided at the paint width, on every frame and after every resize. The text handed to it is capped at 1000 **code points** first (a cost bound that holds for any text, a combining-mark flood included; backed off to a whole visible character, with `…` appended when the cap cut, so a capped text never looks whole; stated in the spec as an exception). The shown text is a prefix; the last word may lose characters to make room for `…` (that is `clamp_rows`'s contract, not a word boundary). The test-only `BAR_LINE` hook and `bar_line` go; a `cfg(test)` record of what `ClampedText` painted replaces them (design D1).
- **Names of private chats (`chat-list`, `chat-creation`).** For a private chat the partner's name from the user lookup wins; the name the server put on the chat entry is the fallback; «Без названия» stays the last one. The dialog needs no code of its own: its people carry the row's name (design D2). The lookup is already requested for these partners, so no new request is made.
- **Popover placement (`reaction-list`).** The popover stays anchored at the menu's place but is kept, vertically, inside the timeline area, between the header (and pin bar) and the composer, with the 8 px margin; a list taller than that area is capped and scrolls. Horizontally it stays inside the window as today (it may lie over the sidebar or the info panel; O5). gpui's `anchored()` knows only the window (its margin applies only after the box crosses the window edge), so a small `Placed` element with a pure, unit-tested `place` function replaces it for this overlay; the area is the bounds of the `timeline` element, recorded by a canvas, and a change of it re-renders the list (design D3). The context menu has the same anchoring and is **not** changed (non-goal; open question O3).
- A final gate in the VM and one read-only live check with screenshots confirm the three on the real account.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `message-pins`: two requirements added: the bar's line shows as much of the text as fits and ends with an ellipsis when it is longer; the cut follows the width at every moment (re-cut on resize), one row high.
- `chat-list`: two requirements added: the name of a private chat is the partner's looked-up name, then the server's chat-entry name, then «Без названия»; a chat has one name in the row, the header and the dialog.
- `chat-creation`: one requirement added: a person the dialog offers from a private chat carries the name the chat row shows and is not hidden by it.
- `reaction-list`: two requirements added: the list stays inside the timeline area (never over the header, the pin bar or the composer); it is placed at the menu's point, moves only as far as it must, is capped to the area and scrolls.

## Impact

- `crates/desktop/src/desktop.rs`: the pin bar block and `bar_line` / `BAR_LINE` (unit P); `reactors_view`, the timeline wrapper's area canvas and the new field (unit R).
- `crates/desktop/src/timeline.rs`: a `cfg(test)` record in `ClampedText::paint` (unit P). `fragment_lines` and `clamp_rows` are used as they are.
- `crates/desktop/src/yandex_backend.rs`: `summary()` name order and its tests (unit N).
- `crates/desktop/src/popover.rs` (new): `Placed` and the pure `place` (unit R); `crates/desktop/src/reactors.rs`: the list takes its maximum height from the caller instead of the constant alone (unit R); `main.rs` gets the module line.
- `crates/desktop/src/tests.rs`: one section per unit.
- **File overlaps with open work** (design D4, tasks.md "Precondition"): `add-cross-platform-support` (XP, branch `xp/d`, unmerged but **started**) owns `desktop.rs` (2.5), `timeline.rs` (2.4), `main.rs` and `tests.rs` (2.1, 2.4). Main-session decision: no handover; every implementation task of this change that touches one of those files **depends on the XP merge to `main`** (only XP's Linux tasks remain). Inside this change `tests.rs` and `desktop.rs` have one owner at a time: the units are serialised P, then N, then R (rule 1, no hunk exceptions).
- No wire change, no new request, no allowlist change, no model change (`ChatSummary` is untouched).

## Non-goals

- The other 22 `truncate()` sites of the desktop crate (research R1 counts 23 in all, the bar's among them) are not changed: only the pin bar was reported. Whether another one clips without an ellipsis is **not examined** [INFERENCE: those in flex rows with a definite width probably do not]; a read-only audit can answer it (Follow-ups).
- The context menu's own placement (`composer.rs:1096-1098`): same pattern, not reported, a spec of another capability (`message-editing`). Open question O3.
- Keeping the popover inside the timeline *horizontally* (design D3, O5): the reported defect is the composer; a 320 px list does not fit a timeline narrowed by the sidebar and the info panel in the smallest window.
- A deleted-account flag on `ChatSummary` and hiding people from the dialog (design D2 explains why hiding was rejected).
- The two people shown as «Без названия» are not special-cased: they follow the same name order and stay as they are if neither source has a name.
- Flipping the popover above the anchor (design D3, rejected: it would not stay "where the menu was").

## Follow-ups

- Audit of the other `truncate()` sites (23 in 8 files, counted in R1) for the first-measure defect, if any is seen to clip.
- The context menu inside the timeline area, with the same helper, if the live check 4.2 sees it cover the composer (open question O3).
- If the live check finds that the lookup also names the two people «Unknown», a new decision on labelling (O2); until then they stay as the server names them.

## Decisions on the Open Questions

1. **Fix the bar with the existing `ClampedText` or with gpui's `line_clamp(1)` + `text_ellipsis`?** Decision: `ClampedText` with one row. Why: it shapes at the real paint width on every frame and is not cached, so the first-measure defect cannot recur; it is already tested by TS-Q (`tests.rs:13850-13912`); gpui's clamp cuts by the width of all the text together and can show a text that needs one more row without any ellipsis (`timeline.rs:544-547`), which is why TS-Q wrote `ClampedText` (design D1, alternatives).
2. **Hide, label or resolve the two «Unknown» people?** Decision: resolve (the lookup name first), do not hide, do not special-case the string. Why: every offered person already has a private chat with the account (`new_chat.rs:141-147`), so choosing one opens that chat and creates nothing (`new_chat.rs:173-179`); hiding removes a working shortcut, and a filter on the literal "Unknown" is a symptom patch. The lookup is already loaded for these partners; whether it holds a better name for these two is checked live in 4.2 (design D2, O2).
3. **Flip above the anchor or clamp inside the timeline?** Decision: clamp (move up just enough, cap the height). Why: the spec says the list opens "anchored where the menu was"; a clamp keeps the list covering that point, a flip would not. `Anchored` cannot clamp to the timeline (its margin applies only after the window edge is crossed, `anchored.rs:193-207`), hence the small `Placed` element (design D3).
4. **One change or three?** Decision: one change, three independent units. Why: each is a few dozen lines with its own tests, one gate and one live session serve all three, and the three share files only through `tests.rs` and `desktop.rs`.
