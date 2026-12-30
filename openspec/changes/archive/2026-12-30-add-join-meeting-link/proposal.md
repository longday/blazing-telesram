# Proposal

## Why

Issue #48 «Telemost calls and meetings» names, as a first slice, «opening a meeting link in the browser». The decision record of `add-user-card-actions` task 5.5 (`research-calls.md` "Decision", main session 2026-12-01) chose **option B for joining only**: when a chat has a meeting running, the user can join it in the system browser. **Starting a call is not built**: `create_personal_meeting` rings the other person and is a write the app never makes; native media (option C) is rejected.

Today the app says nothing about a running meeting: a colleague starts a group call in a chat and the user, who works in this app, has no sign of it except the call lines that `add-call-events` shows after the call has ended. The web client shows a bar with «Присоединиться» while the meeting runs.

## What Changes

- **Research (static, then live, reads only).** How the web client builds the join target from a `MeetingInfo`; what the account's chat entry holds while a meeting runs (the id, the status values, whether it updates when the meeting ends). The change goes ahead only if the research determines the link (the closing task 0.3 is a go / no-go).
- **Read** the running meeting of a chat from the chat entry's `MeetingInfo` (the id and nothing else); held in memory only.
- **Show** a thin bar under the chat header while the chat's meeting is running: «Идёт групповой звонок» with the button «Присоединиться» and the line «Откроется в браузере».
- **Open** the meeting in the system browser when the button is chosen: one `https` link, the address the server gives, checked against two fixed Telemost addresses. **The app sends nothing to the server, rings nobody, starts nothing and uses no microphone or camera**: the browser page asks for those by itself.

## Capabilities

### New Capabilities

- `meeting-join`: the active-meeting bar, the hand-off of the meeting to the system browser, and the limits on what the app builds, sends and logs.

### Modified Capabilities

None.

## Impact

- `crates/yandex-proto`: `wire.rs` (the chat entry's `MeetingInfo`: the id and the status), `tests/wire_fixtures.rs` and a sanitised live fixture, `bin/bt-probe.rs` (`meeting-info`, task 1.1).
- `crates/chat-core`: `model.rs` (`ChatSummary.meeting`, not serialised; `MeetingLink` with its parser), `client.rs` (the running meetings, put on every summary sent out).
- `crates/desktop`: `yandex_backend.rs` (the mapping), `desktop.rs` (the bar), tests.
- **No new request, no allow-list change, no write**: the app only reads the chat list it already reads. The only live tasks are reads and a user's own browser check.
- **File overlaps** (tasks «Precondition»): `wire.rs`, `model.rs`, `yandex_backend.rs`, `desktop.rs`, `main.rs` (one module line), `tests.rs` are held or edited by other open changes, and `add-call-events` extends `wire.rs`, `model.rs`, `yandex_backend.rs`, `tests.rs`. This change's unit J starts after `add-call-events` unit C is merged or split off. This proposal does not edit `DEPENDENCIES.md`.

## Non-goals

- **Starting a call** from the card, the header or a message (`create_personal_meeting`, `create_meeting`, `meeting_call`): a write that rings people. A separate change `add-start-call-from-card` would need the user's explicit wish and its own approval checks.
- **Answering or declining a ringing**, a ringing display, a sound (they are writes).
- **In-app media**, a call window, joining from inside the app (option C was rejected).
- **A join button on a call line** of the timeline, on the person's card or in the chat list: the bar is the only control.
- **The participant count, the meeting's title, the conference history, ending a meeting for others.**
- **Choosing the browser or the account the browser uses**: the system's default browser opens the link under its own session; the app cannot know which.

## Follow-ups

- `add-start-call-from-card`: only on the user's request.
- A join control in the chat list for a chat with a running meeting.

## Decisions

1. **A bar for the chat's running meeting, not a button on a call line.** Why: the server states a running meeting on the chat entry (`MeetingInfo.Status`); a started line in the timeline does not say whether the meeting is still running, and a button that may point at an ended meeting is worse than none. The bar exists only while the entry says so.
2. **The link is the server's address, checked against two fixed addresses, never text from a message.** Why: the live value is the whole link (`research.md` R3); only `/j/` and digits on the two Telemost hosts pass, so no other server string can be opened.
3. **The app does not confirm and does not join.** Why: choosing a button that says «Откроется в браузере» is the user's explicit action; the browser's own page asks for microphone, camera and the join. The app shows the destination, not a warning.
4. **Go only if the link is determined.** Why: «not determined» for the id-to-link mapping (`research-calls.md` R-media §1) would make the button a guess; task 0.3 stops the change, with a comment on #48, instead.
5. **Memory only.** Why: a running meeting is a state of the moment: not cached, forgotten with the session, not logged at `debug` and above (the id grants entry).

## Open Questions

None left. O1: the wording is as stated, with the web client's title; no participant count. O2: groups and channels; a personal meeting shows no bar, because what its address opens is not known. O3: the browser's session is not the app's to know.
