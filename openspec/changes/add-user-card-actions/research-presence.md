# Presence on the card: research (task 0.2)

Section **R-bundle** is static (public bundle, no account request). Section **R-live** (task 0.3) is the live read with `bt-probe presence`; "Amendments" collects what task 0.5 must change.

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

## R-live

**Run.** Task 0.3, 2026-12-02, reads only, in `bt-vm` with the tree of `main` `c186bc1` (it contains `8794d2e`, the probe command `presence`), release `bt-probe`, the VM's session, `BT_WRITE_ONLY_CHAT` set to an id that matches no chat. `presence` sends one `subscribe` (body type `HEARTBEAT`) per person and sends no heartbeat itself, exactly like the app. It prints a word, the reply's key paths and value kinds, and (with `--seconds`) the transport's `push ignored` line with the key paths of an undecoded push; no id, name, time or text is printed. Persons were taken from the account's 44 private chats through `--partner <private chat id>`, so no guid was typed or printed; they were classed by `user-keys --partner` (key shapes only) into the same categories as `add-user-profile-card` `research-r1.md`.

**What was not observed (read first).**

- **The web client's ground truth was not observed.** The user's web client was not available, so nobody was known to be online or offline. The targets (a) "online in the web client" and (b) "not online" could not be chosen; all 35 colleagues were probed instead and the states are the server's own answers.
- **No person was online.** Both passes ran in the early morning, before the working day; every answering person was `LastSeen`. The `Online` word, and so the shape of a heartbeat that is still inside its window, is **not observed**. The shape is the same object as the `LastSeen` one (only the time differs), by the bundle's reading (R-bundle 8 and 10); that is an inference, not a capture.
- **"A later event when the person toggles" is not observed** (the user toggled nothing).
- **No sanitised fixture was captured.** The probe prints key paths and value kinds only and has no raw output; a raw capture would need a throwaway probe variant, which this task forbids. The live key shape equals that of the synthetic fixture `synthetic-presence-subscribe-reply.json` only for `online_single` and `nothing_known`, and only apart from the reply's own `RequestId` (the fixture has none). The other cases, `window_still_open` and `window_lapsed` (their heartbeats carry `OnlineUntil: 300`, absent in every live heartbeat), `stale_list`, `other_person_only`, `no_heartbeat` and `refused`, stay **synthetic, bundle-based coverage**: no live reply matches them. `live-push-heartbeat.json` (an earlier live capture) is still the only captured heartbeat push. Nothing is added to the fixtures; a raw capture, if 2.x wants one, belongs to a task that may add a `--raw`-like probe output.

**Counts.** The account has 44 private chats: 43 partners and the self chat. First pass: one subscription for each of the 44 persons (the self chat's person is the account itself); a second pass some fifteen minutes later gave the same word for every one (0 of 44 differ). Then an 8-minute watch (`--seconds 480`, one resubscription every 50 s, 10 replies each) on 14 sockets at once: 13 colleagues and the account itself.

| Class (by `user-keys` key shapes) | Persons | Reply word | Notes |
|---|---|---|---|
| colleague (`employee_info`, no `deleted`, no `is_robot`) | 35 | `LastSeen` 35 | none `Online`, none `Unknown` |
| deleted account (`account_deleted`) | 4 | `LastSeen` 1, `Unknown` 3 | a deleted account can still answer with a heartbeat |
| employment removed (`employee_info.deleted`, no `account_deleted`) | 1 | `LastSeen` 1 | |
| external (no `employee_info`) | 1 | `LastSeen` 1 | |
| bot (`is_robot`) | 2 | `Unknown` 2 | |
| the account itself | 1 | `LastSeen` 1 | the reply carries a heartbeat of the account's other clients; the app sends none |
| **Total** | 44 | `Online` 0, `LastSeen` 39, `Unknown` 5 | |

Watch totals: 14 sockets, 140 replies, all `LastSeen`, all with the same key set, 0 refusals, 0 pushes of any kind (0 `push ignored` lines), no `WARN` or `ERROR`. The server accepted 14 simultaneous sockets of the account with their subscriptions. Reply time (`elapsed_ms` of the `subscribe` call): 202 to 232 ms, median 221.

**Reply shapes (key paths and value kinds, the whole reply).**

- `LastSeen` (and, by inference, `Online`): `CurrentTime` number; `RequestId` string; `LastMessage` object; `LastMessage.ClientMessage` object; `LastMessage.ClientMessage.Heartbeat` object; `LastMessage.ClientMessage.Heartbeat.Type` number; `LastMessage.ServerMessageInfo` object; `LastMessage.ServerMessageInfo.From` object; `LastMessage.ServerMessageInfo.From.Guid` string; `LastMessage.ServerMessageInfo.Timestamp` number. 39 persons, identical key sets in all 39 and in all 140 watch replies.
- `Unknown`: `CurrentTime` number and `RequestId` string only: no `LastMessage`, no `LastMessages`, no `Status`. 5 persons (2 bots, 3 deleted accounts). It is an ordinary successful reply, not an error.
- Never seen in any reply: `LastMessages` (the list form), `Heartbeat.OnlineUntil`, a `Status`, a status text, any wording. `Heartbeat.Type` is present but its value was not printed.

**Findings (each: observed, or not observed).**

| # | Question | Result |
|---|---|---|
| L1 | Does the server answer a person-presence `subscribe` from the app's socket without the app sending heartbeats? | Observed: yes, for 39 of 44 persons the reply holds a heartbeat; a subscriber needs no heartbeat of its own to get the last-seen state. Whether it is needed for pushes: not determined (no push arrived). |
| L2 | The reply's key | Observed: a single `LastMessage` object (R-bundle 8 confirmed). The list `LastMessages[]` was never seen. |
| L3 | A time | Observed: `LastMessage.ServerMessageInfo.Timestamp` and the reply's own `CurrentTime`, both numbers (the server's clock; the unit was not printed, R-bundle says microseconds). |
| L4 | `OnlineUntil` | Observed absent in all 39 + 140 heartbeat replies: no live heartbeat names a window, so the default one-minute window (R-bundle 10) is what applies to them. Present-with-a-value: not observed. |
| L5 | What a person with no presence answers | Observed: an empty reply (`CurrentTime`, `RequestId`), no error, for 2 bots and 3 deleted accounts. A refusal: not observed in 44 + 140 + 44 subscriptions. Whether a person whose privacy setting hides presence answers `Unknown` or a heartbeat: not determined (no person is known to hide it; all 35 colleagues answered with a heartbeat). |
| L6 | A deleted or removed person | Observed: 1 of 4 deleted accounts and the 1 removed employee answer `LastSeen`; the server does not suppress them, so the card has to. |
| L7 | The account itself | Observed: answers `LastSeen` (the account has a heartbeat from its other clients). |
| L8 | Does a later event arrive for a subscribed person within a bounded wait? | Observed: **no push of any kind** in 480 s on 14 subscriptions (13 colleagues, the account), 10 subscriptions each (the first and 9 renewals); the probe would have printed `push ignored` with its key paths for an undecoded push. The shape of a later heartbeat push is therefore the one captured earlier (`live-push-heartbeat.json`: `ClientMessage.Heartbeat.Type`, `ServerMessageInfo.From.Guid`, `ServerMessageInfo.Timestamp`, no `OnlineUntil`); it was not seen again. |
| L9 | A later event when the person toggles | Not observed. |
| L10 | `Online` | Not observed (nobody inside a window, early morning). |
| L11 | A subscription's life | Observed: 9 renewals at 50 s each for 14 persons all answered; no refusal; the bundle's 60 s TTL is consistent. Whether a subscription that is not renewed stops pushes: not observed. |

## Amendments

For task 0.5 (design D3, requirement «Presence», tasks 2.x). Each item says what the live read supports; "not observed" items stay as bundle-based or defensive text and are named as such in the artifacts.

1. **Go for unit R, with the limits below.** The server answers from the app's socket, the reply has a time, and nothing needs a write or a heartbeat; no refusal was seen. `Online` and the push were not observed: say in D3 and in the 2.5 live check that **the `Online` dot is live-confirmed only by 2.5** (a person inside a window at the time) and the later push only by 2.5 too.
2. **D3, the reply.** Fix the form as `LastMessage` (a single object) with `ServerMessageInfo.Timestamp`, plus the reply's `CurrentTime`; `LastMessages[]` was never seen, so `presence.rs` may drop reading it (or keep it as a tolerated form; 0.5 decides, the fixture `stale_list` follows). `OnlineUntil` is absent in every observed heartbeat, so the one-minute default is the working case.
3. **D3, `Unknown`.** A reply with no `LastMessage` is an ordinary success and means no presence (bots, deleted accounts: 5 of 44). It draws nothing. The refusal path stays in D3 as a defensive sentence only, marked "not observed".
4. **D3 and the requirement, no server text.** «the last-seen text the server gives» is wrong: the server sends no text. The card formats it itself from the heartbeat time: «В сети» while online, «был {time}» / «была {time}» / «был(а) {time}» otherwise (R-bundle, wording; the gender field is not determined, so the card uses «был(а) {time}» unless a gender source is fixed by 0.5), the time relative (seconds, minutes, hours, days) as the web client does. Reword «or the last-seen text the server gives» and the scenario «Person offline with a last-seen time» ("the last-seen text the card formats from the server's heartbeat time").
5. **D3 and the requirement, going offline.** Whether the server signals a person going offline is **undetermined**: no online person and no toggle was observed, and R-bundle 10 shows only that the web client computes the flag itself and flips it by a local timer when the window ends. The scenario «Presence changes while the card is open» («the server reports that the person went offline») must therefore not depend on a server event: the card flips from «В сети» to the last-seen text when the window ends, by a local timer, and a later heartbeat push renews it; a server-side offline signal, if one exists, is to be found by 2.5 and is not required. The window end is the heartbeat time plus the heartbeat's `OnlineUntil` seconds when it carries one, and plus the one-minute default when it does not (R-bundle 10); every heartbeat observed live had no `OnlineUntil` (L4), which shows the default is the working case, not that it is the only one. D3 needs that timer, and 2.2/2.3 must carry the computed window end in `WirePresence::Online` (the probe's doc comment already flags it), never a fixed 60 s.
6. **D3, who gets no subscription.** Do not subscribe for the current user (the reply exists, L7, but the requirement shows nothing for the account; saves a request). For a deleted account the server may answer a heartbeat (L6): the card must gate on `account_deleted` **before** drawing, not on the reply being empty; the requirement already says «deleted account … nothing». The removed employee (`employee_info.deleted` without `account_deleted`) also answers a heartbeat; the requirement does not name it. 0.5 decides: either name it («employment removed») with a scenario, or leave it showing the server's last-seen (evidence: the server gives it, the web client's `forceOffline` rule for a not-active account is not determined to include it). Do not leave it silent.
7. **D3, renewal.** Renew the subscription every 50 s while the card is open (observed to work for 8 minutes, no refusal), no unsubscribe (R-bundle 6).
8. **Open questions for the proposal:** whether a person who hides presence answers `Unknown` or a heartbeat (L5, not determined); whether pushes need the subscriber to send heartbeats (not determined; the app never sends, so the card works in the app's own conditions); gender for «был/была» (not determined).
9. **#43 comment:** proposed text is in the report of this task (no GitHub write was made).
