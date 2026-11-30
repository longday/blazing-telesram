# Calls from the card: research (tasks 5.1, 5.2)

Static only: public, cookie-less reads of the web client bundle. No account request, no probe. Sections **R-events** (task 5.3, live, needs the user) and **Decision** (task 5.5) are added by their own tasks.

**Source and build.** `GET https://yandex.ru/chat/` (anonymous) names **web client build 3.7.5**, assets under `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/`. Files read (date 2026-12-01):

| File | URL (under the root above) | Used for |
|---|---|---|
| `main.js` | `main.js` | proto enums (`CallType`, `EndRingingReason`, `CallInfoStatus`, `MeetingEndedReason`, `ReportReason`), the build's dependency list |
| `app.js` | `web/app.js` | registry API, socket transport, meeting controllers, Telemost front API, page-flag names |
| `calls.chunk.js` | `web/calls.chunk.js` | the older 1:1 call engine (`CallingMessage`, media-session states) |
| `ui.chunk.js`, `ui-additionals.chunk.js`, `info-panel.chunk.js` | `web/*.chunk.js` | the iframe container, the card's call buttons |
| `lang-ru.chunk.js` | `web/lang-ru.chunk.js` | texts |

"Bundle shows X (file, symbol)": symbols are the bundle's names; minified locals are written `local eE`. Names and key paths only; no code copied.

## R-signalling (task 5.1)

### 1. Two call stacks coexist in build 3.7.5

- Bundle shows: **meeting-based calls** (`create_personal_meeting` and `create_meeting`, ringing through `MeetingCallingMessage`, media in an embedded Telemost page): `app.js` registry API class, module 804 export `X` (the choice of path), module 22832 (`deserializeMeetingCallingMessage`, local `ti`).
- Bundle shows: an **older messenger-native call engine** (`calls.chunk.js`): signalling through `CallingMessage` (below), media through the page's own `RTCPeerConnection`. It is initialised only when the page flag `calls` is set (`app.js`, bootstrap: `Po("calls")` then the controller `init`). Which of the two a given account is served in practice (the `calls` flag value is server-provided per account): **not determined**; module 804 chooses the meeting path for a private chat when the card's call button is used (below).

### 2. The meeting creation request

Bundle shows (`app.js`, registry API class; each is `this.request(<method>, <body>, {retry: 3, headers?})` over the same HTTP API as the other registry methods):

| Method | Body keys | Reply |
|---|---|---|
| `create_personal_meeting` | `call_type`, `user_guid`, `supported_features` | `{ringing_id, meeting_info}` |
| `create_meeting` | `chat_id`, `supported_features` | `meeting_info` (through `deserealizeYambMeetingInfo`) |
| `end_personal_meeting` | `meeting_id`, `action`, `details` | not read |
| `meeting_call` | `meeting_id`, `guids`, `tz_offset_minutes` | `normalizeMeetingCall`: `userErrors[{guid, code, displayName}]`, `allUserErrorsCount` |

- Headers: both creation methods add **`X-Telemost-Env`** (value = the page flag `telemostEnv`) **only when that flag is set**; otherwise no extra header. Bundle shows (`app.js`, the two methods). The meeting-front calls (section R-media) send `X-Telemost-Client-Version`.
- Feature list (`app.js` module 804): `supported_features` is `["end_action"]` and adds `"goloom"` when the page flag `enableGoloom` is on. Enum `MeetingSupportedFeature { END_ACTION = 0 }` in `main.js`.
- `CallType` (`main.js`): `VIDEO = 0`, `AUDIO = 1`. Which string the request body takes for `call_type` (a name or the number): the card passes `"audio"` by default per module 804; not determined beyond that.
- Meeting info keys (`deserealizeYambMeetingInfo`, module 22832): `meeting_id`, `create_timestamp`, `status`, `participants_count`, `max_participants_count`, `version`, `chat_id`, `is_video_call`, plus `participant_guids` in the full form. History and chat entries carry the same data as `MeetingInfo` (`MeetingId`, `ChatId`, `Status`, `Version`, `CreateTimestamp`, `ParticipantsCount`, `MaxParticipantsCount`, `IsVideoCall`).
- The write class: **every one of these is a write** (it rings or creates a meeting for other people) and none is in the repository's `ALLOWED_METHODS` (8 names, `crates/yandex-proto/src/request.rs`).

### 3. The ringing exchange

All of it is sent as socket `push` (a write) and received as pushes. Bundle shows (`app.js` modules 22832 and the controllers `eE` incoming and `eA` outgoing):

- Outgoing messages: `MeetingCallingMessage {RingingId, EndRinging {Reason, SupportedFeatures: [0]}}`; `MeetingCallingMessage {RingingId, NotifyRinging {IgnoreReason?, Details?}}`; `MeetingCallingMessage {RingingId, EndOutgoingRinging {}}`.
- Inbound variants (`deserializeMeetingCallingMessage`): `IncomingCall {MeetingInfo, CallSettings {Mic, Camera, SkipConnectionScreen}}` (the caller comes from `ServerMessageInfo.From`); `Ringing {ToGuid}`; `OutgoingRingingEnded {ToGuid, Reason}`; `RingingEnded`.
- Reasons (`EndRingingReason`, `main.js`): `ACCEPTED = 0`, `DECLINED = 1`, `ALREADY_ON_THIS_MEETING = 2`, `TIMEOUT = 3`, `BUSY = 4`. Ignore reasons (`NotifyRingingIgnoreReason`, strings): `duplicate_call`, `already_ended`, `meetings_disabled`, `not_chat_member`.
- Timeouts: ringing lasts `MINUTE + 20 * SECOND` = **80 s** on both sides.
- Incoming: the web client **answers by itself**: it sends `NotifyRinging` (or with an ignore reason), then `EndRinging` with `BUSY` if it is on a call, `ALREADY_ON_THIS_MEETING`, `ACCEPTED` on accept, `TIMEOUT` at 80 s.
- Outgoing: `ACCEPTED` or `ALREADY_ON_THIS_MEETING` → the callee is connecting; `DECLINED`, `TIMEOUT` or `BUSY` → the call is cancelled; the drop timer sends `EndOutgoingRinging`.
- The transport handler returns early (no dispatch) for the `NotifyRinging`, `EndOutgoingRinging` and `EndRinging` variants, so these are not delivered to the UI as events.
- **For the live task 5.3:** because the web client of the called account auto-sends `NotifyRinging`, the observer in 5.3 must not reply; the app never replies (no ringing write exists in the repository).
- The older engine's messages (`calls.chunk.js`, `CallingMessage` with keys `CallGuid`, `ChatId`, `DeviceId`, optional `SeqNo`): inbound `IncomingCall {CallType}`, `Ringing`, `CallAccepted {AcceptedDeviceId}`, `CallDeclined`, `CallEnded`, `TransportMessage {Payload}` (base64 text, the media negotiation); outbound by `sendCallingMessage` → `push({CallingMessage})`. A privacy refusal is the error code `blocked_by_privacy_settings`, mapped to the text key `call.error.privacy_blocked` (`app.js`, local `ec`): «Пользователь запретил звонить ему».

### 4. How a 1:1 call differs from a group meeting

Bundle shows (`app.js` module 804, export `X`):

- A **private chat**: `create_personal_meeting {call_type, user_guid}` → the reply has a **`ringing_id`**; the other person is rung by the ringing exchange above; the meeting is the 1:1 call.
- A **group chat**: `create_meeting {chat_id}`; there is no `ringing_id`; people are invited by `meeting_call {meeting_id, guids}`, or join from the entry the chat gets.
- **No chat** (a detached conference): the Telemost front API's own `createConference` / `createBroadcastConference`; not relevant to the card.
- The card's buttons call the same action with the person's guid and a video flag: voice → `(guid, false)`, video → `(guid, true)` (`info-panel.chunk.js`, the card container: `onVoiceCallClick`, `onVideoCallClick`; the action's minified name is `rY`).

### 5. The call entries in the timeline and the chat list

Bundle shows (`app.js`, `deserializeSystemMessage`, module 22832): a call entry is a **`SystemMessage`** whose body is one of

| Key | Fields read |
|---|---|
| `CallInfo` (older engine) | `CallGuid`, `Status`, `Duration` |
| `MeetingStartedMessage` | `MeetingId` |
| `MeetingEndedMessage` | `MeetingId` |
| `PersonalMeetingEndedMessage` (1:1 meeting) | `MeetingId`, `Reason`, `DurationSeconds`, `CallType` (`VIDEO` when absent) |

Enums (`main.js`): `CallInfoStatus` `NONE 0`, `SUCCESS 1`, `MISSED 2`, `DECLINED 3`, `FAILED 4`, `CANCELED 5`; `MeetingEndedReason` `DECLINED 0`, `CANCELED 1`, `USER_DISCONNECTED 2`, `TIMEOUT 3`, `EMPTY 4`, `ABANDONED 5`. The text for a 1:1 ended meeting is chosen by the reason (`app.js` module 1093733 area, keys `call.info_status.declined`, `.canceled`, `.success`, `.ignored`, `.missed`, `.none`: `USER_DISCONNECTED`, `EMPTY`, `ABANDONED` read as success; `TIMEOUT` is `missed`, or `ignored` when a second argument of the helper is true, whose meaning is not determined).

- The chat list's last message uses the same message decoder, so a call entry there is the same `SystemMessage`; whether the list entry carries a separate preview text: **not determined** (it is formatted by the client from these keys; no server text field was found).
- Repository shows: a system body is already decoded by `system_body` (`crates/yandex-proto/src/wire.rs`) into `WireBody::System { kind, text }` with `kind` the first key (`CallInfo`, `MeetingStartedMessage`, `PersonalMeetingEndedMessage`, ...), and the desktop shows `MessageBody::Unsupported(kind)` for it (`yandex_backend.rs`). Nothing decodes the call fields (`DurationSeconds`, `Reason`, `CallType`, `Status`).

### 6. The page flags that gate calls

Bundle shows (`app.js`: the flag list near the page-config reader `Po`, and the uses named):

| Flag | What it switches |
|---|---|
| `calls` | the whole call feature of the older engine: the call buttons (`Po("calls")` with the chat's `call.isAvailable`), the engine's initialisation at start-up, declining an incoming call, the support check `v()`; per chat, a per-chat option object named `calls` (keys `may_call`, `video` where `force_off` hides video; read through the chat-option selector in module 1327263, its source not traced) |
| `enableTouchCalls` | calls on touch devices: the support check is `calls && (enableTouchCalls || desktop) && getUserMedia available && not Edge && Chrome or Firefox` |
| `enableTelemostGroupCalls` | a **number**, not a boolean: levels `>= 1`, `>= 2`, `>= 3` open three tiers of group-meeting features; every tier also requires the page value `isTelemostSupported` (module 1093733, helpers `k`, `R`, `M`) |
| `enableGoloom` | adds `"goloom"` to `supported_features` and the query `next_gen_media_platform_allowed` of the conference-creation call (below); backed by the experiment `web_enable_goloom` |
| `callsDisplay` | screen sharing in the older engine (`call.display_sharing.*` texts) |
| `telemostEnv` | the `X-Telemost-Env` header value |
| `isTelemostSupported`, `isTeam`, `isConferencesHistoryEnabled` (page values) | the gate of every Telemost tier; the per-chat `may_call` path is for team accounts (`isTeam`) |
| `isGroupCalls1v1OutgoingEnabled`, `isGroupCalls1v1ExtendingEnabled` | derived store values passed into the meeting context; they decide whether a 1:1 call is started as, or may be extended to, a group meeting; their exact sources are not determined |

The flag values for the account in use: **not determined** (they come from the server's page config; reading them is outside this task).

## R-media (task 5.2)

### 1. How the web client sets up media

- Bundle shows: the messenger hosts a **meeting container** `MeetingIframeContainer` (`ui.chunk.js`, with `postMessage` JSON to the frame) and an iframe permission policy `allow` of `microphone; camera; display-capture; screen-wake-lock; compute-pressure; clipboard-write; speaker-selection` (`app.js` module 93296, export `FO`). The Telemost address builder that was read (`getTelemostUrl`/`createSrc`, config values `telemostCommonUrl` / `telemostLegalUrl`, `isB2bUser`) belongs to the sibling `ConferencesHistoryService` (`private-conferences-history`, `ui.chunk.js`), **not** to the meeting loader. So the source of the meeting frame's address, and whether a meeting runs in that frame or inline through the bundled Telemost SDK (`call-kit` chunks, the `data-telemost-call-kit-bridge` attribute), is **not determined**; likewise whether the messenger page itself requests the microphone or camera for meeting calls (only the frame's permission policy is shown).
- Bundle shows: the older engine (`calls.chunk.js`) uses the browser's `RTCPeerConnection`, `navigator.mediaDevices.getUserMedia` and `getDisplayMedia`; a state machine takes an `rtc_configuration` (`ice_servers`, `ice_transport_policy`, `sdp_semantics` default `unified-plan`), `mediasession_configuration.keepalive_interval`, `video_configuration.preferred_encoder`; offers, answers and ICE candidates travel as `TransportMessage.Payload` in `CallingMessage` over the messenger socket. So **its signalling is the messenger's own socket**; the media servers (ICE servers) come from a config message; the transport is the standard browser WebRTC stack.
- Bundle shows (Telemost front API, `app.js` class `CloudApi`; base URL from the config value `cloudApiUrl`, header `X-Borigin: telemost` for settings calls):
  - `POST /telemost_front/v2/telemost/conferences` (query `next_gen_media_platform_allowed`, `is_rc`; header `X-Telemost-Client-Version`),
  - `GET /telemost_front/v2/telemost/conferences/:conferenceUrl/connection` (query `display_name`, `waiting_room_supported`, `breakoutRoomsSupported`, `reconnect`, `is_rc`),
  - `PUT .../peers`, `POST .../rooms/:roomId/leave` (query `peer_id`, `peer_token`, `media_session_id`), broadcast and history endpoints, `GET .../users/me`,
  - the conference link form `https://<telemost host>/j/<id>` (`connectToConference`).
  Telemost hosts named in the bundle: `telemost.yandex.ru`, `telemost.360.yandex.ru` and test variants.
  A reception call returns `uri`, `room_id`, `media_platform`, `default_permissions {camera_enable_default, microphone_enable_default}`, `is_legal_entity` (`getConferenceReception`); it is used when joining a meeting by link (`meetingId` there is the conference `uri`). Whether a messenger `meeting_id` of a 1:1 call is such a `uri`: not determined.
- Where the signalling of a Telemost meeting goes (a websocket to the media platform, "goloom"): **not determined**; the meeting loader and the call-kit path were not traced, so which part of the Telemost client the messenger bundle ships beyond the API client above is also not determined. A search of `calls.chunk.js` for a websocket found none (0 `WebSocket`, 0 `wss:`).

### 2. The vendor's client library, its origin and terms

- Bundle shows (`main.js`, the embedded dependency list of the build): `@yandex-360/telemost-sdk` **2.34.0**, `@yandex-video-platform/goloom-sdk` **6.8.0**, `@yandex-video-platform/goloom-sdk-react` **6.6.0**, `@weavix/sdk-core` 0.0.29, `@yandex-weavix/plugin-host-react`, `@yandex-weavix/yandex360-api-host`. The Telemost UI is localised by the chunks `telemost-call-kit-<lang>`.
- Where they come from: scoped packages of the vendor (`@yandex-360`, `@yandex-video-platform`); whether they are published on a public package registry: **not determined** (the registry is outside the permitted reads of this task: only the web client bundle at `yandex.ru/chat` and `yastatic.net` may be fetched).
- Licence and terms of use: **not determined**. No licence banner or `*.LICENSE.txt` for these packages is served with build 3.7.5 (`main.js.LICENSE.txt` and `web/app.js.LICENSE.txt` answer 404). The only legal links in the bundle are the vendor's general `yandex.ru/legal` and the messenger rules `yandex.ru/support/messenger/rules.html`.
- A protocol description: **not determined**; none is referenced from the bundle.
- Not asked, therefore not claimed: whether the vendor permits a third-party client to use its servers.

### 3. The options (the table 5.2 requires)

Basis for effort: the repository today decodes a call entry as a system row with an unsupported kind and has no write path for calls (`ALLOWED_METHODS` has 8 names, none a call method; no socket write at all). Platform costs are about this desktop client (Rust, macOS / Windows / Linux).

| | Effort | Platform cost (macOS / Windows / Linux) | Permission and privacy cost | Maintenance and risk |
|---|---|---|---|---|
| **A. Call events in the timeline only** | small: decode `CallInfo`, `MeetingStartedMessage`, `MeetingEndedMessage`, `PersonalMeetingEndedMessage` (fields in R-signalling §5) in `wire.rs`, map status and reason to the texts of §5, show a row; reads only; no new request | none: pure text, the same on all three | none: nothing is requested, nothing starts, no write | low: depends on seven enum values and four keys; risk is a changed key (a row falls back to the unsupported kind as today); texts are the client's, not the server's |
| **B. Hand the meeting link to the system browser** | small to medium for joining an existing meeting (a link from an entry); medium for **starting** a call from the card, because it needs `create_personal_meeting` (a write, a new allow-list entry, an approval check per rule 5) and a mapping from `meeting_info` to the link `https://<telemost host>/j/<id>`, which is **not determined** for a 1:1 meeting (the reply has `meeting_id`, no link key was found) | one call each: the platform's open-URL (already used by the app for links, [INFERENCE] not re-checked here); the browser needs its own signed-in session | starting a call **rings the other person** (a write with visible effect) so it needs an explicit user action and a confirmation; the microphone and camera consent is asked by the browser, not by the app; the app holds no media | low code, medium product risk: depends on the Telemost host, the header `X-Telemost-Env` rules and the flags in R-signalling §6; behaviour if the browser's session is another account: not determined |
| **C. A native WebRTC stack with the vendor's signalling** | very large: a Rust WebRTC library, the Telemost front API client, the media platform's signalling (**not determined**; inside the vendor's SDK), the ringing exchange in R-signalling §3 as socket writes, ICE servers and keep-alive, codecs, echo cancellation, device selection, screen sharing | highest: audio and video capture per platform (CoreAudio / AVFoundation, WASAPI / Media Foundation, PulseAudio-PipeWire / V4L2), packaging, code signing and entitlements for the microphone and camera on macOS and Windows | the app itself captures the microphone and camera: OS consent prompts (macOS TCC entitlement and usage strings), an always-visible "in a call" indicator is a requirement, nothing may start without the user's action; every ringing reply is a write | highest: tracks a closed vendor protocol that changes with the SDK (the SDK is at 2.34.0 and 6.8.0 in this build); terms of use for a third-party client **not determined**; the account could be flagged; the older engine's `CallingMessage` path (R-signalling §3) is the only signalling that is visible in the messenger bundle, and whether the server still serves it: not determined |
| **D. Nothing** | none | none | none | none; the card keeps no call button (the spec's "no unavailable controls" rule applies) |

Not known, in short: the flag values of the account; whether the older `CallingMessage` engine is served to the account; the media signalling of the Telemost client; the licence and terms of the vendor's SDK; the mapping from a 1:1 `meeting_info` to a shareable link.

## Decision (task 5.5)

Date 2026-12-01. **Decided by the main session; the user may override any line.** The user's answers to O1 («is the link hand-off acceptable as the first slice?») and O6 (which «Ещё» items) were not given; this decision narrows the recommended default of O1 and records O6's default (see `research-more.md` "Decision"). Task 5.3 (the live observation of call events with the user as the caller) was **not run**; the reasons are under "5.3" below.

### The decision per option

| Option (R-media §3) | Decision | Reason |
|---|---|---|
| **A. Call events in the timeline, reads only** | **Go**, now: change `add-call-events` | The cheapest slice and the one issue #48's acceptance names first («call and meeting events in the timeline without any media transport»). Pure reads of history the app already loads; one wire variant, one model variant, one row; no allow-list change, no write, no permission cost on any platform. The entry is today a grey placeholder and `[PersonalMeetingEndedMessage]` in the chat list. |
| **B. Hand the link to the system browser: JOINING a running meeting** | **Go**, gated: change `add-join-meeting-link` | No write by the app: the browser page joins under its own session and its own microphone and camera prompts; the app builds one `https` link and opens it. **It is a go only if its own research determines the id-to-link mapping and the host** (R-media §1 and "Not known" below are exactly that gap); otherwise its task 0.3 closes it as a no-go with a comment on #48. |
| **B. Hand-off: STARTING a call** (`create_personal_meeting`, `create_meeting`, `meeting_call`) | **No-go: not built** | A write that **rings the other person** (visible, not undoable); `create_personal_meeting` is not in `ALLOWED_METHODS` and would be the first call write; the mapping from the reply's `meeting_info` to a link is not determined (R-signalling §2, R-media §3); the user did not ask for it. A change `add-start-call-from-card` would be written **only** on the user's wish, with its own `[live][approval]` write check (one real ring of the user's own second account, never a colleague), a guard that `BT_WRITE_ONLY_CHAT` refuses, and a confirmation. |
| **C. A native WebRTC stack with the vendor's signalling** | **Rejected** | Very large effort; the vendor's media signalling, licence and terms for a third-party client are **not determined** (R-media §2); the app would capture the microphone and camera on three platforms (macOS TCC, Windows, Linux portals), the highest permission, privacy and maintenance cost; the vendor's SDK versions move (2.34.0 and 6.8.0 in this build); the account could be flagged. Issue #48's own acceptance says no microphone or camera access without an explicit design and per-platform permission handling. Not revisited unless the user asks and the licence question is answered. |
| **D. Nothing** | **Not chosen** (A and B-join are) | D is the fallback only for what is rejected above: **the card keeps no «Звонок», «Видео» or «Ещё» tile** (the `user-card` rule «no unavailable controls»; proposal decision 6; design D2 is unchanged: the tile row appears with the first working action). Neither A nor B-join adds a control to the card. |

### 5.3, the live observation, is not run

It asked for a ringing event, a missed-call entry or a call message to be observed while the user calls the account. **It is not needed for A and B-join**, which read entries the account already holds, and the ringing (`IncomingCall`, `Ringing`, `OutgoingRingingEnded`) is a signalling exchange the app **does not consume and does not answer** (the replies `NotifyRinging` and `EndRinging` are writes; the web client of the called account sends them by itself, R-signalling §3). What the live read of history and of the chat entry has to show is moved into the two follow-up changes' own research: `add-call-events` 0.2 (which call entries the account's history holds, their keys and enum values, whether the author is the caller) and `add-join-meeting-link` 0.2 (the chat entry's `MeetingInfo` while a meeting runs, needs the user). Task 5.3 stays open and non-gating; nothing in this change waits for it, and the live slot is not taken by this task.

### The follow-up changes created

Both were created with `openspec new change` and carry a proposal, design, tasks, a spec delta and a `research.md`, in the style of the sibling changes. **Names differ from the ones tasks.md 5.5 expected (`add-calls-from-card`):** neither slice is attached to the card, so the names say what they do.

| Change | What it holds | Units | Gate |
|---|---|---|---|
| `add-call-events` | the decoder of the four call bodies, `MessageBody::Call`, one muted line in the timeline and the same text in previews; no action, no write | P (probe, alone), C (one merge) | research 0.2 (live, reads only) before 0.3 fixes the artifacts |
| `add-join-meeting-link` | the «Активный звонок» bar with «Присоединиться» under the header while the chat's meeting runs, the link built from a validated id and a fixed host, opened in the system browser | P (probe, alone), J (one merge) | research 0.1, 0.2 (live, needs the user), **0.3 go / no-go**; J starts after `add-call-events` unit C (shared files) |

Neither change has a microphone or camera code path, a write, or a request not already sent. Neither edits `DEPENDENCIES.md`; the Integrator adds the sections.

### Corrections to the sections above

- R-media §3 says the repository «has no socket write at all»; it has: `write.rs` pins `WRITE_METHODS = ["push"]` with four `ClientMessage` variants (`Plain`, `SeenMarker`, `Typing`, `Reaction`), and `manage.rs` the creation writes. **None is a call, report, block, clear-history or hide-chat write**, which is the fact the analysis uses; no conclusion changes.

### Still not known (carried into the two changes' research)

The flag values of the account; whether the older `CallingMessage` engine is served to it (`add-call-events` 0.2 sees it as a `CallInfo` entry or not); the media signalling and the licence of the vendor's SDK (matters only for option C); the mapping from a meeting id to a shareable link (`add-join-meeting-link` 0.1, 0.2).

### The comment for #48 (task 5.6, written by the Integrator)

«Decision record: `openspec/changes/add-user-card-actions/research-calls.md` "Decision" (main session, 2026-12-01). First slice A (call and meeting events in the timeline, reads only) is proposed as `add-call-events`; joining a running meeting in the browser as `add-join-meeting-link` (gated by its own research of the id-to-link mapping). Starting a call from the app is not built (it rings the other person); a native media stack is rejected. No microphone or camera code is in either change.»
