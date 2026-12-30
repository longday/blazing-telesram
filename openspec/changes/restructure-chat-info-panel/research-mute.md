# Research: muting a chat (tasks 0.2, 0.3, then 2.2, 2.5)

Writer chain: 0.2 (section "R3 web bundle", this file's first writer), then 0.3 ("R4 live reads"), 2.2 ("R5 write check"), 2.5 ("R6 app check"), 2.6 ("R7 gate"). Each section is written only by its task. The artifacts (`design.md`, `tasks.md`, `proposal.md`, the spec) are edited only by 0.7; what they must change is listed under "Amendments from R3".

## R3. What the public web client sends to mute a chat (task 0.2, static)

Method as the archived `add-user-profile-card` R2 and `add-chat-members-and-creation` 1.2: anonymous GETs without a cookie, no account, nothing called on the account. The page `https://yandex.ru/chat/` was fetched on 2026-11-30 inside the Tart VM `bt-vm` and names **build 3.7.5**; the static files below were fetched from `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/web/` and searched as text (the VM scratch directory was removed afterwards):

| File (under the build URL) | Size, bytes | Used for |
|---|---|---|
| `app.js` | 4125153 | the registry client, the store, the mute action, the push handler |
| `info-panel.chunk.js` | 609791 | the chat card and the person card: the «Звук» toggle |
| `sidebar.chunk.js` | 117564 | the multi-select menu of the chat list |
| `lang-ru.chunk.js` | 185306 | the toast texts |

`ui`, `ui-additionals`, `quick-access-panel`, `search`, `settings`, `message-editor` and `global-bar` chunks were searched for `onMuteChange`, `chat_mutings` and `mute_mentions` and hold no mute call. The reference `docs/protocol-research.md` of the public `yandex-messenger-mcp` (`main` on 2026-11-30, 109664 bytes) lists `get_bucket`, `get_buckets` and `set_bucket` as "client KV state" (lines 323 and 676-681 of the file), says `set_bucket` carries a `version` and retries on a mismatch (lines 681, 718-719), lists `StateSync` as the multi-device push (lines 501, 563, 840), and **does not know the bucket name or any mute**; the chat-list entry key `Muted?` is in its chat-entry key list (line 1348). No code is copied here: names and key paths only. Module ids (`mod N`) and export names are those of build 3.7.5 and only help to find the place again.

### Answer in one line

**The web client mutes a chat by writing the client bucket `chat_mutings` with the registry method `set_bucket`.** It is a registry call (HTTP, CSRF-guarded), not a `push` `ClientMessage` variant and not a chat-info field: it belongs in `manage.rs` (`ManageRequest`), not in `write.rs`. Other sessions are told by a `StateSync` push of type `user_bucket`.

### Facts

1. **The two buttons are one action.** The chat card's «Звук» switch (`info-panel.chunk.js`, `mod 52333`, container prop `onMuteChange`, test tag `chat-info-notifications`, switch name `chat-mute-switch`) calls the thunk `app.js` `mod 18960` export `J_` with the chat id and the new state (`muted = !checked`; the switch holds "notifications on"). The person card (`mod 47979`) calls export `wK` with the person's guid, which maps the guid to the private chat's id and calls the same `J_`; it is not offered for the account's own card. The chat list's multi-select bar (`sidebar.chunk.js`, `mod 88050`: entries `MUTE` (i18n `chat.menu.notification_off`) / `UNMUTE` (`chat.menu.notification_on`), shown when the selection holds an unmuted / muted chat) calls export `K4` with a list of chat ids. `J_` is `K4` with one id. The switch is debounced by 300 ms and the local switch state flips at once; the store changes only when the reply arrives. After a success a toast «Уведомления отключены.» / «Уведомления включены.» is shown; an error shows the generic request-error toast.
2. **The request.** `app.js` `mod 23366` (the registry client class that also holds `get_users_data`), method `setBucket(name, value, version)` sends registry method **`set_bucket`** with params `{ bucket_name, bucket_value, version }`, `retry: 3`, CSRF on (the default; the read methods of the class pass `enableCSRF: false`, this one does not). For a mute:
   - `bucket_name`: the string `chat_mutings`;
   - `bucket_value`: an object **keyed by chat id** whose value is `{ mute: <bool>, mute_mentions: <bool> }`; the web client writes **only the chats it changes** (one key for the card, the selected ids for the multi-select bar) and always writes `mute_mentions: false`;
   - `version`: the integer version of the locally known bucket, `0` when the bucket is not known yet.
3. **The reply.** The thunk takes `{ buckets: [...] }` from the reply and puts it into the store at once (the reducer is fed the full bucket with its new version), so **the reply carries the new state**; record keys seen in code: `bucket_name`, `bucket_value`, `version` (the keys of the record literals the store builds and the `buckets[0].version` that the conflict handler reads; the raw reply was not captured, `deserializeBuckets`, `mod 22832`, passes an object through and turns anything else into `{ buckets: [] }`).
4. **Version conflict.** When the error's `data.code` is **`object_version_is_mismatch`** (read as `response.data.data.code`), `handleSetBucketError` calls registry **`get_bucket { bucket_name }`** (no CSRF; reply `{ buckets: [{ ..., version }] }`), takes `buckets[0].version`, and repeats `set_bucket` **once** with the same `bucket_value` and that version; a bucket without a version rethrows the first error. `get_buckets { version, versions }` (no CSRF) is the bulk read used at start-up and for synchronisation (`app.js` `mod 50573`: `syncBuckets`, started after bootstrap, and `fetchBucketsFromDB`); it sends the highest known version and a per-bucket version map and applies the buckets that come back.
5. **How the state is read.** The store keeps `buckets.chat_mutings.data` (selector `mod 73195`, export `Kb`); a chat is muted when `data[chatId].mute` is true (`mod 71072` export `WH`, a function that reads only that boolean; `mute_mentions` is not read by it). The notification decision (`mod 76340`) asks the same selector, and an incoming message with the behaviour `IGNORE_MUTES` or an important message is delivered anyway. The chat-list entry's own top-level `Muted` (archived NB `research-r2.md`: 25 of 117 entries, `bool`) is the server's copy of the same fact for the entry; whether it follows a `set_bucket` is a live question (0.3).
6. **The push to other sessions.** `app.js` `mod 87786` handles `STATE_SYNC` pushes: `ClientMessage.StateSync.Data` is deserialised into `{ type, data }` and for `type` **`"user_bucket"`** the store is fed `[data]` as one bucket record (the same shape as a reply record). So an own change in another session arrives as a `StateSync` push whose payload names no chat at the `StateSync` level. The encoding of `Data` is **not determined** here: two serializer classes exist in the bundle (an identity one and a JSON-over-base64 one) and the one in use is injected; 0.3 sees the real bytes.
7. **Who may toggle.** The card shows the switch when `canToggleNotifications` is true (`mod 98130` export `N4`): the chat is known to the store and is available (`mod 68337` export `l7` is false: not a private chat with an unavailable partner, and the chat-visibility check `V6` of `mod 71072` holds). **No right of the account's role is read**: the mute is a personal setting. Channels and groups are treated alike.
8. **Merge semantics are inferred, not seen.** Every writer sends a partial object (only the changed keys): the mute action sends only the changed chats; the pin bucket (`pinned_chats`) sends its one key with the whole list; the folders bucket sends one organisation key. A server that **replaced** the whole `bucket_value` would make every web toggle erase the other mutes, so the server must merge by top-level key. This is an inference from the web client's own behaviour; 2.2 has to confirm it without recording any id (count of keys before and after).

### What the repository has today (checked in the source)

- `request.rs` `ALLOWED_METHODS` has 8 reads and an exact-list test (`allowlist_has_no_mutating_or_presence_methods`); neither `get_bucket` nor `set_bucket` is there. `MUTATING_MARKERS` contains `set_`, so `set_bucket` is flagged as a mutation by the marker test and cannot enter the read list.
- `manage.rs` `MANAGE_METHODS` is `["create_chat", "create_private_chat"]` with an exact-list test; `deferred_management_methods_are_not_representable` names `leave`, `set_chat_info`, ... and not `set_bucket`.
- `wire.rs` decodes the chat entry's `Muted` (`unwrap_or(false)`) and treats a `StateSync` push as `PushEvent::ChatChanged` **only when the `StateSync` object carries a `ChatId`** (`chat_changing`, `wire.rs:1247-1258`); the web client's `user_bucket` payload carries none, so today such a push is `Ignored { kind: "StateSync" }`.

### Not determined

- The raw `set_bucket` and `get_bucket` replies (the exact record keys; 2.2 sees them).
- The encoding of `StateSync.Data` and whether the chat-list entry's `Muted` follows the bucket at once (0.3 observes both).
- Whether `bucket_value` may omit `mute_mentions` (the web client never does).

## Amendments from R3 (for 0.7)

1. **Unit S is "go"; the request is a registry call.** 2.1 builds `ManageRequest::SetChatMuted { chat, muted, … }` in **`manage.rs`** (not `write.rs`): wire method `set_bucket`, `bucket_name` fixed to `chat_mutings` in the builder (**no variant takes a bucket name**, so no other bucket is writable), `bucket_value` `{ <chat>: { mute, mute_mentions } }`, `version`. `MANAGE_METHODS` becomes `["create_chat", "create_private_chat", "set_bucket"]` and the exact-list test and the disjoint-from-reads test follow; add a test that no other bucket name is expressible. 2.1's «Owns» line (`manage.rs` or `write.rs`) becomes `manage.rs`, `registry.rs` only if the reply handling needs it, and `request.rs` (see 2).
2. **The version needs a read, so a read method is added.** `get_bucket { bucket_name: "chat_mutings" }` is a read (no CSRF, no write marker in its name). 2.1 adds `ReadRequest::GetBucket` (or a fixed-name variant) to `request.rs`: `ALLOWED_METHODS` goes from 8 to 9 and its exact-list test and the `allowlist_has_no_mutating_or_presence_methods` assertion change by exactly this name. **`request.rs` joins 2.1's «Owns»** (today it is not listed). `Client::set_chat_muted(chat, muted)` reads the bucket, then writes with the version it read.
3. **Preserve `mute_mentions` and the other keys.** Because `get_bucket` returns the current `bucket_value`, the builder keeps the chat's existing `mute_mentions` (and sends only that chat's key); the web client's habit of writing `false` would clear a mention-only mute set from another device. 2.1's body test covers: on, off, an existing `mute_mentions: true` kept, a chat with no entry yet written with `mute_mentions: false`.
4. **Conflict handling (D7).** One `object_version_is_mismatch` (read from the error's `data.code`) → one `get_bucket` and one repeat, as the web client does; a second failure is reported, never looped. `ManageError` already separates `Rejected` (the server answered) from `Unknown` (outcome not known); a mute repeated after an unknown outcome is harmless (the same value), but the engine still sends at most one request per command (2.3's test), the user retries.
5. **Push.** `user_bucket` is a `StateSync` push with no chat id at its level, ignored today. For 2.3 / 2.4 ("the tile follows a push that changes `muted`") either `wire.rs` decodes the `Data` payload for `user_bucket` (needs 0.3's real bytes; `wire.rs` is then a unit S file) or the engine re-reads the chat list entry on any `StateSync` (no decode). 0.3 decides which; until then 2.3's test list must not assume a decoded payload.
6. **No role gate for the tile.** The tile is shown for every available chat (and not for the person card of the account itself); the contract line «sound needs no rights» stands. The tile must not be shown for a chat the store does not hold.
7. **2.2's check.** Before and after each of the two writes read the bucket (`get_bucket`) and record only **counts and booleans**: number of keys before and after (equal, to confirm the by-key merge of fact 8), the one key's `mute` before and after, the reply's top-level keys. No chat id, no value. If the key count drops, stop and report: the server replaces, and 2.1's body must carry the whole bucket (a different request; 5.2 decides).
8. **`mute_mentions` is not a UI feature here.** «Звук» is one switch; a mention-only mute is out of scope and only preserved (3).

## R4. Live reads (task 0.3, 2026-12-30)

The toggle was the probe's own approved write (R5), not the user's click in the web client.

- (a) The entry's `Muted` follows the bucket: true after the mute, absent after the unmute.
- (b) Delay: the first re-read, some seconds after each write, already showed the new state. The exact lag was not measured.
- (c) Push: not observed. No `StateSync` was captured, so the encoding of its `Data` stays unknown. Nothing decodes it (design D7).

Amendments: none for D7's rule. The engine reads the list a second time when the first one does not show an accepted change yet (design, "Result (2.2-2.4)").

## R5. Write check (task 2.2, 2026-12-30)

One mute and one unmute of the disposable group through `bt-probe mute`, with the guard set to it.

| | keys before | keys after | the chat's `mute` | entry `Muted` after a re-read |
|---|---|---|---|---|
| sound off | 30 | 31 (the chat had no key before) | true | true |
| sound on | 31 | 31 | false | absent |

No key was dropped: the server merges by key. The version advanced. The reply carries `buckets`, an array of one record. The user did not watch the web client.

## R6. App check (task 2.5, 2026-12-30)

The debug build in the VM, the guard set to the same group. «Звук» was clicked twice. After each click the tile, the chat list's «🔇» and the `Muted` that `bt-probe chat-counters` read agreed: muted, then not muted. No message was shown. The log has two `chat_mute` lines without ids. Not compared: the web client's own view and the badge total.

## R7. Gate (task 2.6, 2026-12-30)

In the VM on the unit's last commit: 2609 tests passed, 0 failed; format clean; clippy adds no warning to the baseline; `openspec validate --all --strict` passes. Three review passes; every finding is fixed except these, accepted as residual risk:

- Under a guard that names another chat (developers only) the list is still read after the local refusal; nothing is written.
- If a reconnect, a sound change and a failed list read fall together, the tile or other rows may show the state from before the reconnect until the next list read.
- When the changed chat is gone from the list, cached history of chats without a list row is dropped, as on every list reload.
