# Research: joining a running meeting through the browser

## R1. What is known (static, 2026-12-01)

Source: the public web client bundle, build 3.7.5, root `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/`; no account was read. Details are in `add-user-card-actions/research-calls.md` (R-signalling §2, §5, §6; R-media §1); the parts that matter here:

- A chat entry and a history entry carry `MeetingInfo { MeetingId, ChatId, Status, Version, CreateTimestamp, ParticipantsCount, MaxParticipantsCount, IsVideoCall }` (bundle, `deserealizeYambMeetingInfo` / `MeetingInfo`). Which `Status` values mean «running»: **not determined**.
- The web client draws an **active call bar** for a chat whose meeting is running: the texts of `web/lang-ru.chunk.js` group `chat_active_call_bar` are `title` «Активный звонок», `button_join` «Присоединиться», `button_return` «Вернуться к звонку» (when this client is already in it), `description` «{count} участник(а/ов)». The app copies the first two only.
- The Telemost link form is `https://<telemost host>/j/<id>` (`connectToConference`); the hosts named are `telemost.yandex.ru` and `telemost.360.yandex.ru` (and test variants); joining by link reads `GET .../conferences/:conferenceUrl/connection` and a reception call returning `uri` (the conference id). **Whether a messenger `MeetingId` is the `<id>` of that link: not determined.** Which host an account uses (the `isB2bUser` / `isTeam` page values): not determined.
- The flags that gate calls for the account (`calls`, `enableTelemostGroupCalls`, `enableGoloom`, `isTelemostSupported`) are server-provided per account and unread (`research-calls.md` §6).
- Joining a meeting needs no write by the messenger client: it is the media page's own join, in the browser, under the browser's session and consent prompts (R-media §1: the permission policy and the media access are the page's).

## R2. How the web client joins (task 0.1)

(Filled by 0.1: which action the bar's join button runs, how the target is built from a `MeetingInfo`, whether the page is the same `/j/<id>` form, the host choice, whether the join needs the user's own session.)

## R3. What the account's chat entry holds (task 0.2, live, reads only, needs the user)

(Filled by 0.2: whether a chat-list entry carries `MeetingInfo` while a meeting runs, its key paths and kinds, the `Status` values (counts and values of an enum, never an id), the length and character class of `MeetingId`, whether the entry updates when the meeting ends, and how: a push or only a reload.)

### Amendments

(Filled by 0.2: what task 0.3 must change in design D1, D2, D3 and the spec.)
