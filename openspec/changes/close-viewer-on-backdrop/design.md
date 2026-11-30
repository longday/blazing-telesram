# Design

## Context

The image viewer (`crates/desktop/src/viewer.rs`) is one element tree rebuilt from the store on every render (`Desktop::viewer_view`, `desktop.rs:1067-1078`): a root `div` (`viewer.rs:242-250`: `absolute`, `size_full`, `occlude`, dim background) with three bands as children: the top bar (`:251-270`, a `flex_1` position label and the «Закрыть» button), the picture band (`:271-287`: previous arrow, the picture box, next arrow, `p(16)`, centred) and the download line (`:288-322`: an optional status text, an optional reveal button, the action button). It closes by the button and by Escape (`dismiss`, `composer.rs:650`). The root has no mouse handler. Evidence is cited by file and line; gpui is pinned `=0.2.2` (crates.io, not patchable), so the fix lives in the app. Nothing here was run: the gpui facts are read from its source (marked **[read, not run]**) and the first red test is what turns them into observations.

## Goals / Non-Goals

Goals: a click on the free space closes the viewer, and nothing that a user aims at the picture or a control does. No change outside `viewer.rs` and one test section.

Non-goals: see `proposal.md` (other overlays, gestures, hover style, video and voice).

## Decisions

### D1. What counts as free space

**Keep the viewer open** (a click does what it did): the **picture box** (`viewer-image`, the placeholder and the loaded image alike, also the letterbox the `Contain` fit leaves inside the box: the box is the unit, not the pixels of the image), and **every control, enabled or inert**: «Закрыть» (it closes anyway), the previous and next arrows (a dimmed arrow at an end and the arrow of a single image does not exist), the Download / Cancel / Retry / Download again action (`viewer-download`, also disabled offline) and the reveal button (`viewer-reveal`).

**Close:** everything else in the overlay: the dim space around the picture, the arrows' column outside the buttons themselves, the gaps between arrow and picture, the three bands' empty parts, **the position label and the status text**.

Why the labels are free: the position label's box is `flex_1` and fills the top bar from the left edge to the Close button (`viewer.rs:259-264`), the status text is centred in the bottom bar; if they kept the viewer open the two bars would be dead zones and "click on the free space" would not be true to what the user sees. A passive text that does nothing is not something a user aims a click at. Why inert controls keep it open: the user aimed at a button; "a click on a dimmed Next closes the viewer" is the surprise to avoid. (Open questions O1 and the Decisions of the proposal.)

### D2. How: `.occlude()` on the kept elements, one `on_click` on the root

gpui's click is "a left press and a left release on the same element": the element records the press in its bubble-phase `MouseDownEvent` listener only if its hitbox `is_hovered`, and fires its click handlers on the release only if the recorded press exists and the hitbox is `is_hovered` at the release (capture phase clears a press whose release is elsewhere without firing) (`gpui-0.2.2/src/elements/div.rs:2134-2147`, `2212-2247`) **[read, not run]**. `Hitbox::is_hovered` is false when a hitbox in front of it has `HitboxBehavior::BlockMouse`, i.e. `.occlude()`, and the hit test stops at the first such hitbox from the front (`window.rs:553-555`, `775-797`) **[read, not run]**. Therefore:

- **Chosen.** The root gets `.on_click(cx.listener(|this, event, _, cx| ...))` that closes the viewer; the picture box, «Закрыть», both arrows (both branches of `arrow`), the action button (both branches) and the reveal button get `.occlude()`. Over the picture or a control the root is not hovered, so it neither records a press nor fires a click there. Press on a control and release on the free space: no press recorded at the root, no click. Press on the free space and release on a control: the root's capture-phase handler sees the root not hovered and drops the press, no click. Both halves of "press and release both on the free space" come from the framework, with no state of ours and no geometry. A control's own click is unchanged (it is still the front-most hitbox there).
- **The handler.** It runs only for a mouse click (`ClickEvent::Mouse`; the root is not focusable, so no keyboard click reaches it, and the handler matches the variant anyway) with `click_count() == 1` (D3) and calls the existing `Desktop::close_viewer(cx)`. Only the left button produces a gpui click (the press is recorded for `MouseButton::Left` only, `div.rs:2139`), so a right or middle click does nothing. Closing is the same path Escape and the button take: `viewer = None`, `place_focus` gives the focus back to the composer on the next render (`desktop.rs:307-322`).
- **The chat beneath gets nothing.** The root keeps its own `occlude()`; the chat's elements are not hovered while the overlay is up, so neither the press nor the release reaches them, and after the close the next frame has no memory of the gesture (the elements beneath recorded no press).
- **No movement threshold.** A press and a release at different points of the free space close it: nothing in the viewer can be dragged or selected, and gpui's click does not look at the distance.
- **Alternatives rejected.** (a) *Close on the press* (`on_mouse_down`): the overlay is gone before the release, which then lands on the chat; and the "press on the picture, change my mind, release outside" cancel would be lost. (b) *A separate full-window backdrop layer behind the bands:* the bands are `Normal` hitboxes and do not block it, so every control would still need `.occlude()` or `stop_propagation`; it adds a layer for nothing. (c) *`stop_propagation` in `on_mouse_down` and `on_mouse_up` of every kept element:* works as well, is twice the code and leaves a stale `captured_mouse_down` closure value until the next frame (`div.rs:2213`); it is the **fallback** if the first red test shows `.occlude()` does not behave as read (for example if the test window's hit test differs). (d) *Hit-testing the click position against `viewer-image` and the controls' bounds:* the geometry is already known to gpui; a second copy would drift (the picture box depends on the window size).

### D3. The click that opened the viewer, and a click series

- The viewer opens on the **release** of the thumbnail's click (`timeline.rs:1043-1049`, `on_click`, then `Desktop::open_viewer`). The overlay does not exist when the press happens, so it records no press, so the opening release cannot be a click on the root. Nothing needs to be done; a test pins it (a click on a thumbnail opens the viewer and the viewer is still open after the next frame).
- The realistic variant is a **double-click** on a thumbnail: the second press and release land on whatever the freshly drawn overlay has at that point; the thumbnail sits in the timeline, which is usually not under the picture, so it is often the free space, and the viewer would flash open and shut. A second or later click of a series carries `click_count >= 2` (gpui takes it from the platform; the release repeats the press's count, `interactive.rs:256-259`), so the root ignores a click whose `click_count()` is not 1. Cost: a deliberate click on the free space within the system's double-click time of another click on it is ignored once; the user clicks again (O2).
- No timer after opening, no "armed" flag: a timer would be a hidden state and a flaky test.

### D4. Video and voice

Not applicable. The viewer is a viewer of **pictures**: `open_viewer` returns without opening when `gallery_of` has no item at the index (`desktop.rs:1007`) and `MessageBody::gallery_items` is non-empty only for `Image` and `Gallery` (`model.rs:298-317`); `the_viewer_ignores_what_it_cannot_show` (`tests.rs:3776`) pins that a text message is ignored. A voice message plays inside its bubble through `Player` (no overlay); a video card hands its playback copy to the system (`PlayerEvent::OpenExternal`, `player.rs:145`, `main.rs`'s `cx.open_with_system`). Neither has a full-window layer, so there is nothing to close. The spec requirement is worded for the *image* viewer; if a future change adds an overlay for video it takes this requirement over by name.

### D5. No visual change

The free space gets no hover style and no pointer cursor: the dim overlay already reads as "outside", the cursor over it stays the default arrow, and adding a cursor would be a second affordance to keep in step with the controls' `cursor_pointer`. If the user wants the hint it is a one-line follow-up (`.cursor_pointer()` on the root would also give the controls the root's cursor unless they keep theirs: a hitbox-order question, not examined).

### D6. Files and ordering

- `crates/desktop/src/viewer.rs` (D2's `.occlude()` calls, the root's `on_click`, and nothing else; `render` and `arrow` only). No open change lists it (checked 2026-11-30: `rg "viewer"` over `openspec/changes/`; XP 2.4's hunk is on `main`).
- `crates/desktop/src/tests.rs`: one section appended at the tail. It cannot go elsewhere: the harness (`harness`, `open_viewer`, `viewer_at`, `click`, `bounds`, `four_pictures`) is private to that module, so a new test file would need a `mod` line in `tests.rs` anyway, which is the same ownership.
- **Not touched:** `desktop.rs` (`close_viewer` exists and is `pub(crate)`; `viewer.rs` calls it through `cx.listener`), `desktop/composer.rs` (Escape stays), `main.rs`, `chat-core`, `yandex-proto`.
- **Ownership against MENU** (DEPENDENCIES rule 1, no hunk exceptions): MENU's unit M holds `tests.rs` until `integ/move-create-actions-to-menu` is merged into `main` (1.6); MENU 1.3 (Escape closes the menu) holds `composer.rs` and `tests.rs`; MENU 3.3 holds `new_chat.rs`, `desktop.rs`, `tests.rs`. VC needs only `tests.rs` of those. Proposed order: **MENU 1.6, then VC 1.1 and its gate and live check, merged to `main`, then MENU 1.3, then 3.3** (3.3 is anyway gated on the user's approval of 2.2). Rule 6 applies: a task that has not started locks nothing, so if 1.3 starts first, VC waits for 1.3's merge; both are a few hours of work. VC is one small unit on its own branch `vc/viewer` cut from `main` after 1.6, merged `--no-ff` after its gate and live check; no integration branch.

### D7. Tests (red first; the section is in `tests.rs`, the harness is the viewer section's)

Harness: `harness`, `open_with`, `four_pictures` (a four-picture gallery, so both arrows exist), `open_viewer`, `viewer_at`, `blocked`, `bounds`, `click`, and raw `cx.simulate_event` with `MouseDownEvent` / `MouseUpEvent` for the gestures. Points are computed from `bounds(cx, "viewer")`, `"viewer-image"` and the controls, never hard-coded. A small picture is used so the picture band has free space above and below it.

1. **Red: a click on each free place closes it.** For each of: the dim space left of the picture band (`overlay.left + 8`, the band's middle), the gap between `viewer-prev` and `viewer-image`, the band above the picture box (picture top minus 8, picture centre x), the band below it, the empty part of the top bar (the label's box, left of the centre), the empty part of the bottom bar, **the position label itself** (`viewer-pos-1-4`), and the status text when a download runs (`viewer-status`): reopen, click there, assert `viewer_at == None`, `blocked == false`. **Red today:** the viewer stays open.
2. **Pin (green from the start, guards over-closing): a click on the picture, on `viewer-next`, on `viewer-prev` (also dimmed at index 0: the index stays 0 and the viewer stays), on `viewer-download` (the `Download` command is sent once and the viewer stays), on `viewer-download` offline (disabled: nothing is sent, the viewer stays), on `viewer-reveal` (the REV harness state at `tests.rs:9157-9207`)** all keep the viewer open; «Закрыть» still closes it.
3. **Pin: the gestures.** Press on the picture and release on the free space, press on `viewer-download` and release on the free space (no download starts), press on the free space and release on the picture, press on the free space and release on a control: the viewer stays open each time (this is the test that decides D2: if one of these closes it, the `.occlude()` reading is wrong and the fallback of D2(c) is used). Press on the free space and release on a *different* free point: closes.
4. **Pin: the opening click.** Click a grid cell in the timeline (`CELLS[2]` and `msg!(1, "image")`, as `clicking_a_cell_or_the_single_image_opens_the_viewer_at_it`, `tests.rs:4374`, does): the viewer is open, and after `run_until_parked` it is still open. A click series: with the viewer open, a `MouseDownEvent` and a `MouseUpEvent` with `click_count: 2` on the free space leave it open; the next ordinary click there closes it.
5. **Pin: other buttons.** A right-button press and release on the free space leaves it open (`simulate_mouse_down`/`up` with `MouseButton::Right`, as `tests.rs:1809-1810`).
6. **Pin: nothing reaches the chat.** Over a chat with a text message behind the free point: after the closing click no `Command` was sent (`h.commands()` empty), no message mode started, and `viewer_at == None` and `blocked == false` as in the Escape test (`tests.rs:3826-3837`).
7. **Existing tests unchanged:** `escape_and_the_close_control_close_the_viewer`, `the_arrow_controls_step_through_the_pictures`, `the_viewer_fits_the_smallest_window` (it reads the controls' bounds; `.occlude()` changes no layout).

Only 1 is red on today's code (the rest assert what already holds, plus the new `click_count` rule once it exists), and says so in the commit.

## Risks

- **`.occlude()` is read, not run.** If the test window's hit test or the real window's differs from the source reading (a child `img` inside the occluding picture box, a disabled button), the gestures test 3 fails and D2(c) is the fallback. The live check (tasks 2.1) repeats the gestures on the real window, because simulated events skip the platform's click counting and its hit test.
- **`click_count` on the platform.** macOS reports `clickCount` from the system; the Linux and Windows backends compute it themselves. A platform that reports 1 for the second click of a double-click would let the viewer flash shut (cosmetic, the old behaviour is unchanged otherwise). The live check on macOS covers macOS only; XP's other platforms are not re-checked (Windows is "compiled, not run").
- **A click on the status text during a download closes the viewer.** The download continues (it is the store's, not the viewer's) and the card shows the progress; accepted (D1).

## Open Questions

O1 to O3 are in `proposal.md`.
