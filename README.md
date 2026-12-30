# Blazing Telesram

Blazing Telesram (БТ) is a native Rust + GPUI desktop client for Yandex Telemost / Messenger chats, styled after Telegram Desktop. It is not affiliated with Telegram or Yandex.

> **Risk:** there is no public API. The client speaks the unofficial protocol of the Telemost web client, using your Yandex session cookies. Yandex can change or block it at any time.

## Features

- Sign-in through the Yandex web page (two-factor and Yandex 360 steps included); the session is reused on later starts.
- Chat list in a Telegram Desktop style sidebar: avatars, previews, unread counters, pinned and muted markers, filter by name and kind, server search of chats, people and messages.
- History with reply quotes, forwarded-from lines, edited and deleted markers, image thumbnails and galleries with a viewer, file cards.
- Sending text and replies with delivery state, offline queue and per-chat drafts; edit and delete own messages; reactions and the list of who reacted.
- Voice messages played in the timeline, videos in the system player; files saved to `~/Downloads` only on request, with progress, cancel and retry.
- Live updates over the Xiva push channel with automatic reconnect; read markers and typing indicator.
- Offline cache: the last state of chats and history is visible without a network.
- Diagnostic log: terminal, in-app log window and JSON Lines files.

## Screenshots

Chat names, people's names, message texts and photo avatars are pixelated; the interface itself is untouched.

![Chat list and an open chat with video cards](docs/screenshots/chat-list.png)

![Voice message player](docs/screenshots/voice-message.png)

![Chat info panel with the member list](docs/screenshots/chat-info.png)

![Profile dialog](docs/screenshots/profile.png)

## Run

The app is built from source; there are no automatic builds or ready packages yet (see [TODO](#todo)). You need a Rust development environment: [rustup](https://rustup.rs). The toolchain version is pinned in `rust-toolchain.toml` and installed by the scripts.

| OS | Command | Status |
| --- | --- | --- |
| macOS | `./run-mac.sh` (needs the Xcode Command Line Tools; full Xcode is not required) | works |
| Linux | `./run-linux.sh` (needs system libraries and a Vulkan driver, installed by you; the script checks them first and prints the `apt` line) | builds, passes its tests and runs in an Ubuntu 24.04 aarch64 VM; not run on a real desktop |
| Windows | `.\run-windows.ps1` | compiled with `cargo xwin check`, **never run**: no Windows machine was available |

The Linux and Windows ports of the change `add-cross-platform-support` are described in [docs/platforms.md](docs/platforms.md): the prerequisites per OS, what was checked and what was not. On those systems sign-in opens a window of its own, and there is no unread badge on Linux.

Each script installs the pinned toolchain, sets `BT_RUNTIME_DIR` to `.runtime/` in the repository (git-ignored; session, cache, previews and logs live there) and starts the app in release mode. To run cargo directly, set the variable yourself; the app refuses to start without it:

```sh
BT_RUNTIME_DIR="$PWD/.runtime" cargo run --locked --release -p blazing-telesram
cargo test --locked --workspace
```

On macOS `./run-mac.sh` starts the app from an ad-hoc-signed application bundle (`scripts/bundle.sh`), which is what lets it show notifications of incoming messages; a plain `cargo run` shows the Dock badge only.

## Sign-in

On first start a window with the Yandex sign-in page opens. Sign in as on `telemost.yandex.ru`; the window closes once the session is verified. The session (cookies, account ids) is stored in `.runtime/session.json` with mode 0600, not in the Keychain. Sign out from the app deletes the session, the account cache and previews, but keeps the files you saved.

«Скачать» on a file saves it to `~/Downloads`, never overwrites an existing file and never downloads on its own.

`bt-probe` checks the stored session without the UI and never prints cookie values:

```sh
BT_RUNTIME_DIR="$PWD/.runtime" cargo run --locked -p yandex-proto --bin bt-probe -- me
```

Two more read-only commands inspect the profile and chat member endpoints; both print the parsed reply (`{:#?}`: guids, display names, roles, status text) on stdout, a header line goes to stderr; keep it out of commits and logs:

```sh
bt-probe whoami                                  # the signed-in account: UserInfo and UserStatusInfo
bt-probe members <chat>                          # get_chat_members, first page of 50 users of one chat id
```

`members` answers for group chats only: private chats, the self chat and (for the account it was recorded on) channels are refused with `no_permissions_for_this_chat_operation`. The client has no `get_group_members` call: it answers `bad_request` for every shape.

More read-only commands inspect the account's threads (the web client's «Треды»), so `BT_WRITE_ONLY_CHAT` does not apply. Except `thread-counters` (numbers and booleans) and `thread-rights` (booleans), they print key paths and value kinds only, never a value, a number or an id (a map key that is not a plain field name prints as `<key>`), with or without `--keys`, which is accepted and changes nothing:

```sh
bt-probe threads [--keys] [--min-ts <micros> | --since-newest | --after-newest] [--drop-parent] [--only-timestamps] [--drop-payload] [--limit <n>]   # every thread chat entry of the account; --since-newest / --after-newest read again from the newest LastTsMcs (or one past it; counts only); --only-timestamps and --drop-payload add the web client's resync filter keys; --limit <n> sends Limit n instead of 0 and compares the answer with the default one (counts only)
bt-probe thread-parents <id>...                                # the parent messages of the listed threads
bt-probe thread-history <id> | --thread <n> [--before <micros> | --next-page | --to-end] [--limit <n>] [--keys]   # one history page of a thread (its id is the chat id; --thread takes a list position, --next-page reads the second page, --to-end pages until an empty one; counts and booleans only)
bt-probe thread-derived refused|no-thread <n>                  # one read of a thread id derived inside the command (never printed)
bt-probe thread-counters <thread>                              # replies, read position, unread and mute of a thread, the read position and unread of its parent chat, and the 14 newest rows as chat-counters prints them; numbers and booleans only
bt-probe thread-rights                                         # the account's rights in the first 3 listed threads and one unlisted one it finds itself: the list's mask against get_chats_info, booleans and key paths only
```

The output is `entries=<n>` and one `path<TAB>kinds` line per key path of the reply.

One more read-only command inspects the account's settings buckets (saved statuses, preferences and others); it is one registry `get_buckets` read, so `BT_WRITE_ONLY_CHAT` does not apply, and it prints counts, bucket names, key paths and value kinds only, never a value (no status text, emoji or id; only `custom_user_statuses` and `preferences` get their key paths, any other bucket is named and nothing more); `--keys` is accepted and changes nothing:

```sh
bt-probe buckets [--keys]                        # get_buckets: the number of buckets, their names, the saved statuses' count and key paths
```

`status-watch` reads the status the account's own guid has on the wire, and it is read-only (a socket `subscribe` to the statuses of that one guid, body type `USER_STATUS`; `BT_WRITE_ONLY_CHAT` does not apply, nothing is written). It keeps the connection for `--seconds <n>` (1 to 3600, default 30) and subscribes again every 50 s, because a subscription lives 60 s. Per subscription it prints `subscribe <k> entries=<n>` and one `status own=<bool> availability=<default|away|busy|dnd> notifications=<on|off> duration=<bool> custom=<bool> set-at=<bool>` line per entry: kinds and booleans only, never a guid, status text, emoji or time. It prints no push: a status push is not decoded yet, so the transport drops it (the push socket's debug log names it as ignored).

```sh
bt-probe status-watch [--seconds <n>]            # subscribes to the own status and prints it as kinds and booleans
```

`bt-probe common-chats <guid>` reads the chats shared with one person. It sends only `common_with` to the registry's `get_chats_info`, without a limit or other filters. It reports the returned and usable row counts, chat kinds inferred from IDs, field shapes and counts, and any recognised pagination counts and flags. It prints no IDs, titles, avatars or server error text. This read does not require `BT_WRITE_ONLY_CHAT`.

`presence` reads whether one person is online, and it is read-only (a socket `subscribe` to the presence of that one person, body type `HEARTBEAT`; `BT_WRITE_ONLY_CHAT` does not apply, nothing is written, and the client has no way to send a heartbeat of its own). Name the person by guid or with `--partner <private chat id>` (the partner of the private chat `<partner>_<own>`, so no guid is typed or printed). It subscribes once and prints `subscribe <k> presence=<online|last-seen|unknown>` and one `path<TAB>kinds` line per key path of the reply: the word and the shape, never a guid, name or time. `--seconds <n>` (1 to 3600) keeps the connection and subscribes again every 50 s, because a subscription lives 60 s. A heartbeat from that person prints `push presence=online` without the sender or time. A server refusal prints `subscribe <k> refused: <status>` and the run goes on.

```sh
bt-probe presence <guid> [--seconds <n>]         # subscribes to one person's presence and prints the word and the reply's key paths
bt-probe presence --partner <private chat id>    # the same for the partner of a private chat
```

`call-entries` counts the call and meeting entries of the account's history, for the research of `add-call-events`; it is read-only (socket `history` reads, so `BT_WRITE_ONLY_CHAT` does not apply, nothing is written) and prints counts, key paths, value kinds and enum words only, never an id, name, time or text. It reads the newest history page of the first `<n>` chats of the list (`--chats <n>`, at least 1; default every chat) and, for the four system bodies `CallInfo`, `MeetingStartedMessage`, `MeetingEndedMessage` and `PersonalMeetingEndedMessage`, prints `call-entries chats=<n> unreadable=<n> messages=<n>`, then per body kind `<kind> entries=<n> chats=<n>`, `<kind> author own=<n> other=<n> none=<n>` (whether the row's sender is the signed-in account, another person or absent: what decides a call's direction), one `<kind><TAB><path><TAB><k>/<n><TAB><kinds>` line per key path (present in `k` of the `n` entries; a map key that is not a plain field name prints as `<key>`), `<kind> Reason|Status|CallType: <word>=<n> ...` per enum field (a word is `absent`, `number:<0 to 99>` or `string:<ENUM_NAME>`, anything else `<other>`: whether the server writes the enums as numbers or names) and, for `MeetingStartedMessage`, `unmatched=<n> of <m> no-id=<k>` (the started entries whose `MeetingId` has no `MeetingEndedMessage` with the same id and a later time in the same page (the times are compared inside the command and never printed), and those without an id).

```sh
bt-probe call-entries [--chats <n>]              # counts, key paths and enum words of the call and meeting entries
```

`meeting-info` reads how the account's chat list carries a running meeting, for the research of `add-join-meeting-link`; it is read-only (one chat list read, so `BT_WRITE_ONLY_CHAT` does not apply, nothing is written) and prints counts, key paths, value kinds, enum words and the shape of the meeting id only, never an id, name, link, time or text, and no connection banner. It prints `meeting-info entries=<n> with-meeting=<m> infos=<k>` (the chat entries, those that carry a `MeetingInfo` key anywhere in them, and the values found), `found at: <path>=<n> ...` (where the key sits in the entry), `kind with-meeting: Private=<n> Group=<n> Channel=<n>`, one `<path><TAB><k>/<infos><TAB><kinds>` line per key path of the `MeetingInfo` values, `Status: <word>=<n> ...` (`absent`, `number:<0 to 99>` or `string:<ENUM_NAME>`: whether the server writes the status as a number or a name), `Status/ParticipantsCount: <word>/<class>=<n> ...` (the class `absent`, `zero`, `positive` or `<other>`), `MeetingId shape: <class>/<length>=<n> ...` (the class `digits`, `word`, `url-j-digits:<common|legal|other>` for exactly `https://<host>/j/<digits>` with the host `telemost.yandex.ru`, `telemost.360.yandex.ru` or another, `url-other`, `other`, `empty`, `absent` or `not-string:<kind>`; the length in characters) and `ChatId equals the entry's id: <n> of <infos>`.

```sh
bt-probe meeting-info                            # counts, key paths, status words and the id's shape of the chat entries' MeetingInfo
```

`search-chat` searches the messages of one chat, for the research of `add-chat-content-lists`; it is read-only (one registry `search` with the chat id on the bare cookie, so `BT_WRITE_ONLY_CHAT` does not apply, nothing is written) and prints counts and booleans only, never an id, name, time, text or the query. The query may be empty; `--important` adds the importance filter (`messages_filter.is_important`). It asks for the first page of 100 and prints `search-chat items=<n> hits=<n> foreign=<n> skipped=<n> limit=<n> full=<bool>` (the reply's items, those of the asked chat, those of another chat that are dropped, those without an address, the asked limit, whether the reply is full), `search-chat envelope total=<n> limit=<n> page=<n> pages=<n>`, `search-chat order newest-first=<true|false|unknown>` and `search-chat bodies text=<n> other=<n>`. A refusal prints the server's error code and nothing else. Stderr is private too: the log of this command stops at `debug` whatever `BT_LOG` says, because the registry logs a whole reply body at `trace` (`BT_LOG=yandex_proto::registry=trace` has no effect here); a sanitised fixture of a live reply has to come from another route than this command's output.

```sh
bt-probe search-chat <chat> <query> [--important]   # counts and booleans of one in-chat search
```

`media` reads one page of a chat's content list, for the research of `add-chat-content-lists`: `files`, `links`, `media` (pictures) or `important`. It is read-only (one registry `get_media_messages` with the chat id on the bare cookie, so `BT_WRITE_ONLY_CHAT` does not apply, nothing is written) and prints counts, key paths, value kinds and yes/no words only, never an id, name, address, time or text: the rows, items, other-chat and skipped counts, the reply's `has_prev`/`has_next` (true, false or absent), whether the rows run oldest first, whether `metadata` is parallel to `messages`, what the items hold, then the reply's key paths. The first page is the newest (pivot now minus one) with `--limit <n>` rows (default 40); `--next-page` reads a second page at the pivot of the first page's oldest row minus one and says whether it holds older rows only. Its log stops at `debug` whatever `BT_LOG` says.

```sh
bt-probe media <chat> files|links|media|important [--limit <n>] [--next-page]   # counts and words of one content-list page
```

One command changes the real account outside the self chat: `bt-probe create-private <guid> --confirm-create` opens (creating it when missing) the private chat with that user, through the CSRF-guarded `create_private_chat` call, once and never retried. Without `--confirm-create` it prints the target and exits with code 2 without any request. Exit codes: 0 created (the chat id is printed when the reply names one), 1 not sent or rejected (nothing was created), 3 outcome unknown (the chat may exist: check the web client before repeating). The raw reply is logged only at `BT_LOG=yandex_proto::registry=trace`; share it with care.

```sh
bt-probe create-private <guid>                   # refuses: prints the target, sends nothing
bt-probe create-private <guid> --confirm-create  # sends the one request
bt-probe create-chat <title> <guid>...                   # refuses: prints title and participants, sends nothing
bt-probe create-chat <title> <guid>... --confirm-create  # sends the one request
bt-probe create-channel <title>                         # refuses: prints the payload values, sends nothing
bt-probe create-channel <title> --confirm-create        # sends the one request (BT_WRITE_ONLY_CHAT must be unset)
```

`create-chat` creates a group chat through the CSRF-guarded `create_chat` call with the payload the web client's own wizard sends (description empty, not a channel, `is_public: true`, your own guid not listed); that payload was read from the web client's code and has not been confirmed against the server yet. Same rules as `create-private`: once, never retried, no request without `--confirm-create`, the same exit codes; the title must be non-blank and at most 250 characters and at least one distinct guid is required. Participants the server could not add are printed by code; the group exists anyway.

`create-channel` creates a channel through the same `create_chat` call with the group's payload and `channel: true`: no participants, description empty, `is_public: true` (a public channel), the values the web client's own wizard sends; the payload was read from the web client's code and has not been confirmed against the server yet. Same rules as `create-private`: once, never retried, no request without `--confirm-create` (without it the probe prints the title and the values and exits with code 2), the same exit codes; the title must be non-blank and at most 250 characters and nothing may follow it except `--confirm-create` (no participant). The channel stays on the account: the user removes or leaves it in the web client. Run it only with the owner's approval of the title.

`status-set` changes the account's own status, which its colleagues see, through a socket `push` of the `UserStatus` variant (the frame the web client builds). `<availability>` is `default` (the plain «В сети»), `away`, `busy` or `dnd` («Не беспокоить», which also turns notifications off); `--minutes <n>` ends the status after n minutes (at least 1), `--until-midnight` at the next local midnight by the local UTC offset of now (read from `date +%z`; across a clock change the end can be an hour off), neither means no end. There is no text or emoji option. It sends once and never retries; without `--confirm-status` it prints what it would send and exits with code 2 without any request. With `--confirm-status` the `BT_WRITE_ONLY_CHAT` guard runs first: set to any value, even an id that matches no chat, it refuses the change with exit code 2 and no connection, because a status has no chat that could match it. The acknowledgement is read by the probe itself (the web client takes an absent `Status` and `9` for success, which the shared write parser refuses) and printed as one line of closed words, `ack status=<absent|1|8|9|other> message-info=<true|false> timestamp-mcs=<true|false>`, never a value from the reply; only `other` exits with code 1.

```sh
bt-probe status-set <availability> [--minutes <n> | --until-midnight]                   # refuses: prints what it would send, sends nothing
bt-probe status-set <availability> [--minutes <n> | --until-midnight] --confirm-status  # sends the one request (BT_WRITE_ONLY_CHAT must be unset)
```

`mute <chat> on|off` turns the sound of one chat off (`off`: the chat is muted) or on (`on`: unmuted) on the real account. It reads the account's `chat_mutings` bucket (`get_buckets`), then sends one CSRF-guarded `set_bucket` for that bucket only, carrying that chat's key alone, the version just read and the chat's own `mute_mentions` (`false` for a chat with no entry), once and never retried, not even after a version conflict (`object_version_is_mismatch`: it exits with code 1 and the web client's mute is untouched). Without `--confirm-write` it prints what it would do and exits with code 2 without any connection; nothing may follow the chat and the word except `--confirm-write`. With `--confirm-write` the `BT_WRITE_ONLY_CHAT` guard runs first (unset lifts it; set, it must name `<chat>`). It reads the bucket again afterwards and prints counts and booleans only: the number of keys, whether the chat has an entry, its `mute` and `mute_mentions`, whether the reply carries the record, whether the version advanced and whether keys were dropped, plus the key paths of the reply's top level; never an id, a key or a value. Exit codes: 0 sent, 1 not sent or rejected (nothing was changed), 3 outcome of the write unknown (check the web client before repeating), 4 the server accepted the write but reading the bucket again failed, so the new state is not confirmed (check the web client; the write is not repeated).

```sh
bt-probe mute <chat> off                  # refuses: prints what it would do, sends nothing
bt-probe mute <chat> off --confirm-write  # mutes the chat: one read, one set_bucket, one read
bt-probe mute <chat> on --confirm-write   # unmutes it again
```

`thread-join <thread>` and `thread-leave <thread>` subscribe the account to one thread or unsubscribe it (registry `join_to_thread` / `leave_thread`, CSRF-guarded, once and never retried). Without `--confirm-write` they print what they would do and exit with code 2 without any connection; with it they still need `BT_WRITE_ONLY_CHAT` set to exactly that thread id. They print the account's rights in the thread after the change as booleans, never an id. Exit codes: 0 accepted, 1 nothing was changed, 3 outcome unknown.

```sh
bt-probe thread-join <thread> --confirm-write
bt-probe thread-leave <thread> --confirm-write
```

`edit-chat <chat>` changes the title and/or the description of one group, for everyone in it. It reads the chat list, then sends one registry `set_chat_info` (CSRF-guarded, once and never retried, even after a version conflict) with the text given and with the other text and the version as that read returned them. At least one of `--title` (non-blank, up to 250 characters) and `--description` (up to 500 characters; an empty one clears the description) is needed. Without `--confirm-write` it prints what it would do and exits with code 2 without any connection; with it it still needs `BT_WRITE_ONLY_CHAT` set to exactly that chat id. Nothing is sent to a private chat, a channel or a thread, without the right to change the chat, or when the texts are already the current ones. It reads the list again afterwards and prints the reply's top-level key paths and booleans, never an id or a text; the title and the description you type may stay in the shell history. Exit codes: 0 accepted (or nothing to change), 1 nothing was changed, 3 outcome unknown, 4 accepted but not confirmed by the read afterwards.

```sh
bt-probe edit-chat <chat> [--title <text>] [--description <text>] --confirm-write
```

`leave <chat>` takes the account out of one group or channel. It reads the chat list, then sends one registry `leave` (CSRF-guarded, once and never retried) with the version that read returned; the probe cannot undo it. Without `--confirm-leave` it prints what it would do and exits with code 2 without any connection; with it it still needs `BT_WRITE_ONLY_CHAT` set to exactly that chat id. Nothing is sent to a thread, or when the entry is missing or does not give the right to leave (no private chat does). It prints the account's rights after the change as booleans, the reply's top-level key paths and whether the list read again afterwards still holds the chat, never an id. Exit codes as for `edit-chat`.

```sh
bt-probe leave <chat> --confirm-leave
```

`saved-status-set` edits the real account's saved statuses, not the current status. Use only with explicit approval for the entry and both writes. `add` appends a new entry (notifications on, one emoji, nonblank text up to 75 characters) to the list just read, refusing duplicates or a sixth entry. `remove` requires the version printed after `add` and the same last entry. Each command reads the complete list, sends one conditional `set_bucket` for `custom_user_statuses`, then checks the result by reading it back. A version conflict drops the edit and refreshes without retrying (exit 1); an uncertain outcome or unconfirmed read-back means check the list before repeating (exit 3). Without `--confirm-bucket` or with `BT_WRITE_ONLY_CHAT` set, it exits 2 before connecting. The probe never prints or logs the text or emoji, but command arguments may appear in shell history and process listings.

```sh
bt-probe saved-status-set add <emoji> <text> --confirm-bucket
bt-probe saved-status-set remove <version> <emoji> <text> --confirm-bucket
```

Every `bt-probe` command that writes (`send-self`, `edit-self`, `delete-self`, `react-self`, `typing-self`, `seen`, `delete`, `typing`, `create-private`, `create-chat`, `create-channel`, `status-set`, `saved-status-set`, `mute`, `send-reply`, `send-to`, `edit-in`, `react-in`, `thread-join`, `thread-leave`, `edit-chat`, `leave`) obeys `BT_WRITE_ONLY_CHAT` like the app: set, it limits writes to the chat it names; a write to another chat, a set but empty value, any creation (a new chat is never the named one; so `create-channel --confirm-create` is refused whenever the variable is set, even to an id that matches no chat) and any status change (it names no chat) are refused on stderr with exit code 2 before the probe connects or sends anything. A refusal names neither the chat asked for nor the one the variable limits to (nor does the refusal of `--chat <other chat>` by the `*-self` commands): stderr is logged. The writes to a named chat or thread (`send-reply`, `send-to`, `edit-in`, `react-in`, `delete`, `seen`, `thread-join`, `thread-leave`, `edit-chat`, `leave`) are stricter: they are also refused when the variable is not set.

`send-to <chat> <text>` sends a text without a reply, `edit-in <chat> <micros> <text>` rewrites the account's own text message (its reply and importance stay; any other content is refused, because the edit would drop it), `react-in <chat> <micros> <code|remove>` sets or removes the account's own reaction. `<chat>` may be a thread id, here and in `delete`, `seen` and `listen --watch <chat>`, which prints the pushes of a watched chat.

`seen <chat> <micros> --seq <n>` reports the message with that timestamp and its own sequence number (both from one `history` row) as read; without `--seq` it prints the usage and exits 2, because a timestamp-only marker moves nothing on the server. `delete <chat> <micros>` removes one message (it cleans up disposable test messages). `chat-counters <chat>` is a read: it prints `unread`, the numeric and boolean keys of the chat's list entry and of its `ChatInfo` / `PrivateChatInfo` object, and the 14 newest history rows as `msg<TAB>timestamp<TAB>seq<TAB>kind`; no title, id or text.

## Diagnostics

The app logs to three places at once: the terminal (stderr), the log window (⌘⇧L or the 🐞 button next to search; «Копировать» copies it) and a JSON Lines file `.runtime/logs/<UTC time>-<pid>.jsonl`, one object per record, written as it happens. The ten newest files are kept.

`BT_LOG` selects what is logged, in [`tracing-subscriber` `EnvFilter`](https://docs.rs/tracing-subscriber/0.3.23/tracing_subscriber/filter/struct.EnvFilter.html) syntax; the default is `info`. An invalid value stops the app at startup.

```sh
BT_LOG=debug ./run-mac.sh                               # every HTTP and socket request with status and timing
BT_LOG=info,yandex_proto::xiva=trace ./run-mac.sh       # plus raw Xiva frames, including message text
jq -c 'select(.level != "DEBUG")' "$(ls -t .runtime/logs/*.jsonl | head -1)"   # read the running app's log
```

No level logs cookie values, tokens or URL query strings; `trace` does log message text, so share trace logs with care. `bt-probe` uses the same `BT_LOG` and writes its log to stderr only, e.g. `BT_LOG=yandex_proto::xiva=trace bt-probe listen --watch <chat>` shows the raw frames; `--watch` adds the per-chat subscription the app makes for the open chat.

## TODO

- Automatic builds (CI) and ready-to-install packages for macOS, Windows and Linux.

## License

Original code is MIT. See [THIRD_PARTY.md](THIRD_PARTY.md) for the separately licensed GPUI input example and the patched dependency copies in `vendor/`.
