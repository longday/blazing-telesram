# Research: joining a running meeting through the browser

## R1. What is known (static, 2026-12-01)

Source: the public web client bundle, build 3.7.5, root `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/`; no account was read. Details are in `add-user-card-actions/research-calls.md` (R-signalling §2, §5, §6; R-media §1); the parts that matter here:

- A chat entry and a history entry carry `MeetingInfo { MeetingId, ChatId, Status, Version, CreateTimestamp, ParticipantsCount, MaxParticipantsCount, IsVideoCall }` (bundle, `deserealizeYambMeetingInfo` / `MeetingInfo`). Which `Status` values mean «running»: **not determined**.
- The web client draws an **active call bar** for a chat whose meeting is running: the texts of `web/lang-ru.chunk.js` group `chat_active_call_bar` are `title` «Активный звонок», `button_join` «Присоединиться», `button_return` «Вернуться к звонку» (when this client is already in it), `description` «{count} участник(а/ов)». The app copies the first two only.
- The Telemost link form is `https://<telemost host>/j/<id>` (`connectToConference`); the hosts named are `telemost.yandex.ru` and `telemost.360.yandex.ru` (and test variants); joining by link reads `GET .../conferences/:conferenceUrl/connection` and a reception call returning `uri` (the conference id). **Whether a messenger `MeetingId` is the `<id>` of that link: not determined.** Which host an account uses (the `isB2bUser` / `isTeam` page values): not determined.
- The flags that gate calls for the account (`calls`, `enableTelemostGroupCalls`, `enableGoloom`, `isTelemostSupported`) are server-provided per account and unread (`research-calls.md` §6).
- Joining a meeting needs no write by the messenger client: it is the media page's own join, in the browser, under the browser's session and consent prompts (R-media §1: the permission policy and the media access are the page's).

## R2. How the web client joins (task 0.1, static, 2026-12-01)

Reads only: cookie-less `GET` of public files, no account, no session, no write, nothing run on the host but the downloads (kept outside the repository and deleted afterwards). One generic desktop-browser `User-Agent` string was sent. Names, key paths and enum values are recorded; no code is copied (the minified module numbers and local names are pointers for the next reader and change with every build).

**Build and files.** `GET https://yandex.ru/chat/` answered 200 (`text/html`, 124 973 bytes) and names the build: page value `version` **3.7.5**, `frontendConfig` 197. (The response set a cookie; none was stored or sent back.) Assets under the root `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/` (all 200, `br`, sizes are decoded bytes, sha-256 prefix in brackets):

| File (under the root) | Bytes | Read for |
|---|---|---|
| `main.js` | 1 467 386 [2e22ef31b23c] | `MeetingStatus` enum |
| `web/app.js` | 4 125 153 [bc2e4c19eeb1] | meeting store, selectors, join action, controller, link helpers, deep-link bootstrap, polling |
| `web/ui.chunk.js` | 1 637 991 [c3969f595fcf] | chat view, the bar, the meeting frame |
| `web/meetings.chunk.js` | 16 516 [282564f7fa1b] | call panel and incoming-call widgets (nothing about the bar) |
| `web/sidebar.chunk.js` | 117 564 [1e63f147be73] | the join-by-number modal |
| `web/lang-ru.chunk.js` | 185 306 [cac51b2b02bd] | texts |
| `web/ui-additionals.chunk.js`, `web/info-panel.chunk.js`, `web/calls.chunk.js`, `web/search.chunk.js`, `web/settings.chunk.js`, `web/quick-access-panel.chunk.js`, `web/message-editor.chunk.js`, `web/global-bar.chunk.js`, `server/ensureReact.js` | 1 890 881, 609 791, 85 898, 41 042, 230 190, 348 534, 1 282 607, 252 700, 365 | only searched for the same symbols; nothing found that the files above do not already show |

The Telemost pages themselves (`telemost.yandex.ru`, `telemost.360.yandex.ru`, `yandex.ru/j/...`) were **not** fetched: they are outside the permitted reads of this task.

### Q1. The bar and the action of its join button

- Bundle shows: the bar is drawn in the chat view (`web/ui.chunk.js`, module 9126, view `eF`, container `eH`; scope name `meeting_chat_bar`, controls `btn_join_meeting`) **only when** the user is a member of the chat, the chat has a meeting of type `reduced` or `full` (the chat entry's, not a meeting without a chat), and the router is not on the meeting route (`lU`, `web/app.js` module 47518).
- Bundle shows: the meeting comes from the selector `kG(state, chatId)` (`web/app.js` module 62841): `meetings.mapChatIdToMeetingId[chatId]`, then the "visible meeting" check (see Q4), and the chat gate `C(state, chatId)`: **group** chat: `isTelemostSupported` and the page flag `enableTelemostGroupCalls >= 1` and the server config's `meetings` restriction accepts this kind of chat (`private`, `channel`, `namespace`, `is_business`; module 14345 `G7`); **private** chat: `isTelemostSupported`, the page value `telemost1v1Tags` contains `incoming`, and the partner is not a robot.
- Bundle shows: the button reads «Вернуться к звонку» when this client is already in that meeting (the active meeting's id equals the chat's), otherwise «Присоединиться»; it is shown only when the user is already in it **or** is not anonymous; it is disabled when `isTelemostSupported` is false or (not already in it and the messenger is not synchronised).
- Bundle shows the click (`ui.chunk.js` `eV`): already in that meeting → the join action at once with that call's settings; otherwise the action `qP` (`web/app.js` module 90109): **no active meeting → `onProceed` at once**; an active meeting that is not waiting "continue in browser" → a modal «Открыть страницу в новой вкладке?» («Если открыть в этой, вы отключитесь от звонка»; «Открыть в этой» / «Открыть в новой»).
- Bundle shows the join action `_T` (module 90109 export): `joinMeeting({ chatId, meetingId, roomId: none, callSettings, source: "chat_bar" })` on the meeting controller (`web/app.js`, class with `loadMeeting` / `joinMeeting` / `toLoadingState`). **The web client joins inside the messenger page**: the controller loads the Telemost page in an iframe (`MeetingIframeContainer`, `ui.chunk.js`; permission policy of R-media §1). In the code read there is **no messenger registry method between the click and the frame load**; the Telemost side then calls its own front API (`GET .../conferences/<conference url>/connection`, R1). Not traced end to end: what the frame does after it loads.

### Q2. How the target is built from `MeetingInfo`

- Bundle shows: the chat entry's `MeetingInfo` is read **verbatim**: `meetingId` = `MeetingId` (`web/app.js` `eU`, called for `Chats[].MeetingInfo` and for a chat's `MeetingInfo`), and the bar passes that value unchanged as `meetingId` to the join action. No transformation of the id between the chat entry and the controller.
- Bundle shows: the address of the meeting frame is built by a function in `ui.chunk.js` (near offset 738 958 in this build; arguments: the meeting id, the chat id, options) that does `new URL(<meetingId>)` on its first argument: **the controller's `meetingId` is an absolute URL**, not a bare number. Consistent with that: the replies of the Telemost front API map `uri` into `meetingId` (`web/app.js` module 12879: create-conference and reception replies), the controller sends `conferenceUri: <meetingId>` to the frame, and a "meeting without chat" carries the `uri` as its id. **Inference (not observed): the messenger's `MeetingInfo.MeetingId` of a chat meeting is the conference URL itself, `https://<telemost host>/j/<digits>`.** Whether the live id has that shape (starts with `https://`, or is digits) is the question of 0.2; if it is a URL, the host is inside the id and the host constant of design D3 is not the source of truth.
- Bundle shows the helpers that take **either form** of an id (`web/app.js` module 71301): `qw(id, trustedOrigins)` returns the digits of `<trusted origin>/j/<digits>` (the pattern `/j/(\d+)` followed by end, `/`, `?` or `#`) or the id itself when it is all digits (`^\d+$`), else nothing; the trusted origins are the page's own origin, `commonUrl`, `legalUrl`, `telemostCommonUrl`, `telemostLegalUrl`, `telemostConferenceUrl` and its `.360.` twin. Used for the desktop-app deep link, the broadcast short id and the join-by-number modal.
- Bundle shows the link forms:
  1. **`https://<host>/j/<digits>`**: the Telemost conference link. Builders: `TC(config, id)` (against `telemostConferenceUrl`, used to turn a typed number into the URL for the reception call `getConferenceReception`), `bZ(config, id)` (against the host of Q3; the desktop-app deep link is `telemost://` + that URL, `web/app.js` module 46792; skipped for on-premise and Linux), and the link builder `et` (`<base>/j/<digits>`). The numbers are decimal digits only.
  2. **the frame address**: the meeting URL with its **path `/j/` replaced by `/private-join/`** when the page's Telemost UI is on (`isTelemostUIEnabled`: not read), plus query parameters for the embedding (`embed`, `lang`, `theme`, `call_type` = `direct` for a chat meeting, `mic`, `camera`, `selectedUid`, `user_guid`, `client_instance_id`, and for a 1:1 `is_one_on_one`, `wait_accept`, `disable_local_recording`). Its **host is replaced by the hostname of the page config value `telemostUrl`** when set (class extending `URL` in `ui.chunk.js`). This is the embedded page, **not** a standalone join page.
  3. **the messenger itself in a new tab** (the modal's «Открыть в новой»): the current messenger URL with the chat route and the search parameters `action=meeting_action` and `meetingAction=<JSON>` with the keys `type: "joinMeeting"`, `chatId`, `meetingId`, optional `roomId` and `callSettings` (`camera`, `mic`, `skipConnectionScreen`), `source` (`web/app.js` module 47207). On load the bootstrap reads it and, after the first sync, dispatches the join action (`web/app.js`, near the end of the bundle). It needs the browser to hold a messenger session.
  4. a Telemost link **inside a message** is recognised as a deep link (`web/app.js`, deep-link table before the module 47886: an origin in `telemostCommonUrl` or `telemostLegalUrl`, unless `isTeam`, or any trusted origin with `/j/<digits>` via `qw`) and the click runs the join-by-number action `U6(digits)` in the page (the confirm modal first when the client is in a different meeting). The join route of the page calls `getConferenceReception(TC(config, digits))`, reads `uri`, `room_id`, `is_legal_entity` and the default permissions from the reply and joins with `meetingId = uri`, no chat id (`ui.chunk.js`, route component, source `join-route`). Not traced: the exact hop from `U6` to that route. Errors the route distinguishes: 403 `FraudUser`, 403 `TelemostUserKickedWithBanError` («Вас удалили из звонка», 24 hours), 404 / `ConferenceNotFound` («Такого звонка нет»), anything else «Звонки сейчас недоступны».
- **No standalone page is ever opened by the bar.** The bundle opens `https://<host>/j/<digits>` in a tab nowhere in the code read; the only new-tab target of the bar is link form 3. So "the browser opens Telemost's join screen for that meeting" is **not shown by the bundle**; it rests on the Telemost front API's own link form (1) and on 3.1 (the user's observation).

### Q3. Which host

Page values of the anonymous `GET https://yandex.ru/chat/` (tld `ru`; **public constants, not the account's**): `telemostCommonUrl` = `https://telemost.yandex.ru`; `telemostConferenceUrl` = `https://telemost.yandex.ru`; `telemostLegalUrl` = `https://telemost.360.yandex.ru`; the config value `telemostUrl` = `https://yandex.ru`; `isB2bUser` false, `isTeam` false, `isLegalDomain` false, `isOnPremise` false, `isTelemostSupported` true (the anonymous page's own values). The static flags the page carries: `enableTelemostGroupCalls` 3, `enableGoloom` on, `telemost1v1Tags` = `incoming,outgoing,extending` (anonymous defaults; the account's are server-provided).

- Bundle shows: `X(config)` = `isB2bUser ? telemostLegalUrl : telemostCommonUrl` (`web/app.js` module 71301): the host of the desktop deep link, of the link builder and of the conferences-history frame. The reception call uses `telemostConferenceUrl`. The meeting frame's host is the id's own host, overridden by `telemostUrl`'s hostname (Q2, form 2).
- Bundle shows: after a reception reply the page compares `is_legal_entity` with its own `isLegalDomain` and, when they differ, **replaces the page's host** by the other of `telemostCommonUrl` / `telemostLegalUrl` (and the `-dev` / `-qa.dsp` test pairs) and reloads (`web/app.js` module 47886). So the two hosts serve different account classes (a 360 organisation uses `telemost.360.yandex.ru`); what the server answers for a legal-entity conference opened on the common host: **not determined**.
- **Which of the two hosts the user's account gets** (`isB2bUser`, `isTeam`, `isLegalDomain` are per-account page values the app does not read): **not determined**. `isTeam` (internal staff) switches off the deep-link recognition of both Telemost hosts; its host: **not determined**.

### Q4. Which `MeetingInfo.Status` values the bar treats as running

- Bundle shows: enum `MeetingStatus` `CREATED = 0`, `ACTIVE = 1`, `ENDED = 2` (`main.js`; the same in `web/app.js` module 24229 as `e0`). The chat entry's reader maps `Status` missing or 0 to `CREATED` (`Status || CREATED`; proto3 omits the zero value), `Version` and `CreateTimestamp` and `ParticipantsCount` missing to 0.
- Bundle shows the "visible meeting" check `O` (`web/app.js` module 62841), the only place the bar's meeting is chosen: a meeting is shown when the status is **not `ENDED`**, **and** not (`ACTIVE` with `participantCount <= 0`), **and** the chat gate `C` of Q1 holds. So **`CREATED` and `ACTIVE` with at least one participant mean running**; `ENDED` and an `ACTIVE` with none do not. Statuses outside 0 to 2: the code does not name them; as written they pass the first two tests. The wire form of `Status` (number or name): the client compares with the numeric enum; **to be confirmed live (0.2)**.
- The participant count on the bar is `ParticipantsCount` (a plural text «N участник/а/ов», «Нет участников» for none).

### Q5. A personal 1:1 meeting

- Bundle shows: a **private chat has a bar** under the gate of Q1 (the `incoming` tag, a partner that is not a robot); its title is «Идёт личный звонок» (a group's is «Идёт групповой звонок»); the button and the join action are the same (Q1); the frame is the same builder with `call_type=direct` and the 1:1 parameters (Q2, form 2).
- Whether the 1:1 meeting has **a standalone joinable page** at `https://<host>/j/<digits>`: **not determined** (the bundle only embeds it; the `/private-join/` path of the frame address names a separate page kind).

### Q6. The user is not the meeting's member

- Bundle shows: **no bar** for a user who is not a member of the chat (Q1); a signed-out (anonymous) user sees no join button. The join route's reception call (Q2, form 4) takes the conference number only, no chat id; the errors it maps are 403 / 404 / ban of 24 hours (Q2, form 4). In the ringing path the server's ignore reason `not_chat_member` exists (R-signalling §3). What the Telemost page itself shows a guest: **not determined**.
- Bundle shows: the bar path runs inside the messenger page, under the messenger session of that browser; the bundle does not show what the Telemost page needs from a visitor, and whether it admits an unauthenticated one to a conference: **not determined** (not fetched).

### Q7. What keeps the chat's meeting fresh in the web client

- Bundle shows (`web/app.js`, reducer `meetings`): a meeting enters the store from (a) every chat update (`Chats[].MeetingInfo` of a chat-list or history reply), (b) a periodic task `pollMeetings` that calls `history { Limit: 0, HasMeeting: true }` (a read of the chat list **filtered to chats with a meeting**, period of the order of a minute, built from 1 min and 10 s; the exact backoff not read), (c) `get_meetings_info` (`reduced`) for the previous meeting id of a chat whose meeting id changed. A **newer `Version` replaces, an older or equal one is ignored**; a stored non-"without chat" meeting that is **absent from a poll** reply and older than a threshold is **set to `ENDED` locally**. Whether a push carries the change (R-signalling §3 names `MeetingCallingMessage`, which carries a `MeetingInfo` for ringing only): **not determined**; for 0.2.

### Corrections to R1

- R1 says the bar's `title` is «Активный звонок». In 3.7.5 that text is `chat.active_call_bar.title`, the bar of the **older native incoming call** (`incoming_call_chat_bar`, drawn when `shouldShowIncomingCallChatBar`; its button is also «Присоединиться»). The **meeting bar's** texts are `meetings.chat_active_call_bar`: `group_title` «Идёт групповой звонок», `title` «Идёт личный звонок», `description` plural «{count} участник/а/ов», `description_no_members` «Нет участников», `button_join` «Присоединиться», `button_return` «Вернуться к звонку». Tasks 2.3 and 2.4 and design D4 name the bar «Активный звонок»: the wording is for 0.3 to settle (the app's own text need not copy the web client's).
- R1 says the Telemost link is `https://<host>/j/<id>` "with `<id>` the messenger `MeetingId`": the bundle suggests a stronger statement (Q2: the `MeetingId` may be the whole URL), still to be confirmed by 0.2.

### Summary for 0.3 (inputs, not decisions)

| Question of 0.1 | Result |
|---|---|
| Handler of the bar's join button | shown (Q1): join action `_T` with `meetingId` = the chat entry's `MeetingId` verbatim, joins **inside the messenger** in an iframe; no standalone-page open in the bundle |
| Link built from `MeetingInfo` | **partly determined**: the conference link form is `https://<host>/j/<digits>`; the bundle implies `MeetingId` is that URL (inference) or digits (the helpers accept both); the shape live is for 0.2 |
| Host an account uses | **not determined** per account; rule `isB2bUser ? telemost.360.yandex.ru : telemost.yandex.ru` (Q3); if the id is a URL its own host applies |
| Running status values | **determined**: not `ENDED`, and not `ACTIVE` with 0 participants (Q4); wire form to confirm |
| 1:1 meeting bar and page | bar **yes** (flag-gated); standalone page **not determined** |
| Non-member | no bar; the link's reception call takes only the conference number; whether the server admits a non-member, and the Telemost page's own behaviour, **not determined** |

Consequence for the go criterion of 0.3 ("the link form and host are determined from the bundle **and** the observed id has the shape that fits it"): the form is determined; the host is determined only as a rule whose input (`isB2bUser`) the app does not have, unless the live `MeetingId` carries its own host; so **0.2 must record whether `MeetingId` starts with `https://` (and its host's class, never the value), or is digits only, and its length and character class**. If the id is digits, a host constant is needed and the per-account choice is open; if it is a URL, the validator must accept only a fixed set of hosts and `/j/<digits>` and rebuild the link from the digits, rejecting every other shape.

## R3. What the account's chat entry holds (task 0.2, live, reads only, 2026-12-30)

The agent, with the user's approval, started one meeting from the web client in a throwaway group of the user's own two accounts and hung up two minutes later. The embedded browser had no camera or microphone permission and could not show the call page, so **nobody ever joined**.

- **While it ran:** `bt-probe meeting-info`: 1 of 122 entries, a group, carried `MeetingInfo` at its top level: `ChatId` (string, equal to the entry's id), `MeetingId` (string), `CreateTimestamp`, `MaxParticipantsCount`, `Version` (numbers). `Status` and `ParticipantsCount` were **absent**, which is `CREATED` (Q4).
- **`MeetingId` is the conference link itself**: `https://telemost.360.yandex.ru/j/` and digits, 71 characters in all (38 digits). It confirms the inference of Q2, and the host comes with it.
- **After it ended** the entry had no `MeetingInfo` at all. The server ended it about 110 s after the hang-up.
- **Pushes:** `ChatChanged` and `MessageUpserted` (the call entry, started) at the start; `ChatChanged` one second after the hang-up; `ChatChanged` and `MessageUpserted` (the call entry, ended) at the end. The app reads the chat list again on `ChatChanged`, so the bar needs no request of its own.
- **Not observed:** `ACTIVE` with participants, `ENDED` on an entry, a personal 1:1 meeting, the common host `telemost.yandex.ru`. For these the rules of Q3 and Q4 are taken from the bundle.
- `bt-probe listen` prints whole pushes, names and texts included. A check that records push kinds must filter its output before it is stored or shown.

### Amendments

1. `MeetingId` is a whole address. The app checks it against two fixed addresses and digits and opens it; no link is built (D1 to D3).
2. Running: `Status` absent or 0, or 1 with `ParticipantsCount` above 0.
3. Groups and channels only: what a personal meeting's address opens stays "not determined" (O2).
4. The bar's title is the web client's «Идёт групповой звонок».

## Decision (task 0.3, 2026-12-30): go

The link form and the host are determined and the live value has that shape; the entry carries a running state; the status values are known.

## App check (task 3.1, 2026-12-30)

The second and last throwaway meeting in the same group, started by the agent from the web client with the user's approval, nobody joined; the release app in the VM.

- **Start, app running: the bar did not appear.** The list read made on `ChatChanged` had no `MeetingInfo` yet; a read by `bt-probe` some seconds later (less than 15 s after the start) had it. Fixed by the repeated reads of design D5. **The fix is covered by a test only: it was not seen live**, because no further meeting was allowed.
- **After a restart of the app during the meeting** the bar was there, with its title, line and button.
- **«Присоединиться»** opened the VM's browser at a page of `telemost.360.yandex.ru` that offers to continue the call in the browser. Nothing was pressed on it.
- **End:** the bar was gone 49 s after the hang-up, when the server dropped the meeting.
- **The log at `debug`** holds neither the address nor a line about the hand-off; the app sent no write for it.

## Gate (task 3.2, 2026-12-30)

VM `bt-vm`: `cargo fmt --check` clean; `cargo test --workspace` 2653 passed, 0 failed; build and clippy at the baseline. The reviewer agent read the unit in several rounds; its findings about the order of answers led to `meetings.rs`. Two remaining remarks (a lost push of the end while online) are accepted, see design, Risks.
