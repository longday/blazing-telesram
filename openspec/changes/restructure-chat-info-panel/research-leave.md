# R5: Leave a chat: the request, the rights, the version

Section "R-bundle" (task 0.5). The section "R-live" belongs to task 0.6 and is not written here.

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
