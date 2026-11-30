# Presence on the card: research (task 0.2)

Section **R-bundle** is static (public bundle, no account request). Section **R-live** (task 0.3) is added by its own task.

## R-bundle

**Source.** The anonymous, cookie-less `GET https://yandex.ru/chat/` names **web client build 3.7.5**, assets under `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/`. Files read, all under that root: `main.js` (the proto enums and the build's dependency list), `web/app.js` (the messenger API, the transport, the controllers), `web/ui-additionals.chunk.js`, `web/info-panel.chunk.js`, `web/settings.chunk.js`, `web/lang-ru.chunk.js`. Date of reading: 2026-12-01. "Bundle shows X (file, symbol)": the symbols are the bundle's own names, minified locals are given as `local eR` and so on. Names and key paths only; no code is copied.

Earlier research in the repository: `openspec/changes/archive/2026-11-29-add-user-profile-card/research-r2.md` already records the two subscribe kinds and that `whoami` for another guid is refused. This section adds what that note lacks.

### Findings (each: bundle shows, or "not determined")

| # | Question | Result |
|---|---|---|
| 1 | The `subscribe` form for one person, kind `HEARTBEAT` | Bundle shows: messenger API `subscribeHeartbeat` (`app.js`) sends method `subscribe` with `ToGuid`, `TtlMcs`, `MessageBodyType: 2` (`HEARTBEAT`) and `ClientSupportedFeatures`; the reply goes through `normalizeSubscription`. The socket transport adds `ClientTransportId: {XivaSubscriptionId}` and `UserAgent` (`createClientTransportId`). |
| 2 | The form for the `USER_STATUS` kind | Bundle shows: `subscribeToUsersStatuses` (`app.js`) sends `subscribe` with `ToGuids` (a **list**), `TtlMcs`, `MessageBodyTypes: [26]` (`USER_STATUS`, the enum `MessageBodyType` in `app.js` module 86840) and `ClientSupportedFeatures`; the reply goes through `normalizeUserStatusesSubscription`. This is the custom status text; it is not the online flag. |
| 3 | Per person or per list | Bundle shows: `HEARTBEAT` is **one request per person** (`ToGuid`); `USER_STATUS` takes a **list** (`ToGuids`). |
| 4 | The value of `ClientSupportedFeatures` that the web client sends | Not determined (a minified constant). The repository sends `0` for `SubscribeChat` (`crates/yandex-proto/src/request.rs`, `ReadRequest::SubscribeChat`). |
| 5 | The lifetime | Bundle shows: `TtlMcs` is `1e3 * MINUTE` with `MINUTE = 6e4` ms, i.e. **60 s** (`app.js` module 85057); the controller (module 58538) **resubscribes every minute** by a timer (`app.js` module 15598, option `onVisibleOnly: true`, so it ticks only while the page is visible) and again when the socket reopens. The repository's `SUBSCRIPTION_TTL_MCS = 60_000_000` equals it. |
| 6 | How the web client unsubscribes | Bundle shows: **it does not send an unsubscribe**. `cancel()` of the controller only clears the local timer; the server's TTL lapses. |
| 7 | What triggers a subscription in the web client | Bundle shows: a hook on **every visible avatar** (`app.js`, hooks `d.Y`/module 76538 and the status controller module 29966) subscribes for that person; it is per visible avatar, not per card. |
| 8 | The reply (`subscribe` response) | Bundle shows: `normalizeSubscription` (local `eR`, module 22832) reads `LastMessage.ServerMessageInfo.Timestamp` (microseconds; divided by 1e3 into `lastSeenMs`) and `LastMessage.ClientMessage.Heartbeat.OnlineUntil` (named `onlineDuration`). So the reply carries the person's last heartbeat message. Whether the reply exists and is non-empty for a person who hides presence: not determined (task 0.3). |
| 9 | The later event (push) | Bundle shows: the transport handler dispatches `HEARTBEAT` when the push has `ClientMessage.Heartbeat`; `deserializeHeartbeat` (local `eO`) reads `ServerMessageInfo.From.Guid`, `ServerMessageInfo.Timestamp` and `ClientMessage.Heartbeat.OnlineUntil`. The dispatcher calls `handleHeartbeat` and updates the person's record. |
| 10 | The online flag | Bundle shows: it is **computed on the client**: `onlineUntil = lastSeenMs + (onlineDuration ? 1000 * onlineDuration : default MINUTE)`, kept as the maximum with the earlier value; online is `Date.now() < onlineUntil` (`isOnline`, `app.js` module 64771); a timer flips the person to offline when the window ends. The server sends no boolean. |
| 11 | The shape that the app's existing fixture has | Repository shows: `crates/yandex-proto/tests/fixtures/live-push-heartbeat.json` is `ClientMessage.Heartbeat.Type: 2`, `ServerMessageInfo.From.Guid`, `ServerMessageInfo.Timestamp` and **no `OnlineUntil`**, so the default one-minute window applies. `wire_fixtures.rs` asserts it decodes to `PushEvent::Ignored { kind: "Heartbeat" }`; `xiva.rs` drops `Ignored` pushes in the push loop (`debug!(%kind, "push ignored")`). |
| 12 | The sender side | Bundle shows: the web client itself sends heartbeats (`sendHeartbeat` → `push({Heartbeat: {Type}})`, `BACKGROUND = 1`, `FOREGROUND = 2`). The app never sends one (`request.rs`/`write.rs` forbid the `heartbeat` marker), so the app's account looks offline to others (the same finding as in `add-own-status`). Whether a subscriber must itself send heartbeats to receive others': not determined. |
| 13 | A status text | Bundle shows: `USER_STATUS` events carry the custom status (`serializeUserStatus`/`normalizeUserStatusesSubscription`); the flags that gate it are `enableUserStatuses`, `enableUserStatusesDuration`, `enableCustomUserStatuses`. The exact keys of the status record belong to `add-own-status` research. |

### Wording: who formats the last-seen text

Bundle shows: **the web client formats it; the server sends no text.** Component `online-status` (`ui-additionals.chunk.js`, module 69395, export `W`):

1. online → `common.online`;
2. else, if a "will be online" time exists → `chat.will_in_network` with `{time}`;
3. else, if a last-seen time exists → `chat.was_in_network_male` / `_female` / `_unknown` with `{time}`;
4. else `common.offline`.

The time is relative (`datetime.*` units seconds, minutes, hours, days, months, years, plus `datetime.ago`; `ui-additionals.chunk.js` module 90895 export `PI`). The info-panel wrapper (`info-panel.chunk.js`) passes `lastSeenTime`, `online`, `userStatusText` and `forceOffline` into it; `forceOffline` is set for a person whose account is not active.

Russian strings of build 3.7.5 (`lang-ru.chunk.js`): keyset `common`: `online` «В сети», `offline` «Не в сети»; keyset `chat`: `was_in_network_male` «был {time}», `was_in_network_female` «была {time}», `was_in_network_unknown` «был(а) {time}», `will_in_network` «будет в сети {time}». The gender comes from the person record (not determined which field name).

The card therefore formats the text itself from the heartbeat time; there is no server wording to reuse. The key `last_seen` that also exists in the `ui` chunk belongs to the user-link preview; its source is not determined and it is not part of the card.

### Privacy and gating

- Bundle shows: `settings.chunk.js` has the privacy field `settings.privacy.online_status` («Кто может видеть, что я в сети»: everybody / contacts / nobody). This is evidence that the server may withhold presence for a person.
- What the server returns for such a person (an empty reply, no `LastMessage`, an error): not determined (task 0.3).
- Page flags read in the bundle: `enableUserStatuses`, `enableUserStatusesDuration`, `enableCustomUserStatuses`, `enableUsersOnlineStats` (statistics only, not presence).

### Can the app's socket express it

Repository shows: `ReadRequest::SubscribeChat` (`request.rs`) sends the envelope `{ChatId, TtlMcs, ClientTransportId, UserAgent, ClientSupportedFeatures}`; the web client's form differs only in the target key (`ToGuid`, or `ToGuids`) and the body-type key (`MessageBodyType: 2`, or `MessageBodyTypes: [26]`). So **yes, with a new `ReadRequest` variant** (a read; no change to the forbidden list). The decoder needs a `PushEvent` for `Heartbeat` (today it is `Ignored`) and a subscription reply shape. Task 2.1 and 2.2 cover these.

### Notes for the Integrator

- `add-own-status` plans `ReadRequest::SubscribeUserStatuses` in `request.rs`, `PushEvent::UserStatus` in `wire.rs`, and edits in `xiva.rs`, `client.rs`, `bin/bt-probe.rs`, `tests/wire_fixtures.rs`. These are the same files and the same family of variants as this change's units R (2.1, 2.2). Merge them in the order that rule 1 sets, and share one subscribe-envelope helper instead of two copies.
- `add-own-status` takes `ALLOWED_METHODS` from 8 to 9 names; this change's 3.1 adds `get_chats_info`. Tests that assert the exact list will collide; whichever merges second updates the assertion.

### Amendments for 0.5 (design D3, requirement «Presence»)

None yet: the live part (0.3) decides whether the reply is answered for a hidden person. From the bundle alone: the card shows the online flag computed from `OnlineUntil` or the one-minute default, shows «был(а) {time}» from the heartbeat time, and must not show a status when no heartbeat time arrives.
