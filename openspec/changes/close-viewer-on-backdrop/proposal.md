# Proposal

## Why

The user asked (2026-11-30): "the media viewer must close not only by the Close button but also by a click on the free space, on the overlay". Today the image viewer closes by exactly two things: the «Закрыть» button (`viewer.rs:266-268`) and Escape (`desktop/composer.rs:650-651`, `dismiss`). The overlay is a full-window layer (`viewer.rs:242-250`: `absolute`, `size_full`, `occlude`, a dim `rgba(0x000000dd)` background) whose three bands (top bar, picture band, download line) hold the picture and a few controls; every other pixel of it is dead: a click on the dim space does nothing, and (because of `occlude`) does not reach the chat either. A click outside the picture is the ordinary way to leave a picture viewer.

## What Changes

- **A click on the free space of the viewer closes it.** The free space is everything in the overlay except the picture box and the interactive controls (the «Закрыть» button, the previous and next arrows, the Download / Cancel / Retry action and the reveal action). The position label and the status text count as free space (their boxes fill the bars, design D1). A click is a left-button press and release **both** over the free space (design D2): a press on the picture or on a control and a release on the free space, or the reverse, does nothing. A click that is a second or later click of a quick series (`click_count > 1`) is ignored, so the double-click that opened the viewer cannot close it again (design D3).
- **Implementation (design D2, small):** the picture box and each control get `.occlude()`, and `render` adds one click layer, `div().id("viewer-backdrop").absolute().size_full().on_click(..)`, as the first child of the overlay (behind the bands); its handler calls the existing `Desktop::close_viewer`. (`on_click` needs an `.id()`, which would turn the overlay root into a `Stateful<Div>` and break `viewer_view -> Option<Div>`; the child layer keeps `render -> Div` and `desktop.rs` untouched, design D2(b).) gpui hands the layer a click only when press and release both had it, and no occluding child, under the pointer (`gpui-0.2.2/src/elements/div.rs:2134-2247`, `window.rs:775-797`). No change to `desktop.rs`, `composer.rs` or `main.rs`; Escape, the close button, the arrow keys and `sync_viewer` stay as they are.
- **Scope: images only.** The viewer shows nothing else: `open_viewer` ignores a message with no picture (`desktop.rs:1007`, `MessageBody::gallery_items` is empty for `File`, `Voice`, `Video`, `Text`, `model.rs:298-317`). A voice message plays inside its bubble and a video is opened by the system player (`PlayerEvent::OpenExternal`, `player.rs:145`); neither has an overlay to close.
- Tests (red first): a click on each kind of free space closes the viewer; a click on the picture, on each control (also the inert ones) and the mixed press and release gestures keep it open; the opening click does not close it; a series click does not close it. The log view, the profile, the user card and the new chat dialog are **not** changed (Non-goals).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `message-history`: the requirement "Image viewer" is modified (its close sentence names the third way and its scenarios keep the three that exist); three requirements are added: a click on the viewer's free space closes it (what is free); only a whole left click closes it (press and release, the right button); a click series does not close it and nothing reaches the chat.

## Impact

- `crates/desktop/src/viewer.rs`: `render` (the `viewer-backdrop` click layer as the first child; `.occlude()` on the picture box, the «Закрыть» button and the two action buttons, enabled or inert; still returns `Div`) and `arrow` (`.occlude()` on both arrows, enabled or inert); nothing else in the file.
- `crates/desktop/src/tests.rs`: one new section appended at the tail, `// ---- close the viewer on its free space (VC 1.1) ----`.
- **File overlaps with open work** (design D6, tasks.md "Ordering and ownership"): `viewer.rs` is held by no open change (XP's 2.4 is on `main`); `tests.rs` is held by **MENU** `move-create-actions-to-menu` (units M, 1.3 and C 3.3). Proposed slot: VC 1.1 starts **after MENU 1.6** (unit M on `main`) and **before MENU 1.3**, holds `viewer.rs` and `tests.rs` until it is merged into `main`, and releases them; MENU 1.3 and 3.3 start after VC's merge (rules 1 and 6). VC touches no other file of MENU (`desktop.rs`, `composer.rs`, `new_chat.rs`, `info_panel.rs`).
- No wire change, no request, no model or store change, no allowlist change, no new dependency.

## Non-goals

- Closing the other full-window layers (log view, profile, user card, new chat dialog, sign-out confirmation) by a click on their space: not asked; they differ (a dialog's click-away can lose typed input). Open question O3.
- Swipe, scroll-wheel or touch gestures; a pointer cursor or hover style on the free space (the free space gets no visual change, design D5).
- Video and voice: no overlay exists for them; "does it apply" is answered "not applicable" (above and design D4). If a future change adds an in-app video overlay it adopts this rule.
- A movement threshold (a press and a release far apart on the free space still close it): nothing in the viewer can be dragged or selected.

## Decisions on the Open Questions

1. **Is the position label (and the status text) free space?** Decision: yes. Why: the label's box is `flex_1` and fills the whole top bar except the Close button (`viewer.rs:259-264`), and the status text sits in the middle of the bottom bar; excluding them would make the two bars mostly dead, which is the defect. A click on a text that does nothing else closing the viewer is the common lightbox behaviour. Alternative (O1): keep the labels inert.
2. **Does an inert control (the dimmed arrow at an end, the Download action offline) close the viewer?** Decision: no. Why: the user aimed at a control; closing on a click that hit a button, whether or not it can act, is the surprise to avoid. All of them get `.occlude()` for that reason.
3. **Press or release?** Decision: on a complete click (release), with the press also on the free space. Why: closing on the press would drop the overlay under the pointer before the release, which then lands on the chat; the release-based click is the gpui and platform convention and gives the "press on the picture, drag out, release" cancel for free (design D2).
4. **What stops the opening click closing the viewer?** Decision: nothing is needed for the opening click itself (the viewer is opened on the *release* of the grid cell's click, `timeline.rs:1043-1046`, so the overlay never saw its press); a second click of a quick series (a double-click on a thumbnail) is ignored by `click_count > 1`. A test pins both.

## Open Questions

- **O1.** Should the position label and the status text be inert (design D1, Decision 1)? Default chosen: free (close).
- **O2.** Is ignoring a click with `click_count > 1` wanted? Cost: a deliberate click on the free space within the system's double-click time after another click on it is ignored once. Alternative: no filter, a double-click on a thumbnail then flashes the viewer open and shut when the second click lands on the free space. Default chosen: filter.
- **O3.** Should the other full-window layers close on a click on their free space too (consistency)? Not done here; each is its own decision.
