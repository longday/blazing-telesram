# Research: what a valid `SeenMarker` answers (Q1, task 0.1)

Run: live task SeenLive, 2026-11-29, `bt-vm`, `bt-probe` built from `diag/seen` `911b3f0` (`seen <chat> <micros> --seq <n>`, `chat-counters <chat>`), `BT_WRITE_ONLY_CHAT` = the consented private chat of the admin and the app account. The app account is the VM's signed-in session; the sender of the test messages is the admin web client (Orca browser tab). Numbers and status names only below: no id, name or message text.

Question **Q1**: for a valid `SeenMarker { ChatId, SeqNo, Timestamp }` of the app account, what does the server answer and what moves, for (a) the first marker at a higher message, (b) the same marker repeated, (c) a marker for an older message (its own seq and timestamp), (d) the newest again after (c).

## Setup

Baseline (`chat-counters`): `LastSeqNo` 88, `LastSeenByMeSeqNo` 88, `LastSeenByMeTsMcs` 1795896605737038 (the timestamp of seq 88), `unread` 0; the history rows up to seq 88 are deleted ones. The admin sent two messages: **A** = seq 89, **B** = seq 90 (consecutive). After that: `LastSeqNo` 90, `LastSeenByMeSeqNo` 88, `LastSeenByMeTsMcs` unchanged, `unread` 2. Message timestamps (`Timestamp` of a marker is the message's own): seq 88 = 1795896605737038, seq 89 (A) = 1795897504167038, seq 90 (B) = 1795897535482038, seq 91 (C, below) = 1795897616420038. Every marker carries a message's own timestamp and its own seq unless the row says otherwise.

## Results

`LastSeenByMeSeqNo` / `LastSeenByMeTsMcs` / `LastSeqNo` / `unread`, read with `chat-counters` right before and right after each call. "Moved" = `LastSeenByMeSeqNo` or `LastSeenByMeTsMcs` changed.

| # | Call (`seen <chat> <timestamp> --seq <n>`) | Reply `status` | Reply `seq_no` | Before | After | Position moved |
|---|---|---|---|---|---|---|
| a | `1795897535482038 --seq 90` (first marker at a higher message) | 1 `FULLY_COMMITTED` | 90 | 88 / 1795896605737038 / 90 / 2 | 90 / 1795897535482038 / 90 / 0 | **yes** |
| b | the same command again | 8 `DUPLICATE` | 90 | 90 / 1795897535482038 / 90 / 0 | 90 / 1795897535482038 / 90 / 0 | no |
| c | `1795897504167038 --seq 89` (older message, its own numbers) | 8 `DUPLICATE` | 89 | 90 / 1795897535482038 / 90 / 0 | 90 / 1795897535482038 / 90 / 0 | no (no move back) |
| d | `1795897535482038 --seq 90` (the newest again after c) | 8 `DUPLICATE` | 90 | 90 / 1795897535482038 / 90 / 0 | 90 / 1795897535482038 / 90 / 0 | no |

Rows (a) to (d) were clear, so the optional mismatched marker was run. The position was already at the newest message, so a third message was needed to see a move: the admin sent **C** = seq 91 (before: 90 / 1795897535482038 / 91 / 1).

| # | Call | Reply `status` | Reply `seq_no` | Before | After | Position moved |
|---|---|---|---|---|---|---|
| e | `1795897504167038 --seq 91` (the timestamp of an older message with the seq of the newest, not the message's own) | 8 `DUPLICATE` | 91 | 90 / 1795897535482038 / 91 / 1 | 90 / 1795897535482038 / 91 / 1 | no |
| f | `1795897616420038 --seq 91` (C's own numbers, a first higher valid marker) | 1 `FULLY_COMMITTED` | 91 | 90 / 1795897535482038 / 91 / 1 | 91 / 1795897616420038 / 91 / 0 | **yes** |

## Outcome (design D4)

**Outcome A matched.** A first higher valid marker is answered `FULLY_COMMITTED` and moves the position (rows a, f, both with `unread` to 0); a repeat of the same marker (b, d) and a marker for an older message (c) are answered `DUPLICATE` and move nothing: the server is idempotent and does not move the position back. A first higher valid marker was never answered `DUPLICATE` (so outcome B did not occur); nothing contradicted A (so outcome D did not occur). Outcome C is covered by A: its condition (a lower seq has no effect, a first higher marker is never `DUPLICATE`) holds, and A adds that a repeat is `DUPLICATE` too.

Row e is one data point and no more: a marker with an older timestamp and the newest seq did not move the position and was answered `DUPLICATE`. It does not say whether the server compares the timestamp, the seq, or checks that they belong to one message; the design keeps taking both numbers from one message (D1, Risks), and nothing relies on e.

`DUPLICATE` is therefore the expected reply to a repeated or stale report, not a failure; `reply seq_no` echoes the marker's own seq in every row.

## Cleanup

The three messages (seq 89, 90, 91) were sent by the admin web client and deleted there (3 deleted; the history rows show seq 89 to 91 as deleted, none left). The app account sent no message in this task (nothing to delete on that side). End state of the chat after the deletions (`chat-counters`): `unread` 0, `LastSeenByMeSeqNo` 91 = `LastSeqNo` 91, `LastSeenByMeTsMcs` 1795897616420038 (the deletions did not move them). The Orca tab screenshots taken to find the delete menu were removed; `~/bt/src-SeenLive` and its output files in the VM were removed; no id, name, text or screenshot path is recorded here.
