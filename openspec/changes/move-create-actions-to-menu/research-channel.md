# Research: creating a channel (move-create-actions-to-menu)

Writer chain of this file: 0.2 (R6), 0.3 (R7), 2.2 (R8), 3.4 (Gate C), 3.5 (App check C). Questions Q1-Q6 are those of R5 in `research.md`.

Marks: **[checked]** = read in the cited file or output; **[INFERENCE]** = a conclusion the files do not state.

## R6. The web bundle (task 0.2, static, 2026-11-30)

### Method and what was read

Public, cookie-less GETs only (`curl`, no `Cookie` header sent, the `Set-Cookie` of the page not stored); no sign-in, no request to any account, no title, id or participant anywhere. Nothing was written to the repository except this file.

| What | URL | Result |
|---|---|---|
| the page | `https://yandex.ru/chat/` | HTTP 200, 124878 bytes; it embeds the public config and the feature flags |
| the build | `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.4/web/` + `app.js` (4125153 B), `ui.chunk.js` (1637991), `info-panel.chunk.js` (609791), `sidebar.chunk.js` (117564), `lang-ru.chunk.js` (185306), and nine other chunks that were searched but hold nothing of the channel path | all HTTP 200 |
| the previous build | `.../telemessenger/_/3.6.3/web/ui.chunk.js` (1429309 B) | HTTP 200; compared for the wizard only |
| help pages | `https://yandex.ru/support/yandex-360/customers/messenger/ru/channels-author.md`, `channels.md`, `channels-users.md` | HTTP 200; re-read for the wording of R1 |

**The page serves telemessenger 3.7.4 now** (CM's D4 read 3.6.3). The create wizard's `onCreate` in `ui.chunk.js` is the same in both builds (the 3.6.3 file has the same `create_group_chat_wizard`, `isPublic:!0` and the same `permissions` / `group_refs` branch) **[checked]**. The literal `enableImprovementsFederations` is **not** in `ui.chunk.js`: the wizard picks the branch through a flag selector (`dP(state)`), and the flag itself is read in `app.js` (the table entry `web_enable_improvements_federations`). Symbols below are minified names of 3.7.4; the module ids are stable enough to find them again (`ui.chunk.js` module 93196 `CreateChatWizardContainer`; `app.js` module 18960, the `createChat` action).

### Q1: steps and people. **Answered [checked]**

- **Where a channel is started.** The web sidebar menu (`sidebar.chunk.js`, `app.js` module 63362) has newCall, joinCall, scheduleCalendar, newChat, newFolder, invite and **no** "new channel" entry. «Новый групповой чат» (`chat.create_group`, test tag `create-group-chat-btn`) and «Новый канал» (`chat.create_channel`, test tag `create-channel-btn`) are two buttons in the header of the one wizard that newChat opens («Написать сообщение», `create-chat-wizard`). So the web client has one «new chat» entry and picks the kind inside; this change's three menu entries are the app's own layout (R3), not the web's.
- **Step 1 (channel).** Avatar (optional); name, placeholder «Название (обязательно)», `maxLength` = `maxChatTitle`; description (`chat.group_description`), `maxLength` = `maxChatDescription`, at most 19 rows. The button reads «Добавить участников», and is disabled with the hint «Укажите название канала» while the name is blank (a `trim()` test; the name that is **sent** is the raw string, not trimmed).
- **Step 2 (channel).** «Добавить участников»: one picker for users, groups and departments. The create button «Создать канал» (`card.create_new_channel`) has **no `disabled` prop**, and `onCreate` does not check the member list: **a channel with no member can be created from the web UI**. The form starts as `new Xq({name:"", description:"", members:[], isPublic:!0})`, one object for group and channel.
- No link step and no access control exist in the wizard. With `enableGroupAndUnitMarkers` on (it is `true` in the page's flags) and groups or departments among the members, a confirm dialog asks «Создать канал с N участниками?».
- Consequence for D8 / O1: the web wizard **does** offer people for a channel (R1's help text says a new channel starts with none, subscribers join by link), but it does not **require** any. The server's acceptance of an empty list is not shown by the client (Q3, task 2.2) **[INFERENCE]**: the client sends it, so a server that refused it would make the web wizard's own default path fail.

### Q2: the payload. **Answered [checked]**

`onCreate` (`ui.chunk.js`, module 93196) calls the `createChat` action (`app.js` module 18960) with
`Object.assign({name, description}, m, {channel: isChannel, is_public: form.isPublic})`, where `m` is, with `enableImprovementsFederations` on (**it is `true` in the page's flags today**): `{permissions: {users}, group_refs, department_refs}`; off: `{permissions: {users, groups, departments}}`. For a channel with no member the body is therefore

```json
{"name":"<title>","description":"","permissions":{"users":[]},"group_refs":[],"department_refs":[],"channel":true,"is_public":true}
```

that is `CreateChat`'s body of `manage.rs` with `channel: true` and nothing else changed **[checked]**; it is the body D8 already assumes.

- `is_public`: initial value `true` (`isPublic:!0`), **no control changes it** for a channel or a group; the web client always sends `true`.
- `description`: a string, `""` when untyped, at most 500 characters. Nothing else is channel-only: no alias (`check_alias` is a separate call and the channel's «Персональная ссылка» is set later in the info panel, 5-20 characters of `[a-z0-9_-]`, with at least `setAliasMinSubscribers` = 100 subscribers).
- `avatar_id`, `key`: merged in only after the client uploaded an avatar (`uploadAvatar` first); never sent otherwise.
- Transport: a multipart field `request` = `{"method":"create_chat","params":{...}}`; headers `X-Request-Attempt: 0`, `X-Origin-Service-ID`, `X-Uid`, the CSRF token, and **`X-Ya-Organization-Id` when the client has a current organisation** (`app.js`, the registry transport's request interceptor). The repository sends no organisation header (grep of `crates/`: none) **[checked]**; CM 6.2 saw that a group created that way carries no organisation and lands in the web client's «Внешние чаты» list. The same is expected for a channel **[INFERENCE]**; it does not affect the creator's list in this app (CM: `bt-probe chats` listed the group at once).

### What `is_public: true` means for a channel. **Not determined by code; partial evidence**

- The channel info panel (`info-panel.chunk.js`) reads it straight from the server (`isPublic: isChannel ? !!is_public : public`) and writes it as `{is_public: ...}` for a channel; the wire reader (`app.js`) maps `ChatInfo.IsPublic` to `is_public: !!r.IsPublic`. For a group `public` is derived from `invite_hash`, and CM 6.2 saw that `is_public: true` did **not** make a group link-joinable (`public: false`, no `invite_hash`) **[checked, CM]**.
- The channel's invite-link public switch is hidden (`canSwitchPublicInviteLink: canEdit && !isChannel`), so the info panel has **no** UI that toggles `is_public` for a channel **[checked]**.
- `lang-ru.chunk.js`, group `channel`: `public_channel` «Публичный канал»; `public_info` «Публичные каналы могут попасть в блоки рекомендаций Мессенджера, и их сможет найти каждый. Сообщения в них модерируются по правилам сервиса.»; also `accessibility_settings_title` «Доступ», `info_created` «Канал «{name}» создан», `join` «Подписаться на канал», `leave` «Отписаться». **No code in any of the 14 files of 3.7.4 calls `channel.public_channel` or `channel.public_info`** (searched in all of them) **[checked]**: they are strings of the dictionary, shown nowhere today. So what the strings say is the only statement of the semantics, and it is a dead one.
- Reading: `is_public: true` = a public channel that the service may recommend and anyone can find; moderated by the service's rules **[INFERENCE from the strings]**. R1 (the help) says that the created channel is seen only by its author until they share the link, and that search finds only channels of a programme; both can hold if recommendation is a moderated, opt-in step. What the server does with `false` for a channel (accepted? different reach?) is unobserved and untestable by code: **open, 2.2 can only send the value the web client sends**.
- The words «Для всех» / «Для коллег» (`create_broadcast_modal.access_level.*`) belong to broadcasts (live streams), not channels.

### Q6, static half. **Answered [checked]**

- `canCreateNewChat` (`app.js` module 48136) = `!chatsUnavailable && (!isGuest || rights.includes(CAN_CREATE_CHAT))`. It gates the **one** «new chat» entry; group and channel are chosen inside, so there is **no channel-specific creation right** in the client. The rights enum has two values: `CAN_CREATE_CHAT = 0`, `CAN_HAVE_SAVED_MESSAGES = 1`.
- `isGuest` holds when `enableGuestRights` (it is `true` in the flags) and the current organisation is not the default one (`hO(orgId) = !enableWorkplace || orgId === W0`); the right is then bit 0 of the organisation's `Rights` (`rights & (1 << CAN_CREATE_CHAT)`). A disabled entry shows «Недоступно для гостя» (`sidebar_create_menu.new_chat_disabled_tooltip`).
- The repository's sanitised `tests/fixtures/live-whoami.json` holds `UserInfo.OrganizationInfos[0].Rights = 3`, i.e. bits 0 and 1 set, so the account's organisation lists `CAN_CREATE_CHAT` **[INFERENCE]**: it is a fixture of CM 1.2 whose numbers may have been altered, and a group was created live from this account (CM 6.2). The real answer for a channel stays with 2.2.
- No channel-creation limit exists in the client (R1: no limit either). Limits it shows are `maxChatTitle` 250, `maxChatDescription` 500, `maxChatDescriptionRows` 19, `maxMembersCountInPublicOrganization` 3000, `maxMembersCountInPrivateOrganization` 10000, `maxMembersCountInYandex` 30000 (the page's config).

### (d) After a successful reply, and (f) errors [checked]

- The `createChat` reply is read as `{errors, chat}`; `chat` goes through `normalizeYambGroupChat` and the only id the client uses is `chat.chat_id`. **CM 6.2 saw a different live shape for a group: `data` is the chat itself, `data.chat_id`** (the repository's `created_chat_id` tries `/chat_id` first and tolerates `/chat/chat_id`). The channel's reply shape is unobserved; the parser needs no change **[INFERENCE]**.
- A non-private chat gets `relations.role = ADMIN` **set by the client**, not read from the reply, so the reply need not carry the creator's role (Q5 stays live). Then: history load, 3 tries 300 ms apart ("New chat history was not loaded" logged, never shown), the chat is added to the store, then it is opened (`chat_id`). No invite link or other step follows. The service message of a new channel is «Канал «{name}» создан» (`channel.info_created`; a group's is «{author} создал(а) чат «{name}»»).
- Failure: **one** generic toast `error.create_chat` «Не удалось создать чат», with no mapping of codes for channels; `error.create_channel` «Не удалось создать канал.» exists in the dictionary and has no caller **[checked]**. `errors[]` of a success is mapped to toasts only for blocked-by-privacy, many-blocked and joinwall (they concern added people); a channel with no member has none. So the **server's refusal code for a refused channel cannot be learnt from the client**; only 2.2 can show it.

### Q3, Q4, Q5

Not decidable from static files: whether the server accepts `channel: true` from this account (Q3), the reply's id and namespace and whether the list holds it at once (Q4; the id's namespace is expected to be 1: `DG(id) = /^1\/(\d+)\//` of the bundle is the rule of `wire.rs` `namespace_of`), the creator's role and whether they may post (Q5). They are the live task 2.2; D8's code is written only after it.

### What R6 changes for the tasks

1. D8's request body is confirmed as the web client's own for a channel: **no change** to `CreateChannel { title }` (`users: []`, `description: ""`, `is_public: true`).
2. The web wizard's people step is optional: row B of D8 ("the web wizard asks for people") is **not** triggered by a requirement, only by an offer. See 0.4 in `design.md` D8 "Static result".
3. Ask for 2.2: after the creation look for `is_public` (and `organization_ids`, `invite_hash`) in the `chat` of the **`create_chat` reply** (key presence only), not in the list row: R7 found that the list row carries no `IsPublic`. It tells whether a channel created without the organisation header is org-less like the group.

## R7. Live reads (task 0.3): plan, then the run of 2026-11-30

The plan was written first by the agent that wrote R6 (it held no live slot), then run by the agent that was given the slot; the result is at the end of this section. Exact, read-only plan. Nothing is written to the account; no title, id or text reaches the report.

Setup (VM `bt-vm`, `docs/vm.md`): own `~/bt/src-<Name>`, the release `bt-probe` of the integration branch, `--locked --offline`, the session in `.runtime`, and **`BT_WRITE_ONLY_CHAT` set to an id that matches no chat** (the probe's reads ignore it, every write and creation is refused).

1. `bt-probe chats --keys > ~/bt/<Name>/chats-keys.txt` (stdout is the report only: key names, counts, JSON types; no banner). Record whether the top-level and `ChatInfo` keys include `IsPublic`, `InviteHash`, `Alias`, `OrganizationIds`, `Rights`, `MyRole`, `Federative`, `HasGuests`, `MemberCount`, and with what counts. The counts are over **all** entries, so they say that channels' keys exist, not which are the channels'.
2. `bt-probe chats > ~/bt/<Name>/chats.txt` (it prints ids and titles; **the file stays in the VM, only the line count and the number of `Channel` rows are reported**). From the saved copy pick the id of each of the account's two `Channel` rows (kind `Channel`, id namespace 1) with a separate filter on the copy.
3. For each of the two ids: `bt-probe chat-counters <id>` (its stdout holds only `unread`, numeric and boolean keys of the entry and of `ChatInfo` as `path<TAB>value`, and the 14 newest rows as `msg<TAB>timestamp<TAB>seq<TAB>kind`). Record: the value of `ChatInfo.IsPublic` (`true`/`false`) for each channel (**this is the only live evidence of what the server stores for a channel the web client created: `true` for both would match the wizard's constant**), `ChatInfo.MemberCount` as a count, whether any `Rights`/`Role` numeric key exists, and the set of history `kind`s (a service row of a new channel). Do not paste the id, the title or any text.
4. Q6: the organisation `Rights` is **not observable with the present probe**: `whoami` prints the parsed reply (name, guid; not `Rights`) and `user-keys --whoami` prints key paths only, never values. Do not add code for it (this task owns no code). Say "not observable" and rely on the fixture's `Rights: 3` (R6, an [INFERENCE]) and on 2.2.
5. `bt-probe members <channel>` is **not** repeated: CM recorded 403 `no_permissions_for_this_chat_operation` for both channels (no new information, one more call).
6. Release the live slot; record the observations as booleans and counts; Q5 stays "not observable for a created channel" until 2.2.

### R7 result (run 2026-11-30, VM `bt-vm`, release `bt-probe` built from `2ab5b19`)

The plan above was run as written, with `BT_WRITE_ONLY_CHAT=00000000-0000-0000-0000-000000000000` (matches no chat) and the VM's `.runtime` session. Only `bt-probe chats --keys`, `bt-probe chats` and `bt-probe chat-counters <id>` (twice) were run: reads. `chat-counters` reads one history page internally; **no separate `history`, `members`, `search`, write or creation command was run**; every command exited 0. The id and title files stayed in the VM and were deleted afterwards; only shapes, flags and counts are recorded here **[checked: output of the run]**.

- **The list** has 117 entries: 2 `Channel` rows, 71 `Group`, 44 `Private` (`ChatInfo` on 73 = 2 + 71 entries, `PrivateChatInfo` on 44). Both `Channel` ids are in namespace 1 (`1/...`), as `namespace_of` and the bundle's `DG` say **[checked]**.
- **`ChatInfo.IsPublic` is absent**: none of the 73 `ChatInfo` objects of the list carries the key (`chats --keys`), and neither channel's `chat-counters` shows it (a boolean, `true` or `false`, would have been printed). The `ChatInfo` keys the list does carry, with counts of 73: `Name`, `MemberCount`, `Version`; `HasBots` 71 (a boolean), `OrganizationIds` 64 (array), `AvatarUrl` 28, `Description` 20, `InviteHash` 17 (strings). No `Alias`, `Rights`, `Federative` or `HasGuests` key anywhere **[checked]**. Entry level (117 entries): `ApprovedByMe` (bool, all), `MyRole` (object, all), `Counters` (object, all), `ApproximateOnlineUserCount` (number, all), `Muted` 25, `LastModeratedRange` 86, `PinnedMessageInfo` 11.
- **What that says about `is_public` [INFERENCE]**: the chat-list read does not return `is_public` for these channels, either because the server omits a `false` (the list drops other false booleans: `HasBots` is on 71 of 73) or because the list never carries it. The web client's wizard always sends `true`, so, if these channels and groups were made by the web client, a stored `true` would be expected to show as a key: **none does**. The list therefore **cannot be used to read back what `is_public` a created channel got**; the app cannot show it either. Whether the server stores `true`, ignores it or treats `false` differently stays open; 2.2 can only compare the reply's `chat` object (if it carries `is_public`) with the list row.
- **The two channels (not created by this account; the account is a subscriber)**: both have `ApprovedByMe` `true`, `MemberCount` above 40 and `ApproximateOnlineUserCount` above 20, `LastSeenByMeSeqNo` equal to `LastSeqNo`, `unread` 0, no `Muted`. History kinds of the newest rows: one channel `text` (one `gallery`), the other a `system` row with no seq (the service message of the channel's creation, the web's `channel.info_created`) followed by one `text` at seq 1 **[checked]**: a created channel opens with a `system` row, which the app's history already has a kind for (`body_kind` `system`).
- **Q5 (may the creator post)**: `MyRole` is an object, and `chat-counters` prints only top-level numbers and booleans, so the role and any posting right are **not observable** with the present probe, for these channels and for any account row. Left to 2.2 (the reply's `chat`, `bt-probe members` after the creation, the first post).
- **Q6 (creation right)**: the organisation's `Rights` is not observable with the present probe (R7 step 4); nothing was added. The static half of R6 and the live group of CM 6.2 stand; 2.2 decides.
- **Cleanup**: the VM's `~/bt/src-MenuChannelResearch` and the output files `~/bt/MenuChannelResearch-*` were removed; the live slot is released.

## R8. Live creation (task 2.2, run 2026-11-30)

Marks as above. VM `bt-vm`, release `bt-probe` built from `main` `d167954` (`--locked --offline`), the VM's `.runtime` session. No id, name or title of a real chat is recorded here; the new channel's id is in the report to the user only. The sanitised reply is `tests/fixtures/live-create-channel.json`, pinned by `live_create_channel_fixture` in `wire_fixtures.rs`.

### What was run

1. **Guard.** `BT_WRITE_ONLY_CHAT` set to an id matching no chat: `bt-probe create-channel <title> --confirm-create` printed the refusal («refusing to create a chat: BT_WRITE_ONLY_CHAT limits writes to …, and a new chat can never be that chat; nothing was sent»), **exit 2**, and the trace log held **no** request line **[checked: output]**.
2. **Network precheck**, then **one** creation. Earlier runs of this task never reached `create_chat`: they stopped at the CSRF exchange on a broken VM network (the HTTP connection to `yandex.ru` timed out, then DNS did), so nothing was created; the VM was restarted bridged (`docs/vm.md` §1) and the precheck passed (3 `POST .../csrf-token/` from inside the VM, 3 of 3 answered 200). Then `bt-probe create-channel <the approved throwaway title> --confirm-create` with `BT_WRITE_ONLY_CHAT` **unset for that command**, run once, **exit 0**, printed `created: chat 1/0/<uuid>`. One `create_chat` request, **no retry**, no organisation header, no other write (the CSRF token exchange took 908 ms, the `create_chat` call 935 ms: HTTP 200 `status: ok`).
3. **Reads** (guard set to a non-matching id; reads ignore it): `chats`, `chats --keys`, `members <channel>`, `history <channel>`: all exit 0.

### Answers to Q1-Q6 of R5

- **Q1 (people).** The server created a channel from `permissions.users: []`, `group_refs: []`, `department_refs: []`: **an empty people list is accepted [checked]**. Outcome-B row "a participant is required" is **not** met.
- **Q2 (`is_public`).** The request carried `is_public: true` (the web client's own value) and **was accepted**; the reply reads **`public: true`** (the key is `public`, not `is_public`) **and carries an `invite_hash`**; a live group made the same way on 2026-11-27 got `public: false` and no `invite_hash` (`live-create-chat.json`). So for a channel `is_public: true` yields a **public channel with an invite link at once [checked]**: this is the access the dialog's line «Публичный канал» states. Whether the server accepts `is_public: false` for a channel, and what it changes, is **not observed** (the value was never sent) and is **not observable without a second creation**.
- **Q3 (is `channel: true` accepted).** **Yes**, from this account, with no organisation header: HTTP 200, `status: ok`, `data.channel: true` **[checked]**. Outcome C is not indicated.
- **Q4 (the reply and the list).** Keys of `data`: `chat_id`, `version`, `create_timestamp`, `name`, `description`, `invite_hash`, `channel`, `public`, `rights` (20 strings), `role`, `role_version`, `members_count`, `members`, `roles`. **`data.chat_id` is there and in namespace 1** (`1/0/<uuid>`, the `namespace_of` rule). **No `errors` key**, **no `is_public`, no `organization_ids`, no `has_bots`** (the group's reply had `has_bots: false`, a `public: false`, no `invite_hash`). The list read after the creation (the first read, taken about a minute after the reply; the interval was not measured finer) **held the channel**: first row (newest), kind `Channel`, its title, `unread=0`; 118 entries (was 117): 3 `Channel` (was 2), 71 `Group`, 44 `Private`. Whether the list holds it in the first seconds is **not observed**. `chats --keys`: `ChatInfo` 74 (was 73), `InviteHash` 18 (was 17), `OrganizationIds` **64 (unchanged)**, `HasBots` 71 (unchanged), `IsPublic` still absent. So the new channel has an `InviteHash`, **no `OrganizationIds`** (org-less, as the CM group, so it lands in the web client's «Внешние чаты» **[INFERENCE from the key, not seen in the web client]**) and no `IsPublic` in the list row.
- **Q5 (the creator).** The reply names `role: "admin"` (the server's own value, not set by the client), `members_count: 1`, `members` = `roles.admin` = the creator, and `rights` including `write`, `change`, `change_role`, `list_members`, `send_attachments`, `send_reactions`, `create_invite_link`, `share`, `leave`. `bt-probe members <channel>` **succeeded** (no refusal): one member, the creator, `role: Admin`, `skipped: 0`. The two channels the account subscribes to refuse it (`no_permissions_for_this_chat_operation`, R2), so an **admin of a channel may list its members [checked]**. A first post was **not made** (no write beyond the creation); that the creator may post rests on `write` in `rights` **[INFERENCE]**.
- **Q6 (a rights rule).** **No rule refused the creation**: the account may create a channel; the organisation's `Rights` itself stays not observable with the probe (R7 step 4) and is no longer needed.

### History of the new channel

`bt-probe history <channel>`: one message, `reached_start=true`, `skipped=0`; the row's kind is `System { kind: "ChatCreatedInfo", text: None }` with a timestamp, no text (the web's «Канал «{name}» создан» is built by the client from it); the same row is the channel's last message in the list **[checked]**.

**Key paths of the raw reply** (a second, read-only `bt-probe history <channel>` with `BT_LOG=yandex_proto::xiva=trace`, the guard set to an id matching no chat; the one `history` reply frame; key names and JSON types only, no value) **[checked]**: `Chats[].{ApprovedByMe: bool, ApproximateOnlineUserCount: int, ChatId: str, Counters.{HiddenMessageCount, TotalMessageCount}: int, LastModeratedRange.{Min, Max}: int, LastTsMcs: int}`; the one message is `Chats[].Messages[].ServerMessage.{ClientMessage.SystemMessage.{ChatCreatedInfo.InitialInfo.Name: str, ChatId: str, PayloadId: str}, ServerMessageInfo.{From.{DisplayName: str, Guid: str, Version: int}, Timestamp: int, Version: int}}`; top level `RequestId: str`. The creation row has **no `SeqNo`** in `ServerMessageInfo` (as the `system` row of an existing channel in R7), and the reply carries no `ChatInfo`. `ChatCreatedInfo.InitialInfo` holds only `Name` (no description, no `IsPublic`).

### What R8 settles for D8 and the tasks

1. **Row A of D8** (`channel: true`, no users, accepted, id in namespace 1, reply `data.chat_id`): `CreateChannel { title }`, `parse_created_chat` and the engine path need **no change**. The reply names the chat, so the "reply names no chat" path stays a defensive case only.
2. **Access wording (O2).** `is_public: true` produced `public: true` and an invite link. The line «Публичный канал» describes that result; it is the user's decision (O2) whether the default stays `true`; `false` was not tried.
3. **Unverified, and why:** `is_public: false`; the list latency in seconds; the creator's first post; the web client's «Внешние чаты» placement; the organisation `Rights`.
4. **Cleanup.** The VM's `~/bt/src-MenuProbeChannel2` and `~/bt/MenuProbeChannel2-*` are removed; no probe or app process is left; the live slot is released. **The channel stays on the account; the user removes it by leaving it in the web client.**

## Gate C (task 3.4, 2026-11-30)

Run on `integ/move-create-actions-to-menu-c` `203c2f3` (3.1 `039d139` = `menu/c1`; 3.2 `menu/c2` `2cd9d50` merged as `1cd1290`; 3.3 and 3.3b `menu/c3` `4ea4d29` merged as `203c2f3`; the commits after it touch `.md` only), cut from `main` `24b7b7d`. Agent `IntegrateUnitC`, `bt-vm`, own copy `~/bt/src-IntegrateUnitC` (tracked and untracked files, no ignored ones), `--locked --offline`, full output of each command saved to a file and the totals read from it; the copy and the files are removed afterwards.

| Check | Where | Result |
|---|---|---|
| `cargo fmt --all --check` | `bt-vm` | clean (exit 0, no output) |
| `cargo build --workspace --all-targets` | `bt-vm` | 0 warnings (exit 0) |
| `cargo test --workspace` | `bt-vm` (macOS) | desktop 1119, chat-core 381, platform 9, yandex-proto lib 244, bt-probe 72, `probe_write_guard` 12, `wire_fixtures` 25 passed; 0 failed, 0 ignored (the doc-test targets run 0) |
| `cargo clippy --workspace --all-targets` | `bt-vm` | 9 warnings, the baseline places (the line numbers moved only by added lines): `yandex-proto` `wire.rs:231`, `wire.rs:336`, `xiva.rs:127`, `ws.rs:130`; `bt-chat-core` `client.rs:72`, `client.rs:197` (was 195), `client.rs:5004` (was 4984); `desktop` `yandex_backend.rs:407` (was 390), `tests.rs:626`. None in `new_chat.rs`, `desktop.rs`, `store.rs`; the three moved ones are old warnings shifted by 3.1 and 3.2 |
| `openspec validate --all --strict` | host, integration worktree | 28 passed, 0 failed |
| no `allow(` added | `git diff main...HEAD -- '*.rs'` (the merge base `24b7b7d`, so what `main` gained since does not show) read | 0 added lines with `allow(` |
| `git diff main..HEAD -- crates/yandex-proto/src/request.rs` | host | empty: `request.rs` (the allowlist) is untouched |
| `MANAGE_METHODS` unchanged | `git diff main..HEAD -- crates/yandex-proto/src/manage.rs` read | no `MANAGE_METHODS` line in the diff: still `["create_chat", "create_private_chat"]`; the only `manage.rs` change is 3.3b: the constant `CHANNEL_IS_PUBLIC` and the request body reading it, with a test |
| Linux, `bt-vm-linux` | n/a | **Linux not run: VM stopped** (the VM is not started by an agent) |

Notes:

- Test totals against Gate M (unit M): desktop 1079 -> 1119 (+40), chat-core 373 -> 381 (+8, 3.1); yandex-proto lib 238 -> 244, bt-probe 69 -> 72, `probe_write_guard` 10 -> 12, `wire_fixtures` 24 -> 25: of these only one test is unit C's (3.3b's `the_channel_body_carries_the_exported_access_constant`, in the yandex-proto lib); the rest comes from 2.1 and 2.2, which are on `main` before the cut point and were not in the branch Gate M ran on (`git diff main...HEAD --stat` touches no probe, `request.rs` or fixture file).
- The `dead_code` warning that 3.1 and 3.2 had on their own (no caller) is gone in the whole unit: build 0 warnings.
- Not run here: the Windows `cargo xwin check` (not part of the 1.4 command list). The live check of the refusal path is 3.5.

## App check C (task 3.5)

Live app check of the refusal path, reads only, 2026-11-30, agent `MenuC35` (branch `menu/c5` from `integ/move-create-actions-to-menu-c` `9cee814`; the code is that of `203c2f3`, the commits after it touch `.md` only). Release build of `9cee814` in `bt-vm` (`~/bt/src-MenuC35`, `--locked --offline`, 1 min 19 s, exit 0), run from `target/release/blazing-telesram` with `BT_LOG=debug`, `BT_RUNTIME_DIR=$HOME/bt/.runtime` and **`BT_WRITE_ONLY_CHAT=00000000-0000-0000-0000-000000000000`** (matches no chat), the VM's signed-in session. The window was about 1180 x 795 pt on a 1440 x 900 screen; clicks by the VM's `click.js`, text by `type.js`. **No account write was made and nothing was created.** Names, texts and ids are not recorded here.

| | Check | Result |
|---|---|---|
| (a) | «≡» opens the menu; the order of the entries (screenshot read) | **true**: «Новый чат», «Новая группа», «Новый канал», a thin separator line, «Профиль», «Выйти из аккаунта»; five entries and one separator |
| (b) | «Новый канал» opens a dialog headed «Новый канал», the caret in the title field (placeholder «Название канала»), «Создать» dimmed while the title is blank | **true** |
| (c) | the channel dialog shows no people controls | **true**: only the title field, one access line, «Отмена» and «Создать»; no search field, no list of people, no member chips, no participant line, no tabs |
| (d) | the access line | **true**: «Публичный канал» under the title field, before and after the press |
| (e) | a title typed (one throwaway string, 14 characters), «Создать» enabled and pressed | **true**: the dialog stays open and shows the guard's reason, the red line «создание чатов запрещено BT_WRITE_ONLY_CHAT» above the buttons; the title and the access line stay |
| (f) | no `create_chat` request line in the log | **true**: the only `create_chat` occurrence in the log is the `WARN` line `creation blocked by BT_WRITE_ONLY_CHAT` (`kind: create_chat`, target `yandex_backend`), followed by one `WARN` `chat creation failed` (`kind: channel`, `error: rejected`, target `bt_chat_core::client`); `is_public` occurs 0 times in the log |
| (g) | «Отмена» closes the dialog | **true**: the chat list is back, no new row |

Log counts (the whole run, 361 lines at the end): `socket request` 21, all `history`; `registry exchange` 11; `create_chat` lines 1 (the guard's warning), **`create_chat` request lines 0**; `WARN` 3 (the two above and one other, not looked at), `ERROR` 0. **Writes attempted: 1 (the channel creation), writes sent: 0** (the `socket request` lines are `history` only); creations refused by `BT_WRITE_ONLY_CHAT`: 1.

Notes:

- The pressed «Создать» used the dialog's own path (`Command::CreateChannel` through the engine to `YandexBackend::create_channel`, refused by the guard before any request); the dialog's reading of the reason is the one the tests of 3.3 pin.
- Screenshots were read and **deleted at once** (they show real chat names and message texts: the standing rule); none is kept under `.runtime/vm/`. They were `c35-0` to `c35-5` (the window, the open menu, the channel dialog before and after the title, the refusal, the window after «Отмена»).
- The live slot is released; the app was stopped, `~/bt/src-MenuC35` and its output files were removed.
