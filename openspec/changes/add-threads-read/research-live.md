# Live research: threads (reads only)

Written, in order and never in parallel, by tasks 2.1 (R5), 2.2 (R6), 2.3 (R7), 3.7 (App check A) and 4.4 (App check B). Public repository: every note here is a key path, a value kind, a count or a closed word; no id, name, time or text of the account.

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
