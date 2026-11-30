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
