# Research: the web client's chat panel and person card against this app

Written with the three proposals `restructure-chat-info-panel` (CIP), `add-chat-content-lists` (CCL) and `add-user-card-actions` (UCA) on 2026-11-30. This file is the shared gap table (R1) and the static reading of the public web client (R2); CCL and UCA cite it instead of repeating it. If this change is archived first, the file moves with it to `openspec/changes/archive/<date>-restructure-chat-info-panel/research.md`.

Source of the two screens: two screenshots of the official web client that the user showed on 2026-11-30 (a group chat panel «Информация о чате», and a person card «Пользователь»). **No name, e-mail, avatar or text from the screenshots is recorded here or anywhere in the repository**; the table names only the controls and their labels.

## R1. Gap table

Status: **present**, **partial** (what differs), **missing**, **planned** (where). "Code" is the repository at `main` `68a431f`. `#N` is a GitHub issue of this repository (`gh issue list`, all open on 2026-11-30).

### Screen 1: «Информация о чате» (a group chat)

| # | Element | Status | Evidence in this repository | Planned in |
|---|---------|--------|-----------------------------|------------|
| 1 | Title bar «Информация о чате» and a close button | **partial**: a right-hand column of 320 px (`info_panel.rs:16`, `264-273`), not a titled modal; its header shows the chat's title and a kind line («Группа», `:182-186`, `:290-296`); a close «✕» exists (`:298-312`) | CIP D1: the column stays (a modal over a chat that the user is reading would hide the timeline; the user's screenshots do not ask for a modal) |
| 2 | Chat avatar (square, initials on a colour) | **missing** in the panel: the header has no avatar (`info_panel.rs:274-297`); `ChatSummary.avatar` exists (`model.rs:82`) and the `avatar` widget is used for member rows (`info_panel.rs:11`, `:162`) | CIP 1.1 |
| 3 | Chat title, large | **present** (`info_panel.rs:181`, `:290-295`), smaller than the web client's | CIP 1.1 (size follows the avatar row) |
| 4 | «Звук» (mute or unmute the chat) | **missing**. The mute flag is read (`ChatSummary.muted`, `model.rs:85`; the list shows «🔇», `desktop.rs:1549`, `:1595`) but nothing writes it: the closed write set is `push` with four `ClientMessage` variants (`write.rs:22-25`); spec `chat-members` «Viewing changes nothing» forbids it | **not planned** (#71 only observes pushes; #49 is app settings) → **CIP unit S** |
| 5 | «Настройки» (chat settings) | **missing**; the web client shows it only when the chat's rights allow (R2.4). The spec forbids any chat-info request (`chat-members` «Viewing changes nothing», `spec.md:124-125`) | **not planned** (#64 is members, roles, leave, invite; #49 is the app's own settings) → **CIP unit E** |
| 6 | «Выйти» (leave the chat) | **missing**; `leave` is outside every allowlist | **#64** (first slice named «Покинуть чат») → **CIP unit L** takes that slice |
| 7 | «Участники N ›» (a row with the count, opens the list) | **partial**: the list is the panel itself; the count is the line over it (`info_panel.rs:228-239`, `count_text` `:49-56`), counted from the loaded pages and flagged as partial when the bound is hit; no row and no list sub-view | CIP 1.1, 1.2 (unit P) |
| 8 | «Поиск в чате ›» | **missing**: search is global only (`ReadRequest::Search` has no chat scope, `request.rs:63-68`; `search.rs` knows no `chat_id` in the request) | **#35** (an issue, no change) → **CCL unit S** takes it |
| 9 | «Медиа, файлы и ссылки ›» | **missing**: the media browser (`get_media_messages`) is not implemented and not on the read allowlist (`request.rs:20-29`) | **#36** (research of `get_media_messages`), **#44** (media tab in the panel) → **CCL unit M** takes both |
| 10 | «Важные сообщения ›» | **missing**: the «⚡» marker is shown (spec `message-importance`) but there is no list and no filter | **not planned** (#62 writes the flag, #63 lists pins). R2.3 (corrected by 0.7): the web client builds the list with `get_media_messages` and `types: ["important"]`, not with `search` → **CCL unit I**, on unit M's request |

### Screen 2: «Пользователь» (the card of a colleague)

| # | Element | Status | Evidence in this repository | Planned in |
|---|---------|--------|-----------------------------|------------|
| 11 | Title bar «Пользователь», scrolling body | **partial**: a 380 px modal without a title bar (`user_card.rs:232-251`); the body does not scroll, so it cannot grow | UCA 1.1 |
| 12 | Avatar with an online dot | **partial**: the avatar is shown (`user_card.rs:139-146`, 96 px); no dot. Spec `user-card` «What the card never shows» forbids presence (`spec.md:91-92`) | **#43** (research of the per-person `subscribe`; an issue, no change) → **UCA unit R** |
| 13 | Name | **present** (`user_card.rs:147-155`) | |
| 14 | «В сети» (presence line) | **missing** (same as 12); R2 of the archived `add-user-profile-card` found no source in `get_users_data` | **#43** → **UCA unit R** |
| 15 | «Чат» button | **present as «Написать»** (`user_card.rs:266-275`, spec `user-card` «Write to the person», `spec.md:174-195`); the label differs and the card has it only after the details have loaded | UCA open question O5 (the label) |
| 16 | «Звонок» and «Видео» buttons | **missing**: no call code, no meeting request anywhere | **#48** (an issue, «Telemost calls and meetings»; no change, no task) → **UCA unit K** (research first) |
| 17 | «Ещё» (overflow menu) | **missing**; R2.2 lists what the web client puts into it: report, block or unblock, clear history, hide the chat (and, in other layouts, «Звук»). Every item is a write | **not planned** → **UCA unit K** tasks 5.4 (static research of each item) and 5.5 (decision) decide which, if any, are in scope |
| 18 | «Медиа, файлы и ссылки ›» (of the person) | **missing** | #36, #44 → **CCL**, entry from the card in **UCA 4.1** |
| 19 | «Важные сообщения ›» (of the person) | **missing** | → **CCL unit I**, entry from the card in **UCA 4.1** |
| 20 | E-mail row, copyable | **present**: a labelled line and «Копировать почту» (`user_card.rs:217-225`); the web client shows every `email` contact as its own row and one `default` only here | |
| 21 | «Должность» | **present** (`user_card.rs:211-213`) | |
| 22 | «Подразделение» | **present as «Отдел»** (`user_card.rs:214-216`; the archived design D2 chose «Отдел»); the web client's label is «Подразделение» | UCA open question O2 |
| 23 | «Общие чаты N» and the list | **missing**: `get_chats_info` with `common_with` is outside the allowlist (archived `add-user-profile-card/research-r2.md` §2, §4) | **#44** → **UCA unit G** |

Not asked for by the screenshots and left alone: the card's «Ник» line, «Копировать ID» and the deleted-account line exist here and have no counterpart on the screens.

## R2. What the public web client does (static)

Method as in the archived `add-user-profile-card` R2 and `add-chat-members-and-creation` 1.2: anonymous GET of `https://yandex.ru/chat/` on 2026-11-30 (build **3.7.5**, `yastatic.net/s3/chat-static/telemessenger/_/3.7.5/web/`), then the static files `app.js`, `info-panel.chunk.js`, `calls.chunk.js`, `lang-ru.chunk.js`. No cookie, no account, nothing called; the scratch copy was deleted. No code is reproduced: names of wire methods and keys, i18n keys and module roles only. Module ids and export names are specific to this build and only help to find the place again.

**R2.1 Where the buttons come from.** The chat panel and the person card are built by `info-panel.chunk.js`. The person card's action row is an array with ids `send-message` (label «Чат»), `voice-call` («Позвонить»; i18n `chat.audio_call`) and `video-call` («Видео», expanded «Видеозвонок»); the two call ids are hidden for a bot, disabled for a deleted account. The chat card's action row has `settings` (only when the chat view model says `canOpenSettings`) plus the `notifications` toggle (i18n «Без звука» / «Звук», expanded «Выключить звук» / «Включить звук», debounced by 300 ms) and a leave action; the rows below are «Участники», «Медиа, файлы и ссылки» (`chat-info-assets-browser`), «Важные сообщения» (`chat-info-important`), and for a chat «Поиск в чате» (the i18n keys `search_chat`, `search_in_chat`).

**R2.2 «Ещё».** The overflow menu of the person card is built by one function that adds, in this order: **report** (i18n `chat.report.report`, «Сообщить…»), **block / unblock** the person, **clear history**, **leave** (a chat card), **hide chat** (`chat.menu.hide`). For a person the buttons are report, block, clear history, hide chat; the `notifications` toggle moves into the menu when the row is too long. All of them mutate server state; none is a read. Their request names were **not** traced (not determined).

**R2.3 What the lists call** (corrected by CIP 0.7, 2026-12-01: the first text of this paragraph said that «Важные сообщения» is `search` with the importance filter; `add-chat-content-lists/research-search.md` «Finding that changes unit I» and `research-media.md` read the same build 3.7.5 again and found the list's own request). `app.js` has one chat-search thunk for the three tabs of the in-chat search: **messages** = registry `search` with `entities: ["messages"]`, `limit: 100`, the chat id, an optional invite hash and an optional filter object (`sender`, `after`, `before`, `is_important: true`); **files** and **links** = registry `get_media_messages` with the chat id, a pivot timestamp (now in microseconds, minus one), `prev_num: 100`, `next_num: 0`, `types: ["file"]` or `["link"]`, an optional query, and for links a `link_options` object (favicon size, `multiple_links`, `filter_links`). A separate hook pages media the same way with `types` chosen by the caller and `size` as the page. **«Важные сообщения» is not `search`**: the panel's list (`ui.chunk.js`, container `ImportantListContainer`, hook `useImportantMessages`) is registry `get_media_messages` with `types: ["important"]`, `prev: 40`, `next: 0`, a pivot, no query and no filter, paged by the reply's `info.has_prev`; the `is_important` filter above is only the importance switch of the in-chat **search**. So the in-chat search needs a **chat-scoped, filtered variant of a method that is already on the read allowlist** (`search`); the media browser and the important list both need `get_media_messages`, which is not. Which of these the server honours for this account was **not** tried here (the live reads belong to `add-chat-content-lists`).

**R2.4 What each write is.**
- Mute: the toggle lives in the chat view model's `onMuteChange`; the request that carries it was **not found** by name in `app.js` (no `update_*` or `*mute*` registry request exists; the notification field `NotificationBehaviour` of `ClientMessage` is the per-message sound and is not the chat's mute). Not determined → CIP task 0.2.
- Leave: registry **`leave { chat_id, version }`**; on HTTP 409 the client re-reads the chat (`get_chats_info`) and repeats `leave` with the fresh body. The action is disabled when the rights say the account cannot leave (`canLeaveChat`) and for a channel it is worded «Отписаться».
- Chat settings: the page's own config names `chatAvatarUploadUrl` (`…/change_chat_avatar/{chatId}`, an HTTP upload), `maxChatTitle` 250 and `maxChatDescription` 500; the edit dialog is titled «Редактировать информацию о чате» with «Название», «Описание» and the avatar. `update_chat_settings { chat_id, member_rights, version }` also exists (member rights, not the title). The registry request that saves a title or a description was **not found by name** → CIP task 0.4. `update_chat` is in this repository's list of forbidden names (`request.rs:429`).
- Common groups: registry **`get_chats_info { common_with: guid }`**, no CSRF, a read by name only (confirmed again; nothing was called). Behind the page flag `enableCommonGroupChats`, which is on.

**R2.5 Calls.** A call is not a chat message: the web client calls registry **`create_meeting { chat_id, supported_features }`** (a write: it creates a meeting on the server), then for a 1:1 call a **ringing** exchange (`notify_ringing` / `end_ringing`, reasons ACCEPTED, DECLINED, ALREADY_ON_THIS_MEETING, TIMEOUT, BUSY), then connects media in the browser: `calls.chunk.js` and `app.js` build an `RTCPeerConnection`, `getUserMedia` and `getDisplayMedia`, with the Telemost client library (feature flags `calls`, `enableTelemostGroupCalls`, `enableTouchCalls`, `enableGoloom`). Timeline entries for calls exist as message kinds (i18n `…incoming_audio`, `…missed`, `…outgoing_video`, `…success`, cancelled / declined / failed). **What this means for a Rust + GPUI client:** the signalling is registry and socket calls (reachable), but the media is WebRTC with the vendor's own client library; this repository has no WebRTC stack, no capture device code and no permission handling on any platform. Feasibility of anything beyond «show call events in the timeline» and «open the meeting link in the browser» is **not determined** and is the subject of UCA unit K, tasks 5.1 and 5.2.

**R2.6 Page flags that matter.** `enableCommonGroupChats`, `enableMemberRights`, `enableMarkUnread`, `enableOrbitaContactCard`, `importantMessages`, `enableUserStatuses` are on; `chatAvatarUploadUrl`, `maxChatTitle` and `maxChatDescription` are in the page config. A flag being on in an anonymous page says nothing about the signed-in account's own rights.

## R3. What this means for the grouping

- Rows 2, 3, 7 need no protocol work and no research (CIP unit P).
- Rows 4, 5, 6 are writes on the account: each needs its request fixed by research, a confirmation where destructive (6), and a live check with the user's approval (CIP units S, L, E). The spec's «viewing changes nothing» sentence must be narrowed in the same change.
- Row 8 is a read that reuses `search`; rows 9, 10, 18, 19 need one new read method, `get_media_messages` (CCL; row 10 with `types: ["important"]`, R2.3).
- Rows 12, 14, 23 are reads outside the present allowlist (UCA units R, G); rows 16, 17 are writes and a media stack (UCA unit K, research only until it says otherwise).
- Rows 11, 15, 22 are layout and wording (UCA unit A).
