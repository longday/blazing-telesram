# Research: static findings (2026-11-29, host, code reading only)

No cargo, VM or live account was used. Every line below is **[checked]** (read in the cited file at `main` `569341b`, or in the cited archived record) or **[INFERENCE]**. Live results go under "Live check" at the end (task 4.2).

## R1. The pin bar line is clipped without an ellipsis

| What | Where | Status |
|------|-------|--------|
| The bar line is `div().truncate().text_size(13).text_color(MUTED).child(bar_line(text))` inside the bar's column; `bar_line` wraps the text in a bare `StyledText` | `crates/desktop/src/desktop.rs:1718-1730`, `1971-1976` | checked |
| `truncate()` is `overflow_hidden` + `whitespace_nowrap` + `text_ellipsis` | `gpui-0.2.2/src/styled.rs:123-125` | checked |
| For `whitespace_nowrap` the wrap width is `None`; the truncation width is the known width or a *definite* available width, else `None`; and when a layout is already cached and `wrap_width` is `None`, **the cached size is returned whatever width is asked now** | `gpui-0.2.2/src/elements/text.rs:347-378` | checked |
| `truncate_line` (the only code that inserts the ellipsis) runs only with a truncation width | `text.rs:381-387` | checked |
| Probe in the real tree during 4.5: taffy measured the line first at `Definite(0px)` (with `min_w_0`), then `MinContent`, then `Definite(828px)`; without `min_w_0` the first call is `MinContent`. 4.5 dropped `min_w_0`, which fixed the bare "…" and **explicitly left** "a text longer than the bar is clipped at its edge without an ellipsis (gpui measures the line at `MinContent` first and keeps that)" | `openspec/changes/archive/2026-11-28-add-pins-and-importance-view/tasks.md` task 4.5, "Finding" and "Not changed" | checked (record) |
| So the root cause: the first measurement is `MinContent`, no truncation width, the full text is shaped and cached, the box is the bar's width, `overflow_hidden` clips the paint | the three rows above | checked for the mechanism; **[INFERENCE]** that this is the only way the user's report arises (not seen on screen in this task) |
| The existing tests do not pin the ellipsis: a text longer than the bar is only asserted to *start with* its own words | `crates/desktop/src/tests.rs:9148-9156` (`PIN_LONG`, `starts_with`) | checked |
| `BAR_LINE` (test-only thread-local with the `StyledText` layout) is the hook the 4.5 tests read | `desktop.rs:1978-1983`, `tests.rs:9085-9088` | checked |
| Reusable: `fragment_lines(text, max)` builds a `ClampedText`; `clamp_rows(window, text, style, width, max)` shapes at the given width, cuts at the end of the last row and shortens until the ellipsis fits, by whole graphemes; `ClampedText::request_layout` has no cache (it re-shapes at every offered width) and `paint` re-shapes at the real `bounds.size.width` | `timeline.rs:532-538`, `548-609`, `611-700` | checked |
| Test helper for it already exists (`clamped(cx, text, width, max)` at the test font, 15 px, glyph 9 px) | `tests.rs:13850-13861` | checked |
| Cost: the preview text is not length-capped anywhere on the way to the bar (`one_line` only flattens; `MessagePreview.text` comes from `preview_text`); `clamp_rows` shapes the whole text, and the bar is rebuilt every frame | `format.rs:275`, `chat-core/src/model.rs:320`, `timeline.rs:556-569` | checked; the size of a real preview is **[INFERENCE]** (a long message) |
| The other `truncate()` sites: 23 in 8 files (`desktop.rs` 6, `timeline.rs` 6, `new_chat.rs` 3, `info_panel.rs` 2, `user_card.rs` 2, `composer.rs` 2, `reactors.rs` 1, `search_results.rs` 1) | grep of `\.truncate\(\)` in `crates/desktop/src` | checked (count); whether any other clips without an ellipsis is **not examined** |
| Whether the layout hazard remains for `ClampedText` in the bar: its measure takes `known.width` or a definite available width and otherwise shapes unwrapped; if the *last* measure of a leaf that is not stretched were `MinContent`, the leaf would be as wide as the text and the paint would not cut. The TS-Q fragment (a flex column with `max_w(300)`) works live; the bar's column has no `max_w`. | `timeline.rs:637-661` | checked (code); **[INFERENCE]** that the bar's text div stretches to the bar width (the 4.5 test asserted `line == bar - 32` for the *div*, `tests.rs:9121-9125`); task 1.1 pins it with a test at both window sizes and makes the div `w_full` if the test shows otherwise |

## R2. «Unknown» in «Новый чат»

| What | Where | Status |
|------|-------|--------|
| The dialog's people: partners of the account's private chats, named by **the chat's title**; plus the members of the open info panel (named by the member record, «Без имени» without one); never the current user | `crates/desktop/src/new_chat.rs:126-162` (`candidates`) | checked |
| A private chat's title: `PartnerInfo.DisplayName`, else `PublicName`, else `ChatInfo.Name` | `crates/yandex-proto/src/wire.rs:840-844`, `434-437` | checked |
| `ChatSummary.title` is **`chat.title` first**, then the looked-up partner's `display_name`, then «Без названия» | `crates/desktop/src/yandex_backend.rs:1251-1257` | checked |
| The adapter already asks the user lookup (`get_users_data`) for **every partner of the list**, before it builds the summaries; a failed lookup leaves the fallbacks | `yandex_backend.rs:249-270` (`chat_list`), `1069-1085` (`Users::load`), `1098-1114` | checked |
| No app code makes the title "Unknown": every hit for `Unknown` in `crates/` is an error or notice variant (`CreateError::Unknown`, `ManageError::Unknown`, `Notice::Unknown`, `FrameError::UnknownType`), a doc comment ("Unknown dimensions") or a test JSON key; the Russian fallback for a missing author is «Неизвестный» (`timeline.rs:372`, `yandex_backend.rs:1580`, `format.rs:199`, `reactors.rs:22`) and for a missing title «Без названия» (`yandex_backend.rs:1181,1197,1257`); none of them is the English word | grep of `Unknown` / `Неизвестн` / `Без названия` in `crates/` | checked |
| The earlier live check saw it: "two cached private chats titled "Unknown" and two "Без названия" appear as separate candidates in the picker (the title is what the server sends...)" and "some shown as "Unknown" until named" | `openspec/changes/archive/2026-11-28-add-chat-members-and-creation/tasks.md` task 5.3 (observation a), `design.md` "App UI" | checked (record) |
| So the string is the server's `PartnerInfo.DisplayName` of those partners | the four rows above | checked for the path; **[INFERENCE]** for the string's origin (not read from a live reply in this task) |
| What kind of people they are is **not established**. The live user-lookup survey of 44 partners found 4 deleted accounts, 1 with employment removed, 1 external, 2 bots, 35 colleagues; every deleted account had a **non-blank** `display_name` and a blank `public_name` | `openspec/changes/archive/2026-11-29-add-user-profile-card/research-r1.md` Q7 | checked (record); that the two "Unknown" are among the deleted ones is **[INFERENCE]** |
| Whether the lookup's `display_name` for them is a real name, and whether it equals the chat entry's name for ordinary partners, is **unknown** | none | open (O2); answered by the live check 4.2 |
| Every offered partner of a private chat already has a private chat with the account, so choosing one opens that chat and sends nothing | `new_chat.rs:141-147` (candidates come from chats), `173-179` (`existing_chat`), spec `chat-creation` "Chat already exists" | checked |
| The user card says nothing is written to a deleted account: «Написать» is not offered for one | `openspec/specs/user-card/spec.md:99-105, 175` | checked |

## R3. The reactors popover over the composer

| What | Where | Status |
|------|-------|--------|
| The popover is a full-window `absolute` `occlude` overlay (outside click closes) with `anchored().position(popover.position).snap_to_window_with_margin(px(8.))` and the list inside | `crates/desktop/src/desktop.rs:419-452` | checked |
| It is a child of the root div **after** the pane (so it paints over the composer; this is the layering, not a z-order bug): `.child(pane)` at 2113, `.children(reactors)` at 2122 | `desktop.rs:2071-2084`, `2112-2122` | checked |
| `position` is the point the message menu opened at | `desktop/composer.rs:737`, `desktop.rs:370-389` | checked |
| gpui's `Anchored` limits are the **window** (`window.viewport_size()`); the default fit mode switches the anchor corner only when the window edge is crossed; `SnapToWindowWithMargin` shifts a box **only once it has crossed the window edge** (`if desired.bottom() > limits.bottom() { y -= desired.bottom() - limits.bottom() + edges.bottom }`), so a margin larger than the gap to the window edge changes nothing for a box that ends inside the window; there is no parameter for another limit rectangle | `gpui-0.2.2/src/elements/anchored.rs:152-207` | checked |
| The list is at most 420 px (`MAX_HEIGHT`), 320 px wide, and scrolls inside; nothing in it knows the timeline | `crates/desktop/src/reactors.rs:17-19, 367-371`, `354-364` | checked |
| The composer is a sibling below the timeline in the chat pane column; it is at least 55 px high (36 px send button + 2 × 9 px padding + 1 px border), taller with a reply or edit bar | `desktop.rs:1925-1926`, `desktop/composer.rs:22, 903-953` | checked |
| The timeline element is `div().debug_selector("timeline").relative().size_full()` inside `div().flex_1().min_h_0()`: its bounds are exactly the area between the header or pin bar and the composer; the same element already holds `canvas` probes that run in prepaint | `desktop.rs:1758-1783, 1925` | checked |
| Window minimum is 850 × 560; with the header (56), a pin bar (about 50) and the smallest composer (55) the timeline area is about 400 px, **less than** the 420 px cap plus margins, so a long list cannot fit and must be capped | `main.rs:213`, the two rows above | checked (numbers from the code); the bar height is an estimate **[INFERENCE]** |
| The observation: "a popover anchored at a message near the bottom of the chat covers part of the composer; it stays inside the window and scrolls" | `openspec/changes/archive/2026-11-28-add-reaction-list/research.md` Findings 4 | checked (record) |
| The context menu uses the same anchoring (`position(menu.position)` + `snap_to_window_with_margin(px(8.))`, 220 px wide) | `desktop/composer.rs:1089-1119` | checked; whether it covers the composer is **not observed** |
| Existing tests that the fix must keep green: the list is drawn **exactly** at the given anchor `(300, 200)`; it covers the point the menu opened at; Escape, an outside click (header) and a click inside behave as before | `tests.rs:7650-7676, 7679-7689, 7692-7720` | checked |

## Gate (task 4.1, 2026-11-29)

Integration branch `integ/fix-ui-nits` at `8c81623` (units P `8762361`, N `f6f4450`, R `8c81623` merged `--no-ff`; the branch was cut from `main` `50b6db7`, and `main` has since moved only in `DEPENDENCIES.md`). Run by the Integrator in the Tart VMs from a copy of the tree (`--locked`; macOS `bt-vm` also `--offline`; `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_INCREMENTAL=0`), full output of each command in a file in the VM, totals read from the file.

| Command | macOS `bt-vm` | Linux `bt-vm-linux` (`TMPDIR` on tmpfs) |
|---------|---------------|------------------------------------------|
| `cargo fmt --all --check` | exit 0 | not run (the same source) |
| `cargo build --workspace --all-targets` | exit 0, 0 warnings | exit 0, 0 warnings |
| `cargo test --workspace` | exit 0; blazing-telesram 1068, chat-core 373, bt-platform 9, yandex-proto lib 238, bt-probe 69, `probe_write_guard` 10, `wire_fixtures` 24; 0 failed | exit 0; 1065 (1 ignored), 373, 12, 238, 69, 10, 24; 0 failed |
| `cargo clippy --workspace --all-targets` | exit 0, 9 warnings | exit 0, 9 warnings |
| `cargo xwin check --workspace --all-targets --locked --keep-going --target x86_64-pc-windows-msvc` | exit 0, 0 warnings | not applicable |
| `openspec validate --all --strict` (host) | 27 passed, 0 failed (25 specs + 2 changes: this one and `add-cross-platform-support`) | |

- Clippy: the 9 warnings are exactly the baseline, at the same places as on `main`: `wire.rs` 231 and 336, `xiva.rs:127`, `client.rs` 72, 195 and 4984, `ws.rs:130`, `yandex_backend.rs:390`, `tests.rs:625`. None lies in a hunk of this change (the change's hunks in `yandex_backend.rs` start at line 1251, in `tests.rs` at 6439), so none is new and none is in a line this change touched.
- No `allow(` is added by `git diff main..integ/fix-ui-nits -- '*.rs'` (read: `grep` for added lines with `allow(`, none).
- `BAR_LINE` and `bar_line(` no longer occur in `crates/desktop/src`; `AnchoredFitMode` does not occur, and `snap_to_window_with_margin` occurs only in `desktop/composer.rs` (the message menu, not touched by this change, design D3).

## Live check

(task 4.2 appends its results here)
