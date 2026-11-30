# Proposal

## Why

Issue #48 «Telemost calls and meetings» asks for a first slice that shows call and meeting events in the timeline without any media transport. The decision record of `add-user-card-actions` task 5.5 (`research-calls.md` "Decision", main session 2026-12-01) chose it: **option A, call events in the timeline, reads only**.

Today a call entry in a chat is shown as a grey placeholder «Сообщение типа «PersonalMeetingEndedMessage» пока не поддерживается» and in the chat list as `[PersonalMeetingEndedMessage]`. The web client shows «Звонок завершён», «Пропущенный звонок», «Групповой звонок завершился» and so on. The wire is known from the public bundle (`add-user-card-actions/research-calls.md` R-signalling §5, build 3.7.5): a call entry is a `SystemMessage` whose body key is `CallInfo` (older engine), `MeetingStartedMessage`, `MeetingEndedMessage` or `PersonalMeetingEndedMessage`; `system_body` in `wire.rs` already carries the key as `WireBody::System { kind, .. }`, and nothing decodes the fields.

## What Changes

- **Probe and live read (research).** A read-only probe command that reports, for the newest page of the account's chats, how many call entries of each kind exist and the key paths and enum values of those bodies (shapes and counts, never an id, name, time or text), so the decoder is written against what the server really sends, not only against the bundle. A live read (reads only) records it.
- **Decode** the four call bodies in `yandex-proto` (`WireBody::Call`), only the fields the row shows: for a personal call the end reason, the duration in seconds and the video flag (`CallType`, video when absent); for the older engine the status and the duration; for a group meeting only whether it started or ended. Meeting and call ids are **not** read (nothing shows them).
- **Show** such an entry as one muted, centred line in the timeline («Звонок завершён · 5 мин 12 с», «Пропущенный видеозвонок», «Звонок отклонён», «Звонок отменён», «Групповой звонок начался», «Групповой звонок завершился») and the same one-line text, without the duration, in the chat list, in a reply or search preview and in a notification. The texts are the web client's own (`research.md` R1).
- **No actions, no state.** A call row has no reply, edit, copy, forward, react or pin; the app sends nothing, keeps nothing new in the cache beyond the message itself, and never answers a ringing (the ringing exchange is a write and stays out).

## Capabilities

### New Capabilities

- `call-events`: how a call or meeting entry of a chat is shown in the timeline, in previews and in notifications; what it offers (nothing to act on) and what it never does (no write, no media, no ringing reply).

### Modified Capabilities

None. `message-history` «Unsupported message type» stays true for every other type; a call entry is no longer one.

## Impact

- `crates/yandex-proto`: `wire.rs` (`WireBody::Call`, the decoder branch before `System`), `tests/wire_fixtures.rs` and a sanitised live fixture, `bin/bt-probe.rs` (the probe command, task 1.1), `client.rs` only if the probe needs a raw history reply that does not exist yet (`users_raw` is the precedent).
- `crates/chat-core`: `model.rs` (`MessageBody::Call(CallEntry)`, its text, `preview_text`), `cache.rs` only if a match needs an arm, `fixtures.rs`.
- `crates/desktop`: `yandex_backend.rs` (`body()` arm), `timeline.rs` (the row), `selection.rs` and `composer.rs` (the exhaustive matches: a call row is neither copied nor replied to), `tests.rs`. `alerts.rs` is **not** touched (O2).
- **No new request, no allow-list change, no write, no `BT_WRITE_ONLY_CHAT` interaction**: the two live tasks are reads of history the app already loads.
- **File overlaps** (tasks «Precondition»): `tests.rs`, `timeline.rs`, `yandex_backend.rs`, `model.rs`, `wire.rs` are held or edited by other open changes. Unit C starts only when no active claim holds them (rule 7). `add-join-meeting-link` extends the same files and starts after this change's unit C is merged or split off. This proposal does not edit `DEPENDENCIES.md`: the Integrator adds the section when it is merged.

## Non-goals

- **Starting a call, answering or declining a ringing, ending a call, any `create_*meeting`, `end_*meeting`, `meeting_call`, `CallingMessage` or `MeetingCallingMessage` write.** The app never rings anybody and never replies to a ringing (`add-user-card-actions` decision: starting a call is not built).
- **A «Звонок» or «Видео» button on the person's card or in the chat header**, an incoming-call window, a ringing sound, a missed-call badge.
- **Media**: microphone, camera, screen sharing, WebRTC (option C was rejected).
- **Joining a running meeting**: `add-join-meeting-link`.
- **Direction in the text** («Входящий» / «Исходящий») unless research 0.2 shows the entry's author is the caller (open question O1).
- **Rating, comments, the Telemost conference history**, the page flags of the account.

## Follow-ups

- `add-join-meeting-link` (the browser hand-off of a running meeting).
- A «звонок» push-ringing display, only if the user asks and a design for answering exists (it needs writes).

## Decisions

1. **One line of muted text, not a bubble.** Why: a call entry is a service line of the chat, not something a person wrote; the day separator already is such a line. Cost: the row has no author name; a group call names its starter in the text.
2. **Only the fields the row shows are decoded.** Why: the ids would be dead fields (rule 3), would have to stay out of the log and are not needed until `add-join-meeting-link`, which adds exactly the one it needs.
3. **Unknown values fall back to a neutral line, never to an invented outcome.** Why: a wrong «Звонок пропущен» is worse than «Звонок». A reason, status or call type the decoder does not know reads as «Звонок»; the call type of `PersonalMeetingEndedMessage` is video when the key is absent (the web client's own rule), and the older engine's `CallInfo` has no type and never says «видео».
4. **The text lives in chat-core (`MessageBody::preview_text`), so the chat list, search, quotes and notifications agree by construction.** Why: they already share that function.
5. **A call row offers nothing to act on.** Why: it has no content to quote or copy; the same rule as `Unsupported` today.

## Open Questions

- **O1** Direction: «Входящий звонок» / «Исходящий звонок» (the web client's texts) need the entry's author to be the caller. Default: **no direction in the text** until research 0.2 shows it (`From` of the entry versus the callee). If it does, the closing task 0.3 adds the direction to the spec.
- **O2** Notifications: default **unchanged**. A call line that arrives as a new message notifies through the existing path with its one-line text («Звонок пропущен», but also «Звонок завершён»): the path takes its text from `preview_text` and knows no message kind. A rule «only a missed call notifies» needs the kind in `MessagePreview` and `StoreEvent::Incoming` (chat-core `model.rs`, `client.rs`, `store.rs`, `alerts.rs`): a follow-up change, only if the noise matters.
- **O3** Should the chat list's last-message line say «Звонок завершён» or hide the duration? Default: no duration in previews, the duration only in the row.
