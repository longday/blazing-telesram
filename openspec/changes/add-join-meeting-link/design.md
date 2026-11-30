# Design

## Context

See `proposal.md` (the request, decisions 1-5, open questions O1-O3) and `research.md` (R1 what is known from the bundle, R2 how the web client joins, R3 the live read). In short:

- The app shows nothing of a running meeting. The chat entry and the history entry carry `MeetingInfo` (id, status, participants, video flag); the web client draws an «Активный звонок» bar with «Присоединиться» from it.
- The Telemost link form is `https://<host>/j/<id>`; whether a messenger `MeetingId` is that `<id>` and which host an account uses are **not determined** (R1) and are what research 0.1 and 0.2 settle. **The change is a go only if they are** (0.3).
- Joining is the browser's own act under its own session and consent prompts. The app builds a link and hands it over; it sends nothing.
- `cx.open_url(&str)` (GPUI 0.2.2 `App::open_url`) hands a URL to the platform; the test platform records it and `TestAppContext::opened_url()` returns it, so a test observes the hand-off without a platform and without a `main.rs` arm.

## Goals / Non-Goals

**Goals:** the user sees that a chat has a running meeting and can open it in the browser with one click; nothing else leaves the app.

**Non-Goals:** see `proposal.md` (no start, no ringing reply, no media, no control elsewhere).

## Decisions

### D1. Reading the running meeting

`wire.rs` reads `MeetingInfo` of a chat entry at the key path research 0.2 finds, into `WireMeeting { id: String, status: Option<i64> }` on the decoded chat; **no other field** (the count, the video flag and the times would be dead fields, rule 3). Which `status` values mean running is fixed by 0.3 from the live enum values; a value that is missing or unknown means **not running** (the safe default: no bar). An entry with no `MeetingInfo` means no meeting.

### D2. The model

`ChatSummary.active_meeting: Option<ActiveMeeting>` (chat-core `model.rs`) where `ActiveMeeting { id: MeetingId }` and `MeetingId` is a validated newtype **defined in chat-core with its parser** (D3), so the dependency runs desktop → chat-core only. The field is **not serialised** (`#[serde(skip)]`): a running meeting is a state of the moment, never cached; a chat summary loaded from the cache has none. It follows the chat entry: a newer entry replaces it, an entry without `MeetingInfo` or with a non-running status clears it. The store keeps it on the summary only; no separate state.

### D3. The link builder (the only place a URL is made)

`MeetingId::parse(&str) -> Option<MeetingId>` lives in **chat-core** `model.rs` next to `ActiveMeeting` (the adapter in `yandex_backend.rs` calls it, the model never holds an unvalidated id): it accepts only the shape the live read observed (0.3 fixes it; the working assumption is 1-64 characters of `A-Za-z0-9_-`) and rejects everything else, including empty, whitespace, `/`, `?`, `#`, `@`, `:`, `%`, `.` and any non-ASCII; `MeetingId::as_str` exposes it. New `meeting_link.rs` in `desktop` holds **only the URL builder and the host**: `meeting_link(&MeetingId) -> String` is `https://` + the fixed host constant + `/j/` + the id. The host is a **constant** of the app (the one 0.3 fixes; a second host only if the research shows accounts are served by two and how to tell them apart without a server string). No message text, chat name, or any server string other than the validated id enters the URL. A chat entry whose id does not parse has **no** active meeting (the wire mapping drops it), so an unparseable id never reaches the bar.

### D4. The bar

A thin bar under the chat header and above the timeline, next to the pin bar (it stacks with it; task 2.3 names the file that draws the pin bar and the bar goes with it): the title «Активный звонок», the line «Откроется в браузере» and the button «Присоединиться». Selectors `active-call-bar`, `active-call-join`. Drawn only while `active_meeting` is `Some` **and the connection is online** (the state is stale offline, and a stale meeting is worse than no bar). The button calls `cx.open_url(&meeting_link(id))` once per click and does nothing else: no request, no command to the engine, no state change, the bar stays. Keyboard: the button is focusable and Enter or Space press it, as the other buttons of the app do.

### D5. The bar follows the server

The chat list's own update path carries the new entry; the bar appears and disappears with it. How fast the server updates the entry when a meeting starts and ends (a push, or only a reload) is **observed by 0.2**; if only a reload shows it, the spec's wording says «as the client's latest chat entry says» and the bar may lag, which the line «Откроется в браузере» does not hide (the destination is stated, not the liveness).

### D6. Privacy and logs

The meeting id grants entry to a meeting. It is **not logged at `debug` and above, not cached, not in a fixture except as a sentinel, not in `research.md`**; neither is the link. The app's own lines about the bar and the hand-off carry no id (at most the fact that a hand-off was made). `trace` records raw bodies as for any read (as in `user-card`).

### D7. Merge units

Rule 3 forbids a wire field, a model field or a builder with no consumer, and a new `ChatSummary` field compiles only with its literals fixed, so:

- **P (probe)** = 1.1, alone: its own consumer.
- **J (join)** = 2.1-2.4 as **one merge**: the wire read, the model field, the builder, the bar and the hand-off, then the live app check 3.1 and the gate 3.2.
- Order: P, 0.2 (live, needs the user), 0.3 (go / no-go), J, 3.1, 3.2. J starts after `add-call-events` unit C is merged or split off (shared files).

## Risks / Trade-offs

- **The link may not be the meeting's.** A messenger id that is not the Telemost `<id>` would open a wrong page; mitigated by making the change a **go** only if research shows the mapping and by the app check 3.1 (the user opens a real link and sees the right meeting's page; the user does not join).
- **A stale bar** (the meeting ended and the entry did not update): the button opens a page of an ended meeting. The cost is one wasted click; the line states the browser.
- **The browser's session may be another account's or none.** Not the app's to know (O3).
- **Hostile server strings.** The id is validated to a short safe alphabet and the host is a constant; a test feeds hostile ids.
- **Platform differences**: `cx.open_url` is the platform's default-browser hand-off on all three desktops (macOS, Linux, Windows platform implementations exist in GPUI 0.2.2). Verifying it on Linux and Windows is the same open class as issues #1-#18 and is not part of this change.

## Open Questions

O1-O3 of `proposal.md`; and for the tasks: the host and the id shape (0.1, 0.2), the status values for «running» (0.2), the update path (0.2).
