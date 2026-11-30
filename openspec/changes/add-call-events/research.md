# Research: call entries

## R1. Keys, enums and the web client's texts (static, done 2026-12-01)

Source: the public web client bundle, build 3.7.5, root `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/` (cookie-less GET, found from the anonymous `GET https://yandex.ru/chat/`); no account was read. The keys and enums are in `add-user-card-actions/research-calls.md` R-signalling §5 (`SystemMessage` bodies `CallInfo`, `MeetingStartedMessage`, `MeetingEndedMessage`, `PersonalMeetingEndedMessage`; enums `CallInfoStatus`, `MeetingEndedReason`, `CallType`); this note adds the texts.

The texts are the keys of `web/lang-ru.chunk.js` (`call.info_status.*` and the `meeting` group's `system_message_*`):

| Key | Text |
|---|---|
| `call.info_status.success` | «Звонок завершён» |
| `call.info_status.missed` | «Звонок пропущен» |
| `call.info_status.missed_audio` | «Пропущенный звонок» |
| `call.info_status.missed_video` | «Пропущенный видеозвонок» |
| `call.info_status.declined` | «Звонок отклонён» |
| `call.info_status.canceled` | «Звонок отменён» |
| `call.info_status.failed` | «Ошибка соединения.» |
| `call.info_status.ignored` | «Не удалось дозвониться» |
| `call.info_status.incoming_audio` / `incoming_video` | «Входящий звонок» / «Входящий видеозвонок» |
| `call.info_status.outgoing_audio` / `outgoing_video` | «Исходящий звонок» / «Исходящий видеозвонок» |
| `call.info_status.none` | empty |
| meeting `system_message_started` | «{author} начал(а) групповой звонок» |
| meeting `system_message_ended` | «Групповой звонок завершился» |

Facts: the web client has direction texts (incoming, outgoing) and a text «Не удалось дозвониться» for the `ignored` result that the app's mapping does not use (an ignored call has no `MeetingEndedReason` of its own in the bundle: the helper's second argument that turns `TIMEOUT` into `ignored` is not determined, `research-calls.md` §5). Not determined here: whether the server writes the enums as numbers or names; which of the four bodies an account's history holds; whether the entry's author is the caller. Those are task 0.2.

## R2. The live read of the account's history

(Filled by task 0.2: counts per body kind, the key paths and enum values of the four bodies, whether the author of a personal-call entry is the caller; booleans, counts and value histograms only, never an id, name, time or text.)

### Amendments

(Filled by 0.2: what task 0.3 must change in design D1, D2 and the spec.)
