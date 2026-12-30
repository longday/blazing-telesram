# R4: Chat settings (title, description): static web-bundle research (task 0.4)

Static research only: public, cookie-less GETs of the web client bundle. No account request was made.
Nothing below is live-verified; every claim is "the bundle's code does X", and the open points are
named for the live task 0.6 (reads) and 3.2 (the write).

## Source

- Page `https://yandex.ru/chat/`, web client **build 3.7.5**, assets under
  `https://yastatic.net/s3/chat-static/telemessenger/_/3.7.5/web/`:
  `app.js`, `info-panel.chunk.js`, `ui.chunk.js`, `lang-ru.chunk.js` (webpack module ids are in
  brackets below; ids are only valid for this build).
- Reference doc `conarti/yandex-messenger-mcp` `docs/protocol-research.md`
  (`pr.md` below): line 653 lists `update_chat_settings` (`member_rights`, not title); the doc
  does not list `set_chat_info`.

## Findings

### The method

- Title and description are saved by the **registry** method **`set_chat_info`**
  (`app.js` [23366] `setChatInfo`; two call sites: the first try and the conflict repeat).
  It is not a socket method and not `update_chat_settings` (that one edits member rights).
- There is **no `update_chat` method** in the bundle (zero occurrences). `request.rs:429` lists
  `update_chat` only as a sample name in `the_marker_list_flags_mutating_names` (it must be flagged
  by the `update_` marker, so `allowlist_has_no_mutating_or_presence_methods` can never admit such a
  name into `ALLOWED_METHODS`). It is a test sample, not a statement about the server and not a
  list of forbidden methods.
- CSRF: `set_chat_info` is called through the default registry path (CSRF on; only reads that opt
  out pass `enableCSRF:false`). Treat it like `create_chat`/`set_bucket`: token required.
- The repo lists it as deferred and not representable (`manage.rs` test
  `deferred_management_methods_are_not_representable`). Task 3.2 makes it representable and
  removes it from that test's list.

### The save path (the edit dialog)

- The chat card's settings action [info-panel 52333] opens a dialog (title i18n `chat.edit_group`,
  «Редактировать информацию о чате»). Its form controller starts from the card's `name`,
  `description` (empty string when absent), the access flag and the alias.
- Submit calls the chat thunk `tm` [app 18960] with the chat id and the whole form, plus the access
  flag under `is_public` for a channel and `public` for a group.
- `tm` builds the body from the **store chat's** keys `chat_id`, `description`, `public`,
  `channel`, `name`, `version` merged with the form patch. The web client therefore always sends
  **both** `name` and `description`, the unchanged one repeated, and it sends the current
  access flag and `channel`. Further form keys (`alias`, `isPublic`) ride along in the same object;
  whether the server ignores them was not seen. `avatar_id` plus `key` are added only when a new
  avatar was uploaded first (separate HTTP upload; out of scope for this change).
- `version` is the **chat's** version, not the account's relation version (see "Where the values
  come from").
- A new group is created with limits `maxChatTitle` and `maxChatDescription` from the page config
  (the creation forms [ui 93196] read them; `maxChatDescriptionRows` too). The edit form's own
  length guards were not traced (its view is a separate imported component). The 250/500
  numbers of R2.6 stay the working limits.

### Reply and conflicts

- Reply: a chat record, run through `normalizeYambGroupChat` and dispatched as the new chat state.
  So a successful save returns the full new group chat including the new `version`.
- Conflict: any HTTP 409 makes `handleChatConflict` re-read the chat (`get_chats_info`, a read the
  repo does not have) and repeat `set_chat_info` once with `{...body, version: fresh.version}`.
  A non-409 error is rethrown. The repo's registry client (`manage.rs`) has its own error
  surface; the conflict code is not seen here (the web decides on the HTTP status, not a code).
- The 409 re-read is `get_chats_info` (outside `ALLOWED_METHODS`). The chat-list read
  (`ReadRequest::ChatList`, inside the allowlist) already carries `ChatInfo.Version` for the
  same chat, so the app can repeat with the version from a fresh chat-list entry instead
  (needs 0.6 to confirm the entry's `Version` is current after a foreign edit).

### Where the values come from

- The web store's chat is built from the same entry shape as the chat-list entry
  (`normalizeYambGroupChat` and its list twin [22832]): `name` = `ChatInfo.Name`, `description` =
  `ChatInfo.Description`, `version` = `ChatInfo.Version`, access flag = `ChatInfo.IsPublic`,
  alias = `ChatInfo.Alias`, avatar = `ChatInfo.AvatarUrl` (the repo reads `AvatarId`; unrelated).
  The web client treats an entry without `ChatInfo.Version` as "info not loaded".
- `WireChat.raw` keeps the whole entry minus `Messages`, so these keys are reachable without a
  wire change; task 3.1 adds a typed parse (`Description`, `Version`, `IsPublic`).
- `channel` in the body is derived from the chat id's namespace (the repo's
  `WireChatKind::Channel`).

### Rights

- Settings action is shown when `canEditChat`, which is the right **`change`** in the account's
  own chat rights (`chat.relations.rights`, from the chat entry's `MyRole.Rights`).
- `MyRole.Rights` is an **integer bitmask**; `MyRole.Version` and `MyRole.Role` ride beside it.
  Bit order (bit `i` = the `i`-th name): `join`, `leave`, `read`, `write`, `change`, `invite`,
  `add_users`, `change_role`, `list_members`, `remove_users`, `mark_as_important`, `pin_message`,
  `delete_message`, `change_rights`, `edit_message`, `write_to_thread`, `manage_meetings`,
  `translate`, `send_stickers`, `send_reactions`, `send_attachments`, `download_files`,
  `make_ext_call`, `share`, `guest_download_files_toggle`, `create_invite_link`,
  `federative_access`. So `change` is bit 4 (value 16) and `leave` is bit 1 (value 2).
  The bit order is taken from the bundle's list; 0.6 confirms with a count of entries
  whose `Rights` has bit 4 set against the role.
- The same `change` right also gates the invite-link block of the dialog (not part of this task).
- The settings title in the card is `chat_settings.title_chat` («Настройки чата») or
  `chat_settings.title_channel` («Настройки канала»).

### Other sessions

- Others learn of the change by a `StateSync` push of type `chat_info_changed` whose `data`
  carries `chat_id` (the push handler [87786] routes it by `data.chat_id`). Today `wire.rs` ignores
  StateSync without a chat id at its own level; the decode of `Data` was not determined here.
  Without it, the open panel shows the old title until the next chat-list refresh.

## Amendments (for 0.7; not applied)

1. `design.md` / `proposal.md`: the settings write is `set_chat_info` (registry, CSRF on), not
   `update_chat`; drop the `update_chat` wording. Group chats only for the first cut stays valid;
   a channel body uses `is_public`, so the channel case needs its own live check or is
   declared unsupported.
2. Body: always send **both** `name` and `description` (repeat the unchanged one), plus `chat_id`,
   `version` (= `ChatInfo.Version`), `channel` and the current access flag (`public` for a group,
   `is_public` for a channel, from `ChatInfo.IsPublic`). Do not send a title-only or
   description-only body: omitted keys may reset the access flag or blank the other field; 3.2
   confirms the minimal accepted body live, with a counts-only check. The command carries which
   fields the user **changed**; every other field of the body is taken from the entry read at
   send time, never from the cache or from the form's initial values.
3. Tests of 3.1: replace "title only" / "description only" body cases by "unchanged field repeated
   from the entry"; add the access flag. Add the **stale-overwrite race**: a title-only edit whose
   first send is refused as a version conflict, while the fresh entry has a different description
   and access flag; the retry must carry the user's new title and the fresh description, access
   flag and version, never the stale ones. (The web client repeats `{...body, version}` with the
   stale unchanged fields, which silently overwrites the other writer's change; not copied.)
4. Conflict: one retry on a version conflict. The retry **rebuilds the whole body from a fresh
   chat-list entry** (version, unchanged name/description, access flag) and re-applies only the
   fields the user changed; swapping `version` alone is wrong. The fresh read is the chat-list
   read (in the allowlist), not `get_chats_info`. If the user's changed field no longer differs
   from the fresh entry, the retry is skipped as done. Keep the error code unknown until 3.2 and
   do not match on a guessed code.
5. Rights: add a rights read to 3.1 (`MyRole.Rights` bit `change` = 4) and use it for the
   settings button; the `MyRole.Role` check alone is a weaker proxy. Gate in the UI and keep
   the server refusal as the second line.
6. `manage.rs`: `set_chat_info` joins `MANAGE_METHODS` and leaves the deferred list; `leave` does
   not (task 0.5 / R5). Push: add `chat_info_changed` to the StateSync decode decision of 2.2 (same
   push family as `user_bucket` in `research-mute.md`).
7. Out of scope and left deferred: avatar upload (`avatar_id`, `key`), alias, access flag
   changes.

## R-write: the live edit through the probe (3.2)

Date 2026-12-30, in a throwaway group made for this (the account is its admin, the second member is
the user's own second account); the write guard was set to exactly this group.

- Five writes, five accepted: title and description, title only, description only, an empty
  description, the description again. A title-only edit kept the description and the other way round:
  the unchanged field is repeated from the entry read before the write.
- The body has no access flag. The reply is the chat: `chat_id`, `name`, `version`, `public`,
  `description` (absent when empty), `rights`, `role`, `roles`, `members`, `members_count`.
- The chat list read right after a write already had the new text and version in three cases of five
  and lagged behind in two. The app therefore reads the list once more after a pause when an accepted
  change is not shown yet (`research-mute.md` R7).
- No version conflict was seen; the retry on a conflict is covered by tests only.

## R-app: «Настройки» in the app (3.5)

Same date and group, the app in the VM with the same guard. The tile opened the dialog with the stored
title and description; a changed title, then a changed description were saved, one `set_chat_info`
request each (HTTP 200). The dialog closed, the chat row, the header and the panel showed the new
title, and the dialog opened again held both new texts, with «Сохранить» disabled.

### The web client's view (the arbiter of design D9)

Read by the agent in the web client, signed in to the same account (the user delegated the look). The
edited group was compared with a second group, created the same way and never edited: the new title and
description are shown, and the nine switches of the web settings (the public link and the eight member
rights) are the same in both groups. **Limit:** the public link was off in both, so this does not show
that an edit keeps a link that is on.

A group created by the probe carries no `OrganizationIds`; the web client lists it under «Внешние
чаты», not under the organisation.

The limit above was then removed, with the user's word: the public link of the edited group was
switched on in the web client, the probe changed the title only, and after a reload the web client
showed the new title, the old description and the link still on, with the same address. An edit without
the access flag keeps it. The link was switched off again.

## R-gate (3.6)

The app side of units E and L is one merge unit; its gate is in `research-leave.md` "R-gate".
