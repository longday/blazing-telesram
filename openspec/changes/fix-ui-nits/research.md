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

Task 4.2, 2026-11-29 (agent `NitsLive`), VM `bt-vm`, the live slot, **reads only, no account write**. Builds (release, `--locked --offline`, own directory `~/bt/src-NitsLive`, removed afterwards): **after** = `integ/fix-ui-nits` `04b79a9` (worktree clean); **before** = `main` `4cf97b2` (its `crates/` are the integration branch's base: `main` moved only in `DEPENDENCIES.md`). Both apps ran with `BT_WRITE_ONLY_CHAT=00000000-0000-0000-0000-000000000000` (matches no chat) and `BT_LOG=debug`. No name, text or id is written here; counts and shapes only. Screenshots were viewed and deleted at once; **none is kept, so no path is reported**. Every claim is **[observed]** (live, this run) or **[INFERENCE]**.

**Write guard (all three checks together) [observed].** The log of the UI session (329 lines): 3 `read marker failed` and 3 `write blocked by BT_WRITE_ONLY_CHAT` (three read-marker attempts, each refused by the guard, as expected; a refused read marker is not a send); the socket requests were `history` 25, `list_reactions` 3 (the three popover openings, a read), `whoami` 1; no other request method, so no message, reaction, pin, edit, create or delete was sent. The two earlier runs and the cache runs opened no chat.

### (a) Pin bar [observed]

- A group chat whose pinned preview is 82 characters (a link; the author prefix «Вы: » comes first): at the **minimum window (850 × 560)** the bar's second line ends with `…` (zoomed crop checked); in the **same open chat, window enlarged to 1400 wide**, the whole text is shown, no `…` (the cut is re-made at the width after a live resize).
- A private chat whose pinned text is a short link (about 40 characters): shown whole at the minimum width and at the large one, no `…`.
- The bar's height is the same in all four cases: the label and the text line stand at the same y and the timeline starts at the same y (compared on the screenshots, 54 px band under the header) [observed by eye on the screenshots, not measured in code].
- Not observed: a pinned text that does not fit even the largest window (none found; the unit tests carry that). 9 of the 117 chats have a pin; 2 were opened (the others have no cached preview; not needed).

### (b) «Новый чат» and the D2 mass-rename risk gate [observed unless marked]

Method: the chat list is cached in `.runtime/cache/<account>.sqlite` (`chats`, one JSON per chat) and **replaced by every chat-list load**. To be sure a name came from the run and not from an old cache, the titles of all 44 private chats were overwritten with a dummy value before each run (a local file, not the account), the build was run, and the cache read back: **0 dummy titles left in both runs**, so both builds wrote fresh titles. The two caches were then compared by chat id.

| Measure | Value |
|---------|-------|
| Chats in the list (both builds), ids only in one | 117, 0 |
| Private chats | 44 |
| **Private chats renamed, before (main) → after (integ)** | **0 of 44 (0 %)** |
| Non-private chats renamed | 0 of 73 |
| Fields other than title / last message / unread that differ in a private chat | 0 |
| The self chat («Избранное»; the id's two halves are equal) | 1, **name unchanged** |
| Bots (private chats whose partner's user record carries `is_robot`) | 2, **names unchanged** (both named, both resolved by the lookup) |
| Other classes (record keys, shapes only) | 4 deleted accounts (`account_deleted` and `employee_info.deleted`), 1 employment removed, the rest ordinary; every one unchanged |

**D2 verdict: the risk does not materialise. 0 of 44 private chats (0 %) changed name, the self chat and both bots included, so N passes the gate and does not have to be split (4.3 step 1 does not apply).**

How many were decided by the registry: the app's lookup ran as 9 `get_users_data` calls (the same in both builds, one `404` with an empty body in third place; checked from the debug log of every run) and its replies (read at `trace` level into a VM file, only booleans taken out) contained **41 of the 44 partners**; 3 partners are in no reply (the `404` chunk, which `absorb_users` drops whole): one of them is a named chat, two are the «Без названия» rows below. So the rule had a registry name to choose for 41 chats and for every one of them the registry name equals the name the server put on the chat entry; the 3 fall back to the entry as before [observed for the 41/3 split and the equality; the cause of the `404` is **not examined**, a pre-existing behaviour of the lookup].

**The dialog [observed], after build, window of 1180 wide:** 2 people named «Unknown» (they are the first rows) and 2 named «Без названия» (adjacent rows, sorted by name); nothing else is unnamed. **The expectation "0 «Unknown» if the lookup names them" is not met.** Why (from the lookup's own reply, booleans): the four unnamed-looking people are the **4 deleted accounts**, and for all four the registry's `display_name` is the literal string `Unknown` (non-blank; the employee record's name is not); the two «Unknown» rows are therefore named «Unknown» by **both** sources, and the two «Без названия» rows are deleted accounts whose lookup chunk answered `404`, so they have only the entry (which has no name). `bt-probe user-keys` on those four: `account_deleted` and `employee_info.deleted` present, `is_robot` absent; one more partner (not unnamed) has `employee_info.deleted` only.

**O2 answered: no. The lookup does not name the two «Unknown» people better than the server; it says «Unknown» too, so N changes nothing visible for them on this account (and nothing for any other of the 44 chats).** Main-session decision needed (proposal, Follow-ups): leave them, or a label (a new change). N is harmless (0 renames) and its tests pin the rule; whether to keep a rule that changes no name on the one real account is the main session's call, the gate for it is passed.

### (c) Reactors popover [observed]

- **Bottom message (1400 × 794 window).** A private chat's last message (one reaction) right above the composer: «Кто отреагировал» opened from the click point, which is near the bottom. The list (one row) ended about 10 px above the composer's top edge (the timeline's bottom minus the 8 px margin, as designed), did not touch the composer or the header, and was shifted up from the click point to do that.
- **Long list.** A group message with 12 reactors: at the large window the list was about 420 px high (the cap), its top below the header, its bottom about 8 px above the composer; the 8th row was cut at the bottom edge and a wheel scroll inside the list moved it to the last row (12 rows): it scrolls. At the **minimum window (850 × 560)** the same message: the list was again about 420 px, top below the header (118 px band), bottom about 8 px above the composer, x inside the window and inside the timeline; the 8th row cut, so it scrolls.
- A click on the composer closed the list (large window). Not run live: a click on the sidebar (the unit test covers it).
- Not observed: the minimum window **with a pin bar and a long list** (no message with a long reactor list in a chat that has a pin; the pinned group's message has 2 reactors); the unit test (b) covers it.
- **O3 (the context menu): observed to cover the composer.** The same bottom message at the large window: the message menu (emoji row plus four entries, about 182 px) started at the click point shifted up only as far as the window edge needs and ended at about y 815, over the composer's top part (composer top about 770). At the minimum window with the message mid-timeline the menu lay clear above the composer. So the menu has the same defect as the list had, when opened on a bottom message; it stays out of this change (non-goal) and is the follow-up of O3.
- O5 (horizontal): in both windows the list lay inside the timeline (it moved left of the click point when the window edge required it); the list over the sidebar or the info panel was not seen.

### Left in the VM

`~/bt/src-NitsLive`, the two binaries, the cache copies and the scratch files were removed; no screenshot is left on the VM or the host. The VM's `.runtime` cache now holds the after build's chat list (equal to the before one) and the logs of the four runs of this task stay in `.runtime/logs` (the registry reply bodies of the `trace` run were deleted with its log).

## Open questions O1 to O5, answered (task 4.3, 2026-11-30)

- **O1** (is the pin bar's clip seen only when the text is longer than the bar?): yes. Unit P's red test (a) failed on the missing ellipsis and passes now; live 4.2(a): a long line ends with `…` at the minimum window and is whole at the large one, the bar's height unchanged. The `w_full` / fallback of D1 was not needed.
- **O2** (does the lookup name the two «Unknown» people better?): **no.** The lookup's `display_name` for those deleted accounts is the literal «Unknown» too; the rule changes no visible name on the real account (0 of 44 private chats renamed, the self chat and both bots unchanged). The specs do not promise their removal. A label for deleted accounts in the chat list and the dialog is a candidate follow-up change (DEPENDENCIES.md), not started, awaiting the user.
- **O3** (should the context menu get the same limits?): **yes, it needs it.** Live 4.2(c): the message menu on a bottom message at the large window covered the composer's top part. Out of this change (non-goal, `message-editing`); follow-up proposal, not started.
- **O4** (the 1000 code point cap): unchanged, a cost bound chosen by judgement; correctness does not depend on it.
- **O5** (keep the list inside the timeline horizontally): not done; in both live windows the list lay inside the timeline, the list over the sidebar or the info panel was not seen. No follow-up needed unless it is reported.
