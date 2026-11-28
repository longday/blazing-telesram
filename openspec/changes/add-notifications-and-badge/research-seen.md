# Research: the read position does not move (NB 7.2, finding 2)

Where this lives: the finding is recorded in `tasks.md` under 7.2, so the evidence sits next to it, like `research-r1.md` and `research-r2.md`. The fix is **not** part of this change (the badge and the notifications are correct, they only show what the server says); it belongs to the `read-markers` capability, see "Fix shape".

Run: live task LiveSeen, 2026-11-29, `bt-vm`, `bt-probe` built from branch `diag/seen` (adds `seen <chat> <micros> --seq <n>`, `chat-counters <chat>`, `delete <chat> <micros>`; all writes guarded by `BT_WRITE_ONLY_CHAT` = the admin and app private chat; the app account is the signed-in session of the VM, the second party is the admin web client in the Orca browser tab). Numbers and key names only below; no ids, names or message text.

## Verdict

**Root cause: the app's `SeenMarker` carries no `SeqNo`.** With `{ChatId, Timestamp}` only the server answers `status=8 DUPLICATE` and leaves the read position alone; with `{ChatId, SeqNo, Timestamp}` it answers `status=1 FULLY_COMMITTED` and moves `LastSeenByMeSeqNo`. `yandex-proto` accepts both statuses as success (`write.rs`, `STATUS_FULLY_COMMITTED` / `STATUS_DUPLICATE`), which is why the app's `push` looked `ok` while nothing changed.

Ruled out: hypothesis 2 (timestamp semantics): the working and the failing request carry the same `Timestamp` (the message's own timestamp, the same value the web client sends). Hypothesis 3 (private-chat id path): the same chat id string worked once `SeqNo` was added.

## 1. What the web client sends

Admin tab, chat with the app account open; the app account sent one reply (`send-reply`, stored as seq 73). A `WebSocket.prototype.send` hook on the tab (keys and value kinds, numbers kept, strings replaced by `str`; the hook lived only in the tab's memory) recorded, within 0.3 s of the message appearing, two `push` requests:

| Request | `ClientMessage` shape |
|---|---|
| 1 | `SeenMarker { ChatId: str, Timestamp: 1795888339445038, SeqNo: 73, Version: 0 }`, `LogData { YandexUid: str, UserInterface: 1 }` |
| 2 | `ReadMarker { ChatId: str, Timestamps: [1795888339445038, 1795888221416038] }`, same `LogData` |

Envelope: `RequestId`, `ClientTransportId.XivaSubscriptionId`, `UserAgent`, `Meta.Origin` 27, `ClientSupportedFeatures` **1** (the app sends 0). `SeqNo` is present and **equals the seq of the message whose timestamp is in `Timestamp`** (73; the message's `MessageInfo.SeqNo` from the send reply was 73). `Timestamp` is that message's own timestamp, not a clock time. `ReadMarker` (a per-message list: the newest message and the one before it) is a separate `ClientMessage` variant the app never sends; it was not needed for the counter (see 2). The push fixture `live-push-seen-marker.json` agrees: its `SeenMarker` has `SeqNo` and `Timestamp`.

## 2. What moves the counter (app account, chat list entry of this chat)

`unread = LastSeqNo - LastSeenByMeSeqNo` (`wire.rs`, `parse_chat`). Values read with `chat-counters`:

| State | LastSeqNo | LastSeenByMeSeqNo | LastSeenByMeTsMcs | LastSeenSeqNo | unread |
|---|---|---|---|---|---|
| start (NB 7.2 left it so; messages 63 to 71 all deleted) | 71 | 62 | ts of message 62 | 71 | 9 |
| admin sent LS-1 (seq 72) | 72 | 62 | same | 72 | 10 |
| the app sent a reply (seq 73) | 73 | **73** | ts of message 73 | 73 | 0 |
| admin sent LS-3 (seq 74) | 74 | 73 | ts of 73 | 74 | 1 |
| app `seen <ts of 74>` as the app sends it (`Timestamp` only): reply `status=8 DUPLICATE` | 74 | **73** | ts of 73 | 74 | **1 (unchanged)** |
| app `seen <ts of 74> --seq 74` (`SeqNo` + `Timestamp`): reply `status=1 FULLY_COMMITTED`, `seq_no=74` | 74 | **74** | ts of 74 | 74 | **0** |

`LastSeenSeqNo` / `LastSeenTsMcs` equalled the admin's own newest message each time [INFERENCE: they are the other party's read position, not the account's]. The `Timestamp` was identical in the two `seen` calls; only `SeqNo` differed. The test message was live (not deleted) in both, so a deleted target does not explain the no-op.

Side findings:
- **Sending a message from the account moves `LastSeenByMeSeqNo` to the new message** (unread 10 to 0 above, no `SeenMarker` involved). That is what restored the account's private chat: the 9 unread from NB 7.2 are gone (unread 0 now, `LastSeenByMeSeqNo` = `LastSeqNo` = 74).
- The earlier position (seq 62) is not explained: it was set before this task by some path that is not known (an older `SeenMarker` of the app, another client, or a send); not established.
- Not tested: `SeqNo` without `Timestamp`, a `SeqNo` that is not the message's own, a lower seq than the current position (does the server refuse to move back), `Version`, `ReadMarker`. `SeqNo` + `Timestamp` alone sufficed (no `Version`, no `ReadMarker`, `ClientSupportedFeatures` 0).

## Fix shape (not implemented)

Smallest change: add the message's seq to the marker and stop treating `DUPLICATE` as success for it.
1. `yandex-proto/src/write.rs`: `WriteRequest::Seen { chat, timestamp, seq_no: i64 }`, encoded `{ChatId, SeqNo, Timestamp}` (the probe variant `SeenAt` of this branch is exactly that; `seq_no` is required, since a timestamp-only marker is a proven no-op). For `Seen`, a `DUPLICATE` reply is a no-op: log it at `warn` with the chat and the two numbers instead of returning `Ok`.
2. The seq must reach `mark_seen`. The core only has the timestamp today (`chat-core` `Backend::mark_seen(chat, timestamp)`, `client.rs` call; `WireMessage.seq_no` is parsed in `wire.rs` but dropped when messages are mapped; `desktop/src/yandex_backend.rs` `mark_seen` builds the request). Either carry `seq` on the domain message and pass it (`mark_seen(chat, timestamp, seq)`, every caller and the fake backend in the core tests change), or let `YandexBackend` remember `(chat, timestamp) -> seq_no` where it maps `WireMessage` and look it up in `mark_seen`, falling back to a history lookup of that timestamp. The first is the boring one.
3. Tests: exact JSON of the marker with `SeqNo`; a `DUPLICATE` reply to a `Seen` is reported. Live check afterwards (needs the live slot and the same second party): open an unread chat in the app, the server's `LastSeenByMeSeqNo` reaches the message's seq and a reload keeps the unread at 0.

The owner of the `read-markers` spec adds the scenario "the marker names the message by timestamp and sequence number".

## Cleanup

Disposable messages (LS-1 seq 72, the app reply seq 73, LS-3 seq 74) deleted (two in the web client, one by `bt-probe delete`); no message of this task remains. Screenshots deleted; the hook was in the tab's memory only; `~/bt/src-LiveSeen` removed at the end of the task.
