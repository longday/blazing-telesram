# Static comparison: the web client's `push` frame and reply against the repository's (task 0.2)

Read-only, 2026-11-30. **No request was made to any account; nothing was written; no cookie was used.** Sources: the repository at `main` `7e41415` (`crates/yandex-proto`), and the public static files of the web client, fetched with plain anonymous GETs (below). Evidence marked **[checked]** names the symbol it was read from; **[INFERENCE]** is not observed; **not determined** is stated as such. This file extends `research.md` R2 and corrects it where it differs (section 7).

## 1. Sources

Fetched 2026-11-30 16:33 UTC, `curl` without cookies:

| File | URL | Size (bytes) | sha256 (first 16) |
|------|-----|--------------|--------------------|
| page | `https://yandex.ru/chat/` | 125 203 | not recorded (it embeds per-request values) |
| `app.js` | `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/web/app.js` | 4 125 153 | `bc2e4c19eeb18281` |
| `lang-ru.chunk.js` | `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/web/lang-ru.chunk.js` | 185 306 | `cac51b2b02bd3009` |

The page names build **3.7.5** (`globalParams.version`, `"page":"yamb"`, `"serviceId":27`); the sizes and the app.js hash are the ones `research.md` R2 recorded, so the bundle did not change between the two readings. Names below are as minified in 3.7.5; offsets are **character offsets into the decoded `app.js`** (±; the symbol is the stable handle, a later build may differ). The page is the anonymous one: its flags (`enableUserStatuses`, `enableUserStatusesDuration`, `enableCustomUserStatuses`, `enableEphemeralMessages`: all `true`; `serpUserInterface`: `1`) say what the *page* embeds, not what this account's organisation gets.

Repository side read: `crates/yandex-proto/src/write.rs` (`socket_frame` 185-205, `parse_commit` 269-289, `commit_status` 237-265), `xiva.rs` (`push` 206-215, `push_frame` 884-921, `on_frame` 718-775, `yandex_uid` 461), `request.rs` (`USER_AGENT` 44, `SubscribeChat` body 243-249), `wire.rs` (`decode_push` 1171-1267, `parse_profile` 1152-1167).

## 2. The common frame, field by field

The web client builds a push in two layers: `MessengerApi.push(e)` = `transport.push(buildInMessage(e))` (`buildInMessage`, ~1 657 989), and the transport adds the request envelope (`eQ.push`, ~3 980 000: `Object.assign({ RequestId, ClientTransportId: { XivaSubscriptionId }, UserAgent: config.userAgent }, e)`). The body is `JSON.stringify`'d (`eM.serialize`, ~3 976 312) behind a msgpack-style header, so numbers stay numbers and `undefined` keys are dropped.

| Field | Web client sends **[checked]** | App sends (`write.rs` 196-203) | Same? |
|-------|-------------------------------|---------------------------------|-------|
| `RequestId` | a fresh id per attempt (`ey.KZ()`) | `ctx.request_id`, a fresh id per send | yes |
| `ClientTransportId.XivaSubscriptionId` | the connection's subscription id | the connection's subscription id; no frame before `subscribed` | yes |
| `UserAgent` | `chats-web/<version> <navigator.userAgent>` (`c`, ~1 768 700: `${s}/${n}${a}`, `s="chats-web"`, `n` = `globalParams.version`) | the constant `chats-web/3.22.0` (`request.rs:44`) | **no**: other version, no browser string. All four existing write variants work with it live (repository history), so it is not a blocker; **not determined** whether the server looks at it for `UserStatus`. |
| `ClientMessage.<Variant>` | `UserStatus` here | one of the four `CLIENT_MESSAGE_VARIANTS` | the new variant is the only addition |
| `ClientMessage.LogData` | `getLogData()` (~1 657 534): `{ YandexUid: <yuid cookie> }` plus `UserInterface: <serpUserInterface>` **only when that page param is defined** (the anonymous page has `1`) | `{ YandexUid }` | **differs** by `UserInterface` (a search-page embedding value; **[INFERENCE]** logging only). Existing variants work without it; keep as is. |
| `Meta.Origin` | `globalParams.serviceId \|\| 0` = `27` | `27` (`ORIGIN_SERVICE_ID`) | yes |
| `ClientSupportedFeatures` | a bit mask: `parseInt(reverse(bits of [EPHEMERICAL]))` (`C.Y`, ~1 046 571), bit 0 set **iff** the flag `enableEphemeralMessages` is on (`app.js` ~1 649 514); the anonymous page has it `true`, so the web client most likely sends **`1`** | `0` | **differs** (0 says "I do not render `Ephemeral` messages", which is true for the app). Same value is sent by every existing variant and by `SubscribeChat`. Keep `0`; the status push is not an ephemeral. |
| `Heartbeat`, `StateSync`, others | other variants of the same builder | not representable (`write.rs` doc) | unchanged by this change |

## 3. (a) What the web client sends with `UserStatus`

Written by `setUserStatus(e)` = `this.push({ UserStatus: serializeUserStatus(e) }).then(deserializePushResponse)` (~1 656 754) with `serializeUserStatus` (`eJ`, ~1 259 008):

```js
{ Availability: Gw[e.availability],            // number 0..3
  NotificationMode: d3[e.notificationMode],    // number 0..1
  Duration: 0 === e.duration ? undefined : Math.ceil(e.duration / 1e3),
  CustomStatus: e.customStatus ? { Text: e.customStatus.text, Emoji: e.customStatus.emoji } : undefined }
```

The enums (`i.Availability`, `i.NotificationMode`, ~54 856): `DEFAULT 0, AWAY 1, BUSY 2, DO_NOT_DISTURB 3`; `DEFAULT 0, DISABLED 1`. So the whole `UserStatus` body is **four keys at most**; it carries **no** `Timestamp`, **no** guid and no `IconName` / `Localizations` (see (c)).

What differs from what `research.md` R2 / task 1.1 say, or was left open there:

1. **`NotificationMode` is always sent, `0` included.** `d3[DEFAULT]` is the number `0`, which `JSON.stringify` keeps; only `Duration` and `CustomStatus` are ever omitted. «В сети» is therefore `{ "Availability": 0, "NotificationMode": 0 }` (the action `L`, ~919 770: `availability DEFAULT, notificationMode DEFAULT, getDurationMs: () => 0`, no custom status). Task 1.1 test (a) says "`NotificationMode` 1 only for `DoNotDisturb`": **pin the key present with `0` for the other three**, not absent, to be byte-equal to the web client.
2. **`Duration` is omitted (not `0`) when the duration is exactly 0, otherwise `ceil(ms / 1000)` and nothing else.** A duration below 1000 ms still becomes 1 s; a **negative** duration (see (d), the last minute of the day) would be sent negative: the web client has no guard. 1.1's "nonzero `u32`" type is stricter than the web client; the app must make sure it never builds 0 or negative (the 1.5 rule "at least 1" does that).
3. **Which entries send what [checked]** (`N` status action ~919 175; menu `eh` ~1 027 000):
   - «В сети»: `{Availability 0, NotificationMode 0}`, nothing else.
   - «Нет на месте» / «Отвечу позже» / «Не беспокоить»: `{Availability 1 | 2 | 3, NotificationMode 0 | 0 | 1, Duration?}`; `NotificationMode` is `DISABLED` exactly for `DO_NOT_DISTURB` (`e === DO_NOT_DISTURB ? DISABLED : DEFAULT`).
   - **On a pointer device a click on one of the three entries sets it at once with `getDurationMs: () => 0` (no end) and the duration submenu opens on hover** (`onClick: i ? k : R`, `i = !n || !isTouch`): the web client's quick path is "click = no end". The app's design (D6: click opens the duration panel, nothing sent) is a deliberate difference, not a defect; the duration modal's own default is also «Пока не сменю» (`useState("timeless")`, ~917 600).
   - A saved status: `{Availability, NotificationMode, Duration?, CustomStatus: {Text, Emoji}}` taken from the bucket entry (`customStatus: e` where `e` is the whole entry; the serializer picks `text` and `emoji` only).
4. **The local copy is optimistic and rolled back [checked, R2 left it open]** (`class p`, module 9967, ~1 690 581): `setStatus` stores the status locally with `timestamp = 1e3 * serverTime` and `duration` in **ms** at once; on success `handleUserStatus({...d, timestamp: reply.messageInfo.timestamp})` replaces the timestamp with the reply's; on **failure** it rolls back: restores the previous status if the store still holds the optimistic one (`timestamp` equal), clears it if there was none (`IU`), and shows `user_statuses.set_status_error_notification`: «Не удалось сменить статус. Отсутствует подключение к сети» whatever the cause. Offline (`cancelInOffline: true`, retry queue ~1 694 867) nothing is sent: the same rollback and the same toast.
5. **The web client retries; the app does not.** The write goes through a retry queue with `retryCount` 3 (default) and a jittered, growing delay, each attempt a **new** frame (new `RequestId`). Retried: the commit statuses `NOT_LEADING`, `FOREIGN_PARTITION`, `UNCOMMMITED`, `KIKIMR_WRITE_FAILED`, `DEQUEUED_AFTER_ERROR`, `FILESHARE_FAILED`, `THROTTLED`, `RATE_LIMIT_EXCEEDED`, `FAILED`, `UNIPROXY_COMMITTED` (and `SENDER_NOT_IN_CHAT`, `NO_SUCH_CHAT`, `POSTPROC_COMMITTED` are in the list too, not meaningful for a status) and some transport errors (a request timeout among them) (`shouldRetry`, ~1 777 493; queue `S`, ~1 696 000). The design says "never retried" (D4/D5: an unknown outcome is re-read, not resent); a status write is idempotent for the same body but a resend moves the timestamp, so the app's rule stays; **record it as a deliberate difference**.

Nothing the web client sends with `UserStatus` is *missing* from the frame task 1.1 describes (`Availability`, `NotificationMode`, `Duration`, `CustomStatus {Text, Emoji}` inside the common envelope); the differences are item 1 (the explicit `0`), the three envelope fields of section 2, and the behaviours of items 3-5.

## 4. (b) The reply

`deserializePushResponse` (`e3`, ~1 261 327) reads the `MessageAck`:

```js
{ status: e.Status || 0,
  messageInfo: { version: MessageInfo.Version, prevTimestamp: MessageInfo.PrevTimestampMcs,
                 timestamp: MessageInfo.TimestampMcs, seqno: MessageInfo.SeqNo },
  rate_limit: RateLimit && { wait_for: RateLimit.WaitFor } }
```
It **throws** `"Compat: MessageAck.MessageInfo should exists"` when `MessageInfo` is absent.

- **The field is `MessageInfo.TimestampMcs`** (µs), not `Timestamp` as R2 wrote; it is what `parse_commit` already reads (`write.rs` 282). The web client uses it as the status's own timestamp (the expiry base `floor(timestampµs / 1000) + durationMs`), replacing its optimistic `1e3 * serverTime`.
- **What counts as success** (transport check `Ax`, module 62571, ~1 777 900; `u(e)`: `n = void 0 === e.Status ? FULLY_COMMITTED : e.Status`, then the table `l(n)`): `FULLY_COMMITTED` (1), `DUPLICATE` (8) and `POSTPROC_COMMITTED` (9) map to OK; **a missing `Status` counts as `FULLY_COMMITTED`**; `UNIPROXY_COMMITTED` (2) and `FAILED` (3) are `BAD_GATEWAY`; `NOT_LEADING`, `FOREIGN_PARTITION`, `UNCOMMMITED` (0), `KIKIMR_WRITE_FAILED`, `DEQUEUED_AFTER_ERROR`, `FILESHARE_FAILED` are `INTERNAL_ERROR`; `BAD_REQUEST`, `CONFLICT`, `NO_SUCH_USER`, `SPAM_DETECTED` are `BAD_REQUEST`; `NO_SUCH_CHAT`, `MESSAGE_NOT_FOUND`, `NOT_FOUND` are not-found; `SENDER_NOT_IN_CHAT`, `NO_PERMISSION`, `BANNED`, `BLACKLISTED`, `BLOCKED_BY_PRIVACY_SETTINGS` are `FORBIDDEN`; `PUSH_UNAUTHORIZED` is `UNAUTHORIZED`; `THROTTLED`, `RATE_LIMIT_EXCEEDED` are `TOO_MANY_REQUESTS`; any other code is `NOT_IMPLEMENTED`. The enum names are the same table as `write.rs` `commit_status`.
- **Where the app differs** (`parse_commit` 269-289; `xiva.rs` 743-745 keeps a write's body unchecked for `Status`, the check is `parse_commit` only):
  | Case | Web client | App today | For `SetStatus` |
  |------|------------|-----------|------------------|
  | `Status` absent | success | `ProtoError::Protocol("push reply has no Status")` | decision for 0.5; not observed live for any variant |
  | `Status` 9 `POSTPROC_COMMITTED` | success | `ProtoError::Commit { 9, non-permanent }` | decision for 0.5; **not determined** whether a status can answer 9 |
  | `Status` 1 or 8 | success | success | same |
  | `MessageInfo` absent | **failure** (the commit passed but the reply reader throws: rollback and the toast above) | `Committed.message = None`, still success | the app may accept it as "sent, timestamp unknown" and re-read; **record in D5** which of the two |
  | `MessageInfo.TimestampMcs` missing inside `MessageInfo` | `undefined` timestamp | `message = None` | same as above |
- **The reply fields the app must read for `SetStatus`**: `Status` (1, and 8 harmlessly), `MessageInfo.TimestampMcs` (the new status's timestamp, the base of its expiry). `PrevTimestampMcs`, `SeqNo`, `Version` are not used by the status path in the web client either (it carries them but `handleUserStatus` takes only the timestamp). `RateLimit.WaitFor` is read into the web client's value but nothing in the status path uses it. A rejection is the `Status` alone (`Details` and `ErrorInfos` ride along in the web client's error object; the app already keeps a reply's reason out of the log).
- **A status push has no `PayloadId`**, so a `DUPLICATE` cannot mean "this very request was already stored" the way it does for a text; **[INFERENCE]** it does not occur here.

What arrives later (read side, same module): a pushed `ClientMessage.UserStatus` is decoded with `deserializeUserStatus(ServerMessageInfo.From.Guid, ServerMessageInfo.Timestamp, UserStatus)` (~1 658 800, `else if t.UserStatus`), i.e. **the status timestamp is `ServerMessageInfo.Timestamp`** (µs) and the author `ServerMessageInfo.From.Guid`; the push carries **no `CurrentTime`**, so the web client uses its own clock offset (`serverCurrentTime` is set only from `whoami` and the `subscribe` reply, `Math.floor(CurrentTime / 1e3)`). `deserializeUserStatus` (`e0`, ~1 259 198): `availability = Availability || DEFAULT`, `notificationMode = NotificationMode || DEFAULT`, `duration = 1e3 * (Duration || 0)`, `customStatus = { emoji, text, localizations, iconName }` when `CustomStatus` is present. The `subscribe` reply: `LastMessages[]` are read with the same function keyed by `ServerMessageInfo.From.Guid` and `ServerMessageInfo.Timestamp` (`e1`, ~1 259 672: only entries whose `ClientMessage.UserStatus` is present). `whoami` gives `UserStatusInfo.Timestamp` + `UserStatus` + `CurrentTime` (`e2`).

## 5. (c) `CustomStatus.Localizations` and `IconName`

**Web client sends neither.** `serializeUserStatus` writes `CustomStatus` as exactly `{ Text, Emoji }` (section 3); a saved status holds `text` and `emoji` only (bucket entry `{text, emoji, availability, notification_mode}`), so there is no route by which a `Localizations` or an `IconName` could reach the write. **[checked]** for the write path.

They are **read-only display data**: `deserializeUserStatus` fills `localizations` (a `{key: value}` map of the `Localizations[].{key, value}` pairs) and `iconName`; the selectors (~1 432 300) show `localizations[currentLocale] || text` as the status text (and, when there is no text, the availability's title `user_statuses.<availability>.title`), and `iconName` replaces the emoji **only when it is a known name** (`Lf`: `telemost` is `call-solid`) and the custom-status-icons flag is on. They are what a server-side status such as «На встрече» carries (R4); the app's own write has no use for them. For the app's display (task 1.5 `status_view`): read `Text` and `Emoji`; `Localizations` and `IconName` are **not determined** to occur on the own status of this account and are not needed; if one is seen live (task 0.4 reads `UserStatus` key paths) it is a display question for 0.5, never a write.

## 6. (d) Validation of the text and of the durations

**Text** (the «Создать статус» form, `es` / `eo`, ~1 024 074; an `edit` of a saved status uses the same form):
- The input has `maxLength: 75` and `filterLinebreaks: true` (line breaks are removed as typed).
- The submit button is enabled iff `!!text.trim() && text.length <= 75` (the **untrimmed** length against 75; a blank text keeps it disabled with the label «Придумайте статус»); on submit the text is `text.trim()`.
- A form value becomes the bucket entry with `availability = enableNotifications ? DEFAULT : DO_NOT_DISTURB` and `notification_mode = enableNotifications ? DEFAULT : DISABLED` (`HV`, ~1 168 180): **a saved status made with notifications off carries availability «Не беспокоить»**, so the notification switch decides both. Saved statuses are identified by `emoji + "_" + text` (`l`, ~1 168 050); applying one moves it to the front, editing replaces the matching one, removing filters it out; at most 5 (`Vs`).
- The write itself (`setUserStatus`, `serializeUserStatus`) **does not validate or trim anything**: no length check, no trim, no line-break filter. A text longer than 75 reaches the server only if some other route produces it; **the server's own limit is not determined** (task 0.4 sends no text).
- Emoji: a single value from the picker (`ei`: `e[0]` of the pack's `onSelect`), default `😃` (`v`, ~991 700); the write sends it verbatim. No validation is visible for the write.

**Durations**: a **closed list** (module 76983, ~990 900), no free input. `half_hour` 30 min, `hour` 1 h, `four_hours` 4 h (fixed milliseconds), `until_midnight` and `timeless`. Sent as `ceil(ms / 1000)`, omitted for 0. `getDurationMs` is called with the **server-corrected** now (`u.i.getServerTime()`).
- **«До конца дня» is not the next midnight.** `until_midnight.getDurationMs = e => uw(e) - e` and `uw` (module 64771, `_`, ~1 209 980) is
  ```js
  e => { const t = new Date(e); return new Date(t.getFullYear(), t.getMonth(), t.getDate() + 1).getTime() - 60_000 }
  ```
  that is **the next local midnight minus one minute (23:59:00 local), in the browser's time zone** (the `getValidUntilTs` of the entry, which the menu shows as «до …»). **`research.md` R2 and `design.md` D5 / O6 say `nextMidnight(now) - now` and "the web client's `uw(now) - now`" as if `uw` were the midnight: that is off by 60 s.** Within the last minute of the local day (23:59:00 to 23:59:59.999) `uw(now) - now` is **zero or negative**: exactly 0 is sent as **no `Duration` key (no end)**, a negative value is sent as a **negative** `Duration`; the menu has no guard (`eh` is the full list at every time of day). What the server does with a non-positive `Duration` is **not determined**; the app must not reproduce it.
- No upper bound and no check of the chosen duration anywhere in the web client beyond that list; the server's reaction to a long or odd `Duration` is **not determined** (task 0.4 sends one value).
- Expiry is client-side: `isStatusExpired = !(duration <= 0 || serverNow < floor(timestampµs / 1000) + durationMs)` (`~1 739 480`); on a status with `Duration > 0` the controller arms a timer for `max(0, floor(ts/1000) + duration - serverNow)` and re-reads then (`handleUserStatus`, ~1 738 862): **it re-fetches (`handleRequest`) rather than just clearing**, then clears when the re-read says expired.

## 7. Corrections to `research.md` and other findings for 0.5 and the code tasks

| # | Where | Finding | Affects |
|---|-------|---------|---------|
| 1 | R2 «The durations» | «До конца дня» = next local midnight **minus 60 s**, not the midnight; zero/negative in its last minute (section 6) | D5, O6, `specs/own-status/spec.md` (the scenario "until the next local midnight"), 1.5 `next_local_midnight_secs` (rename and its boundary tests: 15:00, 23:59:59, 00:00, DST) and 1.6 (d). 0.5 decides: web parity (23:59, with a floor of 1 s inside the last minute) or the midnight (as written). |
| 2 | R2 «The request's timestamp» | the reply field is `MessageInfo.TimestampMcs`; rollback **is** done by the web client (section 3, item 4) | D5 |
| 3 | task 1.1 (a) | the web client sends `NotificationMode: 0` explicitly for the other three (section 3, item 1) | 1.1 test (a), the `statuses` frame |
| 4 | D4 / D5 | the web client retries up to 3 times; success also includes `POSTPROC_COMMITTED` (9) and a missing `Status`; a missing `MessageInfo` is a failure there (section 4) | D5 (the differences are deliberate; list them), 1.4 (b)/(c) |
| 5 | D6 | the web client sets a status with **no end on a plain click** and offers the duration on hover; the app opens the duration panel first | D6 note |
| 6 | R3 / D9 | a saved status made with notifications off has availability `DO_NOT_DISTURB`; identity of a saved status is `emoji_text` | D9, 3.3, 3.4 (h) (the conflict test names "same text and emoji, another availability": that is **the same status** by the web client's identity key) |
| 7 | R3 | removing a saved status that equals the **current** status also writes «В сети» (`H`: `a && J7(a, entry) && dispatch(L(t))`, ~920 100) | D9, 3.3, 3.4 (an extra write the app must decide on; D9 and the guard) |
| 8 | R2 | on expiry the web client **re-reads** the status (a `subscribe` of the own guid) instead of only clearing it | 1.5 (e) "the expiry wake-up changes the view and sends no command" stays valid for the view; whether a re-read follows is a D3/D5 choice |

## 8. Not determined (to 0.3 / 0.4 or to the first write)

1. Whether the server accepts `push` `UserStatus` from this account, and its reply (`Status`, `MessageInfo` keys): task 0.4 (R6 2).
2. The server's limits on `Duration` (zero, negative, long) and on a text longer than 75: not tested; 0.4 sends one value only.
3. Whether the server looks at `UserAgent`, `LogData.UserInterface` or `ClientSupportedFeatures` (1 vs 0) for `UserStatus`: no sign of it in the web client; the existing variants work with the app's values.
4. Whether `Localizations` / `IconName` occur on this account's own status: 0.4's key-path read.
5. The account's own flag values `enableUserStatuses`, `enableUserStatusesDuration`, `enableCustomUserStatuses`, `enableEphemeralMessages` (the page's are the anonymous ones): R6 5.

## 9. The frame task 1.1 can be written from

```json
{ "RequestId": "<fresh>",
  "ClientTransportId": { "XivaSubscriptionId": "<subscribed>" },
  "UserAgent": "chats-web/3.22.0",
  "ClientMessage": {
    "UserStatus": { "Availability": 1, "NotificationMode": 0, "Duration": 1800 },
    "LogData": { "YandexUid": "<yuid>" } },
  "Meta": { "Origin": 27 },
  "ClientSupportedFeatures": 0 }
```
- `Availability` 0..3; `NotificationMode` always present, 1 exactly for «Не беспокоить» (or a saved status's own mode); `Duration` present only when the status has an end (whole seconds, at least 1, `ceil`); `CustomStatus: { "Text", "Emoji" }` present only for a custom status; nothing else under `UserStatus`.
- The reply: success is `Status` 1 (also 8; 9 and an absent `Status` are the web client's successes, a decision for 0.5), the timestamp is `MessageInfo.TimestampMcs`.
