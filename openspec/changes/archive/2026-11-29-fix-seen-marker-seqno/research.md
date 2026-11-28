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

## Live check of the fix (task 2.2)

Run: live task SeenLive22, 2026-11-29, `bt-vm`, release build of `origin/main` `db1d0d2` (`cargo build --release` of `blazing-telesram` and `bt-probe` in the agent's own VM directory: the build log has no `warning` line), `BT_LOG=debug`, `BT_WRITE_ONLY_CHAT` = the consented private chat of the admin and the app account. The app account is the VM's signed-in session; the sender of the test messages is the admin web client (an Orca browser tab opened for the run and closed after). Numbers and booleans only: no id, name or text. The four disposable messages are called M1 to M4 (seq 92 to 95; the 0.1 run used 89 to 91). `LSBM` = `LastSeenByMeSeqNo`. Baseline (`chat-counters`): `unread` 0, `LSBM` 91, `LastSeqNo` 91.

### Results

| Check | What was done | Observed | Pass |
|---|---|---|---|
| (a) Move | M1 (92) and M2 (93) sent with the app closed: `unread` 2, `LSBM` 91, `LastSeqNo` 93. App started on the cache written by an earlier build, window focused; the chat list showed unread 2; the chat opened. | 1 `write kind=seen` line (16 ms after the open's `history` request), the reply `ok` in 572 ms, 0 `DUPLICATE` lines, 0 `read marker failed`. `chat-counters` after: `LSBM` 93 (= the newest seq), `LastSeenByMeTsMcs` = M2's own timestamp, `unread` 0. The web client showed both messages with the read mark (2 of 2). | yes |
| (b) Reload keeps it | App quit and started again. | The chat list showed no unread badge; `chat-counters` before opening the chat: `unread` 0, `LSBM` 93 (no fall back). Opening the chat: 1 `seen` write, answered `DUPLICATE`: 1 `debug` line (`read marker answered DUPLICATE`, fields `chat`, `seq`, `timestamp`), 0 `warn`; the position stayed 93. | yes |
| (c) Old cache | The cache copy of the earlier build was put back (5058 message rows, 0 with a `seq`; the chat: 102 rows, 0 with a `seq`). M3 (94) sent with the app closed. The VM network was turned off, the app started offline on that cache, the chat opened with the window focused (open about 2 minutes offline), then the network was turned on. | 0 `seen` writes while offline (cached copy, no seq). After the reconnect and the history refresh: 1 `seen` write (the run's only one at that point); `chat-counters`: `LSBM` 94, `unread` 0; 0 `DUPLICATE` lines. | yes |
| (d) Another message after reading | The app window was made inactive (another VM window in front), M4 (95) sent. | `chat-counters`: `unread` 1, `LSBM` 94; still 1 `seen` write in the run (none for an inactive window). The window made active again: 1 more `seen` write (2 in the run), `unread` 0, `LSBM` 95, 0 `DUPLICATE`. App restarted: the chat list showed no unread badge; `unread` 0, `LSBM` 95 (the reload keeps 0). Opening the chat again: 1 `seen` write answered `DUPLICATE` (1 `debug` line, 0 `warn`). | yes |
| (e) An edit keeps the seq | M4 edited in the web client (text changed). | The app showed the message as edited (live push); no `seen` write after the edit; `LastEditTsMcs` changed. `chat-counters` row of M4's timestamp: `seq` 95 before and after the edit (1 of 1). The app's cached row of M4: `seq` 95 after the edit; after an app restart and the chat's history refresh the row still has `seq` 95; `LSBM` 95, `unread` 0. The `[INFERENCE]` of design D1 (an edit keeps the `SeqNo`) holds for this one edit. | yes |

Log totals over the 5 app starts of this task (`write` lines by kind, `DUPLICATE` debug lines, `read marker failed`): `seen` writes 1, 1, 2, 1, 1; writes of any other kind 0; `DUPLICATE` lines 0, 1, 0, 1, 1 (0 on every first report of a message, 1 on every reopening of an already read chat); `read marker failed` 0 in all five. The only other `WARN` lines: `media fetch failed` once per run (a media download, not a read marker) and 4 `connecting failed` + 4 `http exchange failed` in the run where the network was turned off on purpose.

Limits: in (a) the start-up `history` requests (20 in the first 10 seconds) had already refreshed the chat before it was opened, so the "cached copy before the network answers" part of (c) was run separately, offline; that the newest cached row was in the viewport at that moment was not recorded, so (c) shows no write for a chat whose cache has no seq in any row, and the rule for a visible cached row without a seq stays proven by the unit tests of task 1.1. The first message deleted in the cleanup was M3 instead of M4 (a mis-click on the web client's context menu); it changes no result.

### Cleanup (task 2.2)

M1 to M4 were sent by the admin web client and deleted there (4 deleted; the history rows 92 to 95 are all `deleted`, none left); the app account sent nothing (no `bt-probe delete` was needed). Final `chat-counters`: `unread` 0, `LSBM` 95 = `LastSeenSeqNo` 95 = `LastSeqNo` 95, `LastSeenByMeTsMcs` = M4's own timestamp (the deletions did not move them). The Orca tab opened for the run was closed; every screenshot (web client and VM) was deleted; in the VM `~/bt/src-SeenLive22`, the cache backup, the app output and the log copies were removed and the network was turned on again (`curl` to `https://yandex.ru`: 302); the VM `.runtime` cache stays as the app left it (its rows now carry a `seq`, so the old-cache state of (c) is consumed). No id, name, text or screenshot path is recorded here.
