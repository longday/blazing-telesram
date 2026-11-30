# Design

## Context

See `proposal.md` (the request, decisions 1-5, open questions O1-O3) and `research.md` (R1 the texts and enums from the public bundle, build 3.7.5; R2 the live read, filled by task 0.2). In short:

- A call entry is a `SystemMessage` with one of four body keys; `system_body` (`wire.rs`) keeps only the first key as `WireBody::System { kind, text }`, the adapter turns it into `MessageBody::Unsupported(kind)` (`yandex_backend.rs` `body()`), the timeline draws «Сообщение типа «…» пока не поддерживается» (`timeline.rs`) and the chat list shows `[kind]` (`MessageBody::preview_text`).
- Everything the row needs is in the message the app already loads. **No request is added**, nothing is written, no cache schema beyond one new `MessageBody` variant.
- The enums and keys are from the bundle (`add-user-card-actions/research-calls.md` R-signalling §5): `MeetingEndedReason` (`DECLINED 0`, `CANCELED 1`, `USER_DISCONNECTED 2`, `TIMEOUT 3`, `EMPTY 4`, `ABANDONED 5`), `CallInfoStatus` (`NONE 0`, `SUCCESS 1`, `MISSED 2`, `DECLINED 3`, `FAILED 4`, `CANCELED 5`), `CallType` (`VIDEO 0`, `AUDIO 1`). Whether the server sends numbers or names, and which of them an account's history really holds, is what research 0.2 observes.

## Goals / Non-Goals

**Goals:** a call or meeting entry reads as what it is, in the timeline, the chat list, previews and notifications; nothing else about the app changes.

**Non-Goals:** see `proposal.md` (no start, no answer, no ringing, no media, no card or header button, no join).

## Decisions

### D1. The wire type

`WireBody::Call(WireCall)` next to `System`, produced by a branch in the decoder **before** `system_body`, only for the four keys. `WireCall` is `Personal { reason: Option<i64>, duration_secs: Option<u64>, video: bool }`, `Legacy { status: Option<i64>, duration_secs: Option<u64> }`, `GroupStarted`, `GroupEnded`. Numbers are read tolerantly: an enum written as a name or as a number is mapped if 0.2 shows the form, otherwise a missing or unreadable value is `None`. `video` is `true` when `CallType` is absent or is `VIDEO` (the web client's rule), `false` for `AUDIO`. No id is read. A body that carries one of the keys but nothing readable still decodes (to a `Personal` with `None`s) so the row says «Звонок», not the unsupported placeholder.

### D2. The model and the one text function

`MessageBody::Call(CallEntry)` in chat-core, `CallEntry` = `Personal { video, outcome, duration_secs }`, `Group(GroupCall::{Started, Ended})`; `CallOutcome` = `Completed | Missed | Declined | Canceled | Failed | Unknown`. The mapping is **one pure function per wire form** (a table, in the adapter so chat-core does not know server enums): `Personal.reason` `USER_DISCONNECTED`, `EMPTY`, `ABANDONED` → `Completed` (the web client reads all three as success); `DECLINED` → `Declined`; `CANCELED` → `Canceled`; `TIMEOUT` → `Missed`; anything else or `None` → `Unknown`. `Legacy.status` `SUCCESS` → `Completed`, `MISSED` → `Missed`, `DECLINED` → `Declined`, `CANCELED` → `Canceled`, `FAILED` → `Failed`, `NONE` or anything else → `Unknown`.

Texts (the web client's own keys `call.info_status.*` and `call.*.system_message_*`, `research.md` R1; the web client has separate video texts only for a missed call. The app's own words are only the neutral «Звонок» / «Видеозвонок» and «Групповой звонок начался»):

| Outcome | Voice | Video |
|---|---|---|
| Completed | «Звонок завершён» | «Звонок завершён» |
| Missed | «Пропущенный звонок» | «Пропущенный видеозвонок» |
| Declined | «Звонок отклонён» | «Звонок отклонён» |
| Canceled | «Звонок отменён» | «Звонок отменён» |
| Failed | «Ошибка соединения.» | «Ошибка соединения.» |
| Unknown | «Звонок» | «Видеозвонок» |

Group: «Групповой звонок начался» and «Групповой звонок завершился» (`system_message_ended`). `CallEntry::text()` (chat-core) returns that line; `MessageBody::preview_text` returns `text()`. The timeline's `call_row_text(entry, author)` (desktop, `format.rs`) adds the duration for a `Completed` personal call with a non-zero duration (« · 5 мин 12 с», a small helper next to `duration_label`) and, for a started group call whose author's name is known, says «{author} начал(а) групповой звонок» (the web client's text).

### D3. The row

`timeline.rs` `body()` gets a `MessageBody::Call` arm only for the **text**; but a call row is not a bubble, so the row function (the one that decides the bubble, the author line and the time) branches before the bubble for a call: a muted, centred line (`msg-{ts}-call`), the send time at the end of the line, no author line, no avatar, no reactions, no read marker, no selection highlight. Its vertical size is one line plus the same gap as a bubble, so the timeline's row-height measuring and the scroll anchoring need no special case (a test pins the measured height for a call row between two messages). The day separator logic is unchanged (a call row counts as a message of its day).

### D4. No actions

Every exhaustive match on `MessageBody` and every `matches!(.., Unsupported(_))` gets the call variant treated like `Unsupported`: `selection.rs` copies nothing (`None`), `composer.rs` allows no reply, no edit (a call is never own text), no forward (#29), no react or pin or importance (the context menu lists only what applies to a message with content; for a call row it lists none, so a right click opens nothing). A test per match pins it. Deleting is not a call-row action either: the server's own rule for system messages is not observed, so none is offered.

### D5. The cache

`MessageBody::Call` serialises with `serde` like the others, no schema change otherwise. A row cached before this change is `Unsupported("PersonalMeetingEndedMessage")` and shows the placeholder until the server's copy of that part of the history replaces it (the same rule as a voice message cached by an earlier version, `message-history`); a test loads such a row and expects the placeholder without an error. A cache written by this version and read by an older one is not supported (the app has no downgrade path anywhere).

### D6. Privacy and logs

A call row has no name, id or text of anybody except the starter's display name in the row (already shown for the user's own messages). At `debug` and above the decoder logs nothing about the body; the probe prints shapes and counts only.

### D7. Merge units

Rule 3 forbids a wire variant, a model variant or a text function with no consumer, and the adapter's `body()`, `preview_text` and the exhaustive matches fail to compile the moment a variant is added. So:

- **P (probe)** = 1.1, alone: the probe command is its own consumer; touches `bin/bt-probe.rs` (and `client.rs` only if a raw history reply is missing).
- **C (events)** = 2.1-2.5 and their tests as **one merge**: decoder, model, adapter arm, row and the exhaustive matches compile together and the row is the first consumer of the text.
- The live app check 3.1 and the gate come last.

## Risks / Trade-offs

- **The bundle's keys may not be the account's.** The older engine's `CallInfo` and the meeting entries may be served in different proportions per account; the live read (0.2) is what the decoder is written against, and the unknown-value fallback means a surprise reads «Звонок», never a wrong outcome.
- **No direction.** The web client says «Входящий» / «Исходящий»; without knowing the entry's author is the caller the app says neither (O1).
- **Notification noise** (O2): every call line that arrives as a new message notifies.
- **A call that is still running has no row yet** (the ended entry is written when it ends); the app shows only what the server has written. `add-join-meeting-link` handles a running meeting.

## Open Questions

O1-O3 of `proposal.md`; and for the tasks: whether the server writes enums as numbers or names (0.2), and whether a started group meeting without an ended entry is common (0.2).
