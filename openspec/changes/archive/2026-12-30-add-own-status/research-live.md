# Live research (add-own-status)

## App check S

2026-12-25, guarded release app in `bt-vm`. Own status read and subscription: yes. The pill matched the current availability after loading; unknown before the first reply was checked in the window tests, not captured live. Four choices visible: yes. Away for one hour: refused locally, previous availability retained, one guard rejection and zero outgoing push requests. Profile opened without a status control. External change from the web client: not run.

## App check P

2026-12-25, same guard. Four saved entries read, four rows visible after the four built-ins. Zero applied, zero outgoing push requests. Screenshot inspected and deleted.

Notes of the live tasks, in the order of the live slot: 0.3 (R7), then 0.4 (R8), 1.8, 2.5, 3.2, 3.6. Reads only here unless a section says otherwise. Only key names, value kinds, booleans and counts are recorded: no name, id, text or emoji (the repository is public).

## R7. The buckets reply and the own status shape (task 0.3, reads only)

**Setup.** 2026-11-30, VM `bt-vm`, release `bt-probe` built from `os/p03` (`ReadRequest::GetBuckets`, `Client::buckets_raw`, `bt-probe buckets --keys`), the app's stored session, `BT_WRITE_ONLY_CHAT` set to an id that matches no chat. Two commands, both exit 0, nothing written (`get_buckets` and the own-guid `subscribe` that `--whoami` opens are reads): `bt-probe buckets --keys` and `bt-probe user-keys <own guid> --whoami` (the guid read from the session file in the shell, never printed). The probe prints shapes only; its output was read, not copied beyond the lists below.

### `get_buckets` (R6 item 4)

- **The request the app builds is accepted.** `{"version": 0, "versions": {}}` (the web client's first-sync body, R3), cookie only, no CSRF: the server answered with every bucket; no retry or other body was needed. `version` 0 therefore means "all buckets".
- **Envelope:** the `data` object has **one key, `buckets`, an array of 11** records. There is no top-level version, count or cursor.
- **Record:** the two records read below the name level (`custom_user_statuses`, `preferences`) have exactly three keys, `bucket_name` (string), `bucket_value` (object), `version` (number). **Their container key is `bucket_value`, not `data`** (the probe's report accepts both; the parser of 2.1 reads `bucket_value` for these two). **Not observed:** the keys of the other nine records (the probe prints their names only), so that they share this record shape, or carry no further key, is an assumption.
- **The 11 buckets** (`bucket_name` values, a closed vocabulary): `chat_mutings`, `custom_user_statuses`, `folders`, `hidden_private_chats`, `miniapps`, `pinned_chats`, `preferences`, `privacy`, `restrictions`, `status`, `sticker_packs`. Only `custom_user_statuses` and `preferences` were read below that level (the probe names any other bucket and nothing more: a bucket such as `chat_mutings` is keyed by chat ids). **The shape of the bucket `status` was not read**: its name only. It is not known whether it holds the active status, the heartbeat-style availability or something else; if 0.4 or 1.8 needs it, the probe's `DETAIL_BUCKETS` (two names today) is where it is added, after a look at the keys.
- **`custom_user_statuses`:** present. `bucket_value` is an object with **one key, `statuses`, an array of 4 entries** (the web client's limit is 5, R3). An entry is an object with exactly four keys: `text` (string), `emoji` (string), **`availability` (number)** and **`notification_mode` (number)**. No `Localizations`, `IconName`, id or duration in an entry. `version` is a number.
- **`preferences`:** present. `bucket_value` has two keys, both **bool**: `telemost_auto_status` and `telemost_auto_status_notifications` (R4: the «На встрече» switches). `version` is a number.

So the saved statuses of unit S read `buckets[]` → record named `custom_user_statuses` → `bucket_value.statuses[]` → `{text, emoji, availability: number, notification_mode: number}`, and the two switches `bucket_value.telemost_auto_status` and `telemost_auto_status_notifications` of the record named `preferences` are booleans.

### The own status today (R6 item 1 only in part)

- `user-keys <own guid> --whoami`: `UserInfo.Guid` equals the asked guid. `UserStatusInfo` has two keys, `Timestamp` (number) and `UserStatus` (object), and **`UserStatus` has no keys at all**: this account had no status at the time of the read, and an unset status is observed as an **empty object** (not null, not absent) for this account only. The key names of a populated status stay **[checked]** in the bundle and are observed in 0.4 (R6 items 1 to 3).
- The registry `get_users_data` record of the own guid had **no status key** while no status was set (neither `status`, nor `availability`, nor an expiry): among its 40-odd keys none is about status. **Not observed:** whether a populated status ever appears in that record; only the unset state was read. Until 0.4 shows otherwise, the own status is read from `whoami` (and the own-guid `subscribe`, once 0.4 shows it), and the profile record is not relied on for it either way.
- `whoami` carried no other status-like key in that state: `CurrentTime` (number), `TelemostSupport` (`BotGuid`, `State`) and `UserInfo`.

### The three flags (R6 item 5): not observable by a read

Neither `whoami` nor `get_users_data` (their full key paths were read) carries `enableUserStatuses`, `enableUserStatusesDuration` or `enableCustomUserStatuses`, and none appears in the envelope or the two bucket records read (the web client reads them from its page config per account, R1 row 15). **Not observed:** the contents of the other nine bucket records, so `get_buckets` as a whole is not shown to be flag-free. **Marked not observable by the reads made; the first write (0.4) decides** whether the account may set a status and a duration. One **[INFERENCE]**, not a flag value: the account holds four saved custom statuses, so at some point the web client let it save custom statuses (`enableCustomUserStatuses` was on then); it says nothing about today or about durations.

### Findings for the later tasks

1. Unit S parses the buckets reply by the record name, never by position, and treats an absent `custom_user_statuses` record as "no saved statuses" (an account that never saved one may not have the record; the probe reports `present=false` for that).
2. `availability` and `notification_mode` are numbers in the saved entries, as in the push (R2); no string form was seen.
3. The own status, when set, is **not known** to appear in the profile record (only the unset state was read); 0.4 observes `UserStatusInfo.UserStatus`'s keys after the one write, whether the own-guid `subscribe` carries it and whether the profile record then gains a key.

## R8. The one real status write (task 0.4, live, user-approved)

**Setup.** 2026-12-01, VM `bt-vm`, release `bt-probe` built from `main` `a59bf90` (`os/live04` as created, no code change; the branch was fast-forwarded to `e4c6fdb` only afterwards, for the test commit, and the probe was not rebuilt), the app's stored session, `--locked --offline`. Approval (the user, 2026-12-01) covered exactly: the refusal check, `status-watch`, **one** `status-set away --minutes 30 --confirm-status` with `BT_WRITE_ONLY_CHAT` unset for that command only (never retried), **one** reset `status-set default --confirm-status`, and a read. **Two writes in all, no other account write**: no «Не беспокоить», no text, no emoji; every other command ran with the variable set to an id matching no chat. The web client was **not** opened as an observer (not run). Raw logs (`BT_LOG=info,yandex_proto::xiva=trace`, which hold ids and values) stayed in a 0700 directory of the VM and were deleted after the key paths and booleans below were taken from them; the build directory is removed too. Only key names, value kinds, booleans and closed words are recorded.

### Steps and results

1. **Before:** `user-keys <own guid> --whoami`: `UserStatusInfo` = `Timestamp` (number), `UserStatus` (object, no keys): no status, as in R7.
2. **Refusal check** (variable set): `status-set away --minutes 30 --confirm-status` exited **2**, stderr one line naming `BT_WRITE_ONLY_CHAT` and «nothing was sent», stdout empty, **no `connecting` and no request line** in its debug log. Passed.
3. **`status-watch`** started (130 s, own-guid `subscribe`, renewed every 50 s) in a second connection, then **the one write** from a third (variable unset, `--minutes 30`, probe stderr `duration: 1800 s`): exit **0**, stdout `ack status=1 message-info=true timestamp-mcs=true`.
4. **`user-keys --whoami` after the write**: two new key paths, `UserStatusInfo.UserStatus.Availability` (number) and `UserStatusInfo.UserStatus.Duration` (number); nothing else changed.
5. **Watcher:** see R6 3 below.
6. **Reset:** a second watcher (70 s) was started first, then `status-set default --confirm-status` once: exit **0**, `ack status=1 message-info=true timestamp-mcs=true`. A `whoami` read after it: `UserStatusInfo` = `Timestamp` (number), `UserStatus` (object, **no keys**), and the key-path list is **identical** to step 1 (`diff` empty). **The account is left with no status.** The `subscribe` reply of the second watcher, 50 s later, carried the empty `UserStatus` too.

### R6 1: the populated own `UserStatus` (answered)

- `whoami.UserStatusInfo.UserStatus` = **`Availability`** (number, `1` for «Нет на месте», as the frame sent) and **`Duration`** (number, **seconds**: the value is exactly the 1800 sent). **No `NotificationMode` key and no `CustomStatus` key**: no custom status was sent, and the `NotificationMode: 0` the app's frame carries (the web client sends it explicitly) is **not echoed** in `whoami`, the push or the subscribe reply: the server drops a zero; the reader (`1` is `Disabled`, anything else `Enabled`) already covers it.
- `UserStatusInfo.Timestamp` (number, 16 digits, microseconds) **equals the reply's `MessageInfo.TimestampMcs` and the push's `ServerMessageInfo.Timestamp`**: true. `CurrentTime` (number, 16 digits, microseconds, the same clock): the difference to `Timestamp` was the elapsed time since the write, as expected. So the acknowledged timestamp is the exact `set_at` and the end is `set_at + Duration` seconds on the server's clock (design D5).
- The unset state after the reset is `UserStatus: {}` again, but its `Timestamp` is now the **reset's** timestamp (the same value as the reset's reply and push), so `Timestamp` is "when the last status write happened", set or cleared.

### R6 2: is `push` with `UserStatus` accepted (answered: yes)

- **Accepted for this account, with no flag problem**: the frame of 1.1 (`Availability` 1, `Duration` 1800, `NotificationMode` 0, no custom status) gave a reply with exactly three top-level keys: **`DebugInfo`** (object: `Attempts`, `BalancerAddress`, `ProcessingTimeMcs`, `SuccessfulAttemptTimeMcs`, `WorkerAddress`), **`MessageInfo`** (object, **one key `TimestampMcs`**, number) and **`Status`** (number **`1`**, committed). Neither `MessageInfo.Timestamp` nor any other id key. The reset reply has the same keys and `Status` 1. The research's rule (web client: `Status` 1, 8, 9 or absent is success) is consistent: only `1` was seen.
- So the status write itself and its 30-minute duration are **allowed for this account** (R7's «not observable by a read» is settled for those two: the server accepted both, which is consistent with `enableUserStatuses` and `enableUserStatusesDuration` being on). **`enableCustomUserStatuses` is not established by this run**: no custom status was sent (R7's four saved statuses remain only the inference it names). **Not observed:** a custom status, a «Не беспокоить» and any other duration.

### R6 3: the push and the `subscribe` (answered)

- A **`UserStatus` push arrives** on the own-guid subscription of **another** connection: exactly one per write, `ClientMessage.UserStatus` (`Availability`, `Duration` after the write; an **empty object** after the reset) and `ServerMessageInfo` (`From.Guid`, `Timestamp`, the same value as the reply's `TimestampMcs`); no `SeqNo`. The transport dropped it as `Ignored` (`push ignored` at `debug`, the body at `trace`), as the task predicted. **The writer's own connection receives the same push too, before the reply to its `push`.**
- **The `subscribe` reply carries the current status**: `LastMessages` has **exactly one entry for the own guid** (`ClientMessage.UserStatus`, `ServerMessageInfo.From.Guid`, `ServerMessageInfo.Timestamp`; no other keys), also **before any write** (`UserStatus: {}` with an older `Timestamp`), after the write (`Availability`, `Duration`) and after the reset (`{}`, the reset's `Timestamp`). The probe's line therefore reads `set-at=true` even for no status. The renewal rounds at 50 s showed the changed state, so a re-subscribe is a valid re-read after a missed push.
- **Not observed:** that the user's web client shows the status (not opened); the `get_users_data` profile record of the own guid while a status is set (not read; R7's question stays open, and unit S does not rely on it).

### R6 6: the server's treatment of a `Duration` (in part)

One duration only: **1800 s was accepted and stored unchanged (seconds)**. **Not observed:** a clamp or a refusal of a long or very short duration, and what the server does when the duration elapses (the reset came minutes before the end), so whether `whoami` keeps an elapsed status stays **[INFERENCE]**: the client computes the expiry itself (R2, design D5), as planned.

### Other observations

- **The bucket `status` of R7 is the mute state, not the availability.** A `StateSync` push (`ClientMessage.StateSync.Data`, a base64 JSON object whose `data` is a bucket record) naming the bucket **`status`** arrived on the watcher's connection **43 ms after the set push and 45 ms after the reset push**; its `bucket_value` has two keys, `mute_deadline` and `mute_mode`, both numbers, and `version` is a number. It carries **no availability, duration or text** key. Whether the status write causes it is **[INFERENCE]** from the timing (twice); the writer's connection received none. The only other `StateSync` seen in the runs was one for the bucket `folders` (unrelated). Unit S ignores it.
- The fixture of this run is `crates/yandex-proto/tests/fixtures/live-own-status.json` (sanitised: keys and kinds as observed, placeholder guid, timestamps, addresses and timings that keep the observed relations); its test is in `tests/wire_fixtures.rs`.

### Findings for 0.5 and the later tasks

1. D5 can use the acknowledged `MessageInfo.TimestampMcs` as `set_at` (it equals the later `UserStatusInfo.Timestamp`); expiry is `set_at + Duration` s; `Duration` is seconds on the wire and `CurrentTime` is on the same microsecond clock.
2. The read after a write may not rely on `NotificationMode` being present: after the write sent with `0` the key is absent everywhere, so `Enabled` is "key absent". Whether the server returns the key for `1` (a «Не беспокоить» write) is **not observed** **[INFERENCE: it drops the zero, so it probably keeps the one]**.
3. 1.4's `PushEvent::UserStatus` reads `ClientMessage.UserStatus` and `ServerMessageInfo.{From.Guid, Timestamp}`; an empty object means "no status" and must not be dropped (it is the reset).
4. A status push also reaches the writer's own connection before the reply: the engine must treat the push and the acknowledgement as one change (same `Timestamp`), not two.
5. A re-subscribe of the own guid is the re-read after a reconnect (design D3's `LoadOwnStatus`); `whoami` gives the same state.

## R9: one saved-status write (task 3.2, 2026-12-30, user approval)

Two writes with the probe's `saved-status-set`, on the account's own list, with a throwaway entry.

- With `BT_WRITE_ONLY_CHAT` set, the command is refused and nothing is sent.
- Before: 4 saved entries, all parsed, none skipped; `version` is a number of 16 digits.
- **Add:** `set_bucket` was accepted (`data.buckets`, an array of one). The read right after it held 5 entries, a new `version` and exactly the list that was sent. The web client showed the entry as the fifth.
- **Remove**, at that `version`: accepted; the read held 4 entries. The key paths and counts of all buckets were as before, and the web client showed the four entries in their old order. The current status did not change.
- The numeric enums are stored as sent: the read gives the entry back equal to the one written.
- **Not observed:** `object_version_is_mismatch` (its handling rests on scripted replies), and an account with no `custom_user_statuses` record.

## App check E (task 3.6, 2026-12-30)

The app in the VM, the guard set to an id that matches no chat.

- The menu listed the four saved entries and «Создать статус»; a saved entry's panel had the five durations, «Изменить» and «Удалить».
- «Создать статус» opened the form with the text field focused. Saving kept the form and its text and showed the guard's reason; the log had the one line of the blocked write and neither a `set_bucket` request nor the text.
- No real save was made from the app.
