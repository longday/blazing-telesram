# R5: Leave a chat: the request, the rights, the version

Section "R-bundle" (task 0.5) and, after its amendments, section "R-live" (task 0.6).

## R-bundle

Static research only: public, cookie-less GETs of the web client bundle. No account request was
made. Each fact is "checked in the bundle (file, symbol)" or "not determined".

### Source

- Page `https://yandex.ru/chat/`, web client **build 3.7.5**, assets under
  `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/web/`: `app.js`,
  `info-panel.chunk.js`, `ui.chunk.js`, `lang-ru.chunk.js`. Webpack module ids in brackets are valid
  for this build only.
- Reference doc `conarti/yandex-messenger-mcp` `docs/protocol-research.md` line 643: `leave`
  `{chat_id, version}`.

### The request

- Registry method **`leave`**, body **`{chat_id, version}`** (checked: `app.js` [23366]
  `leaveChat(chatId, version)`). Default registry call, CSRF on.
- Triggered by the confirm dialog of the chat thunk (`app.js` [18960], the confirmation thunk and
  the leave thunk). The dialog title is i18n `chat_info.leave_confirmation.chat_title`
  («Выйти из чата?») or `.channel_title` («Отписаться от канала?»); the confirm button is
  `chat_info.leave` (chat) or `channel.leave` («Отписаться», channel); the cancel button is
  `chat_info.leave_confirmation.cancel` (one of the lang file's «Остаться»/«Отмена» strings; which
  of the two was not matched to the key). The «Покинуть чат»/«Выйти» strings of the lang file
  belong to `chat_info.leave` and one other key; the mapping is not determined.
- Failure shows the generic error `error.leave_chat`.
- `leave` is registry, not socket, so it belongs in `manage.rs` next to `create_chat` and
  `set_chat_info`; it is already named in the `deferred_management_methods_are_not_representable`
  list there.

### The version

- `version` is the **chat's** version: the store chat's `version`, built from the chat entry's
  **`ChatInfo.Version`** (`app.js` [22832] chat normalizer: `version: ChatInfo.Version`).
  It is not `MyRole.Version`, which is the version of the account's relation to the chat (also
  returned in the reply, below).
- The chat-list entry (the `Chats[]` element of the chat-list `history` reply) is the same shape
  that normalizer reads, so `ChatInfo.Version` is expected in the repo's chat-list read; 0.6
  confirms it per chat kind. `WireChat.raw` already keeps the entry (minus `Messages`), so the
  key is reachable without a wire change; 4.1 adds the typed parse.
- The web client treats an entry without `ChatInfo.Version` as "chat info not loaded" and does
  not enable chat actions for it.

### The rights

- The «Выйти»/«Отписаться» action is shown when `canLeaveChat`:
  `!pageFlag("disableChatLeave")` **and** the right `leave` is set in the account's own chat
  rights (checked: `info-panel.chunk.js` [52333] chat card view model; `app.js` [33453] right
  helpers, the one for `leave`).
- The account's own rights come from the entry's **`MyRole`**: `{Role, Rights, Version}` plus
  `ProfileId` and `IsTransient`; `Rights` is an **integer bitmask** (`0` when absent), `Role` an
  integer, `Version` an integer (`app.js` [22832], the relation builder; it requires `ChatId` and
  `MyRole` on the entry).
- Bit order, from the bundle's right list (bit `i` = the `i`-th name): `join`, `leave`, `read`,
  `write`, `change`, `invite`, `add_users`, `change_role`, `list_members`, `remove_users`,
  `mark_as_important`, `pin_message`, `delete_message`, `change_rights`, `edit_message`,
  `write_to_thread`, `manage_meetings`, `translate`, `send_stickers`, `send_reactions`,
  `send_attachments`, `download_files`, `make_ext_call`, `share`,
  `guest_download_files_toggle`, `create_invite_link`, `federative_access`. So `leave` = bit 1
  (value 2), `join` = bit 0, `read` = bit 2, `change` = bit 4 (value 16).
  The registry API gives `rights` as a **list of names** instead of the integer (the web client
  converts the list into the mask): the `leave` reply and the registry chat records use the list
  form, the chat-list entry the integer form.
- `canOpenSettings` is the same shape with the right `change`: see `research-settings.md`.
- The `disableChatLeave` flag is a page-config flag, not present in the anonymous page. Its value
  for an account is **not determined**. Decision: the app does not read it; the rights bit is
  the gate, and a refused leave surfaces as an error. [INFERENCE: the flag is an organisation
  switch whose effect on the server is not seen here.]
- Which chat kinds carry the `leave` bit (private chat, own chat, channel) is not determined
  statically; 0.6 records it per kind.

### The reply and its effect

- The reply is a relation object: `rights` as a list of names, `role`, `version`
  (`getRelationFromApi` [22832] reads exactly these). It is not a chat record.
- On success the web client applies the relation to its store (`selfRemoved`):
  - if the new rights still include `join` or `read` (a public group/channel that anyone may
    read or join) the chat **stays** in the store with the new relation (the web shows the preview
    with a join action);
  - otherwise the chat is **removed** from the store and, if open, the view closes;
  - the chat's member count is decremented in the store; a channel also reports an
    unsubscribe event to the host page.
- So whether the chat leaves the chat list depends on its rights after leaving; the server's
  own chat-list answer after a leave is a live question (4.2/4.5): the app must not assume the
  entry disappears. The design's "leaves the list when the server says it is gone" already says so.

### Conflict (409)

- Checked: `handleChatConflict` [23366]: an error with an HTTP response whose status is not 409 is
  rethrown. **An error without a response is also treated as a conflict** (the web client retries
  on a network failure; this is not copied).
- On a conflict the web client re-reads the chat with `getGroupChatInfo`, which is registry
  **`get_chats_info`** (CSRF off) and repeats `leave` once **with the whole freshly read chat
  object as the body** (its `chat_id` and `version` are the fresh ones; many more keys ride along).
  The repo sends only `{chat_id, version}`.
- `get_chats_info` is outside `ALLOWED_METHODS` and stays outside it. A re-read inside the
  allowlist **exists in form**: the chat-list read (`ReadRequest::ChatList`) returns the entry
  with `ChatInfo.Version`. Whether that value is current after a foreign change is not
  determined statically (0.6/4.2). The spec says "a version conflict re-reads the chat and
  asks again once"; with the chat-list read this is implementable inside the allowlist.

### The push (what others and the other sessions see)

- Others in the chat: a **system message** in the history stream rendered with i18n
  `chat.info_left` («{author} покинул(а) чат»), the `left` variant of the system-message
  renderer (`app.js` [4718]). The literal `chat.leave` is not an identifier in the bundle (the
  search hit was `chatLeave`, a host-page message the web client sends); there is no
  `chat.leave` system message.
- Membership events: StateSync types `members_changed_v2`, `roles_changed`, `you_removed`,
  `you_added` all route by `data.chat_id` (`app.js` [87786]). `you_removed` is the one that tells
  the account's other sessions that this account was removed (it carries the same relation shape
  and runs the same store update as the reply, with a notification unless silent).
  `Data` encoding is not determined (same open point as `research-mute.md`).
- The repo's `wire.rs` ignores StateSync without a chat id at its own level, so these arrive as
  `Ignored{kind:"StateSync"}` today.

### Not determined

- The `disableChatLeave` value; the cancel-button string's key mapping; the server error codes of
  `leave` (the web client shows one generic message); whether the reply's `version` bumps the
  chat's `ChatInfo.Version`; the list's behaviour after a leave.

## Amendments (for 0.7; not applied)

1. Request: `leave` is registry, CSRF on, body `{chat_id, version}`, `version` = the chat entry's
   `ChatInfo.Version` (not `MyRole.Version`). It belongs in `manage.rs` (`MANAGE_METHODS` gains
   `leave`, out of the deferred list); `Command::LeaveChat` as already named.
2. Rights read: `ChatRights.leave` = `MyRole.Rights` bit 1 (value 2), `edit` = bit 4 (value 16);
   the integer-mask form, 0 when `MyRole` is absent. Add `MyRole.Version`/`Role` only if a later
   unit needs them. Tiles stay hidden when `MyRole` is absent (the cache default).
3. Version: take it from the chat-list entry's `ChatInfo.Version`; D5's "the backend re-reads the
   chat entry before sending" works with the chat-list read, inside the allowlist; `get_chats_info`
   stays out. 0.6 confirms the key is present per chat kind and current after a foreign change.
4. Conflict: on a refusal that means "version mismatch" re-read via the chat-list and ask once
   (the spec's wording stands). Do **not** copy the web client's retry-on-no-response and its
   whole-object body. The status/code that marks a conflict is **not determined**: 4.2 records it
   live; until then a generic error must not retry.
5. Reply: the reply is a relation `{rights: [names], role, version}`, not a chat. After a success
   the app must not remove the chat from the list itself; it refreshes the list and lets the
   server decide (a chat with `join`/`read` rights stays). Update D8 «Result» and the spec's
   scenario "the chat leaves the chat list" to "when the server's list no longer has it".
6. Push: `you_removed` (StateSync, by `data.chat_id`) is the other-session signal; add it to
   the StateSync decode decision (2.2's, with `user_bucket` and `chat_info_changed`). The system
   message to others is `chat.info_left`, no `chat.leave`.
7. Confirmation texts, from the web client's own strings: chat «Выйти из чата?», channel
   «Отписаться от канала?», channel confirm «Отписаться». D8's current wording «Выйти из чата
   «<title>»?» matches the web client's text apart from naming the chat; naming it is the app's
   own addition and stays.

## R-live

Task 0.6, live, **reads only** (2026-12-01, VM `bt-vm`, the account's signed-in session,
`BT_WRITE_ONLY_CHAT` set to an id that matches no chat). Two `chat_list` reads of the real account,
3 s apart (the app's own chat-list read; no other request). Recorded: key names, value types, bit
counts and booleans only; no name, id or text was printed or is written here.

**Tool.** `bt-probe chats --keys` aggregates over all kinds and does not go below the top level,
`ChatInfo` and `PrivateChatInfo` (no `MyRole`), so it cannot give the per-kind booleans. A
throwaway example in the VM copy (`~/bt/src-CipLive06`, not committed, removed afterwards) read
`chat_list` through the same `Client` and counted per kind: the keys of the entry, of `ChatInfo`,
`PrivateChatInfo` and `MyRole` (a key name that is not a plain identifier would have been
printed as `<non-plain key>`; none was left after the second run), the 27 bits of `MyRole.Rights`
in 0.5's order, the `MyRole.Role` value against bits 1 and 4, and `ChatInfo.Version`. Kinds:
`group`, `channel`, `private` (the partner chats) and `own` (the chat with the account itself, by
`<guid>_<guid>`, kept apart). 118 entries on both reads: 71 groups, 3 channels, 43 private, 1 own.

### Per kind (counts of entries)

| | group (71) | channel (3) | private (43) | own (1) |
|---|---|---|---|---|
| `MyRole` object | 71 | 3 | 43 | 1 |
| `MyRole.Rights` integer (never 0, no bit above 26) | 71 | 3 | 43 | 1 |
| `MyRole.Version` integer | 71 | 3 | 43 | 1 |
| `MyRole.Role` integer | 71 | **1** | 43 | 1 |
| `ChatInfo` object | 71 | 3 | **0** | **0** |
| `PrivateChatInfo` object | 0 | 0 | 43 | 1 |
| `ChatInfo.Version` integer, positive | 71 | 3 | absent | absent |
| `PrivateChatInfo.Version` integer | n/a | n/a | 43 | 1 |
| `MyRole.Version` equals `ChatInfo.Version` | 71 | **2** | n/a | n/a |
| `ChatInfo.Version` unchanged on the second read | 71 | 3 | n/a | n/a |
| `Rights` bit 1 (`leave`) set | **70** | 3 | 0 | 0 |
| `Rights` bit 4 (`change`) set | 33 | 1 | 0 | 0 |
| `Rights` bit 0 (`join`) set | 0 | 0 | 0 | 0 |
| `Rights` bit 2 (`read`) set | 71 | 3 | 43 | 1 |

`MyRole.Role` against the bits: group `Role=1` 38 entries (`leave` 37, `change` 0), `Role=2` 33
(`leave` 33, `change` 33); channel `Role=2` 1 entry (`leave` 1, `change` 1), the other two channels
carry no `Role` key at all and no `change` bit; private and own `Role=1` (no `leave`, no
`change`). In groups `change` is set exactly for `Role=2`, but five other bits (7, 9, 12, 13, 25)
have the same count, so the counts confirm that the bit is an admin right and do not prove that
bit 4 is the one named `change`: the bit order stays "checked in the bundle". Bit 1 behaves like
0.5 says (set on every channel and on all groups but one, never on a private or own chat), but
bits 6 and 22 have the same count in groups. Only the accepted or refused write of 3.2 and 4.2
can tell the bits apart.

### Answers

1. **Do the entries carry the rights?** Yes, on every kind: `MyRole.Rights` is an integer on all
   118 entries (the integer-mask form of 0.5, not a list of names). `leave` is set on 70 of 71
   groups and on all 3 channels and on **no** private or own chat; `change` on 33 groups
   (the `Role=2` ones) and 1 channel and on no private or own chat. So a leave tile follows from
   bit 1 and appears for groups and channels only; a settings tile follows from bit 4 and appears
   for groups and channels where the account is the admin. One group in 71 has no `leave` bit
   (the account may not leave it): the tile must be hidden there, not an error afterwards.
2. **A version?** For a group and a channel: yes, `ChatInfo.Version` (integer, positive, on all
   74), unchanged across two reads 3 s apart. For a private or own chat there is no `ChatInfo`
   and the version is `PrivateChatInfo.Version`; no private chat has a `leave` or `change` bit, so
   no write needs it. `MyRole.Version` is a separate number that equals `ChatInfo.Version` in
   all 71 groups and 2 of 3 channels, so a test must not treat the two as the same field (one
   channel differs): the request takes `ChatInfo.Version` as 0.5 says.
3. **Current after a foreign change?** **Not observed**: no other party acted while the reads ran
   (reads only, no user); the version was stable across the two reads. That stays for 3.2 and 4.2
   (a stale-version refusal, if one can be provoked, is a write and belongs there).
4. **Settings fields of the entry (for 3.1).** `ChatInfo.Name` is present on every group and
   channel; `ChatInfo.Description` only when non-blank (20 of 71 groups, 0 of 3 channels), so
   "absent" means "empty" in the body; **`ChatInfo.IsPublic` and `ChatInfo.Alias` are absent from
   every entry of every kind**. `ChatInfo.InviteHash` is a string on 15 groups and 3 channels.
5. `MyRole` carries exactly `Rights`, `Role` and `Version` on the four kinds (no `ProfileId` or
   `IsTransient` key on any entry). A chat entry also carries a bool `Muted` only when it is
   `true` (25 of 71 groups, none else): the presence rule of the mute flag (task 0.3 observes
   its change).

### Amendments (for 0.7; not applied)

1. **Rights read (3.1, 4.1):** `ChatRights.leave` = `MyRole.Rights` bit 1, `edit` = bit 4, both
   from `chat.raw["MyRole"]["Rights"]` as an integer, `false` when `MyRole` or `Rights` is absent
   (0.5's amendment 2 stands; the key was present on 118 of 118 entries). Private and own chats
   never have either bit, so no per-kind special case is needed in the tile logic: the bits
   decide.
2. **Do not gate on `MyRole.Role`:** two of three channels have no `Role` key while their rights
   exist. 0.4's amendment 5 (use the `change` bit, `Role` is the weaker proxy) is confirmed.
3. **Version (3.1, 4.1):** `ChatInfo.Version` for a group or channel (present on 74 of 74). The
   design's "the backend re-reads the chat entry before sending" works with the chat-list read.
   Not observed: whether it is current after a foreign change, and whether a write bumps it; 3.2
   and 4.2 record both.
4. **Settings body (3.1, 3.2; changes 0.4's amendment 2):** the access flag (`IsPublic`) and the
   alias are **not in the chat-list entry**, so "the current access flag taken from the entry
   read at send time" cannot be built from the allowlisted chat-list read. 0.7 decides between:
   (a) a body with `chat_id`, `version`, `name`, `description` (and `channel`) and no access flag,
   with 3.2 on G1 as the arbiter of whether the server keeps the flag (the user looks at the
   group in the web client) and unit E split off if it does not; or (b) reading the flag through
   a request outside the allowlist (`get_chats_info`), which this change must not add. A channel
   entry carries no description key in the three seen, so the channel edit stays out until a
   live check of its own; "group chats only for the first cut" stays valid.
5. **Hidden tile, not an error:** a group without the `leave` bit (1 of 71) gets no leave tile,
   a group or channel without the `change` bit no settings tile; the cache default (no `rights`)
   keeps both hidden until the next list refresh, as the contract says.
6. No wire change is needed beyond the typed parse of `MyRole.Rights`, `ChatInfo.Version` and
   (for 3.1) `ChatInfo.Description`: `WireChat.raw` already holds all of them.

## R-app: «Выйти» in the app (4.5)

Date 2026-12-30, a throwaway group with two members, the write guard set to exactly it. The question
named the group; «Выйти» sent one `leave` (HTTP 200). The panel and the chat closed, the row left the
chat list, and the web client of the same account no longer listed the group. A server search hit found
before the leave stays in the search results until the next search. The target was a group: leaving a
channel («Отписаться») is checked by tests only.

## R-write: the live leave through the probe (4.2)

Same date, another throwaway group, the guard set to exactly it: one `leave`, accepted for a chat that
carries bit 1. The reply has `flags` (null), `rights` (an empty array), `role` (null) and `version`.
The chat list read right after no longer had the chat. The web client, where the chat was open, still
showed the row a few seconds later, with the leave as its last event. No refusal and no conflict was
seen. It ran after 4.5, not before it.

## R-gate (3.6, 4.6)

Units E and L merged together: they share the `ChangeChat` path of unit S. Review in three passes; found
and fixed: a dialog that survived a change of the open chat, the draft and the open chat after an
accepted leave, an untouched title with outer spaces, limits counted after trimming, a left chat still
watched by the core, a lost keyboard focus.
