# Research: call entries

## Gate

Unit C merged as `17e1715`. macOS VM: formatting, workspace build (all targets), release desktop build and workspace tests passed (2,186 passed, none failed); Clippy reported nine existing warnings. The change passes strict validation. Workspace strict validation remains blocked by the pre-existing long requirement in `restructure-chat-info-panel` (33/34 pass).

## App check

2026-12-25, release build in `bt-vm`, `BT_WRITE_ONLY_CHAT` set to a nonexistent chat. The rendered history showed distinct named group starts and group ends and completed personal calls. Completed-call previews appeared in the sidebar. No unsupported placeholder was observed for those calls. The refreshed cache held 14 completed personal calls; canceled, missing-reason, declined, missed, video, EMPTY and ABANDONED were not individually confirmed on screen. The debug log had no outbound push or bucket write. No meeting was started or joined.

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

## R2. The live read of the account's history (task 0.2, 2026-12-01, reads only)

Run: `bt-probe call-entries` (release build of `main` at the probe's merge, in `bt-vm`, the VM's `~/bt/.runtime` session) with `BT_WRITE_ONLY_CHAT` set to an id that matches no chat. The command is socket `history` reads only (nothing is written, no request was added); the output is counts, key paths and enum words, so this note holds no id, name, time or text. **Scope: the newest history page of each of the account's chats, not the whole history**: 119 chats, 0 unreadable, 3572 messages.

| Body kind (inside `SystemMessage`) | Entries | Chats | Author is the account (`own`) | Another person (`other`) | No author |
|---|---|---|---|---|---|
| `CallInfo` | **0** | 0 | | | |
| `PersonalMeetingEndedMessage` | 31 | 16 | 19 | 12 | 0 |
| `MeetingStartedMessage` | 75 | 19 | 6 | 69 | 0 |
| `MeetingEndedMessage` | 96 | 37 | 15 | 81 | 0 |

Key paths of the system message (`k/n` = entries that have it; kind of the value):

- `PersonalMeetingEndedMessage`: `ChatId` 31/31 string, `PayloadId` 31/31 string, `PersonalMeetingEndedMessage` 31/31 object, `.MeetingId` 31/31 string, `.CallType` 31/31 number, `.Reason` 29/31 number, `.DurationSeconds` 28/31 number, **`IncrementUnreadCounter` 1/31 bool (a sibling of the body key)**.
- `MeetingStartedMessage`: `ChatId`, `PayloadId`, the object and `.MeetingId`, all 75/75 (string, string, object, string); nothing else.
- `MeetingEndedMessage`: `ChatId`, `PayloadId`, the object and `.MeetingId`, all 96/96; `.CallType` 17/96 number; nothing else (no reason, status or duration).

Enum words (numbers only; **no enum value was a name**: 0 string forms among all values):

| Body | `Reason` | `Status` | `CallType` |
|---|---|---|---|
| `PersonalMeetingEndedMessage` (31) | absent 2, `1` 1, `2` 28 | absent 31 | `1` 31 |
| `MeetingEndedMessage` (96) | absent 96 | absent 96 | absent 79, `1` 17 |
| `MeetingStartedMessage` (75) | absent 75 | absent 75 | absent 75 |

Group calls: of the 75 started entries **0** have no later ended entry with the same meeting in the page (`unmatched=0 of 75`, no entry without a meeting id); the ended entries outnumber the started ones by 21 in the same pages ([INFERENCE]: the start of those calls is older than the page).

### Amendments

What task 0.3 must change or decide (facts are the counts above; [INFERENCE] marks a reading the counts do not prove):

1. **Enum form: numbers.** Every `Reason` and `CallType` the account holds is a number. D1's "a name or a number" may shrink to numbers; the unknown-value fallback stays.
2. **`Legacy` / `CallInfo`: none in the account** (0 of 3572 messages in 119 chats). D1, D2 and the spec may drop `WireCall::Legacy`, `CallInfoStatus` and the status table (the only reason to keep it is the older engine's entries in an older part of the history that this read did not reach).
3. **Which outcomes the account can show.** Seen: `Reason` 2 (`USER_DISCONNECTED`, completed) 28, `Reason` 1 (`CANCELED`) 1, `Reason` absent 2. Not seen: `DECLINED` 0, `TIMEOUT` 3, `EMPTY` 4, `ABANDONED` 5, as numbers. **An absent `Reason` is 2 of 31 entries and may be the zero value `DECLINED` 0 left out of the message** ([INFERENCE]: `DurationSeconds` is absent in 3 of 31 and `CallType` in group entries, which fits the same zero-omission; this read cannot tell the two apart). D2 maps an absent reason to `Unknown` («Звонок»); 0.3 decides whether it stays so.
4. **`CallType`: every personal entry is `1` (`AUDIO`): 31 of 31; no personal video call is in the newest pages.** The "video when absent" rule of D1 is observed only on group `MeetingEndedMessage` (absent 79, `1` 17), where D1 does not read it. The video wording of D2 is covered by the bundle (R1) only.
5. **`DurationSeconds`** is a number when present (28 of 31); absent in 3 (a missing value is `None`, as in D1; [INFERENCE]: zero).
6. **Direction (O1) is not decided by this read.** The author of a personal entry is the account in 19 and another person in 12, so the author is not always the same side. That fits "the author is the caller" and rules out "the author is always the account", but the counts carry no outcome or direction per entry and the probe has no cross-tab, so **O1 stays: no «Входящий» / «Исходящий»** unless 0.3 asks for one more read (a cross-tab of author by `Reason`, which needs a probe change owned by a task).
7. **Group entries carry nothing but the meeting id**: no name, participant, duration or reason; the starter's name comes from the entry's author, who is a person in all 171 group entries (none without an author): `GroupStarted` and `GroupEnded` stay unit variants, and «{author} начал(а) групповой звонок» has an author on every started entry.
8. **`IncrementUnreadCounter` beside the body key** (1 of 31): `system_body` takes the first key of the system message that is not `ChatId` or `PayloadId`. If the JSON map is key-sorted (the `serde_json` default; [INFERENCE], not run), the kind of that entry today is `IncrementUnreadCounter`, not the body name, so 2.1 must pick the call branch **by the presence of one of the four body keys**, not by the first key. The fixture has such an entry.
9. **The case "no call entry at all" does not apply**: 202 entries in the newest pages (31 + 75 + 96), so 3.1 can check the app against the account for audio personal calls (completed, canceled, an absent reason) and group start and end; a declined, missed, failed and a video personal call are covered by fixtures only, and 3.1 records them as not observed.

Fixture: `crates/yandex-proto/tests/fixtures/synthetic-history-calls.json`, a history reply of two chats with six system messages in the shapes above (three personal: reason 2 with a duration, reason 1 and the `IncrementUnreadCounter` sibling, no reason and no duration; a started and an ended group call sharing a meeting id; a second ended group call with `CallType` 1). **It is built from the key paths, not captured**: the probe prints no values by design, so every value is a sentinel (guids `00000000-0000-4000-8000-…`, chat ids `0/0/4444…` and `0/0/5555…`, round times, `<name>`), and the wrapper (`ServerMessageInfo` with `From`, `Timestamp`, `PrevTimestamp`, `SeqNo`, `Version`) is copied from `research-history-voice.json`.
