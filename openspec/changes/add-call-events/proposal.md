# Proposal

## Why

Issue #48 «Telemost calls and meetings» asks for a first slice that shows call and meeting events in the timeline without any media transport. The decision record of `add-user-card-actions` task 5.5 (`research-calls.md` "Decision", main session 2026-12-01) chose it: **option A, call events in the timeline, reads only**.

Today a call entry in a chat is shown as a grey placeholder «Сообщение типа «PersonalMeetingEndedMessage» пока не поддерживается» and in the chat list as `[PersonalMeetingEndedMessage]`. The web client shows «Звонок завершён», «Пропущенный звонок», «Групповой звонок завершился» and so on. The wire is known from the public bundle (`add-user-card-actions/research-calls.md` R-signalling §5, build 3.7.5) and from the live read of the account's newest history pages (`research.md` R2, 2026-12-01): a call entry is a `SystemMessage` whose body key is `PersonalMeetingEndedMessage` (31 entries), `MeetingStartedMessage` (75) or `MeetingEndedMessage` (96); the older engine's `CallInfo` has 0 entries. `system_body` in `wire.rs` already carries the key as `WireBody::System { kind, .. }`, and nothing decodes the fields.

## What Changes

- **Probe and live read (research), done.** `bt-probe call-entries` (`e4c6fdb`) and its live read (`277b2f7`, reads only) reported counts, key paths and enum values of the call bodies, never an id, name, time or text; every enum value is a number. The decoder is written against that read, not only against the bundle.
- **Decode** the three call bodies in `yandex-proto` (`WireBody::Call`), only the fields the row shows: for a personal call the end reason, the duration in seconds and the video flag (`CallType`, video when absent); for a group meeting only whether it started or ended. Meeting and call ids are **not** read (nothing shows them). The older engine's `CallInfo` is **not** decoded (0 entries in the account).
- **Show** such an entry as one muted, centred line in the timeline («Звонок завершён · 5 мин 12 с», «Пропущенный видеозвонок», «Звонок отклонён», «Звонок отменён», «Звонок», «Групповой звонок начался», «Групповой звонок завершился») and the same one-line text, without the duration, in the chat list, in a reply or search preview and in a notification. The texts are the web client's own (`research.md` R1), without its direction words.
- **No actions, no state.** A call row has no reply, edit, copy, forward, react or pin; the app sends nothing, keeps nothing new in the cache beyond the message itself, and never answers a ringing (the ringing exchange is a write and stays out).

## Capabilities

### New Capabilities

- `call-events`: how a call or meeting entry of a chat is shown in the timeline, in previews and in notifications; what it offers (nothing to act on) and what it never does (no write, no media, no ringing reply).

### Modified Capabilities

None. `message-history` «Unsupported message type» stays true for every other type; a call entry is no longer one.

## Impact

Unit C is **one merge**; its files, tasks and the work that holds them today are in `tasks.md` "Unit C: files and holders".

- `crates/yandex-proto`: `wire.rs` (`WireBody::Call`, the decoder branch before `System`), `tests/wire_fixtures.rs`, `bin/bt-probe.rs` (**one arm in the exhaustive `body_kind()` match over `WireBody`**, task 2.1; the probe command itself is done, 1.1, and is not changed) and the existing synthetic fixture `tests/fixtures/synthetic-history-calls.json` (a live capture is not possible: the probe prints no values); `client.rs` is **not** touched.
- `crates/chat-core`: `model.rs` (`MessageBody::Call(CallEntry)`, `CallOutcome`, its text, `preview_text`), `fixtures.rs`, `cache.rs` only if a match needs an arm.
- `crates/desktop`: `yandex_backend.rs` (`body()` arm, the reason mapping), `timeline.rs` (the row and the right-click rule), `format.rs` (`call_row_text`), `selection.rs` and `composer.rs` (the exhaustive matches: a call row is neither copied nor replied to), `tests.rs`; `desktop.rs` only if a `matches!(.., Deleted)` filter there must exclude a call (named in the claim of 2.4). `alerts.rs` is **not** touched (O2).
- **No new request, no allow-list change, no write, no `BT_WRITE_ONLY_CHAT` interaction**: the live task 3.1 reads history the app already loads.
- **File overlaps:** unit C starts only when no active claim holds its files (rule 1, rule 7); today `ELL-1` and the `integ/add-threads-read` unit hold `timeline.rs`, `desktop/composer.rs`, `tests.rs` and `desktop.rs`, and `OS-1.2b` holds `wire.rs`, `tests/wire_fixtures.rs` and `bin/bt-probe.rs` (two test literals). `add-join-meeting-link` extends the same files and starts after this change's unit C is merged or split off. This proposal does not edit `DEPENDENCIES.md`: the Integrator records the closing of 0.3.

## Non-goals

- **Starting a call, answering or declining a ringing, ending a call, any `create_*meeting`, `end_*meeting`, `meeting_call`, `CallingMessage` or `MeetingCallingMessage` write.** The app never rings anybody and never replies to a ringing (`add-user-card-actions` decision: starting a call is not built).
- **A «Звонок» or «Видео» button on the person's card or in the chat header**, an incoming-call window, a ringing sound, a missed-call badge.
- **Media**: microphone, camera, screen sharing, WebRTC (option C was rejected).
- **Joining a running meeting**: `add-join-meeting-link`.
- **Direction in the text** («Входящий» / «Исходящий»): the live read does not show which side an entry's author is (O1).
- **The older engine's `CallInfo` entry**: not decoded, no status table; it stays the unsupported placeholder (O5).
- **Rating, comments, the Telemost conference history**, the page flags of the account.

## Follow-ups

- `add-join-meeting-link` (the browser hand-off of a running meeting).
- A «звонок» push-ringing display, only if the user asks and a design for answering exists (it needs writes).
- Direction (O1), an absent reason read as declined (O4) and `CallInfo` (O5): each only if the user asks; each needs data this change does not have (see the questions).

## Decisions

1. **One line of muted text, not a bubble.** Why: a call entry is a service line of the chat, not something a person wrote; the day separator already is such a line. Cost: the row has no author name; a group call names its starter in the text.
2. **Only the fields the row shows are decoded.** Why: the ids would be dead fields (rule 3), would have to stay out of the log and are not needed until `add-join-meeting-link`, which adds exactly the one it needs.
3. **Unknown values fall back to a neutral line, never to an invented outcome.** Why: a wrong «Звонок пропущен» is worse than «Звонок». A reason the decoder does not know, or none, reads as «Звонок»; the call type of `PersonalMeetingEndedMessage` is video when the key is absent or the number `0` (`VIDEO`; the web client's own rule), audio for the number `1`, and not video for any other present value (another number, a string).
4. **The text lives in chat-core (`MessageBody::preview_text`), so the chat list, search, quotes and notifications agree by construction.** Why: they already share that function.
5. **A call row offers nothing to act on.** Why: it has no content to quote or copy; the same rule as `Unsupported` today.
6. **Enums are read as numbers only** (research 0.2: every `Reason` and `CallType` value in the account is a number, 0 names). Why: nothing in the account shows a name form, so a name parser could not be checked; a name, if one ever arrives, is an unknown value (decision 3).
7. **The older engine's `CallInfo` is dropped** (research 0.2: 0 of 3572 messages in 119 chats). Why: a decoder for a body no account entry shows cannot be checked against data, and its failed outcome would be a variant with no producer (rule 3). Cost: such an entry, if an older part of a history holds one, shows the unsupported placeholder, as today (O5).
8. **The call branch is chosen by the presence of one of the three body keys, not by the first key of the system message** (research 0.2: one personal entry carries a sibling `IncrementUnreadCounter`).

## Open Questions

Answers by the user may override the defaults; unit C implements the default of each.

- **O1** Direction: «Входящий звонок» / «Исходящий звонок» (the web client's texts). **Not decided by the research:** the author of a personal entry is the account in 19 and another person in 12, which fits "the author is the caller" and rules out "the author is always the account", but an entry names no callee and the read has no outcome-by-author count. Default: **no direction in the text**. Deciding it needs a controlled call (a call placed by a known party, then reading which author the entry has), which writes and needs the user; not part of this change.
- **O2** Notifications: default **unchanged**. A call line that arrives as a new message notifies through the existing path with its one-line text («Пропущенный звонок», but also «Звонок завершён»): the path takes its text from `preview_text` and knows no message kind. A rule «only a missed call notifies» needs the kind in `MessagePreview` and `StoreEvent::Incoming` (chat-core `model.rs`, `client.rs`, `store.rs`, `alerts.rs`): a follow-up change, only if the noise matters.
- **O3** Should the chat list's last-message line say «Звонок завершён» or hide the duration? Default: no duration in previews, the duration only in the row.
- **O4** A personal call entry with **no `Reason`** (2 of 31 in the account): default «Звонок» / «Видеозвонок». It may be `DECLINED` (zero) left out of the message, which the counts cannot tell from "not set"; reading it as «Звонок отклонён» needs an observed case with a known outcome. The user may decide to read it as declined; the change is one row of the mapping table.
- **O5** The older engine's `CallInfo`: default **not decoded** (decision 7). If a deeper read of an account's history shows such entries, a follow-up adds the status table.
