# Design

## Context

See `proposal.md` (the request, decisions 1-8, open questions O1-O5) and `research.md` (R1 the texts and enums from the public bundle, build 3.7.5; R2 the live read of the account's newest history pages and its "Amendments", all applied here by task 0.3). In short:

- A call entry is a `SystemMessage` with one of three body keys; `system_body` (`wire.rs`) keeps only the first key as `WireBody::System { kind, text }`, the adapter turns it into `MessageBody::Unsupported(kind)` (`yandex_backend.rs` `body()`), the timeline draws «Сообщение типа «…» пока не поддерживается» (`timeline.rs`) and the chat list shows `[kind]` (`MessageBody::preview_text`).
- Everything the row needs is in the message the app already loads. **No request is added**, nothing is written, no cache schema beyond one new `MessageBody` variant.
- The enums are from the bundle (`add-user-card-actions/research-calls.md` R-signalling §5): `MeetingEndedReason` (`DECLINED 0`, `CANCELED 1`, `USER_DISCONNECTED 2`, `TIMEOUT 3`, `EMPTY 4`, `ABANDONED 5`), `CallType` (`VIDEO 0`, `AUDIO 1`). **What the account's history really holds (R2, 3572 messages of the newest page of 119 chats):** `PersonalMeetingEndedMessage` 31, `MeetingStartedMessage` 75, `MeetingEndedMessage` 96, **`CallInfo` 0**; every enum value is a **number** (0 names); a personal `Reason` is `2` in 28, `1` in 1 and absent in 2; a personal `CallType` is `1` in 31 of 31; `DurationSeconds` is a number in 28 of 31; a group entry carries nothing but the meeting id (and `CallType` `1` in 17 of the ended ones).
- **Reading of the counts** ([INFERENCE]): the server leaves out a field whose value is the enum's zero or a false flag (`IncrementUnreadCounter` is present in 1 of 31, `DurationSeconds` absent in 3, `CallType` absent in group entries; the same pattern would make an absent `Reason` the zero value `DECLINED` and an absent `CallType` `VIDEO`, the web client's «video when absent» rule). R2 cannot tell this reading from "the field was not set"; D2 and O4 treat an absent reason accordingly.

## Goals / Non-Goals

**Goals:** a call or meeting entry reads as what it is, in the timeline, the chat list, previews and notifications; nothing else about the app changes.

**Non-Goals:** see `proposal.md` (no start, no answer, no ringing, no media, no card or header button, no join, no direction, no entry of the older call engine).

## Decisions

### D1. The wire type

`WireBody::Call(WireCall)` next to `System`, produced by a branch in the decoder **before** `system_body`. `WireCall` is `Personal { reason: Option<i64>, duration_secs: Option<u64>, video: bool }`, `GroupStarted`, `GroupEnded`. **The older engine's `CallInfo` is not decoded** (R2: 0 of 3572 messages; Amendment 2): such a body stays `WireBody::System` and shows as the unsupported placeholder, as today.

- **Branch by the presence of a key, not by the first key.** The branch looks, in this order, for `PersonalMeetingEndedMessage`, `MeetingStartedMessage`, `MeetingEndedMessage` in the system message and takes the first present. Reason (Amendment 8): `system_body` takes the first key that is not `ChatId` or `PayloadId`; the system message carries a sibling `IncrementUnreadCounter` beside the body key in 1 of 31 personal entries, and with the default key-sorted JSON map of `serde_json` (not run, [INFERENCE]) the first key of that entry is `IncrementUnreadCounter`, not the body name. The branch is correct either way.
- **Numbers only.** `Reason` is `Some(n)` when the value is a JSON number that fits `i64`; an absent key, a name (a string) or any other form is `None`. No name is parsed: no account entry holds one (Amendment 1). `DurationSeconds` is `Some(n)` when it is a non-negative JSON integer, otherwise `None`.
- **`video`** is `true` when the `CallType` key is absent or its value is the number `0` (`VIDEO`; the web client's rule and, by the reading above, the server's own omission of a zero), `false` for the number `1` and for every other present value (a present value the client does not know is not called video). Observed: every personal entry holds `1` (31 of 31), so the «absent is video» rule is not seen on a personal entry; it is covered by the bundle and by fixtures only.
- `GroupStarted` and `GroupEnded` carry nothing: the entries hold nothing but the meeting id (Amendment 7), and no id is read (rule 3, privacy). `CallType` of the group entries is not read.
- No id is read. A body that carries one of the keys but nothing readable still decodes (to a `Personal` with `None`s and `video` true by the absent-type rule, or to the group unit variant) so the row says «Звонок» / «Видеозвонок», not the unsupported placeholder.

### D2. The model and the one text function

`MessageBody::Call(CallEntry)` in chat-core, `CallEntry` = `Personal { video, outcome, duration_secs }`, `Group(GroupCall::{Started, Ended})`; `CallOutcome` = `Completed | Missed | Declined | Canceled | Unknown`. (No `Failed`: its only producer was the older engine's `FAILED`, dropped in D1; rule 3.) The mapping is **one pure function** `Personal.reason` → outcome (a table, in the adapter so chat-core does not know server enums):

| `Reason` | Name | Outcome | Seen in the account (R2) |
|---|---|---|---|
| `2` | `USER_DISCONNECTED` | Completed | 28 |
| `1` | `CANCELED` | Canceled | 1 |
| `0` | `DECLINED` | Declined | 0 as a number |
| `3` | `TIMEOUT` | Missed | 0 |
| `4`, `5` | `EMPTY`, `ABANDONED` | Completed (the web client reads both as success, `research-calls.md` §5) | 0 |
| absent, a name, any other number | | Unknown | absent 2 |

**An absent `Reason` stays `Unknown`** («Звонок»): R2 cannot tell "declined, zero omitted" from "not set" (Amendment 3, [INFERENCE] above), and a wrong «Звонок отклонён» is worse than the neutral line (proposal decision 3). The user may override it (O4); the change to the table is one row. The rows marked 0 in the last column are covered by fixtures and the bundle only; 3.1 records them as not observed unless the account shows them.

Texts (the web client's own keys `call.info_status.*` and `call.*.system_message_*`, `research.md` R1; the web client has separate video texts only for a missed call. The app's own words are only the neutral «Звонок» / «Видеозвонок» and «Групповой звонок начался»):

| Outcome | Voice | Video |
|---|---|---|
| Completed | «Звонок завершён» | «Звонок завершён» |
| Missed | «Пропущенный звонок» | «Пропущенный видеозвонок» |
| Declined | «Звонок отклонён» | «Звонок отклонён» |
| Canceled | «Звонок отменён» | «Звонок отменён» |
| Unknown | «Звонок» | «Видеозвонок» |

Group: «Групповой звонок начался» and «Групповой звонок завершился» (`system_message_ended`). `CallEntry::text()` (chat-core) returns that line; `MessageBody::preview_text` returns `text()`. The timeline's `call_row_text(entry, author)` (desktop, `format.rs`) adds the duration for a `Completed` personal call with a non-zero duration (« · 5 мин 12 с», a small helper next to `duration_label`) and, for a started group call whose author's name is known, says «{author} начал(а) групповой звонок» (the web client's text). The author of every started entry is a person (R2: 75 of 75 have one; 6 of them the account itself), so the name is known whenever the app knows that person.

**Direction is not part of the text.** The author of a personal entry is the account in 19 and another person in 12; that does not say which side called, and a call entry has no callee field (Amendment 6, O1). The web client's «Входящий» / «Исходящий» are not used.

**Entries are not paired.** A started and an ended entry of one meeting are two lines, in the order of their send times; the app keeps no "ongoing" state (all 75 started entries of the newest pages have an ended entry, R2; a running meeting is `add-join-meeting-link`).

### D3. The row

`timeline.rs` `body()` gets a `MessageBody::Call` arm only for the **text**; but a call row is not a bubble, so the row function (the one that decides the bubble, the author line and the time) branches before the bubble for a call: a muted, centred line (`msg-{ts}-call`), the send time at the end of the line, no author line, no avatar, no reactions, no read marker, no selection highlight. Its vertical size is one line plus the same gap as a bubble, so the timeline's row-height measuring and the scroll anchoring need no special case (a test pins the measured height for a call row between two messages). The day separator logic is unchanged (a call row counts as a message of its day). The line is a single one-line text: it uses the one-line ellipsis helper of `fix-text-ellipsis` as it exists on `main` when unit C starts and never a raw `.truncate()` (the gate's clippy deny).

### D4. No actions

Every exhaustive match on `MessageBody` and every `matches!(.., Unsupported(_))` that decides an action gets the call variant treated like `Unsupported`: `selection.rs` copies nothing (`None`), `composer.rs` allows no reply, no edit (a call is never own text), no forward (#29), no react or pin or importance (the context menu lists only what applies to a message with content; for a call row it lists none, so a right click opens nothing; the right-click handler is in `timeline.rs`). A test per match pins it. Deleting is not a call-row action either: the server's own rule for system messages is not observed, so none is offered.

### D5. The cache

`MessageBody::Call` serialises with `serde` like the others, no schema change otherwise. A row cached before this change is `Unsupported("PersonalMeetingEndedMessage")`, or, for an entry with the sibling flag, possibly `Unsupported("IncrementUnreadCounter")` (D1), and shows the placeholder until the server's copy of that part of the history replaces it (the same rule as a voice message cached by an earlier version, `message-history`); a test loads such a row and expects the placeholder without an error. A cache written by this version and read by an older one is not supported (the app has no downgrade path anywhere).

### D6. Privacy and logs

A call row has no name, id or text of anybody except the starter's display name in the row (already shown for the user's own messages). At `debug` and above the decoder logs nothing about the body; the probe prints shapes and counts only.

### D7. Merge units

Rule 3 forbids a wire variant, a model variant or a text function with no consumer, and the adapter's `body()`, `preview_text` and the exhaustive matches fail to compile the moment a variant is added. So:

- **P (probe)** = 1.1, alone: the probe command is its own consumer; merged (`e4c6fdb`).
- **C (events)** = 2.1-2.5 and their tests as **one merge**: decoder, model, adapter arm, row and the exhaustive matches compile together and the row is the first consumer of the text. Its files and what holds them are in `tasks.md` "Unit C: files and holders". Inside the unit (rule 1) 2.1-2.3 (`wire.rs`, chat-core, `yandex_backend.rs`) may start on `integ/add-call-events` as soon as their own files are free, and 2.4, 2.5 start when the desktop files held by other units are merged; nothing reaches `main` before all five are in and the gate has passed.
- The live app check 3.1 and the gate come last.

## Risks / Trade-offs

- **The account's history is read only as the newest page of each chat** (R2). An older part may hold older-engine `CallInfo` entries or outcomes (`DECLINED`, `TIMEOUT`, `EMPTY`, `ABANDONED`, video) that no newest page holds; the unknown-value fallback means a surprise reads «Звонок», never a wrong outcome, and an undecoded `CallInfo` stays the placeholder (O5).
- **An absent `Reason` reads «Звонок».** If it is really `DECLINED`, 2 of 31 observed personal calls read less than the web client says (O4).
- **No direction.** The web client says «Входящий» / «Исходящий»; the counts do not say which side an entry's author is (O1).
- **Notification noise** (O2): every call line that arrives as a new message notifies.
- **A call that is still running has no row yet** (the ended entry is written when it ends; a started group entry has its own line the moment it is written); the app shows only what the server has written. `add-join-meeting-link` handles a running meeting.

## Open Questions

O1-O5 of `proposal.md`; each has the default that unit C implements. The questions of the research are closed: the server writes enums as numbers (R2), and a started group meeting without an ended entry does not occur in the newest pages (`unmatched=0 of 75`).
