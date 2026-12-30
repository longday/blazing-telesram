# Design

## Context

See `proposal.md` (the request, decisions 1-5, open questions O1-O3) and `research.md` (R1 what is known from the bundle, R2 how the web client joins, R3 the live read). In short:

- The app shows nothing of a running meeting. The chat entry and the history entry carry `MeetingInfo` (id, status, participants, video flag); the web client draws a bar with «Присоединиться» from it.
- The Telemost link form is `https://<host>/j/<id>`; a messenger `MeetingId` is that whole link, host included (R3), so the change is a **go** (0.3).
- Joining is the browser's own act under its own session and consent prompts. The app builds a link and hands it over; it sends nothing.
- `cx.open_url(&str)` (GPUI 0.2.2 `App::open_url`) hands a URL to the platform; the test platform records it and `TestAppContext::opened_url()` returns it, so a test observes the hand-off without a platform and without a `main.rs` arm.

## Goals / Non-Goals

**Goals:** the user sees that a chat has a running meeting and can open it in the browser with one click; nothing else leaves the app.

**Non-Goals:** see `proposal.md` (no start, no ringing reply, no media, no control elsewhere).

## Decisions

### D1. Reading the running meeting

`wire.rs` reads the `MeetingInfo` of a chat entry into `WireChat.meeting: Option<String>`: the text of `MeetingId`, only while the meeting runs. It runs when `Status` is absent or 0 (created), or 1 (active) with `ParticipantsCount` above 0; any other status, a word included, is no running meeting. No other field is read.

### D2. The model

`ChatSummary.meeting: Option<MeetingLink>`, `#[serde(skip)]`: never cached. Most updates of a chat row are made from the cache, which does not hold it, so the engine keeps the running meetings in memory (`meetings.rs`) and puts them on every summary it sends out, in one place. List reads and entries of single chats arrive in any order; each has a number of one clock, and the later one decides.

### D3. The link

The server's `MeetingId` is the whole address (R3). `MeetingLink::parse` in chat-core accepts exactly `https://telemost.360.yandex.ru/j/` or `https://telemost.yandex.ru/j/` followed by 1 to 64 ASCII digits (38 were seen) and nothing else, so the text that passes is the link and there is no builder. Two hosts, because the web client uses one per class of account and the app does not know the class. `Debug` does not show the address. Private chats get no meeting (O2).

### D4. The bar

Under the chat header, above the pin bar: «Идёт групповой звонок» (the web client's words), «Откроется в браузере» and the button «Присоединиться». Selectors `active-call-bar`, `active-call-join`. Drawn only while the chat has a meeting and the connection is online. The button calls `cx.open_url` with the address and does nothing else. It cannot be focused from the keyboard, as no button of the app can; the keyboard scenario of the first draft rested on a wrong premise and was removed.

### D5. The bar follows the server

The chat list's own update path carries the new entry; the bar appears and disappears with it. How fast the server updates the entry when a meeting starts and ends (a push, or only a reload) is **observed by 0.2** (R3: a push at both; the server ends an abandoned meeting after about two minutes); The live check 3.1 found one gap at the start: the list read right after the `ChatChanged` of a new call does not name the meeting yet, and no push follows when it does. So a pushed "group call started" entry makes the engine read that chat's entry again, apart from the ordinary reloads, after `ClientConfig::settle` (5 s), and once more after another 5 s if the meeting is still missing. Where a reload is late, the spec's wording says «as the client's latest chat entry says» and the bar may lag, which the line «Откроется в браузере» does not hide (the destination is stated, not the liveness).

### D6. Privacy and logs

The meeting id grants entry to a meeting. It is **not logged at `debug` and above, not cached, not in a fixture except as a sentinel, not in `research.md`**; neither is the link. The app's own lines about the bar and the hand-off carry no id (at most the fact that a hand-off was made). `trace` records raw bodies as for any read (as in `user-card`).

### D7. Merge units

Rule 3 forbids a wire field, a model field or a builder with no consumer, and a new `ChatSummary` field compiles only with its literals fixed, so:

- **P (probe)** = 1.1, alone: its own consumer.
- **J (join)** = 2.1-2.4 as **one merge**: the wire read, the model field, the builder, the bar and the hand-off, then the live app check 3.1 and the gate 3.2.
- Order: P, 0.2 (live, needs the user), 0.3 (go / no-go), J, 3.1, 3.2. J starts after `add-call-events` unit C is merged or split off (shared files).

## Risks / Trade-offs

- **The link is the server's own**, so it is the meeting's; the app check 3.1 opens a real one.
- **`ACTIVE` with participants was not observed live**; its rule is the web client's.
- **A stale bar** (the meeting ended and the entry did not update): the button opens a page of an ended meeting. The cost is one wasted click; the line states the browser. Known case: the push of the end is lost while the connection stays up; a list read that serves a chat change or a chat creation is then not trusted to end the meeting, the next reload is.
- **The browser's session may be another account's or none.** Not the app's to know (O3).
- **Hostile server strings.** The address must be one of two constants followed by digits; a test feeds hostile addresses.
- **Platform differences**: `cx.open_url` is the platform's default-browser hand-off on all three desktops (macOS, Linux, Windows platform implementations exist in GPUI 0.2.2). Verifying it on Linux and Windows is the same open class as issues #1-#18 and is not part of this change.

## Open Questions

None: O1 and O2 are answered by D4 and D3, O3 is not the app's to know.
