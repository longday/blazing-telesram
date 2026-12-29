# Live research: threads (reads only)

Written, in order and never in parallel, by tasks 2.1 (R5), 2.2 (R6), 2.1b (R5b), 2.3 (R7), 3.7 (App check A) and 4.4 (App check B). Public repository: every note here is a key path, a value kind, a count or a closed word; no id, name, time or text of the account.

## R5. The thread list and the chat list (task 2.1)

Run: 2026-11-30 (VM clock, about 20:45 UTC), `bt-vm`, the VM's own session (`~/bt/.runtime`), agent ThreadsLive21, reads only. `bt-probe` built from `main` `c61d6b6` (release, `~/bt/src-ThreadsLive21`, `--locked --offline`, directory removed afterwards). `BT_WRITE_ONLY_CHAT` was set to an id that matches no chat; every command below is a socket `history` read (`threads`, `chats`), none sends a write. The live slot is released with this note.

Commands (the probe prints counts, key paths and kinds only):

| # | Command | Result in one line |
|---|---------|--------------------|
| 1 | `threads --keys` | `entries=300`, thread ids `shaped=300 other=0 parent-hidden=no` |
| 2 | `threads --keys --since-newest` | first read as 1; the re-read from the newest `LastTsMcs`: `entries=300`, `compare first=300 second=300 fewer=false` |
| 3 | `threads --keys --drop-parent` | `entries=300`, `shaped=300 other=0 parent-hidden=no` |
| 4 | `chats --keys` | `entries=118`, thread ids `shaped=0 other=118 parent-hidden=no` |
| 5 | `threads --min-ts <v>` for seven values built from the VM clock (now, now-1d, -7d, -30d, -90d, -365d, and 1) | `entries=300` for every value |

The reads in 1-3 agree on the list size, and on the key set of an entry apart from `ThreadParentMessage` and `Users`, which `--drop-parent` removes; the clock values of 5 are derived inside the shell from `date`, no account time is used.

### (a) Keys and value kinds of a thread chat entry (read 1; union over the 300 entries, so "present" means present on at least one)

Top level of the answer: `Chats` (array), `RequestId`, `Users` (array of one element, its keys `AccountCategory`, `AccountDeleted`, `AvatarId`, `EmployeeInfos[]`, `Guid`, `Version`: not one record per parent author).

Entry (`Chats[]`), all kinds as stated:

| Key | Kind | Note |
|-----|------|------|
| `ChatId` | string | thread-shaped on all 300 entries |
| `LastTsMcs` | number | |
| `LastSeqNo` | number | the thread's own last sequence number |
| `LastSeenByMeSeqNo`, `LastSeenByMeTsMcs` | number | the read position of the account in the thread |
| `LastSeenSeqNo`, `LastSeenTsMcs` | number | |
| `LastEditTsMcs` | number | |
| `Muted` | bool | **present** (see Q3) |
| `ApprovedByMe` | bool | |
| `ApproximateOnlineUserCount` | number | |
| `Counters` | object | `HiddenMessageCount`, `TotalMessageCount` (numbers) |
| `LastModeratedRange` | object | `Min`, `Max` (numbers) |
| `MyRole` | object | `Role`, `Rights`, `Version` (numbers) |
| `ChatInfo` | object | `InviteHash` (string), `MemberCount` (number), `OrganizationIds` (array of numbers), `Version` (number); **no `Name`, `Description`, `AvatarUrl` or `HasBots`** |
| `ThreadParentMessage` | object | only without `--drop-parent` (see (b)) |

Not on any of the 300 entries: `HistoryStartTsMcs`, `MentionTsMcs`, `LastSeenByMeVersion2`, `PinnedMessageInfo`, `PartnerInfo`, `PrivateChatInfo`, `ThreadState` at the entry level.

`ThreadParentMessage` (read 1): the ordinary message keys the history parser already reads (`ClientMessage.Plain` with its body kinds, `ForwardedMessages[]`, `MentionedUsers[]`, `Reactions[]`, `ReactionsVersion`, `RecentUserReactions[]`, `RecentUserReads[]`, `ReadsCount`, `ReadsVersion`, `ShowReadsCount`, `ServerMessageInfo` with `From`, `Timestamp`, `SeqNo`, `PrevTimestamp`, `LastEditTimestamp`, `Version`) plus **`ServerMessageInfo.ThreadState` with exactly two keys, `LastSeqNo` and `LastTsMcs` (numbers)**. `ThreadState` has no `LastSeenByMeSeqNo`, `LastSeenByMeTsMcs`, `LastSeenByMeVersion`, `MentionTsMcs` or `HistoryStartTsMcs` here (R2.10 listed them from the web client and the notes). Consequence for the unread rule (R2.11): the read position comes from the entry's own `LastSeenByMeSeqNo`, the two sequence numbers to compare are the entry's `LastSeqNo` and `ThreadState.LastSeqNo`.

### (b) Is `ThreadParents` needed when `--drop-parent` is absent?

**Observed:** without `--drop-parent` the answer carries `ThreadParentMessage` inline on at least one entry (read 1) and a top-level `Users` array. With `--drop-parent` (read 3) the answer has only `Chats` (the entry keys above without `ThreadParentMessage`) and `RequestId`: no `ThreadParentMessage` and no `ThreadState` anywhere, so the parent's reply count is not in that answer; the entry-level `LastSeqNo` is. **Not observable with the probe, and so not decided here:** whether every one of the 300 entries carries the parent inline (the key report is a union), hence whether a `ThreadParents` batch lookup is ever needed for a row of a request without `--drop-parent`. What is known: the inline form exists, so the batch lookup is not needed for a row that has it; the adapter must still treat a row with no inline parent as `parent: None` (3.1 (b), which is the parser's own default, not live evidence) or look it up with `ThreadParents` (a call 2.2 or 3.7 may exercise); 2.4 decides which, with this gap stated.

### (c) Number of entries; does a `--min-ts` page return fewer?

- 300 entries in every read (reads 1-3 and the seven reads of 5). The chat list holds 118 entries for the same account (read 4), so 300 is not the number of chats.
- **`MinTimestamp` had no effect on the answer's size**: not with the newest `LastTsMcs` of the first answer (read 2, `fewer=false`), not with "now" (a value newer than any entry), not with 1 microsecond, not with the four windows in between. A server that filtered by `LastTsMcs` would have returned fewer entries for "now" and for the newest value; this one did not. For the request body the probe sends (`Threads:true, Limit:0, ChatDataFilter:{}, MessageDataFilter:{DropThreadParentMessage}` plus `MinTimestamp`) the field is inert for the entry count.
- **Not decided: whether 300 is the account's real number of threads or a server cap.** The same 300 in every read, a round number and an inert `MinTimestamp` fit a cap with no cursor reachable from this request; nothing in the probe's output tells (no value is printed, and `thread-history --thread <n>` reads a thread, not the list's end). **[INFERENCE]** A cap is plausible; the web client's resync form (R2.7: `MessageDataFilter:{OnlyTimestamps:true, DropPayload:true, DropThreadParentMessage}`, `MinTimestamp: lastKnown+1`) was **not** sent: the probe has no flag for it (a probe change, not part of 2.1). Task 2.4 must decide whether the unit relies on the full list being the whole list (D4 refresh rules, the `complete` flag of `ThreadList`) or marks the list possibly truncated at 300, and may ask for a probe task for the resync body.

### (d) Does the ordinary chat-list answer contain thread-shaped ids?

**No.** `chats --keys` read 118 entries; the thread-shape counter says `shaped=0 other=118`. Entry keys of the chat list with counts (of 118): `ApprovedByMe` 118, `ApproximateOnlineUserCount` 118, `ChatId` 118, `ChatInfo` 74, `Counters` 118, `LastEditTsMcs` 72, `LastModeratedRange` 87, `LastSeenByMeSeqNo` 115, `LastSeenByMeTsMcs` 117, `LastSeenByMeVersion2` 5, `LastSeenSeqNo` 112, `LastSeenTsMcs` 113, `LastSeqNo` 116, `LastTsMcs` 118, `Muted` 25, `MyRole` 118, `PartnerInfo` 44, `PinnedMessageInfo` 11, `PrivateChatInfo` 44. No `ThreadState` or thread-related key at the chat-entry level (the open assumption of task 1.2, "the chat list may lack `ThreadState`", is confirmed: it does). `ChatInfo` of a chat (74 of 118) holds `Name` (74), `MemberCount`, `Version`, `OrganizationIds`, `HasBots`, `InviteHash`, `AvatarUrl`, `Description`; a thread entry's `ChatInfo` holds none of `Name`, `AvatarUrl`, `Description`, `HasBots`, so **a thread row cannot name its parent chat from its own entry: the title comes from the chat list** (design D3, adapter step 3.3 (a)). Threads therefore are not in the sidebar list and need no filter there (spec `chat-list` stays as written).

### (e) Does any thread's parent lie in a hidden namespace?

**No.** `parent-hidden=no` on reads 1 and 3: none of the 300 thread ids has a parent in a namespace the chat list hides (5, 15, 95). The rule "skip rows whose parent chat is hidden" (Q5) has no observable effect on this account; it stays as the recommended answer, untested against a live hidden parent.

### Answers to the open questions and to R3

| Item | Answer from R5 |
|------|----------------|
| **Q3** (badge excludes muted threads only if a `Muted` flag exists) | `Muted` (bool) **exists on thread entries** (read 1: present on at least one of 300; on the chat list it is present on 25 of 118 entries and absent on the other 93). What an absent `Muted` means is **not established by these counts**: the existing chat parser defaults a missing key to false (not muted), which is the parser's rule, not live evidence; no read here pairs a missing `Muted` with a known unmuted chat. The badge may exclude threads with `Muted: true`; treating an absent key as not muted is the assumption 2.4 records. How many of the 300 are muted is not printed by `threads`. |
| **Q5** (which threads are listed) | Exactly the answer of `history{Threads:true}`: 300 entries, all thread-shaped, none with a hidden parent here. Whether 300 is complete: see (c), undecided. |
| **Q9** (mention marks) | `MentionTsMcs` is on no entry and not in `ThreadState` in this answer, so there is nothing to parse and keep yet; whether it appears for a thread with an unread mention is **not observable** with this read (no known mention). Partly answered: the list read does not need it. |
| **R3.1** (keys and value kinds; inline parent; `HistoryStartTsMcs`; `MinTimestamp`; hidden namespaces) | keys and kinds in (a); parent **inline on at least one entry** without `--drop-parent` (coverage of all rows, and so the need for `ThreadParents`, not observable, (b)); `HistoryStartTsMcs` **absent** from entries and from `ThreadState` (its meaning cannot be read: not observable); `MinTimestamp` inert for the count, (c); no hidden-namespace parent, (e). |
| **R3.2** (thread chats in the ordinary chat list?) | **No**, (d). |
| **R3.4** (`Muted` on a thread entry?) | **Yes**, Q3. |

### Feed for 2.2 and 2.4

- 2.2 can start: the list reads work from the command line, 300 entries to pick `--thread <n>` from.
- Design D3 field set from the wire: id `ChatId`, last activity `LastTsMcs`, own `LastSeqNo` and `LastSeenByMeSeqNo`, `Muted`, the parent where inline (`ThreadParentMessage`, `ThreadState.LastSeqNo`, `ThreadState.LastTsMcs`), the parent author inside it (`ServerMessageInfo.From`). Not on the wire: the parent chat's title, `HistoryStartTsMcs`, `MentionTsMcs`, a seen position inside `ThreadState`.
- Reply count of a row is `ThreadState.LastSeqNo` (parent inline) or the entry's `LastSeqNo`; which of the two is larger in practice and what a reply count is when the thread's first reply has sequence number 1 needs values the probe never prints: 2.2 (history of one thread) or the app check A can settle it by counts.
- `ThreadList.complete` and the cap question: (c).

## R6. A thread's history and the derived id (task 2.2)

Run: 2026-11-30 (VM clock, about 21:00 UTC), `bt-vm`, the VM's own session (`~/bt/.runtime`), agent ThreadsLive22, reads only. `bt-probe` built from `main` `dd72e36` (release, `~/bt/src-ThreadsLive22`, `--locked --offline`, directory removed afterwards). `BT_WRITE_ONLY_CHAT` was set to an id that matches no chat; every command below is a socket `history` read, none sends a write. The live slot is released with this note. Every command ended with exit code 0; the thread read is the one at position 0 of the account's 300 listed threads (R5), so **one thread only**: what is said below about "the thread" is about that one, and a key that is absent from it may still exist on a thread with more or other messages. No id, time, name or text was printed or is noted.

Commands (the probe prints counts, key paths, kinds and closed words only):

| # | Command | Result in one line |
|---|---------|--------------------|
| 1 | `thread-history --thread 0 --next-page --limit 5` | first page `messages=2`, second page `messages=0`, `overlap=false second-older=-` (second page empty) |
| 2 | `thread-history --thread 0 --to-end --limit 20` | `pages=2 messages=2 end-reached=yes stopped=empty-page short-page-before-end=true descending=false older-across-pages=true overlap=false` |
| 3 | `thread-history --thread 0 --next-page --limit 1` | first page `messages=1`, second page `messages=1`, `overlap=false second-older=true` |
| 4 | `thread-history --thread 0 --to-end --limit 1` | `pages=3 messages=2 end-reached=yes stopped=empty-page short-page-before-end=false descending=true older-across-pages=true overlap=false` |
| 5 | `thread-derived refused 0` | `candidates=0`, `answer: unavailable` |
| 6 | `thread-derived no-thread 0` | `candidates=100`, `thread-state: known=0 unknown=100`, `answer: unknown` (nothing was read) |

### (a) Keys of a thread's history answer (reads 1 and 2: the first page of the thread, two messages)

Top level: `Chats` (array of one entry) and `RequestId`; nothing else (**no `MaxTimestamp`, no `Users`, no cursor key** at the top level or in the entry).

Entry (`Chats[]`): `ChatId` (string), `ApprovedByMe` (bool), `ApproximateOnlineUserCount`, `LastSeqNo`, `LastTsMcs`, `LastSeenByMeSeqNo`, `LastSeenByMeTsMcs`, `LastSeenSeqNo`, `LastSeenTsMcs` (numbers), `Counters` (object, `TotalMessageCount` only: no `HiddenMessageCount` here, which the list entries of R5 carry), `Messages` (array, two elements), `ThreadParentMessage` (object). Not on this entry, though the list entry of R5 has them: `Muted`, `ChatInfo`, `MyRole`, `LastEditTsMcs`, `LastModeratedRange`. The history answer therefore does not carry the thread's mute flag or member data; the list does.

A message (`Chats[].Messages[]`): `Meta.Origin` (number), `ServerMessage` with `ClientMessage.Plain` (`ChatId`, `CustomPayload`, `PayloadId` strings, `Text.MessageText` string), `ReadsCount`, `ReadsVersion` (numbers), `ShowReadsCount` (bool), `RecentUserReads[]` (`Timestamp`, `UserInfo` with `AccountCategory`, `AvatarId`, `DisplayName`, `EmployeeInfos[]`, `Guid`, `PublicName`, `Version`), `ServerMessageInfo` (`From` with `AvatarId`, `DisplayName`, `Guid`, `Version`; `PrevTimestamp`, `SeqNo`, `Timestamp`, `Version`). These are the ordinary history keys the existing parser reads; no key in this union is new. **`ThreadState` is not on either message** (union over the two messages of this thread: `ServerMessageInfo` has no `ThreadState`, no `LastEditTimestamp`; no `Reactions`, `ForwardedMessages` or `MentionedUsers` appear on these two).

### (b) `ThreadParentMessage` inline or not

**Inline**, on the first page (read 1) and also on the second, empty page (the entry of an empty page still carries `ThreadParentMessage`, with `ServerMessageInfo.ThreadState.LastSeqNo` and `.LastTsMcs`, and has no `Messages` key at all). The parent has the same keys as the parent in the list (R5 (a)): `ClientMessage.Plain`, `Reactions[]`, `ReactionsVersion`, `RecentUserReactions[]`, `RecentUserReads[]`, `ReadsCount`, `ReadsVersion`, `ShowReadsCount`, `ServerMessageInfo` (`From`, `PrevTimestamp`, `SeqNo`, `ThreadState` with the two keys `LastSeqNo` and `LastTsMcs`, `Timestamp`, `Version`). So a thread's own history read, as `bt-probe thread-history` sends it, carries the parent and its `ThreadState` without a `ThreadParents` call (for this thread). The values are not printed, so `ThreadState.LastSeqNo` was not compared with the number of messages read: that it is the reply count is not checked here.

### (c) Order, page size, end of paging, cursor

- **Page size is honoured.** `--limit 1` returned one message per page; `--limit 5` and `--limit 20` returned two (the thread has two messages in all: `pages=3 messages=2` at limit 1 and `messages=2` at the other limits). A page cut by the limit with older messages behind it was seen only at limit 1.
- **Order.** Within a page the rows run **oldest first** (`descending=false ascending=true` for the two-message page, read 1; the other pages hold one row or none, so the probe says both true, which decides nothing). Across pages the **second page is older than the first** (`second-older=true`, `older-across-pages=true`): the first page holds the newest messages and the cursor walks backwards.
- **The cursor is exclusive.** The second read sets `MaxTimestamp` to the oldest message time of the first page; at limit 1 the second page held the older message and `overlap=false`, so the message at the cursor time did not come back. An inclusive cursor would have repeated it (`overlap=true`).
- **End of paging.** The end is an **empty page**: with limit 5 and 20 the first page was short (2 < limit, `short-page-before-end=true`) and the next read was empty (`messages=0`, no `Messages` key), and with limit 1 the third read was empty; `end-reached=yes stopped=empty-page` in both runs. Whether a short page by itself ends the thread's history is therefore consistent on this thread (the next read after a short page was empty) but is **not tested** against a thread with more messages than a page.
- The answer names no `MaxTimestamp`, no next-cursor and no total of the remaining messages; `Counters.TotalMessageCount` exists as a number but its value is not printed, so whether it equals the number of messages is **not observable** with the probe.

### (d) `ThreadState` on messages

**Not on the thread's own messages** (union of two rows, (a)); present only inside `ThreadParentMessage.ServerMessageInfo` as `ThreadState.{LastSeqNo, LastTsMcs}`. Whether a message in a parent chat's own history carries `ThreadState` is **not read here** (no parent chat's history was read) and the one read that could have shown it through the chat list stayed `unknown` (see (f)); task 4.1 (unit B) states that.

### (e) A thread of a namespace the web client's derivation refuses (`thread-derived refused 0`)

`candidates=0`, `answer: unavailable`: **none of the 300 returned list entries has a parent chat in a namespace with a digit other than 0 and 1**, so the probe had no thread to derive an id for and read nothing. Whether the account has such a thread outside the returned list is **not known**: R5 (c) leaves open whether 300 is the whole list or a cap (task 2.1b). Neither the answer for such an id ("answers with data / entity not found / bad request") nor `derivation-matches` was observed. This is **not observed in the returned list**, not a negative result.

### (f) A derived id for a message that has no thread (`thread-derived no-thread 0`)

`candidates=100`, `thread-state: known=0 unknown=100`, `answer: unknown`. The probe reads a derived id only when the message that would be the parent has a usable `ThreadState.LastSeqNo` equal to 0; `unknown` means no usable non-negative `LastSeqNo` was found for the candidate (the key missing or not a valid number), which is not a finding that `ThreadState` is absent from those messages. For all 100 candidates the state was unknown, so **no derived-id history read occurred**. The error kind for a thread with no replies is therefore **not observed**; it stays `unknown`, and nothing is inferred from the list.

### Answers to R3.3, R3.7 and Q7

| Item | Answer from R6 |
|------|----------------|
| **R3.3** (`history{ChatId:<thread id>}` for a thread the user belongs to / does not; the error for a thread with no replies; a derived id for a namespace the radix-2 code refuses) | **Belongs to** (a listed thread, the id taken from the list inside the command): answers with data, (a)-(c). **Does not belong to**: not run (the probe reads listed threads, and a derived id only from a chat the account is in); **not observed**. **Thread with no replies**: **not observed** (`unknown`, (f)). **Refused namespace**: **not observed in the returned list** (no candidate, (e)); whether the account has one outside the 300 returned entries is not known. |
| **R3.7** (history for a thread of a parent in a hidden namespace) | **Not observed**: R5 (e) found no thread with a hidden parent among the 300 returned entries, so there was nothing to read. |
| **Q7** (id of a thread of a given message, unit B: radix 10, `100 + N`) | **Not settled by evidence.** The recommended answer (radix 10 for any namespace up to 99, falling back to listed threads when the server rejects the id) stands as written; the two reads that would test it, a namespace the radix-2 code refuses and a message with no thread, both ended without a read, (e) and (f). The thread read in (a)-(c) was taken from the list's own id, not derived. |

### Feed for 2.1b, 2.3 and 2.4

- A thread's history read returns the parent inline (with `ThreadState`), the replies as ordinary messages (no `ThreadState` on them), paged newest page first with an exclusive `MaxTimestamp` cursor and an empty page at the end, `Limit` honoured. No new history parser is indicated by the keys (3.1 (d)).
- `Muted`, `ChatInfo` and `MyRole` are on the list entries (R5) and were not on this thread's history entry: the list is the source of `Muted`.
- The unit cannot rely on opening a thread by a derived id outside the list until a thread in a refused namespace and a message with no thread are read; neither was observed (no candidate in the returned list, no usable thread state), so 2.4 keeps the recommended answer of Q7 or marks it for the user.

## R5b. The web client's resync form and the 300-entry limit (task 2.1b)

Run: 2026-11-30 (VM clock, 21:47 to 21:51 UTC), `bt-vm`, the VM's own session (`~/bt/.runtime`), agent ThreadsResync21b, reads only. `bt-probe` built from branch `threads/p21b` `f1a1004d38` (release, `~/bt/src-ThreadsResync21b`, `--locked --offline`, directory removed afterwards), which adds `threads --only-timestamps` (`MessageDataFilter.OnlyTimestamps: true`), `--drop-payload` (`DropPayload: true`) and `--after-newest` (the re-read with `MinTimestamp` = the newest `LastTsMcs` of the first answer **plus one**, the web client's `lastKnown + 1`, R2.7; the re-read carries the same flags as the first read). `BT_WRITE_ONLY_CHAT` was set to an id that matches no chat; every command is a socket `history` read, none sends a write. The compare output now also prints `-- ids shared=<n>`, the number of entry ids both answers hold (a number, never an id). Every command ended with exit code 0. The live slot is released with this note.

| # | Command (`threads --keys` plus) | First read | Re-read (`MinTimestamp` = newest + 1, or the newest) | Thread ids |
|---|---------|------------|-------------------|------------|
| 1 | `--after-newest` | `entries=300` | `entries=300`, `ids shared=300`, `fewer=false` | `shaped=300 other=0 parent-hidden=no` |
| 2 | `--only-timestamps --after-newest` | `entries=300` | `entries=300`, `ids shared=300`, `fewer=false` | same |
| 3 | `--drop-payload --after-newest` | `entries=300` | `entries=300`, `ids shared=300`, `fewer=false` | same |
| 4 | `--only-timestamps --drop-payload --drop-parent --after-newest` (the web client's full resync form) | `entries=300` | `entries=300`, `ids shared=300`, `fewer=false` | same |
| 5 | `--only-timestamps --drop-payload --drop-parent` | `entries=300` | none | same |
| 6 | `--since-newest` (the repeat of R5 read 2) | `entries=300` | `entries=300`, `ids shared=300`, `fewer=false` | same |
| 7 | `--drop-parent` | `entries=300` | none | same |
| 8 | `--only-timestamps --drop-parent` | `entries=300` | none | same |
| 9 | `--drop-payload --drop-parent` | `entries=300` | none | same |

### (a) Do the two flags change the answer?

**No, in neither count nor shape.** The key report of read 1 equals those of reads 2 and 3 line for line (the flags alone, with the parent left in), and the key report of read 7 (`--drop-parent` only) equals those of reads 5, 8 and 9 (one flag, the other and both, with the parent dropped): the files differ only in the probe's two connection log lines. The server accepted both keys (no refusal, exit 0) and sent the same entries. A plausible reason **[INFERENCE]**: with `Limit: 0` an entry carries no `Messages` at all, so `OnlyTimestamps` and `DropPayload` have no message to thin out; the one payload in the answer is the parent message, and that is governed by `DropThreadParentMessage` (R5 (b)), which the flags do not replace.

### (b) Does `MinTimestamp` = newest + 1 return fewer?

**No: `fewer=false` with `ids shared=300` of 300 in every re-read, in the plain form and in the full resync form (reads 1-4)**: the answer to `MinTimestamp` = newest `LastTsMcs` + 1 holds the same 300 entries as the answer without it, although no entry can be newer than that value. Together with R5 (c) (seven other values, the newest value itself), `MinTimestamp` is inert for this request in every form tried, so it is no page cursor and no filter on the server's side. R2.7 says the web client "filters entries by `LastTsMcs` against the last known timestamp" after the answer; that reading fits this observation (the filter is the client's) **[INFERENCE from R2.7 plus this result; the web client's code was not re-read]**.

### (c) Is 300 the account's whole list or a limit?

**Not proven by reads; decided as a limit for the design.** What was seen: the count is 300 in all 14 answers of the first pass here (9 first reads and 5 re-reads), in the 12 answers of the second pass (d) and in the 11 answers of R5 (37 answers over about an hour and a half), whichever of the three `MessageDataFilter` keys is sent, with or without the parent, with a `MinTimestamp` past the newest entry or 1 microsecond, and with `Limit` from 1 to 1000, so it depends on nothing the request can change; 300 is a round number; the chat list of the same account holds 118 entries (R5 (d)); and no read has a cursor to reach an entry beyond the 300 (the `MinTimestamp` that would be that cursor is inert, (b); `Limit` is a per-entry message count, (d)). An account with exactly 300 threads, by chance, in all of these is far less likely than a server maximum of 300 entries per `history{Threads:true}` answer. **[INFERENCE]**: no read here distinguishes "the account has exactly 300" from "the server returns at most 300", and nothing was observed that is beyond the 300 (the probe prints no order or time, so whether the 300 are the newest by `LastTsMcs` is also not known).

**Decision recorded for 2.4 (D4, the `complete` flag of `ThreadList`):** treat 300 as the server's limit. An answer with 300 entries, the observed maximum, is **never `complete`** (it is merged by id and prunes nothing, as an incomplete answer does); only an answer with fewer than 300 entries and every entry parsed may be `complete` and prune. The rule costs only the pruning of a list that happens to hold exactly 300 threads. The consequences the unit has to state: threads beyond 300, if the account has them, **cannot be listed** by this request, a `min_timestamp` refresh is a merge and returns the same 300 (no cheaper than the full read, so a refresh reads the whole answer), and the entry count in the sidebar is "at least" when the list holds 300. What would settle the question, by the user and a count only: the web client's own thread list count for the account compared with 300 (App check A (a), 3.7). The probe cannot settle it: the only other request field, `Limit`, does not bound the entries (d).

*Superseded in part (task 3.7a):* the same account later answered 302 entries (App check A, item 1), so 300 is no hard cap; the rule stays (300 or more entries never prunes), the consequence «threads beyond 300 cannot be listed» is no longer established, and a matching web-client count verifies one snapshot only (design D4, Risks).

### (d) Does `Limit` bound the entries? (second pass, `threads --limit <n>`)

Run: the same day, 22:12 UTC (VM clock), same VM and session, reads only, `BT_WRITE_ONLY_CHAT` an id that matches no chat. `bt-probe` built from branch `threads/p21b` `479ccfac25` (release, own copy, removed afterwards) with `threads --limit <n>`: it sends `Limit: n` instead of 0, then reads the default answer too (same flags) and prints `-- compare to the default limit limited=<a> default=<b> ids shared=<k> prefix=<bool>` (counts and one boolean; `prefix` = the limited answer is the first entries, in order, of the default one). Every command ended with exit code 0.

| `threads --keys --limit` | `entries` of the limited read | default read | `ids shared` | `prefix` | `Chats[].Messages` array lengths seen |
|---|---|---|---|---|---|
| 1 | 300 | 300 | 300 | true | 1 only |
| 50 | 300 | 300 | 300 | true | 1, 2, 3, 6, 8, 50 |
| 299 | 300 | 300 | 300 | true | 1, 2, 3, 6, 8, 85 |
| 300 | 300 | 300 | 300 | true | same as 299 |
| 301 | 300 | 300 | 300 | true | same as 299 |
| 1000 | 300 | 300 | 300 | true | same as 299 |

- **`Limit` does not change the entries**: 300 entries, the same ids in the same order (`prefix=true`, `ids shared=300`), thread ids `shaped=300 other=0 parent-hidden=no`, for every value from 1 to 1000. No answer held more than 300 entries, and no answer with `Limit` below 300 returned the requested number of entries (`Limit` 1, 50 and 299 each returned 300): the conditions that would have proved a limit above 300 or an entry count that follows `Limit` did not occur.
- **`Limit` is the number of messages carried inline by each entry** (`Limit: 0` carries none, R5): with `Limit` 1 every observed `Messages` array had length one, `Limit` 50 gives each entry up to 50 (the length 50 is reached, so that value cut a longer thread), and from 299 up the key reports of the four reads are identical, with the longest thread at 85 messages. This is the same field the thread history read uses as a page size (R6). Which end of the thread the inline messages come from (newest or oldest) was not read.
- **For 2.4 [INFERENCE]**: a thread list read with `Limit` 1 would give a thread row a message without a history read; the 300 stays the entry cap whatever `Limit` is, so the `complete` rule above is unchanged.

### (e) What the first pass printed on stderr (correction) and the check of this one

In the first pass (reads 1-9 above) the probe's stderr carried the connection's real subscription id: the library logged it at INFO (`subscription_id=<id>`, `xiva.rs`) and `bt-probe` sends the log to stderr even with `connect_silent`. Its stdout was counts only, as stated, but the claim that the output has no id did not cover stderr. The agent saw those stderr lines in its own session while the commands ran; they were not copied into this repository or into any note, and the temporary files were deleted. Fixed at the source in this task's extension: the INFO line is now `subscribed` with no id (the id remains only in the TRACE frame dump); a test captures the log at DEBUG and asserts that a distinctive id is absent.

Check of the second pass: stdout and stderr of all six commands were scanned for an id-shaped value (a UUID shape, a `<n>/<n>/` thread-id shape, a run of 10 or more digits, a run of 20 or more hex digits, `subscription_id`): **0 matches**. Stderr is two lines per command: the connecting line with the public push host and path, and `subscribed`.

### Answers

| Item | Answer from R5b |
|------|-----------------|
| R5 (c) open point: the web client's resync form was not sent | Sent (reads 4 and 5): same 300 entries, same keys as the plain form. |
| `MinTimestamp` = last + 1: fewer entries? | **No** (`fewer=false`, `ids shared=300`), (b). |
| `OnlyTimestamps` and `DropPayload` change the answer? | **No**, count and key shape identical, (a). |
| Is 300 a server limit? | **Decided as a limit, not proven**, (c); 2.4 fixes `complete` = "fewer than 300 entries and every entry parsed". |
| Does `Limit` bound the entries? | **No**: `Limit` 1 to 1000 gives 300 entries, the same ids in the same order; `Limit` is the per-entry message count, (d). 300 stays "decided as a limit, not proven"; the 2.4 `complete` rule is unchanged. |
| Did the first pass print an id on stderr? | **Yes**, the subscription id at INFO; fixed at the source, none in the second pass (0 matches over stdout and stderr), (e). |

## App check A (task 3.7)

Run: 2026-12-02, VM clock 02:47 to 03:23 UTC, `bt-vm`, the VM's own session, agent ThreadsLive37, reads only. The release build of `integ/add-threads-read` `11e943d` (`~/bt/src-ThreadsLive37`, `--locked`, directory removed afterwards), started with `BT_LOG=debug` and `BT_WRITE_ONLY_CHAT` set to an id that matches no chat. Screenshots stayed in `.runtime/vm` (not committed). No note below holds an id, a name, a time or a text; titles and authors are not recorded. The live slot is released with this note.

**Web client: not available.** The only tab in Orca's embedded browser was the 360 Telemost page `/chats` (not touched; two fresh tabs of the same profile opened by this run, the second read 25 s after loading, both closed afterwards): the snapshot has the sign-in button («Войти») and the empty-list text, no chat. There is no signed-in Yandex Messenger web client there, so every comparison with the web client below is **pending: user**; the app-side counts are recorded.

| Item | Result |
|------|--------|
| (a) entry present; number | **yes**, the «Треды» entry is in the sidebar; it shows **no number: 0** threads with unread replies, unmuted or muted (the «Непрочитанные» filter shows the empty notice) |
| (a) list size | the debug line `threads` says `rows=302 skipped=0 complete=false` (twice in the first session, once after the reconnect); `bt-probe threads --keys` in the same session says `entries=302`, thread ids `shaped=302 other=0 parent-hidden=no` |
| (a) list order | newest reply first by the day marks on the rows seen (about 20 rows over the scrolled part: weekday marks, then dates, descending): yes; the whole list was not walked row by row (302 rows) |
| (a) rows against the opened thread | 3 of 3 equal, counted in full: rows of 2, 3 and 8 replies show 2, 3 and 8 replies below the parent; the header number equals the row's on all of them; two more rows (41 and 85) were opened, their header equals the row, the replies were not counted one by one |
| (a) web client's count, more than 300, order, unmuted-unread number | **pending: user** |
| (b) a thread opens, parent above replies | **yes**, 5 threads opened (2, 3, 8, 41, 85 replies) |
| (b) older pages | **yes**: the 85-reply thread read 2 `history` pages (the first on opening, one more when scrolling to the top), then the parent sits directly above the first reply and no third read follows; the 41-reply thread read 1 page (page size 50) and reached the start |
| (b) read-only | **yes**: the message field is replaced by the notice, a right-click on a reply offers the one item «Скопировать текст»; both sessions together sent 84 socket requests, **all `history`** (reads), no other method; no guard line (nothing tried to write) |
| (c) offline | **yes**: with the VM's network off (`curl` to the portal: name not resolved, exit 6) the app was restarted: the chat list shows from the cache with the «Нет сети» banner; the entry opens the list with the same rows; the 3 threads opened online (8, 41, 85 replies) show parent and replies from the cache, the 85-reply one also its older page up to the start; **0 socket requests** while offline; network switched on again, `curl` 302, the app reconnected and the banner went away (one further `threads` read, `rows=302`) |
| (c) a thread never opened, offline | the parent shows (from the list), the header says 6 replies, the body says «Ответов пока нет»: **defect 1** |
| (d) chat counters and Dock badge | the two chat counters (1 and 2, both on muted chats) were the same before the first thread open, after 5 opens, after the offline restart and after the reconnect; **no Dock badge** in any of the screenshots. **Not discriminating:** no thread had unread replies and the account had no unmuted unread chat, so a badge was not expected either way; the check needs thread activity (step (e)) and stays **pending** |
| (e) | **approval not given; not run.** The live claim of `live-updates` stays «arrives», not «always arrives» (design Risks); R3.5 stays «not observed»; 3.7b is not triggered by an observation |

### Findings

1. **The list is not cut at 300.** The app's list answer holds 302 entries, the probe agrees. R5, R5b and every probe read before this one gave exactly 300 whatever the request, so the premise of D4 («300 is the server's limit», decided, not proven) is not supported as a hard cap on this day. Either two threads were added to the account since (and 300 was a coincidence) or the server's cap is not 300 **[INFERENCE: nothing in these reads separates the two]**. The rule `wire.len() + skipped < THREAD_LIST_LIMIT` (`yandex_backend.rs:834`, constant `wire.rs:341`) makes this account's list `complete=false` for good: it merges and never prunes, and a thread deleted on the server stays in the cache. Whether the account has more than 302 threads is for the web-client comparison (pending: user).
2. **Defect 1, the empty text offline:** a thread that was never opened online and is opened offline shows «Ответов пока нет» under a header that says N replies (`desktop.rs:1962`; the `empty` flag at `desktop.rs:1883` is `loaded && messages.is_empty()`, so a read that could not run seems to count as an answer of zero replies **[INFERENCE: from the screenshot and these two lines; the load path was not traced]**). The text is untrue for a thread of N replies; the cache simply holds none.
3. Seen, not judged: «←» in the list header returns to the chat list and leaves the open thread's pane as it was.

Pending: **user, in the signed-in web client:** the number of threads (more or fewer than 302, and by how many), the order of the first rows, the number of unmuted threads with unread replies (the app says 0, so the absent-`Muted` assumption is not exercised by this account today); **thread activity (e), approval not given:** the Dock badge and chat counters under thread activity, the live row and count update, R3.5.

### App check A, second run (3.7, 2026-12-02, ThreadsLive37b)

Run: `bt-vm`, the VM's own session, agent ThreadsLive37b, reads only (the app sent no write: 0 guard lines, the socket requests of the app session were 40 of 40 `history`; `bt-probe` ran `threads --keys` and `threads` (reads) and `chat-counters` of the test group (a read)). The release build of `integ/add-threads-read` `cb2b958` (it holds the 3.7a fixes; `~/bt/src-ThreadsLive37b`, `--locked`, directory and the VM copy of the cache removed afterwards), started with `BT_LOG=debug` and `BT_WRITE_ONLY_CHAT` set to an id that matches no chat; the plain binary (the Dock badge of this run was not read; see «Dock check» below). Fixture of the main session in the test space: a new two-member group (the administrator and the app's account) with 3 parent messages and threads of 1, 2 and 3 replies from the administrator («thread 1/2/3»). Screenshots stayed in `.runtime/vm` (not committed). No note holds an id, a name, a time or a text.

| Item | Result |
|------|--------|
| (a) list size | `threads rows=304 skipped=0 complete=false` (was 302); `bt-probe threads --keys`: `entries=304`, the same on two reads about 2 minutes apart; the app and the probe agree |
| (a) the three new threads listed | **no, 0 of 3**. The app's cache table of thread rows holds 304 rows; 0 of them carry the test group's title, its chat id or the test texts (the same match method finds 19 rows of another group with a known title, so the method works). The newest row of the list (the top row on screen) has a last-activity stamp older than the test group's newest message, so no row is newer than the fixture: the three threads are neither on top nor elsewhere |
| (a) order, row reply numbers 1/2/3 | **not checkable**: the rows are not listed |
| (a) entry number | none: **0** (before and after opening the list); «Непрочитанные» shows the empty notice «Нет непрочитанных тредов» |
| (a) group chat's own counter | 0 on the app's chat row (no counter; not muted); the server agrees: `chat-counters` says `unread 0`, `LastSeenByMeSeqNo` = `LastSeenSeqNo` = `LastSeqNo` = 3, the 14 newest history rows are 1 system row and the 3 text rows (the parents); thread replies are not rows of the chat's history. The app had sent nothing, so the read position of 3 is the server's own |
| (a) Dock badge | not read in this run (the Dock icon of the plain binary is the generic «exec» icon; see «Dock check») |
| (a) growth 302 to 304 | the list grew by 2 entries, not by 3 and none of the new rows is the test group's; which rows are the two new ones was not looked at |
| (d), (e) | **not run**: the new threads are not listed, so, as the task says, nothing was opened and **nothing was sent by this run** (no reply text from the web client, no write from the app or the probe) |
| push lines in the app session (about 5 minutes) | 9 `push` debug lines: 7 `Typing`, 2 `MessageUpserted`; no `StateSync` kind and no other kind. The debug line prints the kind only, no chat id, so whether any of the 9 had a thread-shaped `ChatId` is **unknown**; they were not caused by this run (nothing was sent) |

Answers:

1. **The server's thread list of the app's account did not contain the three new threads** (304 entries by the app and by the probe, 0 matching). The account is a member of the group and its parent messages are already seen (counter 0), but it has written in none of the threads and has not opened them; the list of this account seems to hold only threads it takes part in or follows **[INFERENCE: from this one absence; nothing here separates «only participated threads», «a delay of the list» (a second read about 2 minutes later still said 304) and a filter of the list by something else; the web client of this account was not available]**. If so, a thread's unread replies reach the account's list and the «Треды» number only after the account has joined the thread (a write: the web client's `join_to_thread` or a reply), and the app, which sends none, would show no number for a thread the user never took part in.
2. **R3.5 (thread-shaped `ChatId` push, `StateSync` naming a thread): not observed**, same as before; 3.7b's trigger («3.7 (e) observes the thread state-sync shape») is not met by this run, and nothing was decided about it.
3. 3.7a's fixes were not exercised by this run (no thread was opened; the offline text and the 300 rule are covered by tests).

Still pending: the web client's count of the app's own account (the signed-in web client in Orca's embedded browser is another account, the organisation's administrator, so it cannot be compared with this account's list; fact, not an omission); (d) and (e) with a thread the app's account takes part in (the main session decides how: a thread in which the account already wrote, or one it joins with an approved write).

### App check A, third run (3.7, 2026-12-02 evening, ThreadsLive37b)

Run: after the user, as the app's account, subscribed to the three test threads with «Подписаться на тред» (wrote nothing). Same build (`cb2b958`, release, VM clone `~/bt/src-ThreadsLive37b`, removed afterwards), `BT_LOG=debug`, `BT_WRITE_ONLY_CHAT` set to an id that matches no chat, plain binary (the Dock badge of this run was not read; see «Dock check» below). The web client of Orca's embedded browser is the administrator of the space, not the app's account. Screenshots stayed outside the repository. No ids, names, times or texts below; the two replies are named thread 1 and thread 2.

| Item | Result |
|------|--------|
| (a) list size | `threads rows=303 skipped=0 complete=false` (the same on the refresh when the list was opened); `bt-probe threads --keys`: `entries=303`, again 303 after the replies. The list had 304 in the second run, so with the 3 new threads in it 4 older entries are gone from the response; not looked into. The cache holds 307 rows (the merge keeps what the response dropped; `complete=false`, no prune) |
| (a) the 3 new threads listed | **yes, 3 of 3** |
| (a) order, reply numbers | the three are the top 3 rows; newest first: thread 3, thread 2, thread 1; row reply numbers **3, 2, 1**, i.e. 1, 2 and 3 for threads 1, 2 and 3 as expected |
| (a) entry number, filter | no number (0) on «Треды»; the «Непрочитанные» filter shows «Нет непрочитанных тредов». The subscription alone made no unread reply: the rows had no unread mark |
| (a) group chat counter | none (0); the server agrees (`chat-counters`: `unread 0`, `LastSeenByMeSeqNo` = `LastSeqNo` = 3, before and after the replies) |
| push lines at start | none in the first minute (before any open) |
| (d) open thread 3 | parent above its 3 replies, read-only notice; entry number, row mark, group counter: no change (0 / none / 0) — **not discriminating**, the thread had nothing unread. The app began a subscribe round of 1 chat every 30 s from the open (`subscribe round chats=1 ok=1`) and read the thread with one `history` |
| (d) open thread 2 | the same, 2 replies, left shown |
| (e) `bt reply 2.3` into thread 2 (open) | sent once from the web client (verified in the web client). In the app, within the observation window of 30 s (the screenshot 30 s later; appears at once by the log): **appears live in the open thread** (3 replies shown; header says 3); the thread's row **moved to the top**, reply number **3**, unread mark **1**; the row stays marked while the thread is open (the app sends no seen, nothing was written). Log: exactly one `push` `MessageUpserted` at the send second, **no `history` request, no `threads` refresh**, so the update came from the push alone |
| (e) `bt reply 1.2` into thread 1 (listed, not open; thread 2 stayed open) | sent once. **Thread 1's row moved to the top, reply number 2, unread mark 1**; rows of 2 (open, 3 replies, mark 1) and 3 unchanged; again exactly one `MessageUpserted` push, no `history`, no `threads` refresh. So a push for a thread the app has not opened reaches the app, **but** the app showed a subscribe round of 1 chat all the time, so «without a per-thread subscribe» is **not** established: the round names no chat and which chat it was is not logged **[INFERENCE: it is the open thread; the account is also subscribed to all three threads on the server]** |
| after (e), back to the chat list | «Треды» shows **2** (threads 1 and 2 each with 1 unread reply, unmuted); group chat counter still none (0), the server's `unread 0` and `LastSeqNo` 3 unchanged: **thread replies do not touch the group chat counter**; the unread mark stayed on the opened thread 2: **expected by spec** (no read marker; opening leaves the mark: `specs/threads/spec.md`, `design.md`); Dock badge: see «Dock check» |
| other pushes in the session | decoded: 4 `push` lines (2 `Typing`, 2 `MessageUpserted`); `ChatChanged` 0, `PinChanged` 0, `MessageDeleted` 0, `Reaction` 0. Not decoded: **0** `push ignored` lines (the decoder's `PushEvent::Ignored`, which logs the key paths of a shape it does not know) and **0** `undecodable push` warnings in the whole session log (counted over the full file, not only the `push` lines); the only WARN of the session is a media fetch. A state-sync push would show as `ChatChanged` (`wire.rs` decodes `ClientMessage.StateSync.ChatId`, like `SeenMarker`, `ClearUserHistory` and `ChatApproval`, as `PushEvent::ChatChanged`, and `push_kind` names it `ChatChanged`) when it carries a `ChatId`, and as `push ignored` or `undecodable push` otherwise; none of the three occurred |

Answers:

1. **The list holds the three threads after the account subscribes** (second run: 0 of 3, third: 3 of 3, same build). This is consistent with the second run's reading that the account's list holds the threads it follows or took part in **[INFERENCE: one before/after pair, on a response that is itself not known to be complete (`complete=false`, 303 entries); the subscribe is the only known difference, nothing else was varied]**. The server's own «Подписаться на тред» is a write the app does not have; if the inference holds, a thread the user has not followed would not be listed by the app and would add no number.
2. **Live row and unread update: yes** for a listed thread, shown or not (two replies, two pushes). The update arrived with one `MessageUpserted` push each; the debug line holds only the kind, so a thread-shaped `ChatId` is not directly read from the log, but the push reached the thread row without any request from the app, which means the app decoded it as a message of the thread's chat.
3. **R3.5: the push of a reply is a `MessageUpserted` (plain message shape); no state-sync push reached the app in the window** (about 9 minutes, two replies, the subscription already done before the app started): `ChatChanged` 0, `push ignored` 0 and `undecodable push` 0 besides the 4 decoded pushes (the same counts, 0, 0 and 0, in the second run's log, 9 decoded pushes). A state-sync at subscribe time was outside the window. 3.7b's trigger (a thread state-sync shape) is **not met**; nothing was decided about 3.7b.
4. The entry's number counts threads with unread replies (2 after the two replies); whether it equals the web client's number for **this** account is not comparable (another account), and the absent-`Muted` assumption stays unconfirmed by comparison (the three threads are unmuted by the app's rule).

Sent in this run: exactly two replies from the administrator account in the web client, `bt reply 2.3` into thread 2 and `bt reply 1.2` into thread 1; nothing else by anyone (the app and the probe wrote nothing: socket requests of the app after start are `history` only; the probe ran `threads --keys` and `chat-counters`, reads).

Still pending: the web client's comparisons for the app's own account, all of 3.7 (a) (**user**; another account is signed in in Orca's embedded browser, so none can be made there): the **total count** of threads (against the contemporaneous server response, the app's list and the rows the app only retains from its cache), the **order** of the rows, and the **number** of unmuted threads with unread replies (the check of the absent-`Muted` assumption; the app shows 2).

### Dock check (3.7, ThreadsLive37b, correction of the first three runs)

Earlier runs wrote «plain binary: no Dock icon, badge not observable»; that was wrong, a misreading of the screenshots. `crates/desktop/src/dock.rs` takes the app's `NSDockTile` and sets its `badgeLabel`, which needs no bundle (`docs/platforms.md`: «A plain `cargo run` still works and shows the Dock badge only»). Run (VM `bt-vm`, release build of `cb2b958` started from `~/bt/src-ThreadsLive37b` the way `docs/vm.md` starts it, `BT_LOG=debug`, write guard on a non-matching id, nothing sent by anyone):

- **Dock icon: present.** The Dock is visible (not hidden, no auto-hide setting in the VM); with the app stopped the Dock has no «exec» tile, and within 8 s of starting the binary a tile with the generic executable icon (green «exec» on black) and a running dot appears at the right end of the apps, and stays. A bare binary has no bundle icon, so the Dock shows the generic one, which looked like a system tile and was not recognised as the app's. No `dock badge unavailable` line in the session log (0 in the logs of the three runs and of this one); the `ChatChanged`, `push ignored` and `undecodable push` counts of this session are 0 too.
- **Badge observed: none** on that tile (a zoomed screenshot of the Dock), with the entry «Треды» showing **2** (two threads with unread replies, unmuted by the app's rule) and the app's chat list showing counters on muted chats only. The account state in the app's cache at that moment: 0 unmuted chats with unread, 3 muted chats with unread counters 1, 12 and 1 (the earlier runs saw two muted counters, 1 and 2: the account's state moved on). That is what `alerts.rs` (header) and the design say: the badge sums the counters of the chats that are **not muted**, so two unread threads and muted counters give no badge. Observed, and equal to that expectation; it does not show that a badge appears at all (no unmuted unread chat existed to test the positive case), nor what a thread would do to it.

### App check A, fourth run: the web client of the same account (3.7 (a), 2026-12-29)

The user signed in once in a new isolated Orca profile (route B); the account equals the app's (compared by uid, not printed). Release build of the integration branch with `main` merged in (`7ef8feb`), plus a throwaway log of hashed ids, order and unread numbers. `BT_WRITE_ONLY_CHAT` matched no chat; no outgoing push. The web list was scrolled to its end (`hasNext` false) and read from the list component. It was not opened row by row, so nothing was marked read.

| Item | Result |
|---|---|
| Server response | 308 entries (`--keys` and `--drop-parent`, before and after the web read) |
| Web client's list | 308 |
| App | 312 = the same 308, plus 4 rows kept only from the cache of 2026-12-25 |
| Order | equal in all 308 positions; the 4 extra rows are the last ones |
| The 4 extra rows | real threads 204 to 209 days old that still answer a history read; the server's list no longer holds them (its oldest entry is 204 days old). [INFERENCE] the server drops old threads from the list. The rule "a response of 300 or more never prunes" stays |
| Number on «Треды», nothing unread | none in both |
| Number with one thread holding 2 unread replies | web client **2**, app **1**: the web client sums replies (Q16) |
| After the fix (`unread_total` sums replies) | app 2, web client 2 |

For the last two rows the second account sent two replies from the web client into one thread of the test group, with the user's approval; nothing was sent by the app. The two replies reached the app live, one row update each. The absent-`Muted` assumption was not separated from an explicit `Muted: false`.

### Same-account comparison: routes (static, 2026-12-04)

Static work only (agent Threads37Notes, from the report of agent Threads37Route): public web-client files, listings of the VM (names, sizes and counts, no cookie value) and Orca's tab and profile lists were read. Nothing was signed in, sent or run on the live slot; no id, name or text below. It records what the 3.7 (a) comparison with the web client of the app's own account can and cannot rest on, and the route that remains. 3.7 stays open.

**1. Request equivalence.** The web client's first thread-list sync is the same `history` body as `bt-probe threads --drop-parent`.

- Web client (public bundle `telemessenger/_/3.8.3/web`, `app.js` near offsets ~704900-705400, `research.md` R2.5): socket `history {Threads: true, Limit: 0, ChatDataFilter: {}, MessageDataFilter: {DropThreadParentMessage: <lazy>}}`; `MinTimestamp` only on a resync. The page config has `lazyThreadParentMessages: true`, so the web client sends `DropThreadParentMessage: true`.
- The app (`request.rs:388-411`, `client.rs:380-382`): the same body except `DropThreadParentMessage` (the app sends false, the web client true), with no `MinTimestamp`, `OnlyTimestamps` or `DropPayload`. The parent flag changes the **shape** of the answer, not its entry count: with `--drop-parent` the answer carries no `ThreadParentMessage`, no `ThreadState` and no top-level `Users` (R5 (b)), and the same 300 entries as without it (R5b reads 1-3 against 7). With the parent flag held fixed, `OnlyTimestamps` and `DropPayload` change neither count nor shape (R5b (a)), and `MinTimestamp` is inert (R5b (b)). So the web client's first-sync answer holds the same entries as the app's, only without the inline parents; which is why `--drop-parent` is its exact form.
- The web client treats the answer as the whole list: on a resync it removes local threads whose ids are not in it (`app.js` ~705400); it has no paging of the list (its lazy loading fetches parent messages only, R2.6). **[INFERENCE: from minified code, read once, not run.]**
- The list on screen is that answer **filtered on the client** by selector `P` (`app.js` ~1355600-1358000): the parent's membership, `!lastKnown || historyStartTs >= lastKnown` (a thread with nothing after the history start is hidden), and the **selected organisation only** (`enableWorkplace` is on in the public config, `app.js` ~1361372). The Telemost build at `/threads` is the same bundle family **[INFERENCE: not compared byte for byte]**. **[INFERENCE: every filter above is read from minified code.]**

What it proves: the premise of a hard 300-entry server cap is **refuted at the response level**. The one answer the web client would use is the answer the app and the probe read, and it held 302, 303 and 304 entries on the app's account, so the web client cannot list more than the server returns and 300 is no cap on that answer. What it does **not** prove: (i) the **web UI's count**, which is that answer minus the client-side filters, so it can be below the response size (even at or below 300 with more than 300 in the response); (ii) **order** and the rows shown, for the same reason; (iii) **more than 300 in the UI**; (iv) whether the server has a cap above 304: neither the request nor the UI settles that. The comparison, as `tasks.md` 3.7 (a) states it, therefore still needs an observation in a web client signed in as the app's account.

**2. The «Треды» number may be a sum, not a thread count [INFERENCE: minified code, not observed].** The web client's counters reducer sets `conversation.unread = max(0, last_seqno - last_seen_by_me_seqno)`, a message count (`app.js` ~1849627), and adds it to `threadsUnmuted` for every unmuted thread in the unit of `unmuted` (`app.js` ~4058200-4058900); the sidebar shows `threadsUnmuted` of the current organisation (`sidebar.chunk.js` ~62200; `app.js` ~1393000, function `I`). So the web number is probably the **sum of unread replies over the unmuted threads of the organisation**. `research.md` R2.4 («count of threads, not of messages») and design Q3 assume a thread count, and the app's selector (`ThreadsState::unread_total`, `store.rs:74`) counts rows. The third run (two threads with one unread reply each: 2 either way) cannot tell the two readings apart; a thread with two or more unread replies would. A 3.7 (a) number comparison could therefore fail for a reason that is not the absent-`Muted` assumption. Recorded as the open question Q16 in `research.md`; design and spec are **not** changed by this note (a later decision). The app already holds both numbers: per-row `unread` (`yandex_backend.rs:895`).

**3. Routes for the observation.**

| Route | Verdict |
|-------|---------|
| A. Record this argument alone | Honest for the 300-cap premise only; not an observation of count, order or number. Narrowing 3.7 (a) to it needs the main session's or the user's explicit approval, so it does not tick 3.7. |
| **B. An isolated Orca browser profile** (`orca tab profile create --scope isolated`), the user signs in once as the app's account | **The route that remains.** The admin session stays untouched, no credential reaches an agent, nothing is written if only the list is opened (the web client may send presence and subscribe traffic). Needs the user: a one-time sign-in. |
| C. Copy the VM's session cookies into a browser profile | **Rejected.** It moves the session secret out of the VM (`account-session`: session secrets stay local), a second live client touches the account, and the session can be invalidated. |
| D. An imported-scope profile | **Rejected** with C: it may import from another browser, a credential move too. Not inspected. |
| E. Safari in the VM | Not practical: no web session there (empty cookies and history), and the VM runs with no graphics. |

How the app authenticates, for the record: an incognito sign-in page of the Telemost host leaves no web session behind, only the cookie jar is stored (`session.json`, about 386 days left on the VM), and that jar is what a web client would need to act as the account. Route B avoids it by letting the user sign in in the browser itself.

**What 3.7 (a) must record under route B**, in the organisation the app's account uses, taken just after a contemporaneous `bt-probe threads --keys` and `threads --drop-parent` read (so the web client's request and today's size are in the notes):

1. the contemporaneous server response size (`--keys`, `--drop-parent`), the app's list (`rows=`), the rows the app only keeps from its cache (`complete=false` merges), and the web client's displayed count, told apart;
2. the first rows and their order;
3. **three numbers** for the entry: the web client's «Треды» number, the **number of threads with unread replies**, and the **sum of unread replies** over the unmuted threads (the app's per-row `unread`).

Optional, to settle sum against count (Q16): one reply from the administrator's web client into a thread of the app's account that already has one unread reply. That is a **write by a second party and needs the user's approval**; nothing is sent from the app.

Pending: **user, route B** (the one-time sign-in in a new isolated profile); the optional reply above (**approval**). Routes C and D are not to be used.

## App check B (task 4.4)

Run: 2026-12-29, `bt-vm`, the VM's own session, main session, reads only. The debug build of `integ/add-threads-read-b` `e95a1db`, `BT_LOG=debug`, `BT_WRITE_ONLY_CHAT` set to an id that matches no chat. Screenshots deleted. No ids, names, times or texts below.

| Item | Result |
|------|--------|
| `ThreadState` in a chat's own history (R6 (d)) | **yes**: `bt-probe thread-history <chat> --keys` over the 30 newest chats: 27 answered, 21 of them carry `ServerMessageInfo.ThreadState` with exactly `LastSeqNo` and `LastTsMcs` (20 groups or channels, 1 private chat); 3 reads failed, not looked into |
| the count under a message | **yes**: the test group's three parents show 4, 3 and 3 replies; a message without a thread shows nothing |
| equal to the thread's own count | **yes**: 47 cached messages have a thread that the list also holds, 47 of 47 counts are equal; the first test thread was opened and shows 4 replies |
| the count opens the thread | **yes**, 3 of 3, read-only: a listed thread of a group, an unlisted one of a group (namespace 0, 1 reply) and an unlisted one of a channel (namespace 1, 17 replies). The unlisted ones show the clicked message as the parent, and the header names the chat and the count |
| threads the list does not hold | 221 of the 268 cached messages with a thread, so opening from the message is the only way to them |
| namespace case of 2.2 | **not reachable**: every thread parent in the cache is in namespace 0 or 1 or in a private chat |
| writes | none sent: `history` 48, `subscribe` 7, `whoami` 1, registry `get_users_data` 11, `search` 2, `get_buckets` 1; 3 `seen` stopped by the guard (opening chats with unread messages) |

The first connection timed out after 30 s on its first `history` and the app reconnected by itself 11 s later. A live reply raising the count under its parent was not run (a write by a second party); the engine tests of 4.1 cover it.

## Re-check after the review fixes (2026-12-30, `main` at `c85a787`)

Reads only: the app ran in the VM with `BT_WRITE_ONLY_CHAT` naming no chat. One thread outside the thread list, opened from its message: parent, its reaction and the header count were right; the menu offered only «Кто отреагировал» and «Скопировать текст», and the reactors list opened. After an outage of about 25 seconds with the thread open, the parent, the header and the reply were still there; closing returned the parent chat, with the sidebar unchanged. The one write attempted was the chat's own read marker, and the guard blocked it. Not checked, because each needs a write: a deleted parent, a parent dropped by a history answer, a live reply.
