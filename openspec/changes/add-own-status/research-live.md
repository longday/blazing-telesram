# Live research (add-own-status)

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
