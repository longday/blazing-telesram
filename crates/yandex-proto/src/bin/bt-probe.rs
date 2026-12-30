//! Developer probe for the Yandex protocol layer. Reads, plus a few writes that act on the
//! account's self chat only (send, edit, delete, typing, and `react-self`, which sets, replaces or
//! removes the account's own reaction on a self-chat message); never prints cookie values.
//! `listen` prints reaction pushes through `Debug` like every other push and `history` lists the
//! reactions of a message after its text. `download` saves one file, image or voice message
//! of any chat into a local directory (never overwriting) and prints host and path of the
//! request, never its query. `reactors` lists who reacted to one message (a read, covered by no
//! write guard). `create-private`, `create-chat` and `create-channel` are the commands that change
//! the account outside the self chat, and they send nothing without `--confirm-create`.
//! `threads`, `thread-parents`, `thread-history` and `thread-derived` are reads (socket `history`,
//! so no write guard applies); they print key paths, value kinds, counts and yes/no words only,
//! never a value or an id: what a later read needs (the newest `LastTsMcs`, a thread, the oldest
//! message time of a page) is chained inside the command.
//! `thread-rights` is a read too (the thread list, history pages and registry `get_chats_info`):
//! it compares what the two sources say of the account's rights in a few threads it picks itself,
//! as booleans and key paths, and its log stops at `debug` like that of `search-chat`.
//! `thread-counters` is a read too: the counters of one thread and its parent chat and the
//! thread's newest rows, numbers and booleans only.
//! `buckets` is a read too (registry `get_buckets`, no write guard) and prints counts, bucket
//! names, key paths and value kinds only, never a value.
//! `search-chat` is a read too (registry `search` of the messages of one chat, no write guard) and
//! prints counts and booleans only, never an id, name, time, text or the query. Its log stops at
//! `debug` whatever `BT_LOG` says: the registry logs a whole reply body at `trace`.
//! `media` is a read too (registry `get_media_messages`, no write guard) and prints counts, key
//! paths, value kinds and yes/no words only, never an id, name, address, time or text; its log
//! stops at `debug` like that of `search-chat`.
//! `status-set` changes the account's own status, which its colleagues see: it sends nothing
//! without `--confirm-status`, and `BT_WRITE_ONLY_CHAT` set to any value refuses it (a status has
//! no chat that could match the variable).
//! `mute` turns the sound of one chat off or on in the account's `chat_mutings` bucket (a read of
//! `get_buckets`, then one `set_bucket` with that chat's key only): it sends nothing without
//! `--confirm-write`, obeys `BT_WRITE_ONLY_CHAT` for the chat it names, and prints counts and
//! booleans only, never an id, a key or a value.
//! `edit-chat` changes the title and/or the description of one group (a read of the chat list,
//! then one `set_chat_info` that repeats the text not given): it sends nothing without
//! `--confirm-write` and prints key paths and booleans only, never an id or a text.
//! `leave` takes the account out of one group or channel (a read of the chat list, then one
//! `leave`): it sends nothing without `--confirm-leave` and prints key paths and booleans only.
//! `call-entries` is a read too (socket `history` of the account's chats, so no write guard
//! applies): it counts the call and meeting entries of the newest history pages and prints
//! counts, key paths, value kinds and enum words only, never an id, name, time or text.
//! `meeting-info` is a read too (the chat list, so no write guard applies): it counts the chat
//! entries that carry a `MeetingInfo` and prints key paths, value kinds, enum words and the shape
//! of the meeting id (a class and a length) only, never an id, name, link, time or text.
//! `presence` is a read too (a socket `subscribe` to the presence of one person, so no write guard
//! applies; the client sends no heartbeat): it prints the person's presence as a word and the
//! key paths and value kinds of the reply, never an id, name, time or text, and its log stops at
//! `debug` like that of `search-chat`.
//! Every command that sends a write (`send-self`, `send-reply`, `edit-self`, `delete-self`,
//! `react-self`, `typing-self`, `seen`, `delete`, `typing`, `create-private`, `create-chat`,
//! `create-channel`, `status-set`, `saved-status-set`, `mute`, `send-to`, `edit-in`, `react-in`,
//! `thread-join`, `thread-leave`, `edit-chat`, `leave`) obeys `BT_WRITE_ONLY_CHAT` like the
//! desktop app: set, it limits writes to the chat it names, and it refuses every creation. The
//! writes to a named chat or thread (`send-reply`, `send-to`, `edit-in`, `react-in`, `delete`,
//! `seen`, `thread-join`, `thread-leave`, `edit-chat`, `leave`) are stricter: they refuse unless
//! the variable is set and names their target.
//! `thread-join` and `thread-leave` also send nothing without `--confirm-write`.
//! Without `--quote` the reply of `send-reply` carries no quote (a whole-message reply), and
//! `--quote` goes out verbatim, uncut, so it can exceed the 200 characters the old app sent; it
//! exists for the live check of the quote limit, and only the private chat of that check is meant.
//! Command output goes to stdout; diagnostics go through `tracing` to stderr (filter: `BT_LOG`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, IsTerminal, Write};
use std::num::NonZeroU32;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Mutex;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tracing::{Level, Metadata, Subscriber, error};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::{Directive, filter_fn};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use yandex_proto::bootstrap::{RegistryEndpoints, bootstrap};
use yandex_proto::common_chats::parse_common_chats;
use yandex_proto::media::{Exchange, MediaClient, MediaConfig, MediaTarget};
use yandex_proto::media_list::{MediaItem, MediaPage, parse_media_list};
use yandex_proto::presence::{WirePresence, parse_presence};
use yandex_proto::request::{
    HISTORY_CHUNK, IN_CHAT_SEARCH_LIMIT, MEDIA_PAGE, MEMBERS_PAGE, MediaKind, REACTORS_PAGE,
    SEARCH_LIMIT, SearchEntity,
};
use yandex_proto::rights::{Rights, parse_chat_rights};
use yandex_proto::runtime::RuntimeDir;
use yandex_proto::search::{InChatReply, SearchSet};
use yandex_proto::session::Session;
use yandex_proto::wire::{
    DEFAULT_EXCLUDED_NAMESPACES, PushEvent, Relation, WireBody, WireChat, WireChatKind, WireFile,
    WireHistory, WireMessage, WireSavedStatus, WireThread, WireUserStatus, check_status,
    is_thread_id, parse_saved_statuses, parse_threads, without_refusal_reason,
};
use yandex_proto::write::{
    Availability, Committed, CustomStatus, Notifications, ReactionChange, ReplyRef, StatusChange,
    WriteRequest,
};
use yandex_proto::xiva::{XivaEvent, XivaEvents, without_overload_details};
use yandex_proto::{
    ChatInfoWritten, ChatLeft, ChatMutings, Client, ClientConfig, CustomStatuses, MAX_CHAT_TITLE,
    ManageError, MuteWritten, ProtoError, SavedStatusError, check_chat_texts, parse_chat_mutings,
    saved_status_snapshot,
};

const USAGE: &str = "usage: bt-probe me | chats [--keys] | history <chat> [--before <micros>] | listen [--watch <chat>]
       bt-probe send-self <text> [--payload <id>] [--reply <micros>] [--chat <self chat>]
       bt-probe send-reply <chat> <text> --reply <micros> [--quote <text>]
       bt-probe send-to <chat> <text> | edit-in <chat> <micros> <text> | react-in <chat> <micros> <code|remove>
       bt-probe edit-self <micros> <text> [--reply <micros>] [--important] [--chat <self chat>]
       bt-probe delete-self <micros> [--chat <self chat>]
       bt-probe react-self <micros> <code|remove> [--chat <self chat>]
       bt-probe typing-self [--chat <self chat>] | seen <chat> <micros> --seq <n> | typing <chat>
       bt-probe delete <chat> <micros> | chat-counters <chat>
       bt-probe download <chat> <micros> [--item N] [--to <dir>] [--url original|plain]
       bt-probe search <query> [--entities messages,users,chats] [--limit <n>]
       bt-probe search-chat <chat> <query> [--important]
       bt-probe media <chat> files|links|media|important [--limit <n>] [--next-page]
       bt-probe whoami | members <chat>
       bt-probe reactors <chat> <micros> [--before <micros>] [--limit <n>]
       bt-probe threads [--keys] [--min-ts <micros> | --since-newest | --after-newest] [--drop-parent] [--only-timestamps] [--drop-payload] [--limit <n>]
       bt-probe thread-parents <id>...
       bt-probe thread-history <id> | --thread <n> [--before <micros> | --next-page | --to-end] [--limit <n>] [--keys]
       bt-probe thread-derived refused|no-thread <n>
       bt-probe thread-rights
       bt-probe thread-counters <thread>
       bt-probe user-keys <guid> | --partner <private chat id> [--whoami] [--unknown]
       bt-probe buckets [--keys]
       bt-probe create-private <guid> --confirm-create
       bt-probe create-chat <title> <guid>... --confirm-create
       bt-probe create-channel <title> --confirm-create
       bt-probe mute <chat> on|off --confirm-write
       bt-probe edit-chat <chat> [--title <text>] [--description <text>] --confirm-write
       bt-probe leave <chat> --confirm-leave
       bt-probe thread-join <thread> --confirm-write | thread-leave <thread> --confirm-write
       bt-probe status-set <availability> [--minutes <n> | --until-midnight] --confirm-status
       bt-probe saved-status-set add <emoji> <text> --confirm-bucket
       bt-probe saved-status-set remove <version> <emoji> <text> --confirm-bucket
       bt-probe status-watch [--seconds <n>]
       bt-probe presence <guid> | --partner <private chat id> [--seconds <n>]
       bt-probe common-chats <guid>
       bt-probe call-entries [--chats <n>]
       bt-probe meeting-info
common-chats is read-only: registry get_chats_info with common_with only. Prints counts, field shapes and pagination flags, never identifiers or chat contents.
the *-self commands refuse any chat but the account's own self chat
saved-status-set changes only the real account's saved list, never its current status. It appends a new entry with notifications on or removes that exact last entry at the version printed after add. It requires --confirm-bucket and an unset BT_WRITE_ONLY_CHAT before connecting. It sends one set_bucket, never retries, and checks the list by reading it back. No status text or emoji is printed or logged.
seen reports the message with timestamp <micros> and its own sequence number <n> (both from one history row) as read: the server moves the chat's read position to it. A report without --seq is not accepted: a timestamp-only marker is answered DUPLICATE and moves nothing
send-to sends a text without a reply, edit-in rewrites the account's own text message <micros> (its reply and importance stay; a message with any other content is refused with exit code 1) and react-in sets the reaction <code> or removes the account's own, each in the named <chat>, which may be a thread id. They, delete, seen, send-reply, thread-join, thread-leave, edit-chat and leave are refused with exit code 2 before any connection unless BT_WRITE_ONLY_CHAT is set and equals <chat>. An accepted write prints its class and the message's timestamp, which edit-in, react-in and delete take. listen --watch takes a thread id too and prints its pushes
delete removes the message <micros> of <chat> (a write; it exists to clean up disposable test messages). chat-counters is a read (BT_WRITE_ONLY_CHAT does not apply): it prints `unread` and the numeric and boolean top-level keys of the chat's list entry and of its ChatInfo / PrivateChatInfo object as `path<TAB>value`, then the 14 newest history rows as `msg<TAB>timestamp<TAB>seq<TAB>kind` (seq `-` when absent, kind the body's variant name); never a title, an id or a text
BT_WRITE_ONLY_CHAT limits every write command to the chat it names: a write to another chat, a set but empty value, and create-private / create-chat / create-channel (a new chat is never the named one) are refused with exit code 2 before any connection or request
status-set changes the status the account's colleagues see, on the real account, once and never retried. <availability> is default (the plain «В сети»), away, busy or dnd («Не беспокоить», which also turns notifications off); --minutes <n> ends the status after n minutes (at least 1), --until-midnight at the next local midnight by the local UTC offset of now (the offset comes from `date +%z`; across a clock change the end can be an hour off), neither means no end. Without --confirm-status it prints what it would send and exits with code 2 without any request. With --confirm-status the BT_WRITE_ONLY_CHAT guard runs first: set to any value (even an id that matches no chat) it refuses the change with exit code 2 and no connection, because a status has no chat that could match it. It has no text or emoji option. It reads the acknowledgement itself and prints one line, ack status=<absent|1|8|9|other> message-info=<true|false> timestamp-mcs=<true|false>, no value from the reply; an absent Status and 9 are reported, not errors, and only other exits with code 1
send-reply sends a text reply to the message <micros> of <chat> and is a write guarded by BT_WRITE_ONLY_CHAT: it is refused with exit code 2 unless the variable is set and equals <chat> (the chat is required and never defaulted). Without --quote the reply carries no quote (a whole-message reply: the reply refs only, no ForwardedMessageStyles key); the same holds for the --reply of send-self and edit-self. --quote is sent verbatim, uncut, may exceed 200 characters and need not be a substring of the original, so only the private chat of the live check is meant for it
download takes the file, voice message or the N-th (from 1) image of the message with that timestamp, saves it
into <dir> (default: the current directory) and refuses to overwrite an existing file
download --url is the playback research request: it asks for one URL variant (original: file_shortterm/{id}?attach=true, plain: file_shortterm/{id}), needs --to <dir> that already exists and is owner only (the sample directory: the bytes are message content, nothing else is saved under a name that shows them) and prints only status, landed host, content-type, content-length, accept-ranges, whether content-disposition is present, bytes received and sha256; a non-2xx answer reads no body, prints the same lines and exits 1
log filter: BT_LOG (default info), e.g. BT_LOG=yandex_proto=debug or BT_LOG=yandex_proto::xiva=trace
search is read-only: per entity it prints total/limit/page/pages and the raw items, one JSON per line (the query is not echoed or logged above trace; items carry names and message text)
search-chat is read-only (one registry search of the messages of <chat>, first page of 100, so BT_WRITE_ONLY_CHAT does not apply, nothing is written) and prints counts and booleans only, never an id, name, time, text or the query: `items` (what the reply holds), `hits` (of <chat>), `foreign` (of another chat, dropped), `skipped` (no address), the asked limit and `full` (items equal the limit), the envelope's total/limit/page/pages, whether the hits run newest first (true, false or unknown) and how many are plain text. <query> may be empty; --important adds the importance filter (`messages_filter.is_important`). Its log stops at debug whatever BT_LOG says (the registry logs a whole reply body at trace, and BT_LOG cannot lift this ceiling)
media is read-only (one registry get_media_messages of <chat>, so BT_WRITE_ONLY_CHAT does not apply, nothing is written) and prints counts, key paths and words only, never an id, name, address, time or text: files, links, media (pictures) or important is the list asked for, the first page is the newest (pivot now minus one) of --limit <n> items (at least 1, default 40). `media <kind> rows=<n> items=<n> foreign=<n> skipped=<n> limit=<n> full=<bool>` counts the reply's rows, the items made of them (a link gives one per address), the rows of another chat (dropped) and the rows without a usable message or without what the list shows; `info has-prev= has-next= more=` gives the reply's own flags (true, false or absent) and whether the app would offer a next page; `wire order oldest-first= metadata=` says whether the rows run oldest first (true, false or unknown) and whether `metadata` is absent, parallel to `messages`, shorter or longer; one line counts what the items hold (names, sizes, senders, forwarded files; addresses and titles; body kinds), then `envelope` and one `path<TAB>kinds` line per key path of the reply (kinds: string, number, bool, object, array[n], null; a map key that is not a plain field name prints as <key>). --next-page reads a second page with the pivot of the first page's oldest row minus one and adds `next-page rows= items= foreign= skipped= has-prev= older-only=` (older-only: every row of the second page is older than the first page's oldest; unknown for an empty page). Its log stops at debug whatever BT_LOG says (BT_LOG cannot lift this ceiling)
react-self puts the reaction <code> (a positive integer, the web client's reaction type) on the self-chat message with that timestamp, or takes the account's reaction away with `remove`; it sends one write push and prints the same status line as the other *-self commands. history lists a row's reactions after its text: code x count, the version, the recent reactors (user:code)
whoami, members and reactors are read-only and print the parsed reply (`{:#?}`) on stdout (guids and display names; the header line goes to stderr). members asks get_chat_members for the first page of 50 users and answers group chats only
reactors is read-only (a socket list_reactions, so BT_WRITE_ONLY_CHAT does not apply): it prints one page of the users who reacted to the message with that timestamp in <chat>, in server order; --before <micros> asks for the page older than that cursor, --limit <n> (at least 1, default 30) sets the page size. It always sends Mode 0; there is no --mode
chats prints `muted` (after the unread count, before `pinned=`) for a muted chat and nothing for the others; it prints `pinned=<micros>` after that for a chat that has a pinned message (the message's timestamp); a chat without a pin prints nothing extra
chats --keys prints, instead of the list, `entries=<n>` and then one `name<TAB>count<TAB>type=n,...` line per sorted top-level key of the raw chat entries, and the same under `ChatInfo entries=<n>` and `PrivateChatInfo entries=<n>` for the keys of those objects (count = entries that carry the key, type = the JSON value type); key names, counts and value types only, never a value, title or id, and no connection banner (stdout is only the report)
user-keys is read-only (get_users_data over the registry and, with --whoami, a socket whoami; BT_WRITE_ONLY_CHAT does not apply) and prints shapes, never values: for the user <guid>, or for the partner named by a private chat id `<partner>_<own>` (--partner, so no guid is typed or printed; the own part must be the signed-in account), `get_users_data users=<n>`, then one `path<TAB>kinds` line per key path of the user records (kinds: string, number, bool, object, array[n], null; the elements of an array are merged under `path[]`, e.g. `contacts[].type`), the line `contacts[].type words: ...` (the only values printed: the type words of the contacts, sorted; a word that is not 1 to 32 characters of a-z, 0-9, _ or - prints as <other>), then `get_users_data envelope` and the key paths of the reply around the records. --whoami asks the socket whoami for that guid and prints `whoami`, `UserInfo.Guid == asked: true|false` and the key paths of the reply; a refusal prints `whoami refused: ...` and the run goes on. --unknown asks get_users_data for a random UUID (it needs no guid) and prints `unknown users=<n>` and the envelope paths in the same form; a refusal prints `unknown refused: ...`
edit-self rewrites the whole message: --important adds `IsImportant: true` to it (off by default, so the default frame is the plain edit's) for a message that is marked important, to check whether an edit without the flag clears it; it never marks a message by itself
create-private opens (creating it when missing) the private chat with the user <guid> on the real account, once and never retried; without --confirm-create it prints the target and exits with code 2 without any request. Exit codes: 0 created, 1 not sent or rejected (nothing was created), 3 outcome unknown (the chat may exist: check the web client before repeating)
create-chat creates a group chat named <title> with the listed participants (guids, not your own) on the real account, once and never retried; the payload is the web client's own (description empty, not a channel, is_public true), not yet confirmed against the server. Without --confirm-create it prints the title and participants it would send and exits with code 2 without any request; the title must be non-blank and at most 250 characters, every guid distinct. Same exit codes as create-private; a created group whose reply lists participants the server could not add still exits 0 and names them
threads, thread-parents and thread-history are read-only (socket history reads, so BT_WRITE_ONLY_CHAT does not apply) and, like user-keys, print shapes, never values: no id, title, text or number, with or without --keys (--keys is accepted and changes nothing). The output is `entries=<n>` (the length of the reply's Chats) and one `path<TAB>kinds` line per key path of the reply (kinds: string, number, bool, object, array[n], null; array elements merged under `path[]`; a map key that is not a plain field name prints as <key>). threads asks for every thread chat entry of the account (`Threads: true`): --min-ts <micros> sends MinTimestamp (entries newer than it), --drop-parent sends DropThreadParentMessage true (the parent message is left out of the entries), --only-timestamps and --drop-payload send OnlyTimestamps true and DropPayload true in the message filter (the web client's resync form; each key only when asked), --limit <n> (at least 1) sends Limit <n> instead of the web client's 0 and then reads the default answer too, printing `-- compare to the default limit limited=<n> default=<n> ids shared=<n> prefix=<true|false>` (counts; prefix: the limited answer is the first entries, in order, of the default one). thread-parents asks for the parent messages of the listed thread ids. thread-history reads one history page of a thread (its id is the chat id; --before <micros> is the exclusive MaxTimestamp cursor, --limit <n> the page size, at least 1, default 50)
threads --since-newest, threads --after-newest and thread-history --next-page / --to-end chain the values the live reads need and print none of them: --since-newest reads the list, then again with MinTimestamp set to the newest LastTsMcs of the first answer (--after-newest: that value plus one, the web client's resync cursor), and prints both key reports and `-- compare first=<n> second=<n> fewer=<true|false>`; thread-history --thread <n> reads the list and takes the thread at 0-based position <n> of the server's order (no id is typed or printed). Every page it reads is followed by `page order: messages=<n> descending=<true|false|unknown> ascending=<true|false|unknown>` (whether the rows run newest first or oldest first). --next-page reads a second page with the exclusive cursor set to the oldest message time of the first page and prints both key reports and `-- pages first=<n> second=<n> overlap=<true|false|unknown> second-older=<true|false|unknown|->` (a message count per page; overlap is whether a time appears on both pages; second-older is whether every time of the second page is older than every time of the first, `-` when a page is empty). --to-end (not with --before or --next-page) prints the first page's key report, then keeps reading with the cursor set to the oldest time of the previous page until a page comes back empty, and prints `-- paging pages=<n> messages=<n> end-reached=<yes|no> stopped=<empty-page|no-progress|no-time|page-cap> short-page-before-end=<bool> descending=<true|false|unknown> older-across-pages=<true|false|unknown> overlap=<true|false|unknown>` (no-progress: a page did not move the cursor; no-time: a page had a row without a time, so paging stops there; page-cap: 200 pages). A row without a time never makes a property true: the times that exist decide what they can (a contradiction is false, a shared time is an overlap) and what they cannot decide prints `unknown`. A history page whose chat entry carries a refusal status exits 1 with the refusal class (`refused status <n> <NAME>`, never the server's reason), whatever the envelope says. threads also prints `thread ids: shaped=<n> other=<n> parent-hidden=<yes|no>`: how many entry ids have the thread shape (a leading 1xx segment, a numeric namespace and a 16-digit tail), how many do not, and whether the parent of any thread lies in a namespace the chat list hides (5, 15, 95); counts and a word, never ids
chats --keys also prints `thread ids: shaped=<n> other=<n> parent-hidden=<yes|no>` for the ids of the ordinary chat list (the same counts as above), after the key report
thread-derived is read-only (a history read, BT_WRITE_ONLY_CHAT does not apply) and reads one thread id built inside the command, never typed or printed: `refused <n>` takes the thread at position <n> among the account's listed threads whose parent namespace has a digit other than 0 and 1 (the namespace the web client's radix-2 derivation refuses), checks that deriving the id again from its parent by radix 10 gives the same id (`derivation-matches=<true|false>`) and reads it; `no-thread <n>` takes the chat at position <n> among the chats whose newest message has a derivable thread id that the account's thread list does not name and whose message does not carry ThreadState.LastSeqNo above 0 (a message with replies has a thread even when the list does not name it). The candidates whose message says LastSeqNo is 0 come first, then those whose message says nothing usable about it; `thread-state: known=<n> unknown=<n>` counts the two. It derives the id by radix 10 and reads it only when the chosen candidate's message says LastSeqNo is 0; otherwise it prints `answer: unknown` and reads nothing. It prints `candidates=<n>` and `answer: <words>`, one of: `answers with data messages=<n>`, `answers without messages`, `refused status <n> <NAME>` (also when only the chat entry of the reply carries the status), `refused (other protocol error)`, `network error`, `other error`, `unknown` (the thread state of the chosen candidate is not known) or `unavailable` (no candidate at all, exit 0); the server's reason is never printed
thread-rights is read-only (BT_WRITE_ONLY_CHAT does not apply): for the first 3 listed threads and one thread the list does not name but whose parent message counts replies (looked for in the newest messages, then in the newest page of the first 20 chats) it prints the account's rights join, leave, write and write-to-thread from the list's mask and from registry get_chats_info, whether the two agree (true, false or unknown), and the key paths of the relation in the get_chats_info record. A refusal prints its class only. No id, name, time or text is printed, and its log stops at debug
thread-counters is read-only (BT_WRITE_ONLY_CHAT does not apply): it prints `listed`, the replies, read-position, unread and muted of the thread's list row, `parent-listed`, parent-read-position and parent-unread of its parent chat, then the thread's 14 newest rows as chat-counters does. A thread or a parent the lists do not hold prints false and no numbers. Its log stops at debug
buckets is read-only (one registry get_buckets for every bucket, so BT_WRITE_ONLY_CHAT does not apply) and prints shapes, never values: `get_buckets buckets=<n>` (the number of buckets), `buckets: <names>` (the bucket names, sorted, each a plain word or <other>), for custom_user_statuses and preferences whether the bucket is present (and, for the saved statuses, `statuses=<n>` how many entries it holds, `parsed=<n>` how many the app's reader returns and `skipped=<n>` how many it leaves out: an entry with a blank text, no emoji, an availability or notification mode that is not a known number, or past the fifth; `-` when the reply is not one the reader accepts), then the key paths and value kinds of the reply's envelope and, for each of those two buckets, one `path<TAB>kinds` line per key path (kinds: string, number, bool, object, array[n], null; array elements merged under `path[]`; a map key that is not a plain field name prints as <key>). Any other bucket is named and nothing more: its keys may be ids. No text, emoji, name or id is printed; --keys is accepted and changes nothing
status-watch is read-only (a socket subscribe to the statuses of the account's own guid, so BT_WRITE_ONLY_CHAT does not apply): it keeps the connection for --seconds <n> (1 to 3600, default 30), subscribing again every 50 s because a subscription lives 60 s, and prints per subscription `subscribe <k> entries=<n>` and one `status own=<bool> availability=<default|away|busy|dnd> notifications=<on|off> duration=<bool> custom=<bool> set-at=<bool>` line per entry: kinds and booleans only, never a guid, text, emoji or time. The transport decodes status pushes, but this command prints only subscription replies.
presence is read-only (a socket subscribe to the presence of one person, body type HEARTBEAT, so BT_WRITE_ONLY_CHAT does not apply; the heartbeat as a request does not exist and nothing is sent from the account): <guid> names the person, or --partner <private chat id> takes the partner of the private chat `<partner>_<own>` (the own part must be the signed-in account), so that no guid is typed or printed. It subscribes once and prints `subscribe <k> presence=<online|last-seen|unknown>` (no time) and one `path<TAB>kinds` line per key path of the reply (kinds: string, number, bool, object, array[n], null; a map key that is not a plain field name prints as <key>): which keys the answer has, whether a time and an OnlineUntil are given. A server refusal prints `subscribe <k> refused: <status>` and the run goes on. --seconds <n> (1 to 3600) keeps the connection that long and subscribes again every 50 s, because a subscription lives 60 s, so that the pushes that follow can be seen: the command prints `push presence=online` for each heartbeat from that person. The transport logs only the kind of a decoded push and the key paths of an ignored push (names only, never a value) at debug, which this command turns on for the transport whatever BT_LOG says. Its log never goes to trace; no name, id, time or text reaches the output
call-entries is read-only (socket history reads of the account's chats, so BT_WRITE_ONLY_CHAT does not apply) and prints shapes and counts, never a value: it reads the newest history page of the first <n> chats of the list (--chats <n>, at least 1; default every chat) and counts the call and meeting entries in them, the system bodies CallInfo, MeetingStartedMessage, MeetingEndedMessage and PersonalMeetingEndedMessage. The first line is `call-entries chats=<n> unreadable=<n> messages=<n>` (the pages asked for, the pages that could not be read, the history rows seen). Per body kind it prints `<kind> entries=<n> chats=<n>`; for a kind that occurs `<kind> author own=<n> other=<n> none=<n>` (whether the row's sender is the signed-in account, another person or absent: what decides a call's direction), one `<kind><TAB><path><TAB><k>/<n><TAB><kinds>` line per key path of the system message (present in k of the n entries; kinds: string, number, bool, object, array[n], null; a map key that is not a plain field name prints as <key>) and per enum field a line `<kind> Reason|Status|CallType: <word>=<n> ...`, a word being absent, number:<0 to 99> or string:<ENUM_NAME> (anything else <other>: whether the server writes the enums as numbers or as names). For MeetingStartedMessage the last line is `<kind> unmatched=<n> of <m> no-id=<k>`: the started entries whose MeetingId has no MeetingEndedMessage with the same MeetingId and a later time in the same page (the times are compared inside the command and never printed), and those without a MeetingId. No id, name, time or text is printed
meeting-info is read-only (the chat list over the raw layer, so BT_WRITE_ONLY_CHAT does not apply, nothing is written) and prints shapes and counts, never an id, name, link, time or text: `meeting-info entries=<n> with-meeting=<m> infos=<k>` (the chat entries, those that carry a MeetingInfo key anywhere in them, and the MeetingInfo values found), `found at: <path>=<n> ...` (where the key sits in the entry), `kind with-meeting: Private=<n> Group=<n> Channel=<n>`, one `<path><TAB><k>/<infos><TAB><kinds>` line per key path of the MeetingInfo values (kinds: string, number, bool, object, array[n], null; a map key that is not a plain field name prints as <key>), `Status: <word>=<n> ...` (a word is absent, number:<0 to 99> or string:<ENUM_NAME>, anything else <other>), `Status/ParticipantsCount: <word>/<class>=<n> ...` (the class absent, zero, positive or <other>), `MeetingId shape: <class>/<length>=<n> ...` (the class absent, not-string:<kind>, empty, digits, word for letters, digits, _ and -, url-j-digits:<common|legal|other> for exactly https://<host>/j/<digits> with the host telemost.yandex.ru, telemost.360.yandex.ru or another, url-other or other; the length in characters, 999+ above 999) and `ChatId equals the entry's id: <n> of <infos>`; a histogram with nothing to count prints -
create-channel creates a channel named <title> on the real account, once and never retried; the payload is the group's with channel true and no participants (description empty, is_public true: a public channel), the web client's own, not yet confirmed against the server. Without --confirm-create it prints the title and the payload values it would send and exits with code 2 without any request; the title must be non-blank and at most 250 characters, and nothing else may follow it except --confirm-create. With --confirm-create the BT_WRITE_ONLY_CHAT guard runs first: set to any value (even an id that matches no chat) it refuses the creation with exit code 2 and no request. Same exit codes as create-private; the channel stays on the account: the user removes or leaves it in the web client
thread-join subscribes the account to <thread> (registry join_to_thread), thread-leave unsubscribes it (leave_thread), on the real account, once and never retried. Without --confirm-write they print what they would do and exit with code 2 without any connection. With it they are refused with exit code 2 before any connection unless BT_WRITE_ONLY_CHAT is set and equals <thread>. They print one line with the account's rights in the thread after the change (booleans, or `unreadable`), never an id. Exit codes as for mute: 1 nothing was changed, 3 outcome unknown
edit-chat changes the title and/or the description of the group <chat> on the real account, for everyone in it: it reads the chat list, then sends one set_chat_info with the text given, the other text and the version as that read returned them, once and never retried, even after a version conflict. At least one of --title (non-blank, at most 250 characters) and --description (at most 500 characters, may be empty: it clears the description) is needed; a thread id is refused. Without --confirm-write it prints what it would do and exits with code 2 without any connection. With it it is refused with exit code 2 before any connection unless BT_WRITE_ONLY_CHAT is set and equals <chat>. Nothing is sent when the entry is missing, is no group, has no version or lacks the change right (exit code 1), or when the texts given are the current ones (exit code 0). It reads the list again afterwards and prints the reply's top-level key paths and booleans only (whether the version advanced and whether the texts are the ones sent), never an id or a text. Exit codes as for mute
leave takes the account out of the group or channel <chat> on the real account: it reads the chat list, then sends one leave with the version that read returned, once and never retried; the probe cannot undo it. A thread id is refused. Without --confirm-leave it prints what it would do and exits with code 2 without any connection. With it it is refused with exit code 2 before any connection unless BT_WRITE_ONLY_CHAT is set and equals <chat>. Nothing is sent when the entry is missing, has no version or lacks the leave right, as every private chat does (exit code 1). It prints the account's rights after the change (booleans, or `unreadable`), the reply's top-level key paths, and whether the list read again afterwards still holds the chat, never an id. Exit codes as for mute
mute turns the sound of <chat> off (`off`: the chat is muted) or on (`on`: unmuted) on the real account: it reads the account's chat_mutings bucket, then sends one set_bucket for that bucket with only that chat's key, the version just read and the chat's own mute_mentions (false for a chat with no entry), once and never retried, even after a version conflict. Without --confirm-write it prints what it would do and exits with code 2 without any connection; nothing else may follow the chat and the word except --confirm-write. With --confirm-write the BT_WRITE_ONLY_CHAT guard runs first (unset lifts it; set, it must name <chat>, else exit code 2 and no connection; the refusal names no chat id). It reads the bucket again afterwards and prints counts and booleans only (keys, entry, mute, mute_mentions, whether the reply carries the record, whether the version advanced, whether keys were dropped) and the reply's key paths, never an id, a key or a value. Exit code 1: not sent or rejected, nothing was changed; exit code 3: the outcome of the write is unknown, check the web client before repeating; exit code 4: the server accepted the write but reading the bucket again failed, so the new state is not confirmed (check the web client; the write is not repeated)";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

type Failure = (u8, String);

/// Whether a command's whole output, stderr log included, must hold nothing of the account's
/// data. The registry logs a complete reply body (ids, times, texts) at `trace`, so these
/// commands run under a log ceiling that `BT_LOG` cannot lift.
fn counts_only(args: &[&str]) -> bool {
    matches!(
        args,
        ["search-chat", ..]
            | ["media", ..]
            | ["presence", ..]
            | ["common-chats", ..]
            | ["saved-status-set", ..]
            | ["thread-rights", ..]
            | ["thread-counters", ..]
            | ["edit-chat", ..]
            | ["leave", ..]
    )
}

/// The subscriber of the probe: the `BT_LOG` filter, the dependency ceiling and, for a
/// `counts_only` command, a ceiling of `debug` for every crate (`debug` records carry methods,
/// hosts, statuses and durations, no value of a reply).
fn logger<W>(
    filter: EnvFilter,
    counts_only: bool,
    writer: W,
    ansi: bool,
) -> impl Subscriber + Send + Sync
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    tracing_subscriber::registry()
        .with(filter)
        .with(yandex_proto::log::dependency_cap())
        .with(filter_fn(move |meta: &Metadata<'_>| {
            !counts_only || *meta.level() != Level::TRACE
        }))
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(writer)
                .with_ansi(ansi),
        )
}

/// Installs the stderr logger; the error names `BT_LOG` when its value is not a filter.
fn init_logging(args: &[&str]) -> Result<(), String> {
    logger(
        command_filter(args, yandex_proto::log::filter_from_env()?),
        counts_only(args),
        std::io::stderr,
        std::io::stderr().is_terminal(),
    )
    .try_init()
    .map_err(|e| format!("cannot install the logger: {e}"))
}

/// The `BT_LOG` filter with what a command needs on top of it. `presence` lists the key paths of
/// the pushes the transport drops undecoded, and the transport logs them at `debug` only, so
/// that command turns the transport's `debug` on whatever `BT_LOG` says (a filter for one target
/// beats a broader one, so it also lowers a `trace` set for the transport).
fn command_filter(args: &[&str], filter: EnvFilter) -> EnvFilter {
    match args {
        // Even unrelated socket diagnostics can contain server-supplied keys or errors.
        [
            "common-chats" | "edit-chat" | "leave" | "thread-join" | "thread-leave" | "send-to"
            | "edit-in" | "react-in",
            ..,
        ] => EnvFilter::new("off,bt_probe=error"),
        ["presence", ..] => filter.add_directive(
            "yandex_proto::xiva=debug"
                .parse::<Directive>()
                .expect("a fixed directive"),
        ),
        _ => filter,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Err(message) = init_logging(&args) {
        eprintln!("bt-probe: {message}");
        return ExitCode::from(2);
    }
    let result = match args.as_slice() {
        ["me"] => block_on(me()),
        ["chats", flags @ ..] => match chats_mode(flags) {
            Some(mode) => block_on(chats(mode)),
            None => return usage(),
        },
        ["history", chat] => block_on(history(chat, None)),
        ["history", chat, "--before", before] => match before.parse() {
            Ok(before) => block_on(history(chat, Some(before))),
            Err(_) => return usage(),
        },
        ["listen"] => block_on(listen(None)),
        ["listen", "--watch", chat] => block_on(listen(Some(chat))),
        ["send-self", text, flags @ ..] => match send_flags(flags) {
            Some(flags) => block_on(send_self(text, flags)),
            None => return usage(),
        },
        ["send-reply", chat, text, flags @ ..] => match reply_args(flags) {
            Some(flags) => block_on(send_reply(chat, text, flags)),
            None => return usage(),
        },
        ["send-to", chat, text] => block_on(send_to(chat, text)),
        ["edit-in", chat, ts, text] => match ts.parse() {
            Ok(ts) => block_on(edit_in(chat, ts, text)),
            Err(_) => return usage(),
        },
        ["react-in", chat, ts, change] => match (ts.parse(), reaction_change(change)) {
            (Ok(ts), Some(change)) => block_on(write_named(
                named_guard,
                chat,
                WriteRequest::Reaction {
                    chat: (*chat).to_owned(),
                    timestamp: ts,
                    change,
                },
            )),
            _ => return usage(),
        },
        ["edit-self", ts, text, flags @ ..] => match (ts.parse(), edit_flags(flags)) {
            (Ok(ts), Some(flags)) => block_on(edit_self(ts, text, flags)),
            _ => return usage(),
        },
        ["delete-self", ts, flags @ ..] => match (ts.parse(), chat_flag(flags)) {
            (Ok(ts), Some(chat)) => block_on(write_self(chat, move |chat| WriteRequest::Delete {
                chat,
                timestamp: ts,
            })),
            _ => return usage(),
        },
        ["react-self", ts, change, flags @ ..] => {
            match (ts.parse(), reaction_change(change), chat_flag(flags)) {
                (Ok(ts), Some(change), Some(chat)) => {
                    block_on(write_self(chat, move |chat| WriteRequest::Reaction {
                        chat,
                        timestamp: ts,
                        change,
                    }))
                }
                _ => return usage(),
            }
        }
        ["typing-self", flags @ ..] => match chat_flag(flags) {
            Some(chat) => block_on(write_self(chat, |chat| WriteRequest::Typing { chat })),
            None => return usage(),
        },
        ["seen", chat, ts, "--seq", seq] => match (ts.parse(), seq.parse()) {
            (Ok(ts), Ok(seq)) => block_on(write_named(
                named_guard,
                chat,
                WriteRequest::Seen {
                    chat: (*chat).to_owned(),
                    timestamp: ts,
                    seq_no: seq,
                },
            )),
            _ => return usage(),
        },
        ["delete", chat, ts] => match ts.parse() {
            Ok(ts) => block_on(write_named(
                named_guard,
                chat,
                WriteRequest::Delete {
                    chat: (*chat).to_owned(),
                    timestamp: ts,
                },
            )),
            Err(_) => return usage(),
        },
        ["chat-counters", chat] => block_on(chat_counters(chat)),
        ["typing", chat] => block_on(write_named(
            chat_write_guard,
            chat,
            WriteRequest::Typing {
                chat: (*chat).to_owned(),
            },
        )),
        ["download", chat, ts, flags @ ..] => match (ts.parse(), download_flags(flags)) {
            (Ok(ts), Some(flags)) => block_on(download(chat, ts, flags)),
            _ => return usage(),
        },
        ["search", query, flags @ ..] => match search_flags(flags) {
            Some(flags) => block_on(search(query, flags)),
            None => return usage(),
        },
        ["search-chat", rest @ ..] => match search_chat_args(rest) {
            Some(args) => block_on(search_chat(args)),
            None => return usage(),
        },
        ["media", rest @ ..] => match media_args(rest) {
            Some(args) => block_on(media(args)),
            None => return usage(),
        },
        ["whoami"] => block_on(whoami()),
        ["user-keys", rest @ ..] => match user_keys_args(rest) {
            Some(args) => block_on(user_keys(args)),
            None => return usage(),
        },
        ["members", chat] => block_on(members(chat)),
        ["reactors", rest @ ..] => match reactors_args(rest) {
            Some(args) => block_on(reactors(args)),
            None => return usage(),
        },
        ["threads", flags @ ..] => match threads_args(flags) {
            Some(args) => block_on(threads(args)),
            None => return usage(),
        },
        ["thread-parents", ids @ ..] => match thread_parents_args(ids) {
            Some(ids) => block_on(thread_parents(ids)),
            None => return usage(),
        },
        ["thread-history", rest @ ..] => match thread_history_args(rest) {
            Some(args) => block_on(thread_history(args)),
            None => return usage(),
        },
        ["thread-derived", rest @ ..] => match thread_derived_args(rest) {
            Some(args) => block_on(thread_derived(args)),
            None => return usage(),
        },
        ["thread-rights"] => block_on(thread_rights()),
        ["thread-counters", thread] => match thread_parts(thread) {
            Some(parts) => block_on(thread_counters(thread, &parts.parent)),
            None => return usage(),
        },
        ["buckets", flags @ ..] => {
            if buckets_args(flags) {
                block_on(buckets())
            } else {
                return usage();
            }
        }
        ["create-private", guid, flags @ ..] => match create_private_args(guid, flags) {
            Some(CreatePrivate::Send(guid)) => block_on(create_private(guid)),
            Some(CreatePrivate::Refuse(guid)) => {
                eprintln!("{}", refusal(guid));
                return ExitCode::from(2);
            }
            None => return usage(),
        },
        ["create-chat", title, rest @ ..] => match create_chat_args(title, rest) {
            Some(plan) if plan.confirmed => block_on(create_chat(plan)),
            Some(plan) => {
                eprintln!("{}", group_refusal(&plan));
                return ExitCode::from(2);
            }
            None => return usage(),
        },
        ["create-channel", title, flags @ ..] => match create_channel_args(title, flags) {
            Some(plan) if plan.confirmed => block_on(create_channel(plan)),
            Some(plan) => {
                eprintln!("{}", channel_refusal(&plan));
                return ExitCode::from(2);
            }
            None => return usage(),
        },
        ["mute", chat, rest @ ..] => match mute_args(chat, rest) {
            Some(plan) if plan.confirmed => block_on(mute(plan)),
            Some(plan) => {
                eprintln!("{}", mute_refusal(&plan));
                return ExitCode::from(2);
            }
            None => return usage(),
        },
        [command @ ("thread-join" | "thread-leave"), rest @ ..] => {
            match subscription_args(*command == "thread-join", rest) {
                Some(plan) if plan.confirmed => block_on(thread_subscription(plan)),
                Some(plan) => {
                    eprintln!("{}", subscription_refusal(&plan));
                    return ExitCode::from(2);
                }
                None => return usage(),
            }
        }
        ["edit-chat", rest @ ..] => match edit_chat_args(rest) {
            Some(plan) if plan.confirmed => block_on(edit_chat(plan)),
            Some(plan) => {
                eprintln!("{}", edit_chat_refusal(&plan));
                return ExitCode::from(2);
            }
            None => return usage(),
        },
        ["leave", rest @ ..] => match leave_args(rest) {
            Some(plan) if plan.confirmed => block_on(leave(plan)),
            Some(_) => {
                eprintln!(
                    "leave would take the account out of one chat on the real account (one leave, after one read of the chat list); nothing was sent. Repeat with --confirm-leave to send it"
                );
                return ExitCode::from(2);
            }
            None => return usage(),
        },
        ["saved-status-set", rest @ ..] => match saved_status_args(rest) {
            Some(plan) if plan.confirmed => block_on(saved_status_set(plan)),
            Some(_) => {
                eprintln!(
                    "saved-status-set would change the real account's saved list; nothing was sent. Repeat with --confirm-bucket to send it"
                );
                return ExitCode::from(2);
            }
            None => return usage(),
        },
        ["status-set", rest @ ..] => match status_set_args(rest) {
            Some(plan) if plan.confirmed => block_on(status_set(plan)),
            Some(plan) => {
                eprintln!("{}", status_refusal(&plan));
                return ExitCode::from(2);
            }
            None => return usage(),
        },
        ["status-watch", rest @ ..] => match status_watch_args(rest) {
            Some(seconds) => block_on(status_watch(seconds)),
            None => return usage(),
        },
        ["common-chats", guid] if !guid.trim().is_empty() && !guid.starts_with('-') => {
            block_on(common_chats(guid))
        }
        ["presence", rest @ ..] => match presence_args(rest) {
            Some(args) => block_on(presence(args)),
            None => return usage(),
        },
        ["call-entries", rest @ ..] => match call_entries_args(rest) {
            Some(args) => block_on(call_entries(args)),
            None => return usage(),
        },
        ["meeting-info"] => block_on(meeting_info()),
        _ => return usage(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            error!("{message}");
            ExitCode::from(code)
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

/// The newest history rows `chat-counters` prints.
const COUNTER_ROWS: usize = 14;

/// One history row as `chat-counters` prints it: timestamp, seq and the kind of the body.
#[derive(Debug, PartialEq, Eq)]
struct CounterRow {
    timestamp: i64,
    seq: Option<i64>,
    kind: &'static str,
}

/// The variant name of a body, never anything it holds.
fn body_kind(body: &WireBody) -> &'static str {
    match body {
        WireBody::Text(_) => "text",
        WireBody::Image(_) => "image",
        WireBody::File(_) => "file",
        WireBody::Video(_) => "video",
        WireBody::Voice { .. } => "voice",
        WireBody::Gallery { .. } => "gallery",
        WireBody::Sticker { .. } => "sticker",
        WireBody::Poll { .. } => "poll",
        WireBody::Call(_) => "call",
        WireBody::System { .. } => "system",
        WireBody::Deleted => "deleted",
        WireBody::Empty => "empty",
        WireBody::Other(_) => "other",
    }
}

/// The `chat-counters` report as `path<TAB>value` lines: `unread`, the numeric and boolean
/// top-level keys of the chat entry and of its `ChatInfo` / `PrivateChatInfo` object, then the
/// newest `COUNTER_ROWS` rows (oldest first) as `msg<TAB>timestamp<TAB>seq<TAB>kind`. Only
/// numbers, booleans, key names and body kinds are printed: no title, id or text.
fn counter_lines(unread: u32, entry: &serde_json::Value, rows: &[CounterRow]) -> Vec<String> {
    let mut lines = vec![format!("unread\t{unread}")];
    let level = |prefix: &str, map: &serde_json::Map<String, serde_json::Value>| {
        map.iter()
            .filter(|(_, value)| value.is_number() || value.is_boolean())
            .map(|(name, value)| format!("{prefix}{name}\t{value}"))
            .collect::<Vec<_>>()
    };
    if let Some(object) = entry.as_object() {
        lines.extend(level("", object));
        for key in ["ChatInfo", "PrivateChatInfo"] {
            if let Some(inner) = object.get(key).and_then(serde_json::Value::as_object) {
                lines.extend(level(&format!("{key}."), inner));
            }
        }
    }
    lines.extend(row_lines(rows));
    lines
}

/// The newest `COUNTER_ROWS` rows, oldest first.
fn row_lines(rows: &[CounterRow]) -> impl Iterator<Item = String> + '_ {
    let newest = rows.len().saturating_sub(COUNTER_ROWS);
    rows[newest..].iter().map(|row| {
        let seq = row.seq.map_or_else(|| "-".to_owned(), |s| s.to_string());
        format!("msg\t{}\t{seq}\t{}", row.timestamp, row.kind)
    })
}

fn counter_rows(page: &WireHistory) -> Vec<CounterRow> {
    page.messages
        .iter()
        .map(|m| CounterRow {
            timestamp: m.timestamp,
            seq: m.seq_no,
            kind: body_kind(&m.body),
        })
        .collect()
}

/// Diagnostic read of one chat (`BT_WRITE_ONLY_CHAT` does not apply): the counters that decide its
/// unread number and the newest history rows, as `counter_lines` prints them.
async fn chat_counters(chat: &str) -> Result<(), Failure> {
    let (client, _events, _subscription_id) =
        connect_silent(&load_session()?, ClientConfig::production()).await?;
    let list = client.chat_list().await.map_err(fail)?;
    let entry = list
        .iter()
        .find(|c| c.id == chat)
        .ok_or_else(|| (1, "the chat is not in the chat list".to_owned()))?;
    if !entry.raw.is_object() {
        return Err((1, "the chat entry is not an object".to_owned()));
    }
    let page = client.history(chat, None).await.map_err(fail)?;
    for line in counter_lines(entry.unread, &entry.raw, &counter_rows(&page)) {
        println!("{line}");
    }
    Ok(())
}

/// The counters of a thread's list row and of its parent chat's entry as `name<TAB>value` lines.
/// `None` is a thread or a chat its list does not hold.
fn thread_counter_lines(row: Option<&WireThread>, parent: Option<&WireChat>) -> Vec<String> {
    let mut lines = vec![format!("listed\t{}", row.is_some())];
    if let Some(row) = row {
        lines.push(format!("replies\t{}", row.last_seq));
        lines.push(format!("read-position\t{}", row.last_seen_seq));
        lines.push(format!(
            "unread\t{}",
            (row.last_seq - row.last_seen_seq).max(0)
        ));
        lines.push(format!("muted\t{}", row.muted));
    }
    lines.push(format!("parent-listed\t{}", parent.is_some()));
    if let Some(parent) = parent {
        let position = parent
            .raw
            .get("LastSeenByMeSeqNo")
            .and_then(json_micros)
            .unwrap_or(0);
        lines.push(format!("parent-read-position\t{position}"));
        lines.push(format!("parent-unread\t{}", parent.unread));
    }
    lines
}

/// Diagnostic read of one thread and its parent chat (`thread_counter_lines`), then the thread's
/// newest rows. The counters are printed first, so a refused history read does not hide them.
async fn thread_counters(thread: &str, parent: &str) -> Result<(), Failure> {
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let (rows, _) = client.threads().await.map_err(fail)?;
    let chats = client.chat_list().await.map_err(fail)?;
    print_lines(&thread_counter_lines(
        rows.iter().find(|row| row.id == thread),
        chats.iter().find(|chat| chat.id == parent),
    ));
    let page = client.history(thread, None).await.map_err(fail)?;
    for line in row_lines(&counter_rows(&page)) {
        println!("{line}");
    }
    Ok(())
}

fn block_on(future: impl Future<Output = Result<(), Failure>>) -> Result<(), Failure> {
    tokio::runtime::Runtime::new()
        .map_err(|e| (1, e.to_string()))?
        .block_on(future)
}

/// A failure as `main` logs it and the commands print it. A refused status keeps its code and
/// name but not the server's reason (`ErrorInfo.Message`), and an overload keeps its class but
/// not the server's `Details`; the raw reply is at `BT_LOG=yandex_proto::xiva=trace` for a
/// developer who wants it.
fn fail(e: ProtoError) -> Failure {
    match e {
        ProtoError::SessionExpired => (1, "session expired: sign in again in the app".to_owned()),
        ProtoError::Protocol(text) => (
            1,
            ProtoError::Protocol(without_refusal_reason(&text).into()).to_string(),
        ),
        ProtoError::Network(text) => (
            1,
            ProtoError::Network(without_overload_details(&text).into()).to_string(),
        ),
        other => (1, other.to_string()),
    }
}

fn load_session() -> Result<Session, Failure> {
    let dir = RuntimeDir::from_env().map_err(|e| (2, e.to_string()))?;
    Session::load(&dir)
        .map_err(|e| (1, e.to_string()))?
        .ok_or_else(|| (1, "no stored session: sign in first in the app".to_owned()))
}

/// The account's chat with itself: `<guid>_<guid>`.
fn self_chat(guid: &str) -> String {
    format!("{guid}_{guid}")
}

/// The chat a `*-self` command acts on. `--chat` exists only so that naming another chat is an
/// error instead of a silent redirect. The refusal does not name the chat asked for: a chat id is
/// the account's data and stderr is logged.
fn resolve_self_chat(requested: Option<&str>, guid: &str) -> Result<String, String> {
    let own = self_chat(guid);
    match requested {
        Some(chat) if chat != own => Err(
            "refusing a chat other than the self chat: the *-self commands act on the self chat only"
                .to_owned(),
        ),
        _ => Ok(own),
    }
}

/// `[--chat <id>]` or nothing; `None` for anything else.
fn chat_flag<'a>(flags: &[&'a str]) -> Option<Option<&'a str>> {
    match flags {
        [] => Some(None),
        ["--chat", chat] => Some(Some(chat)),
        _ => None,
    }
}

/// The `<code|remove>` argument of `react-self`: `remove`, or a positive integer reaction type
/// (the wire carries `Type` as an integer); anything else is a usage error.
fn reaction_change(arg: &str) -> Option<ReactionChange> {
    if arg == "remove" {
        return Some(ReactionChange::Remove);
    }
    arg.parse::<i64>()
        .ok()
        .filter(|code| *code > 0)
        .map(ReactionChange::Set)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct SendFlags<'a> {
    payload: Option<&'a str>,
    reply: Option<i64>,
    chat: Option<&'a str>,
}

fn send_flags<'a>(mut flags: &[&'a str]) -> Option<SendFlags<'a>> {
    let mut parsed = SendFlags::default();
    while let [name, value, rest @ ..] = flags {
        match *name {
            "--payload" => parsed.payload = Some(value),
            "--reply" => parsed.reply = Some(value.parse().ok()?),
            "--chat" => parsed.chat = Some(value),
            _ => return None,
        }
        flags = rest;
    }
    flags.is_empty().then_some(parsed)
}

/// The flags of `send-reply`: the message to reply to (required) and a quote sent verbatim.
#[derive(Debug, PartialEq, Eq)]
struct ReplyArgs<'a> {
    reply: i64,
    quote: Option<&'a str>,
}

fn reply_args<'a>(mut flags: &[&'a str]) -> Option<ReplyArgs<'a>> {
    let (mut reply, mut quote) = (None, None);
    while let [name, value, rest @ ..] = flags {
        match *name {
            "--reply" if reply.is_none() => reply = Some(value.parse().ok()?),
            "--quote" if quote.is_none() => quote = Some(*value),
            _ => return None,
        }
        flags = rest;
    }
    match (flags.is_empty(), reply) {
        (true, Some(reply)) => Some(ReplyArgs { reply, quote }),
        _ => None,
    }
}

/// The flags of `edit-self`: those of a send minus the payload id, and `--important`. Without
/// `--reply` an edit repeats the reply the message already has; `--reply` re-attaches one to a
/// message that lost it.
#[derive(Debug, Default, PartialEq, Eq)]
struct EditFlags<'a> {
    send: SendFlags<'a>,
    important: bool,
}

fn edit_flags<'a>(mut flags: &[&'a str]) -> Option<EditFlags<'a>> {
    let mut parsed = EditFlags::default();
    loop {
        match flags {
            [] => return Some(parsed),
            ["--important", rest @ ..] => {
                parsed.important = true;
                flags = rest;
            }
            [name, value, rest @ ..] => {
                match *name {
                    "--reply" => parsed.send.reply = Some(value.parse().ok()?),
                    "--chat" => parsed.send.chat = Some(value),
                    _ => return None,
                }
                flags = rest;
            }
            _ => return None,
        }
    }
}

fn print_committed(committed: &Committed) {
    let outcome = if committed.duplicate() {
        "DUPLICATE"
    } else {
        "FULLY_COMMITTED"
    };
    print!("status={} {outcome}", committed.status);
    if let Some(info) = &committed.message {
        print!(
            " timestamp={} seq_no={:?} version={:?}",
            info.timestamp_mcs, info.seq_no, info.version
        );
    }
    println!();
}

async fn send_self(text: &str, flags: SendFlags<'_>) -> Result<(), Failure> {
    let allowed = write_only()?;
    let session = load_session()?;
    let chat = guarded_self_chat(flags.chat, &session.identity.guid, allowed.as_deref())?;
    let (client, _events) = connect(&session, ClientConfig::production()).await?;
    let reply = match flags.reply {
        Some(timestamp) => Some(reply_ref(&client, &chat, timestamp).await?),
        None => None,
    };
    let payload_id = flags
        .payload
        .map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
    println!("payload: {payload_id}");
    let request = WriteRequest::SendText {
        chat,
        payload_id,
        text: text.to_owned(),
        reply,
    };
    print_committed(&client.push(request).await.map_err(fail)?);
    Ok(())
}

/// A reply in `chat`, a write that only goes out when `BT_WRITE_ONLY_CHAT` names exactly `chat`.
/// Without `--quote` the reply is a whole-message one and carries no quote; with it the quote is
/// encoded as given, uncut.
async fn send_reply(chat: &str, text: &str, flags: ReplyArgs<'_>) -> Result<(), Failure> {
    let allowed = write_only()?;
    named_guard(allowed.as_deref(), chat).map_err(|e| (2, e))?;
    let session = load_session()?;
    let (client, _events) = connect(&session, ClientConfig::production()).await?;
    let payload_id = uuid::Uuid::new_v4().to_string();
    println!("payload: {payload_id}");
    let reply = match flags.quote {
        None => reply_ref(&client, chat, flags.reply).await?,
        Some(quote) => {
            find_message(&client, chat, flags.reply).await?;
            ReplyRef {
                timestamp: flags.reply,
                quote: Some(quote.to_owned()),
            }
        }
    };
    let request = WriteRequest::SendText {
        chat: chat.to_owned(),
        payload_id,
        text: text.to_owned(),
        reply: Some(reply),
    };
    print_committed(&client.push(request).await.map_err(fail)?);
    Ok(())
}

/// The failure of a write into a named chat or of the read before it: [`fail`], but a network
/// failure is only its class, because its text can hold the server's close reason.
fn write_failure(error: ProtoError) -> Failure {
    match error {
        ProtoError::Network(_) => (1, error_class(&error).to_owned()),
        error => fail(error),
    }
}

/// A plain text without a reply into `chat`, a chat or a thread.
async fn send_to(chat: &str, text: &str) -> Result<(), Failure> {
    let allowed = write_only()?;
    named_guard(allowed.as_deref(), chat).map_err(|e| (2, e))?;
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let request = WriteRequest::SendText {
        chat: chat.to_owned(),
        payload_id: uuid::Uuid::new_v4().to_string(),
        text: text.to_owned(),
        reply: None,
    };
    print_committed(&client.push(request).await.map_err(write_failure)?);
    Ok(())
}

/// The edit of `message` in `chat`. It replaces the whole message with a text, so the reply and
/// the importance go along, and a message that is not a plain text is refused: the edit would
/// drop its attachment.
fn edit_request(chat: &str, message: &WireMessage, text: &str) -> Result<WriteRequest, String> {
    let timestamp = message.timestamp;
    if !matches!(message.body, WireBody::Text(_)) {
        return Err(format!(
            "message {timestamp} is not a plain text ({}); editing it would drop its content; nothing was sent",
            body_kind(&message.body)
        ));
    }
    Ok(WriteRequest::Edit {
        chat: chat.to_owned(),
        timestamp,
        text: text.to_owned(),
        reply: stored_reply(message)?,
        important: message.important,
    })
}

/// Rewrites a text message of `chat` ([`edit_request`]).
async fn edit_in(chat: &str, timestamp: i64, text: &str) -> Result<(), Failure> {
    let allowed = write_only()?;
    named_guard(allowed.as_deref(), chat).map_err(|e| (2, e))?;
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let message = find_message(&client, chat, timestamp).await?;
    let request = edit_request(chat, &message, text).map_err(|e| (1, e))?;
    print_committed(&client.push(request).await.map_err(write_failure)?);
    Ok(())
}

/// A message of the chat, from the page that ends with it (`before` is exclusive).
async fn find_message(client: &Client, chat: &str, timestamp: i64) -> Result<WireMessage, Failure> {
    let page = client
        .history(chat, Some(timestamp + 1))
        .await
        .map_err(write_failure)?;
    page.messages
        .into_iter()
        .find(|m| m.timestamp == timestamp)
        .ok_or_else(|| (1, format!("no message {timestamp} in the chat")))
}

/// A new reply's target as the composer holds it for a whole-message reply: the timestamp of an
/// existing message and no quote (nothing of the original's text is sent).
async fn reply_ref(client: &Client, chat: &str, timestamp: i64) -> Result<ReplyRef, Failure> {
    find_message(client, chat, timestamp).await?;
    Ok(ReplyRef {
        timestamp,
        quote: None,
    })
}

/// The reply an edited message already has, quote included as displayed. The original may have
/// been edited or deleted since, so it is not read again.
fn stored_reply(message: &WireMessage) -> Result<Option<ReplyRef>, String> {
    let timestamp = message.timestamp;
    match &message.relation {
        Relation::None => Ok(None),
        Relation::Forward { .. } => Err(format!(
            "message {timestamp} is a forward; editing it would drop the forward"
        )),
        Relation::Reply {
            quote,
            reference,
            original,
        } => {
            let target = reference
                .as_ref()
                .and_then(|r| r.timestamp)
                .or_else(|| original.as_ref()?.timestamp);
            match target {
                Some(timestamp) => Ok(Some(ReplyRef {
                    timestamp,
                    quote: quote.clone(),
                })),
                None => Err(format!(
                    "the reply of message {timestamp} has no known target; pass --reply"
                )),
            }
        }
    }
}

async fn edit_self(timestamp: i64, text: &str, flags: EditFlags<'_>) -> Result<(), Failure> {
    let EditFlags {
        send: flags,
        important,
    } = flags;
    let allowed = write_only()?;
    let session = load_session()?;
    let chat = guarded_self_chat(flags.chat, &session.identity.guid, allowed.as_deref())?;
    let (client, _events) = connect(&session, ClientConfig::production()).await?;
    let reply = match flags.reply {
        Some(target) => Some(reply_ref(&client, &chat, target).await?),
        None => {
            stored_reply(&find_message(&client, &chat, timestamp).await?).map_err(|e| (1, e))?
        }
    };
    print_committed(
        &client
            .push(WriteRequest::Edit {
                chat,
                timestamp,
                text: text.to_owned(),
                reply,
                important,
            })
            .await
            .map_err(fail)?,
    );
    Ok(())
}

/// The self chat a `*-self` write goes to: `resolve_self_chat`, then the `BT_WRITE_ONLY_CHAT`
/// guard. Runs before the connection is made, so a refusal sends nothing.
fn guarded_self_chat(
    requested: Option<&str>,
    guid: &str,
    allowed: Option<&str>,
) -> Result<String, Failure> {
    let chat = resolve_self_chat(requested, guid).map_err(|e| (2, e))?;
    chat_write_guard(allowed, &chat).map_err(|e| (2, e))?;
    Ok(chat)
}

/// Delete, typing and reaction: one push into the self chat.
async fn write_self(
    requested: Option<&str>,
    build: impl FnOnce(String) -> WriteRequest,
) -> Result<(), Failure> {
    let allowed = write_only()?;
    let session = load_session()?;
    let chat = guarded_self_chat(requested, &session.identity.guid, allowed.as_deref())?;
    let (client, _events) = connect(&session, ClientConfig::production()).await?;
    print_committed(&client.push(build(chat)).await.map_err(fail)?);
    Ok(())
}

/// One write into any chat or thread; the caller names it on purpose. `chat` is the chat
/// `request` is addressed to, for `guard`: [`chat_write_guard`] or [`named_guard`].
async fn write_named(
    guard: fn(Option<&str>, &str) -> Result<(), String>,
    chat: &str,
    request: WriteRequest,
) -> Result<(), Failure> {
    let allowed = write_only()?;
    guard(allowed.as_deref(), chat).map_err(|e| (2, e))?;
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    print_committed(&client.push(request).await.map_err(write_failure)?);
    Ok(())
}

const WRITE_ONLY_VAR: &str = "BT_WRITE_ONLY_CHAT";

/// `BT_WRITE_ONLY_CHAT` as the desktop app reads it: unset means no limit; set, it must name a
/// chat (a blank value is an error, not "no limit").
fn parse_write_only(value: Option<String>) -> Result<Option<String>, String> {
    match value {
        None => Ok(None),
        Some(chat) if chat.trim().is_empty() => Err(format!("{WRITE_ONLY_VAR} is set but empty")),
        Some(chat) => Ok(Some(chat)),
    }
}

/// The limit from the environment; a usage-class failure (exit 2) when the value is unusable.
/// A value that is not valid unicode cannot name a chat, so it refuses instead of lifting the limit.
fn write_only() -> Result<Option<String>, Failure> {
    let value = match std::env::var(WRITE_ONLY_VAR) {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err((2, format!("{WRITE_ONLY_VAR} is not valid unicode")));
        }
    };
    parse_write_only(value).map_err(|e| (2, e))
}

/// A write into `chat` is allowed when no limit is set or the limit names that chat. A refusal
/// names neither chat: a chat id is the account's data and stderr is logged. Every guarded write
/// goes through here (the `*-self` commands, `typing`, `mute`, and the strict ones by way of
/// [`named_guard`]).
fn chat_write_guard(allowed: Option<&str>, chat: &str) -> Result<(), String> {
    match allowed {
        Some(allowed) if allowed != chat => Err(format!(
            "refusing a write to a chat the limit does not name: {WRITE_ONLY_VAR} limits writes to one other chat; nothing was sent"
        )),
        _ => Ok(()),
    }
}

/// The strict guard: the write goes out only when a limit is set and names its chat or thread.
/// An unset `BT_WRITE_ONLY_CHAT` does not lift it.
fn named_guard(allowed: Option<&str>, chat: &str) -> Result<(), String> {
    match allowed {
        None => Err(format!(
            "refusing a write: this command needs {WRITE_ONLY_VAR} set to its target, and it is not set; nothing was sent"
        )),
        allowed => chat_write_guard(allowed, chat),
    }
}

/// Creating a chat writes outside any one chat and a new chat cannot be the named one, so any
/// limit refuses it, whatever the target. The refusal does not name the limit.
fn creation_guard(allowed: Option<&str>) -> Result<(), Failure> {
    match allowed {
        Some(_) => Err((
            2,
            format!(
                "refusing to create a chat: {WRITE_ONLY_VAR} limits writes to one chat, and a new chat can never be that chat; nothing was sent"
            ),
        )),
        None => Ok(()),
    }
}

async fn me() -> Result<(), Failure> {
    let session = load_session()?;
    let identity = bootstrap(&RegistryEndpoints::production(), &session.cookies)
        .await
        .map_err(|e| (1, e.to_string()))?;
    println!("uid: {}", identity.uid.as_deref().unwrap_or("-"));
    println!("guid: {}", identity.guid);
    println!(
        "display name: {}",
        identity.display_name.as_deref().unwrap_or("-")
    );
    Ok(())
}

/// Starts the client and waits until the push socket is subscribed, so requests do not fail offline.
async fn connect(session: &Session, config: ClientConfig) -> Result<(Client, XivaEvents), Failure> {
    let (client, events, subscription_id) = connect_silent(session, config).await?;
    println!("connected, subscription-id: {subscription_id}");
    Ok((client, events))
}

/// `connect` without the banner, for the research download whose output is restricted.
async fn connect_silent(
    session: &Session,
    config: ClientConfig,
) -> Result<(Client, XivaEvents, String), Failure> {
    let (client, mut events) = Client::start(session, config).map_err(fail)?;
    let wait = async {
        loop {
            match events.recv().await {
                Some(XivaEvent::Connected { subscription_id }) => return Ok(subscription_id),
                Some(XivaEvent::SessionExpired) => return Err(fail(ProtoError::SessionExpired)),
                Some(_) => {}
                None => return Err((1, "connection task stopped".to_owned())),
            }
        }
    };
    let subscription_id = tokio::time::timeout(CONNECT_TIMEOUT, wait)
        .await
        .map_err(|_| (1, "timed out waiting for the push socket".to_owned()))??;
    Ok((client, events, subscription_id))
}

async fn chats(mode: ChatsMode) -> Result<(), Failure> {
    let (client, _events, subscription_id) =
        connect_silent(&load_session()?, ClientConfig::production()).await?;
    if mode.announces_connection() {
        println!("connected, subscription-id: {subscription_id}");
    }
    let list = client.chat_list().await.map_err(fail)?;
    match mode {
        ChatsMode::List => {
            for chat in &list {
                println!("{}", chat_line(chat));
            }
        }
        ChatsMode::Keys => {
            for line in chats_keys_output(&list) {
                println!("{line}");
            }
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum ChatsMode {
    List,
    Keys,
}

impl ChatsMode {
    /// The list keeps the `connect` banner like the other commands; the key report is names and
    /// counts only, so nothing else (a subscription id included) reaches stdout.
    fn announces_connection(&self) -> bool {
        matches!(self, ChatsMode::List)
    }
}

/// The arguments after `chats`: none (the list) or the single flag `--keys`.
fn chats_mode(flags: &[&str]) -> Option<ChatsMode> {
    match flags {
        [] => Some(ChatsMode::List),
        ["--keys"] => Some(ChatsMode::Keys),
        _ => None,
    }
}

/// How many entries carry one key, and how many of them per JSON value type (`null`, `bool`,
/// `number`, `string`, `array`, `object`). The values themselves are never kept.
#[derive(Debug, Default)]
struct KeyCount {
    total: usize,
    types: BTreeMap<&'static str, usize>,
}

/// The key counts of the objects found at one level.
#[derive(Debug, Default)]
struct LevelCounts {
    entries: usize,
    keys: BTreeMap<String, KeyCount>,
}

impl LevelCounts {
    fn add(&mut self, object: &serde_json::Map<String, serde_json::Value>) {
        self.entries += 1;
        for (name, value) in object {
            let count = self.keys.entry(name.clone()).or_default();
            count.total += 1;
            *count.types.entry(json_type(value)).or_default() += 1;
        }
    }
}

/// Key-name counts over the raw chat entries: the top level (`entries` counts every entry, `top`
/// the keys of those that are objects) and the objects under `ChatInfo` and `PrivateChatInfo`
/// (only entries that carry an object there).
#[derive(Debug, Default)]
struct ChatKeyCounts {
    entries: usize,
    top: LevelCounts,
    chat_info: LevelCounts,
    private_info: LevelCounts,
}

fn json_type(value: &serde_json::Value) -> &'static str {
    use serde_json::Value;
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Counts the keys of `WireChat.raw` (the entry without `Messages`). An entry that is not an
/// object counts as an entry with no keys.
fn key_counts(chats: &[WireChat]) -> ChatKeyCounts {
    let mut counts = ChatKeyCounts::default();
    for chat in chats {
        counts.entries += 1;
        let Some(object) = chat.raw.as_object() else {
            continue;
        };
        counts.top.add(object);
        if let Some(info) = object
            .get("ChatInfo")
            .and_then(serde_json::Value::as_object)
        {
            counts.chat_info.add(info);
        }
        if let Some(info) = object
            .get("PrivateChatInfo")
            .and_then(serde_json::Value::as_object)
        {
            counts.private_info.add(info);
        }
    }
    counts
}

fn key_lines(keys: &BTreeMap<String, KeyCount>) -> impl Iterator<Item = String> + '_ {
    keys.iter().map(|(name, key)| {
        let types: Vec<String> = key.types.iter().map(|(t, n)| format!("{t}={n}")).collect();
        format!("{name}\t{}\t{}", key.total, types.join(","))
    })
}

/// The `chats --keys` output: the entry count, then one `name<TAB>count<TAB>type=n,...` line per
/// sorted key, for the top level and for the objects under `ChatInfo` and `PrivateChatInfo`.
fn key_report(counts: &ChatKeyCounts) -> Vec<String> {
    let mut lines = vec![format!("entries={}", counts.entries)];
    lines.extend(key_lines(&counts.top.keys));
    for (label, level) in [
        ("ChatInfo", &counts.chat_info),
        ("PrivateChatInfo", &counts.private_info),
    ] {
        lines.push(format!("{label} entries={}", level.entries));
        lines.extend(key_lines(&level.keys));
    }
    lines
}

/// The `chats --keys` output: the key report, then the thread-shaped id counts of the list.
fn chats_keys_output(chats: &[WireChat]) -> Vec<String> {
    let mut lines = key_report(&key_counts(chats));
    lines.push(thread_ids_line(chats.iter().map(|chat| chat.id.as_str())));
    lines
}

/// One `chats` row: id, kind, title, unread (with the muted flag and, for a chat that has one,
/// the pinned message's timestamp), activity timestamp, last message.
fn chat_line(chat: &WireChat) -> String {
    let preview = chat.last_message.as_ref().map(describe).unwrap_or_default();
    format!(
        "{}\t{:?}\t{}\tunread={}{}{}\tts={}\t{preview}",
        chat.id,
        chat.kind,
        chat.title.as_deref().unwrap_or("-"),
        chat.unread,
        if chat.muted { " muted" } else { "" },
        chat.pinned
            .map_or_else(String::new, |t| format!(" pinned={t}")),
        chat.last_activity
            .map_or_else(|| "-".to_owned(), |t| t.to_string()),
    )
}

async fn history(chat: &str, before: Option<i64>) -> Result<(), Failure> {
    let (client, _events) = connect(&load_session()?, ClientConfig::production()).await?;
    let page = client.history(chat, before).await.map_err(fail)?;
    for message in &page.messages {
        println!("{}", describe(message));
    }
    println!(
        "-- {} messages, reached_start={}, skipped={}",
        page.messages.len(),
        page.reached_start,
        page.skipped
    );
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct SearchFlags {
    entities: Vec<SearchEntity>,
    limit: u32,
}

/// `[--entities messages,users,chats] [--limit <n>]` in any order, each at most once. `contacts`
/// and every other name are refused (the request type cannot express them); a limit is at least 1.
fn search_flags(mut flags: &[&str]) -> Option<SearchFlags> {
    let (mut entities, mut limit) = (None, None);
    while let [name, value, rest @ ..] = flags {
        match *name {
            "--entities" if entities.is_none() => entities = Some(search_entities(value)?),
            "--limit" if limit.is_none() => {
                limit = Some(value.parse::<u32>().ok().filter(|n| *n > 0)?)
            }
            _ => return None,
        }
        flags = rest;
    }
    flags.is_empty().then(|| SearchFlags {
        entities: entities.unwrap_or_else(|| {
            vec![
                SearchEntity::Messages,
                SearchEntity::Users,
                SearchEntity::Chats,
            ]
        }),
        limit: limit.unwrap_or(SEARCH_LIMIT),
    })
}

/// A comma-separated, duplicate-free list of entity names.
fn search_entities(list: &str) -> Option<Vec<SearchEntity>> {
    let mut entities = Vec::new();
    for name in list.split(',') {
        let entity = [
            SearchEntity::Messages,
            SearchEntity::Users,
            SearchEntity::Chats,
        ]
        .into_iter()
        .find(|e| e.wire_name() == name)?;
        if entities.contains(&entity) {
            return None;
        }
        entities.push(entity);
    }
    Some(entities)
}

fn print_search_set(entity: SearchEntity, set: &SearchSet) {
    println!(
        "{}: total={} limit={} page={} pages={}",
        entity.wire_name(),
        set.total,
        set.limit,
        set.page,
        set.pages
    );
    for item in &set.items {
        println!("{item}");
    }
}

/// One registry `search` (HTTP, bare cookie): the first page of every requested entity.
async fn search(query: &str, flags: SearchFlags) -> Result<(), Failure> {
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    let reply = client
        .search_with(query, flags.limit, &flags.entities)
        .await
        .map_err(fail)?;
    for entity in flags.entities {
        let set = match entity {
            SearchEntity::Messages => &reply.messages,
            SearchEntity::Users => &reply.users,
            SearchEntity::Chats => &reply.chats,
        };
        print_search_set(entity, set);
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct SearchChatArgs {
    chat: String,
    query: String,
    important_only: bool,
}

/// `<chat> <query> [--important]`: the chat is not empty, the query may be (the importance filter
/// is asked with none), and the flag appears at most once.
fn search_chat_args(rest: &[&str]) -> Option<SearchChatArgs> {
    let [chat, query, flags @ ..] = rest else {
        return None;
    };
    let important_only = match flags {
        [] => false,
        ["--important"] => true,
        _ => return None,
    };
    (!chat.is_empty()).then(|| SearchChatArgs {
        chat: (*chat).to_owned(),
        query: (*query).to_owned(),
        important_only,
    })
}

/// Whether the hits run newest first: `true` when every step goes down (or stays), `false` when
/// every step goes up, `unknown` for fewer than two different times or a mixed order.
fn newest_first(hits: &[yandex_proto::search::WireSearchMessage]) -> &'static str {
    let down = hits.windows(2).all(|w| w[0].timestamp >= w[1].timestamp);
    let up = hits.windows(2).all(|w| w[0].timestamp <= w[1].timestamp);
    match (down, up) {
        (true, false) => "true",
        (false, true) => "false",
        _ => "unknown",
    }
}

/// The report of one `search-chat`: counts and booleans, nothing the reply carries as a value.
fn in_chat_report(reply: &InChatReply, limit: u32) -> Vec<String> {
    let items = reply.set.items.len();
    let texts = reply
        .hits
        .iter()
        .filter(|hit| matches!(hit.body, WireBody::Text(_)))
        .count();
    vec![
        format!(
            "search-chat items={items} hits={} foreign={} skipped={} limit={limit} full={}",
            reply.hits.len(),
            reply.foreign,
            reply.skipped,
            items == limit as usize,
        ),
        format!(
            "search-chat envelope total={} limit={} page={} pages={}",
            reply.set.total, reply.set.limit, reply.set.page, reply.set.pages
        ),
        format!(
            "search-chat order newest-first={}",
            newest_first(&reply.hits)
        ),
        format!(
            "search-chat bodies text={texts} other={}",
            reply.hits.len() - texts
        ),
    ]
}

/// One registry `search` of one chat (HTTP, bare cookie): the first page, reported as counts.
async fn search_chat(args: SearchChatArgs) -> Result<(), Failure> {
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    let reply = client
        .search_in_chat(
            &args.chat,
            &args.query,
            IN_CHAT_SEARCH_LIMIT,
            args.important_only,
        )
        .await
        .map_err(fail)?;
    for line in in_chat_report(&reply, IN_CHAT_SEARCH_LIMIT) {
        println!("{line}");
    }
    Ok(())
}

/// What `media` is asked for: the list, a page size and whether a second page follows.
#[derive(Debug, PartialEq, Eq)]
struct MediaArgs {
    chat: String,
    kind: MediaKind,
    limit: u32,
    next_page: bool,
}

fn media_kind(word: &str) -> Option<MediaKind> {
    match word {
        "files" => Some(MediaKind::File),
        "links" => Some(MediaKind::Link),
        "media" => Some(MediaKind::Media),
        "important" => Some(MediaKind::Important),
        _ => None,
    }
}

fn media_word(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::File => "files",
        MediaKind::Link => "links",
        MediaKind::Media => "media",
        MediaKind::Important => "important",
    }
}

/// `<chat> files|links|media|important [--limit <n>] [--next-page]`: the chat is not empty, the
/// limit is at least 1, each flag appears at most once, in any order.
fn media_args(rest: &[&str]) -> Option<MediaArgs> {
    let [chat, kind, flags @ ..] = rest else {
        return None;
    };
    let kind = media_kind(kind)?;
    let (mut limit, mut next_page) = (None, false);
    let mut flags = flags.iter().copied();
    while let Some(flag) = flags.next() {
        match flag {
            "--limit" if limit.is_none() => {
                limit = Some(flags.next()?.parse::<u32>().ok().filter(|n| *n >= 1)?);
            }
            "--next-page" if !next_page => next_page = true,
            _ => return None,
        }
    }
    (!chat.is_empty()).then(|| MediaArgs {
        chat: (*chat).to_owned(),
        kind,
        limit: limit.unwrap_or(MEDIA_PAGE),
        next_page,
    })
}

/// A reply flag as a word: `true`, `false`, or `absent` when the reply does not carry it.
fn flag_word(flag: Option<bool>) -> &'static str {
    match flag {
        Some(true) => "true",
        Some(false) => "false",
        None => "absent",
    }
}

/// The timestamps of the rows of a reply's `messages`, in wire order (a row without one is left
/// out). Used for counts and comparisons only; never printed.
fn media_row_times(data: &serde_json::Value) -> Vec<i64> {
    data.get("messages")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            row.get("ServerMessage")?
                .get("ServerMessageInfo")?
                .get("Timestamp")?
                .as_i64()
        })
        .collect()
}

/// Whether the rows run oldest first: `true` when every step goes up (or stays), `false` when
/// every step goes down, `unknown` for fewer than two different times or a mixed order.
fn oldest_first(times: &[i64]) -> &'static str {
    let up = times.windows(2).all(|w| w[0] <= w[1]);
    let down = times.windows(2).all(|w| w[0] >= w[1]);
    match (up, down) {
        (true, false) => "true",
        (false, true) => "false",
        _ => "unknown",
    }
}

/// How `metadata` stands against `messages`: absent, parallel (the same length), shorter, longer.
fn metadata_word(data: &serde_json::Value) -> &'static str {
    let len = |key: &str| {
        data.get(key)
            .and_then(serde_json::Value::as_array)
            .map(Vec::len)
    };
    let messages = len("messages").unwrap_or(0);
    match len("metadata") {
        None => "absent",
        Some(n) if n == messages => "parallel",
        Some(n) if n < messages => "shorter",
        Some(_) => "longer",
    }
}

/// One line that counts what the items of a page hold, by the list asked for.
fn media_items_line(kind: MediaKind, page: &MediaPage) -> String {
    let word = media_word(kind);
    match kind {
        MediaKind::File => {
            let files: Vec<_> = page
                .items
                .iter()
                .filter_map(|item| match item {
                    MediaItem::File(file) => Some(file),
                    _ => None,
                })
                .collect();
            format!(
                "media {word} files={} named={} sized={} senders={} forwarded={}",
                files.len(),
                files.iter().filter(|f| f.file.name.is_some()).count(),
                files.iter().filter(|f| f.file.size.is_some()).count(),
                files.iter().filter(|f| f.from.is_some()).count(),
                files.iter().filter(|f| f.forwarded).count(),
            )
        }
        MediaKind::Link => {
            let links: Vec<_> = page
                .items
                .iter()
                .filter_map(|item| match item {
                    MediaItem::Link(link) => Some(link),
                    _ => None,
                })
                .collect();
            let mut stamps: Vec<i64> = links.iter().map(|l| l.timestamp).collect();
            stamps.dedup();
            format!(
                "media {word} addresses={} titled={} messages={}",
                links.len(),
                links.iter().filter(|l| l.title.is_some()).count(),
                stamps.len(),
            )
        }
        MediaKind::Media | MediaKind::Important => {
            let messages: Vec<_> = page
                .items
                .iter()
                .filter_map(|item| match item {
                    MediaItem::Message(message) => Some(message),
                    _ => None,
                })
                .collect();
            let count =
                |wanted: fn(&WireBody) -> bool| messages.iter().filter(|m| wanted(&m.body)).count();
            let text = count(|b| matches!(b, WireBody::Text(_)));
            let image = count(|b| matches!(b, WireBody::Image(_)));
            let gallery = count(|b| matches!(b, WireBody::Gallery { .. }));
            let file = count(|b| {
                matches!(
                    b,
                    WireBody::File(_) | WireBody::Video(_) | WireBody::Voice { .. }
                )
            });
            format!(
                "media {word} messages={} text={text} image={image} gallery={gallery} file={file} other={} important={}",
                messages.len(),
                messages.len() - text - image - gallery - file,
                messages.iter().filter(|m| m.important).count(),
            )
        }
    }
}

/// The report of one `media` page: counts, words and key paths, nothing the reply carries as a
/// value.
fn media_report(
    kind: MediaKind,
    limit: u32,
    page: &MediaPage,
    data: &serde_json::Value,
) -> Vec<String> {
    let word = media_word(kind);
    let mut lines = vec![
        format!(
            "media {word} rows={} items={} foreign={} skipped={} limit={limit} full={}",
            page.rows,
            page.items.len(),
            page.foreign,
            page.skipped,
            page.rows == limit as usize,
        ),
        format!(
            "media {word} info has-prev={} has-next={} more={}",
            flag_word(page.has_prev),
            flag_word(page.has_next),
            page.more(limit),
        ),
        format!(
            "media {word} wire order oldest-first={} metadata={}",
            oldest_first(&media_row_times(data)),
            metadata_word(data),
        ),
        media_items_line(kind, page),
        format!("media {word} envelope"),
    ];
    let mut shape = Shape::scrubbed();
    shape.add_root(data);
    lines.extend(shape.lines());
    lines
}

/// The line of the second page of `--next-page`: its counts and whether it holds older rows only.
fn media_next_report(
    kind: MediaKind,
    first: &MediaPage,
    page: &MediaPage,
    data: &serde_json::Value,
) -> String {
    let times = media_row_times(data);
    let older_only = match (first.oldest, times.is_empty()) {
        (Some(oldest), false) => (times.iter().all(|t| *t < oldest)).to_string(),
        _ => "unknown".to_owned(),
    };
    format!(
        "media {} next-page rows={} items={} foreign={} skipped={} has-prev={} older-only={older_only}",
        media_word(kind),
        page.rows,
        page.items.len(),
        page.foreign,
        page.skipped,
        flag_word(page.has_prev),
    )
}

/// One registry `get_media_messages` (HTTP, bare cookie): the newest page, reported as counts,
/// and with `--next-page` the page before it.
async fn media(args: MediaArgs) -> Result<(), Failure> {
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    let data = client
        .media_raw(&args.chat, args.kind, None, args.limit)
        .await
        .map_err(fail)?;
    let page = parse_media_list(&data, &args.chat, args.kind).map_err(fail)?;
    for line in media_report(args.kind, args.limit, &page, &data) {
        println!("{line}");
    }
    if args.next_page {
        let Some(pivot) = page.next_pivot() else {
            println!(
                "media {} next-page none: the first page has no rows",
                media_word(args.kind)
            );
            return Ok(());
        };
        let next = client
            .media_raw(&args.chat, args.kind, Some(pivot), args.limit)
            .await
            .map_err(fail)?;
        let second = parse_media_list(&next, &args.chat, args.kind).map_err(fail)?;
        println!("{}", media_next_report(args.kind, &page, &second, &next));
    }
    Ok(())
}

/// The signed-in account's own `whoami` reply, parsed (guid, name, avatar id, status text).
async fn whoami() -> Result<(), Failure> {
    let (client, _events) = connect(&load_session()?, ClientConfig::production()).await?;
    println!("{:#?}", client.whoami().await.map_err(fail)?);
    Ok(())
}

/// Whom `user-keys` asks about.
#[derive(Debug, PartialEq, Eq)]
enum KeysSubject<'a> {
    Guid(&'a str),
    /// The two guids of a private chat id `<partner>_<own>`.
    Partner {
        partner: &'a str,
        own: &'a str,
    },
}

/// What `user-keys` asks for: a user, a random unknown guid, or both, and optionally the
/// socket `whoami` for the user.
#[derive(Debug, PartialEq, Eq)]
struct UserKeys<'a> {
    subject: Option<KeysSubject<'a>>,
    whoami: bool,
    unknown: bool,
}

/// The partner and own guid of a private chat id `<partner>_<own>`; `None` for anything else
/// (no or several separators, an empty part, a `/` as in a group chat id, whitespace).
fn private_chat_guids(chat: &str) -> Option<(&str, &str)> {
    let plain = |guid: &str| {
        !guid.is_empty() && !guid.contains(['_', '/']) && !guid.contains(char::is_whitespace)
    };
    let (partner, own) = chat.split_once('_')?;
    (plain(partner) && plain(own)).then_some((partner, own))
}

/// The arguments after `user-keys`: a guid or `--partner <private chat id>` (not both), and
/// `--whoami` (needs the user) and `--unknown`, each at most once, in any order. Nothing to
/// ask, a blank or flag-looking guid, a malformed chat id or any other flag is a usage error.
fn user_keys_args<'a>(args: &[&'a str]) -> Option<UserKeys<'a>> {
    let mut parsed = UserKeys {
        subject: None,
        whoami: false,
        unknown: false,
    };
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        match arg {
            "--whoami" if !parsed.whoami => parsed.whoami = true,
            "--unknown" if !parsed.unknown => parsed.unknown = true,
            "--partner" if parsed.subject.is_none() => {
                let (partner, own) = private_chat_guids(args.next()?)?;
                parsed.subject = Some(KeysSubject::Partner { partner, own });
            }
            guid if parsed.subject.is_none()
                && !guid.starts_with('-')
                && !guid.trim().is_empty() =>
            {
                parsed.subject = Some(KeysSubject::Guid(guid));
            }
            _ => return None,
        }
    }
    (parsed.subject.is_some() || (parsed.unknown && !parsed.whoami)).then_some(parsed)
}

/// The path whose string values are printed: the contact types are a closed vocabulary.
const TYPE_WORDS_PATH: &str = "contacts[].type";
const OTHER_WORD: &str = "<other>";

/// The kind of a JSON value as `user-keys` prints it; an array carries its length.
fn value_kind(value: &serde_json::Value) -> String {
    use serde_json::Value;
    match value {
        Value::Array(items) => format!("array[{}]", items.len()),
        other => json_type(other).to_owned(),
    }
}

/// A contact type as printed: a short lowercase word, else `<other>`, so that a free-text value
/// never reaches the output.
fn type_word(word: &str) -> String {
    let plain = (1..=32).contains(&word.len())
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    let shown = if plain { word } else { OTHER_WORD };
    shown.to_owned()
}

/// Key paths of JSON values with the kinds seen at each (array elements merged under `path[]`),
/// and the `contacts[].type` words. Values are never stored, only their kind (and the words).
#[derive(Debug, Default)]
struct Shape {
    kinds: BTreeMap<String, BTreeSet<String>>,
    words: BTreeSet<String>,
    /// Prints a map key that is not a plain field name as `<key>` (see [`Shape::key`]).
    scrub: bool,
}

impl Shape {
    /// A shape that never prints a key which could be an id: the thread replies carry maps whose
    /// keys are not fixed field names.
    fn scrubbed() -> Self {
        Self {
            scrub: true,
            ..Self::default()
        }
    }

    /// `key` as it is printed: itself, or `<key>` when this shape scrubs and `key` is not a plain
    /// field name (an ASCII letter then at most 47 letters, digits or `_`, and not a long run of
    /// hex digits, which an id without dashes would be).
    fn key(&self, key: &str) -> String {
        if !self.scrub || is_field_name(key) {
            key.to_owned()
        } else {
            "<key>".to_owned()
        }
    }

    /// Records the kind of `value` at `path` without looking inside it.
    fn note(&mut self, path: &str, value: &serde_json::Value) {
        self.kinds
            .entry(path.to_owned())
            .or_default()
            .insert(value_kind(value));
    }

    fn add(&mut self, path: &str, value: &serde_json::Value) {
        use serde_json::Value;
        self.note(path, value);
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    let key = self.key(key);
                    self.add(&format!("{path}.{key}"), child);
                }
            }
            Value::Array(items) => {
                let element = format!("{path}[]");
                for item in items {
                    self.add(&element, item);
                }
            }
            Value::String(word) if path == TYPE_WORDS_PATH => {
                self.words.insert(type_word(word));
            }
            _ => {}
        }
    }

    /// Adds `value` as a root: an object contributes its keys, anything else `(root)`.
    fn add_root(&mut self, value: &serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    let key = self.key(key);
                    self.add(&key, child);
                }
            }
            other => self.add("(root)", other),
        }
    }

    /// One `path<TAB>kinds` line per path, sorted.
    fn lines(&self) -> impl Iterator<Item = String> + '_ {
        self.kinds.iter().map(|(path, kinds)| {
            let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
            format!("{path}\t{}", kinds.join("|"))
        })
    }
}

/// The report of a `get_users_data` reply (`data` object `{users: [...]}`, or a bare array):
/// `<label> users=<n>`, the key paths of the user records, the contact type words when the
/// records carry `contacts[].type`, then `<label> envelope` and the key paths around the records.
/// Only shapes, plus the type words.
fn users_report(label: &str, data: &serde_json::Value) -> Vec<String> {
    use serde_json::Value;
    let mut envelope = Shape::default();
    let users = match data {
        Value::Array(users) => {
            envelope.note("(root)", data);
            Some(users)
        }
        Value::Object(map) => {
            for (key, value) in map {
                if key == "users" {
                    envelope.note(key, value);
                } else {
                    envelope.add(key, value);
                }
            }
            map.get("users").and_then(Value::as_array)
        }
        other => {
            envelope.add("(root)", other);
            None
        }
    };
    let mut records = Shape::default();
    for user in users.into_iter().flatten() {
        records.add_root(user);
    }
    let count = users.map_or_else(|| "-".to_owned(), |users| users.len().to_string());
    let mut lines = vec![format!("{label} users={count}")];
    lines.extend(records.lines());
    if records.kinds.contains_key(TYPE_WORDS_PATH) {
        let words: Vec<&str> = records.words.iter().map(String::as_str).collect();
        let words = if words.is_empty() {
            "-".to_owned()
        } else {
            words.join(",")
        };
        lines.push(format!("{TYPE_WORDS_PATH} words: {words}"));
    }
    lines.push(format!("{label} envelope"));
    lines.extend(envelope.lines());
    lines
}

/// The report of a socket `whoami` reply for `asked`: `whoami`, whether `UserInfo.Guid` is the
/// guid asked, and the key paths of the reply.
fn whoami_report(reply: &serde_json::Value, asked: &str) -> Vec<String> {
    let same = reply
        .pointer("/UserInfo/Guid")
        .and_then(serde_json::Value::as_str)
        == Some(asked);
    let mut shape = Shape::default();
    shape.add_root(reply);
    let mut lines = vec![
        "whoami".to_owned(),
        format!("UserInfo.Guid == asked: {same}"),
    ];
    lines.extend(shape.lines());
    lines
}

/// Whether a protocol error is the server refusing the request: a refused status of a socket
/// reply (`status 4 ENTITY_NOT_FOUND`) or the registry's error code (`get_users_data failed:
/// <code>`). A mismatched `RequestId`, a transport error, a non-JSON body, a reply without
/// `data` and a failed reply without an error code (the registry client then writes `unknown`)
/// are broken exchanges, not answers.
fn is_server_refusal(text: &str) -> bool {
    let refused_status = text
        .strip_prefix("status ")
        .and_then(|rest| rest.split(' ').next())
        .is_some_and(|status| status.parse::<i64>().is_ok());
    let refused_code = text
        .strip_prefix("get_users_data failed: ")
        .is_some_and(|code| !code.is_empty() && code != "unknown");
    refused_status || refused_code
}

/// A server refusal is an answer worth recording, so the run goes on with a line saying so;
/// anything else (offline, expired session, a broken or unreadable reply) fails the run.
fn refusal_line(label: &str, error: ProtoError) -> Result<String, Failure> {
    if matches!(&error, ProtoError::Protocol(text) if is_server_refusal(text)) {
        Ok(format!("{label} refused: {}", fail(error).1))
    } else {
        Err(fail(error))
    }
}

/// Prints the shapes of the registry's user record (and the socket `whoami` for the same guid),
/// and of the answer for a random unknown guid. Reads only; no guid and no value but the contact
/// type words reaches stdout, stderr or the log.
async fn user_keys(args: UserKeys<'_>) -> Result<(), Failure> {
    let session = load_session()?;
    let asked = match args.subject {
        None => None,
        Some(KeysSubject::Guid(guid)) => Some(guid),
        Some(KeysSubject::Partner { partner, own }) => {
            if own != session.identity.guid {
                return Err((
                    2,
                    "refusing: the chat id is not a private chat of the signed-in account"
                        .to_owned(),
                ));
            }
            Some(partner)
        }
    };
    let (client, _events) = if args.whoami {
        let (client, events, _) = connect_silent(&session, ClientConfig::production()).await?;
        (client, events)
    } else {
        Client::start(&session, ClientConfig::production()).map_err(fail)?
    };
    let print = |lines: Vec<String>| lines.iter().for_each(|line| println!("{line}"));
    if let Some(guid) = asked {
        let data = client.users_raw(&[guid.to_owned()]).await.map_err(fail)?;
        print(users_report("get_users_data", &data));
        if args.whoami {
            match client.whoami_raw(guid).await {
                Ok(reply) => match check_status(&reply) {
                    Ok(()) => print(whoami_report(&reply, guid)),
                    Err(e) => println!("{}", refusal_line("whoami", e)?),
                },
                Err(e) => println!("{}", refusal_line("whoami", e)?),
            }
        }
    }
    if args.unknown {
        let random = uuid::Uuid::new_v4().to_string();
        match client.users_raw(&[random]).await {
            Ok(data) => print(users_report("unknown", &data)),
            Err(e) => println!("{}", refusal_line("unknown", e)?),
        }
    }
    Ok(())
}

/// The first page (50 users) of the members of one group chat (`get_chat_members`, registry,
/// bare cookie), parsed.
async fn members(chat: &str) -> Result<(), Failure> {
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    eprintln!("members of {chat} via get_chat_members");
    println!(
        "{:#?}",
        client
            .members(chat, MEMBERS_PAGE, None)
            .await
            .map_err(fail)?
    );
    Ok(())
}

/// What `reactors <chat> <micros> [flags]` asks for.
#[derive(Debug, PartialEq, Eq)]
struct ReactorsArgs {
    chat: String,
    timestamp: i64,
    before: Option<i64>,
    limit: u32,
}

/// The arguments after `reactors`: `<chat> <micros> [--before <micros>] [--limit <n>]`, the flags
/// in any order and each at most once; a limit is at least 1. A missing timestamp, a malformed
/// number or any other flag (there is no `--mode`: the request form is fixed) is `None`, a usage
/// error.
fn reactors_args(args: &[&str]) -> Option<ReactorsArgs> {
    let [chat, timestamp, flags @ ..] = args else {
        return None;
    };
    let timestamp = timestamp.parse::<i64>().ok()?;
    let (mut before, mut limit) = (None, None);
    let mut flags = flags;
    while let [name, value, rest @ ..] = flags {
        match *name {
            "--before" if before.is_none() => before = Some(value.parse::<i64>().ok()?),
            "--limit" if limit.is_none() => {
                limit = Some(value.parse::<u32>().ok().filter(|n| *n > 0)?)
            }
            _ => return None,
        }
        flags = rest;
    }
    flags.is_empty().then(|| ReactorsArgs {
        chat: (*chat).to_owned(),
        timestamp,
        before,
        limit: limit.unwrap_or(REACTORS_PAGE),
    })
}

/// One page of the users who reacted to a message (socket `list_reactions`, `Mode` 0), parsed.
/// A read: nothing is written, so `BT_WRITE_ONLY_CHAT` does not apply.
async fn reactors(args: ReactorsArgs) -> Result<(), Failure> {
    let (client, _events) = connect(&load_session()?, ClientConfig::production()).await?;
    eprintln!(
        "reactors of {} at {} (before {:?}, limit {}) via list_reactions",
        args.chat, args.timestamp, args.before, args.limit
    );
    println!(
        "{:#?}",
        client
            .reactors(&args.chat, args.timestamp, args.before, args.limit)
            .await
            .map_err(fail)?
    );
    Ok(())
}

/// Whether `key` looks like a fixed field name of the protocol and not like data used as a key.
fn is_field_name(key: &str) -> bool {
    key.len() <= 48
        && key.starts_with(|c: char| c.is_ascii_alphabetic())
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !(key.len() >= 16 && key.chars().all(|c| c.is_ascii_hexdigit()))
}

/// A timestamp argument: microseconds, not negative.
fn micros(value: &str) -> Option<i64> {
    value.parse::<i64>().ok().filter(|t| *t >= 0)
}

/// A chat or thread id argument: not blank and not a flag.
fn id_arg(id: &str) -> bool {
    !id.trim().is_empty() && !id.starts_with('-')
}

/// What `threads [flags]` asks for. The output is the key report (and the re-read of
/// `--since-newest` / `--after-newest`), so there is no output mode: `--keys` is accepted for the
/// form the task names and changes nothing.
#[derive(Debug, PartialEq, Eq)]
struct ThreadsArgs {
    min_timestamp: Option<i64>,
    drop_parent: bool,
    /// Reads again with the newest `LastTsMcs` of the first answer as `MinTimestamp`, inside the
    /// command, so no time is typed or printed. Excludes `--min-ts` and `--after-newest`.
    since_newest: bool,
    /// The same re-read with the newest `LastTsMcs` plus one, the web client's resync cursor
    /// (research R2.7). Excludes `--min-ts` and `--since-newest`.
    after_newest: bool,
    /// `MessageDataFilter.OnlyTimestamps: true` in every request of the command.
    only_timestamps: bool,
    /// `MessageDataFilter.DropPayload: true` in every request of the command.
    drop_payload: bool,
    /// The body's `Limit` (a positive integer); the default `0` is the web client's value. With a
    /// limit the command also reads the default answer and prints `threads_limit_line`.
    limit: Option<u32>,
}

/// The arguments after `threads`:
/// `[--keys] [--min-ts <micros> | --since-newest | --after-newest] [--drop-parent]
/// [--only-timestamps] [--drop-payload] [--limit <n>]` in any order, each at most once; the
/// timestamp is a non-negative integer, the limit a positive one. Anything else is a usage error.
fn threads_args(flags: &[&str]) -> Option<ThreadsArgs> {
    let mut parsed = ThreadsArgs {
        min_timestamp: None,
        drop_parent: false,
        since_newest: false,
        after_newest: false,
        only_timestamps: false,
        drop_payload: false,
        limit: None,
    };
    let mut keys = false;
    let mut flags = flags.iter().copied();
    while let Some(flag) = flags.next() {
        match flag {
            "--keys" if !keys => keys = true,
            "--drop-parent" if !parsed.drop_parent => parsed.drop_parent = true,
            "--only-timestamps" if !parsed.only_timestamps => parsed.only_timestamps = true,
            "--drop-payload" if !parsed.drop_payload => parsed.drop_payload = true,
            "--since-newest" if !parsed.since_newest => parsed.since_newest = true,
            "--after-newest" if !parsed.after_newest => parsed.after_newest = true,
            "--min-ts" if parsed.min_timestamp.is_none() => {
                parsed.min_timestamp = Some(micros(flags.next()?)?);
            }
            "--limit" if parsed.limit.is_none() => {
                parsed.limit = Some(flags.next()?.parse::<u32>().ok().filter(|n| *n > 0)?);
            }
            _ => return None,
        }
    }
    let cursors = usize::from(parsed.since_newest)
        + usize::from(parsed.after_newest)
        + usize::from(parsed.min_timestamp.is_some());
    (cursors <= 1).then_some(parsed)
}

/// The arguments after `thread-parents`: one or more thread ids, no flag.
fn thread_parents_args(ids: &[&str]) -> Option<Vec<String>> {
    (!ids.is_empty() && ids.iter().all(|id| id_arg(id)))
        .then(|| ids.iter().map(|id| (*id).to_owned()).collect())
}

/// A position in a list: digits only (no sign), so a negative or fractional value is an error.
fn position_arg(value: &str) -> Option<usize> {
    (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}

/// Which thread `thread-history` reads: an id typed on the command line (the old form) or the
/// 0-based position in the server's order of the thread list, read inside the command.
#[derive(Debug, PartialEq, Eq)]
enum ThreadSelector {
    Id(String),
    Position(usize),
}

/// What `thread-history <id> | --thread <n> [flags]` asks for: the fields of one `history`
/// request, the thread id being the chat id, and whether to read the second page too. The output
/// is always key reports (`--keys` changes nothing).
#[derive(Debug, PartialEq, Eq)]
struct ThreadHistoryArgs {
    thread: ThreadSelector,
    before: Option<i64>,
    limit: u32,
    /// Reads a second page with the exclusive cursor set to the oldest message time of the first;
    /// excludes `--before`.
    next_page: bool,
    /// Keeps reading pages until one comes back empty; excludes `--before` and `--next-page`.
    to_end: bool,
}

/// The arguments after `thread-history`: an id or `--thread <n>`, then `[--before <micros> |
/// --next-page] [--limit <n>] [--keys]`, the flags in any order and each at most once; a limit is
/// at least 1 (default one history page).
fn thread_history_args(args: &[&str]) -> Option<ThreadHistoryArgs> {
    let (thread, flags) = match args {
        ["--thread", position, flags @ ..] => {
            (ThreadSelector::Position(position_arg(position)?), flags)
        }
        [chat, flags @ ..] if id_arg(chat) => (ThreadSelector::Id((*chat).to_owned()), flags),
        _ => return None,
    };
    let (mut before, mut limit, mut keys, mut next_page, mut to_end) =
        (None, None, false, false, false);
    let mut flags = flags.iter().copied();
    while let Some(flag) = flags.next() {
        match flag {
            "--keys" if !keys => keys = true,
            "--next-page" if !next_page => next_page = true,
            "--to-end" if !to_end => to_end = true,
            "--before" if before.is_none() => before = Some(micros(flags.next()?)?),
            "--limit" if limit.is_none() => {
                limit = Some(flags.next()?.parse::<u32>().ok().filter(|n| *n > 0)?);
            }
            _ => return None,
        }
    }
    (!(next_page && before.is_some()) && !(to_end && (next_page || before.is_some()))).then(|| {
        ThreadHistoryArgs {
            thread,
            before,
            limit: limit.unwrap_or(HISTORY_CHUNK),
            next_page,
            to_end,
        }
    })
}

/// The two reads of `thread-derived`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DerivedKind {
    /// A listed thread whose parent namespace the web client's radix-2 derivation refuses.
    Refused,
    /// A message whose derived thread id the account's thread list does not name.
    NoThread,
}

/// What `thread-derived <refused|no-thread> <n>` asks for: the kind and a 0-based position among
/// the candidates; nothing else, so no id is ever typed.
#[derive(Debug, PartialEq, Eq)]
struct ThreadDerivedArgs {
    kind: DerivedKind,
    position: usize,
}

fn thread_derived_args(args: &[&str]) -> Option<ThreadDerivedArgs> {
    let [kind, position] = args else {
        return None;
    };
    let kind = match *kind {
        "refused" => DerivedKind::Refused,
        "no-thread" => DerivedKind::NoThread,
        _ => return None,
    };
    Some(ThreadDerivedArgs {
        kind,
        position: position_arg(position)?,
    })
}

/// A time or id the server sends as a JSON integer or as a digit string.
fn json_micros(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => {
            s.parse().ok()
        }
        _ => None,
    }
}

/// The entries of a reply's `Chats`, none when it has no such array.
fn chat_entries(reply: &serde_json::Value) -> &[serde_json::Value] {
    reply
        .get("Chats")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The newest `LastTsMcs` of the entries of a thread list: the `MinTimestamp` of the re-read.
fn newest_last_ts(reply: &serde_json::Value) -> Option<i64> {
    chat_entries(reply)
        .iter()
        .filter_map(|entry| json_micros(entry.get("LastTsMcs")?))
        .max()
}

/// The `MinTimestamp` of the re-read: the newest time itself (`--since-newest`) or one past it
/// (`--after-newest`, the web client's `lastKnown + 1`); `None` when one past it does not fit.
fn reread_cursor(newest: i64, after: bool) -> Option<i64> {
    if after {
        newest.checked_add(1)
    } else {
        Some(newest)
    }
}

/// How many entry ids the two replies share (an entry with no id counts for neither): `300` shared
/// of two answers of 300 means the same entries again, `0` a different page.
fn shared_ids(first: &serde_json::Value, second: &serde_json::Value) -> usize {
    let first: BTreeSet<&str> = entry_ids(first)
        .into_iter()
        .filter(|id| !id.is_empty())
        .collect();
    entry_ids(second)
        .into_iter()
        .filter(|id| first.contains(id))
        .collect::<BTreeSet<_>>()
        .len()
}

/// The `ChatId` of every entry, an empty string for an entry that has none.
fn entry_ids(reply: &serde_json::Value) -> Vec<&str> {
    chat_entries(reply)
        .iter()
        .map(|entry| {
            entry
                .get("ChatId")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
        })
        .collect()
}

/// A thread id taken apart: `^1(\d\d)/(\d+)/(.+)_(\d{16})$` (research R2.8). `prefix` is the two
/// digits read in radix 10, `parent` the chat the thread hangs on (`<prefix>/<ns>/<uuid>`, or
/// the `<guid>_<guid>` pair for prefix 10) and `stamp` the parent message's time.
#[derive(Debug, PartialEq, Eq)]
struct ThreadParts {
    prefix: u32,
    parent: String,
    stamp: i64,
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn thread_parts(id: &str) -> Option<ThreadParts> {
    let (head, rest) = id.split_once('/')?;
    let prefix = head
        .strip_prefix('1')
        .filter(|digits| digits.len() == 2 && all_digits(digits))?;
    let (namespace, tail) = rest.split_once('/')?;
    let (parent, stamp) = tail.rsplit_once('_')?;
    if !all_digits(namespace) || parent.is_empty() || stamp.len() != 16 || !all_digits(stamp) {
        return None;
    }
    let prefix: u32 = prefix.parse().ok()?;
    let parent = if prefix == 10 {
        parent.to_owned()
    } else {
        format!("{prefix}/{namespace}/{parent}")
    };
    Some(ThreadParts {
        prefix,
        parent,
        stamp: stamp.parse().ok()?,
    })
}

/// The thread id of the message `stamp` of `parent`, derived by radix 10 (design D1): a private
/// chat `<guid>_<guid>` gives `110/0/<pair>_<stamp>`, a group or channel `N/ns/<uuid>` gives
/// `(100+N)/ns/<uuid>_<stamp>`. `None` for a stamp that is not 16 digits and a namespace over 99.
fn derived_thread_id(parent: &str, stamp: i64) -> Option<String> {
    if !(1_000_000_000_000_000..=9_999_999_999_999_999).contains(&stamp) {
        return None;
    }
    match parent.split_once('/') {
        None => Some(format!("110/0/{parent}_{stamp}")),
        Some((head, rest)) => {
            let namespace: u32 = (head.len() <= 2 && all_digits(head))
                .then(|| head.parse().ok())
                .flatten()?;
            Some(format!("{}/{rest}_{stamp}", 100 + namespace))
        }
    }
}

/// Whether the web client's derivation (`parseInt(prefix, 2)`) gives nothing for this thread's
/// parent namespace: a prefix with a digit other than 0 and 1. A private parent (prefix 10) is
/// derived by its own rule.
fn thread_prefix_refused(parts: &ThreadParts) -> bool {
    parts.prefix != 10
        && !parts
            .prefix
            .to_string()
            .bytes()
            .all(|digit| digit == b'0' || digit == b'1')
}

/// The ids among `ids` that are threads of a refused namespace, in the given order.
fn refused_threads<'a>(ids: &[&'a str]) -> Vec<&'a str> {
    ids.iter()
        .copied()
        .filter(|id| thread_parts(id).is_some_and(|parts| thread_prefix_refused(&parts)))
        .collect()
}

/// Whether a message has a thread, as its own `ServerMessageInfo.ThreadState.LastSeqNo` says:
/// `Some(true)` above 0, `Some(false)` at 0, and `None` when the state is missing or not a
/// non-negative number. The thread list names only the threads the account is in, so absence
/// from it says nothing; a missing state says nothing either.
fn message_thread_state(message: &serde_json::Value) -> Option<bool> {
    message
        .get("ServerMessageInfo")?
        .get("ThreadState")?
        .get("LastSeqNo")
        .and_then(json_micros)
        .filter(|seq| *seq >= 0)
        .map(|seq| seq > 0)
}

/// The derived thread ids of the chats' newest messages that the web client can derive (a
/// private chat, or a namespace made of the digits 0 and 1), that the thread list does not name
/// and whose message is not known to have a thread (`message_thread_state`), each with whether
/// its message is known to have none. The known ones come first, in the given order, then the
/// unknown ones. `chats` are `(chat id, newest message time, its thread state)`.
fn no_thread_candidates<'a>(
    chats: impl IntoIterator<Item = (&'a str, Option<i64>, Option<bool>)>,
    listed: &BTreeSet<&str>,
) -> Vec<(String, bool)> {
    let (known, unknown): (Vec<_>, Vec<_>) = chats
        .into_iter()
        .filter_map(|(chat, stamp, threaded)| {
            let id = derived_thread_id(chat, stamp?)?;
            let parts = thread_parts(&id)?;
            (threaded != Some(true)
                && !thread_prefix_refused(&parts)
                && !listed.contains(id.as_str()))
            .then_some((id, threaded == Some(false)))
        })
        .partition(|(_, known)| *known);
    known.into_iter().chain(unknown).collect()
}

/// How many of the candidates have a message known to have no thread and how many have one
/// whose state is unknown. Counts only.
fn thread_state_line(candidates: &[(String, bool)]) -> String {
    let known = candidates.iter().filter(|(_, known)| *known).count();
    format!(
        "thread-state: known={known} unknown={}",
        candidates.len() - known
    )
}

/// The one line about thread-shaped ids: how many have the shape, how many do not, and whether
/// the parent of any thread lies in a namespace the chat list hides. Counts and a word only.
fn thread_ids_line<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    let (mut shaped, mut other, mut hidden) = (0usize, 0usize, false);
    for id in ids {
        match thread_parts(id) {
            Some(parts) => {
                shaped += 1;
                hidden |= DEFAULT_EXCLUDED_NAMESPACES.contains(&parts.prefix);
            }
            None => other += 1,
        }
    }
    let hidden = if hidden { "yes" } else { "no" };
    format!("thread ids: shaped={shaped} other={other} parent-hidden={hidden}")
}

/// The report of a `history` reply, the output of the thread commands: `entries=<n>` (the
/// length of `Chats`, `-` when the reply has none), then one `path<TAB>kinds` line per key path.
/// Only kinds are printed, never a value or an id, and a map key that is not a plain field name
/// appears as `<key>`.
fn threads_key_report(reply: &serde_json::Value) -> Vec<String> {
    let entries = reply
        .get("Chats")
        .and_then(serde_json::Value::as_array)
        .map_or_else(|| "-".to_owned(), |chats| chats.len().to_string());
    let mut shape = Shape::scrubbed();
    shape.add_root(reply);
    let mut lines = vec![format!("entries={entries}")];
    lines.extend(shape.lines());
    lines
}

/// The key report of a thread list and the id-shape line of its entries.
fn threads_report_lines(reply: &serde_json::Value) -> Vec<String> {
    let mut lines = threads_key_report(reply);
    lines.push(thread_ids_line(entry_ids(reply)));
    lines
}

/// The output of the re-read of `threads --since-newest` / `--after-newest`: the second answer's
/// report, the number of ids both answers share and the two counts. The time that made the second
/// request is not printed.
fn threads_since_lines(
    first: &serde_json::Value,
    second: &serde_json::Value,
    after: bool,
) -> Vec<String> {
    let (first_count, second_count) = (chat_entries(first).len(), chat_entries(second).len());
    let heading = if after {
        "-- re-read from one past the newest LastTsMcs"
    } else {
        "-- re-read from the newest LastTsMcs"
    };
    let mut lines = vec![heading.to_owned()];
    lines.extend(threads_report_lines(second));
    lines.push(format!("-- ids shared={}", shared_ids(first, second)));
    lines.push(format!(
        "-- compare first={first_count} second={second_count} fewer={}",
        second_count < first_count
    ));
    lines
}

/// How the answer to a request with `--limit` relates to the answer to the default request, in
/// counts and one boolean: both counts, the ids they share, and whether the limited answer is the
/// first entries, in order, of the default one. No id, time or text.
fn threads_limit_line(limited: &serde_json::Value, default: &serde_json::Value) -> String {
    let (limited_ids, default_ids) = (entry_ids(limited), entry_ids(default));
    let prefix = default_ids.starts_with(&limited_ids);
    format!(
        "-- compare to the default limit limited={} default={} ids shared={} prefix={prefix}",
        limited_ids.len(),
        default_ids.len(),
        shared_ids(limited, default),
    )
}

/// The messages of a history reply: how many rows its entries hold and the time of each row that
/// has one (`Messages[].ServerMessage.ServerMessageInfo.Timestamp`).
fn message_stamps(reply: &serde_json::Value) -> (usize, Vec<i64>) {
    let rows = chat_entries(reply)
        .iter()
        .filter_map(|entry| entry.get("Messages")?.as_array())
        .flatten();
    let (mut count, mut stamps) = (0, Vec::new());
    for row in rows {
        count += 1;
        let stamp = row
            .get("ServerMessage")
            .and_then(|message| message.get("ServerMessageInfo"))
            .and_then(|info| info.get("Timestamp"))
            .and_then(json_micros);
        stamps.extend(stamp);
    }
    (count, stamps)
}

/// How many pages `thread-history --to-end` reads at most; a thread longer than that reports
/// `end-reached=no stopped=page-cap`.
const THREAD_PAGE_CAP: usize = 200;

/// The word for a property that holds unless a time contradicts it: `false` when one does, also
/// when other rows have no time; `unknown` when none does but a row has no time (the missing time
/// could contradict it); `true` only when every row has a time and none contradicts.
fn holds_word(contradicted: bool, complete: bool) -> &'static str {
    match (contradicted, complete) {
        (true, _) => "false",
        (false, false) => "unknown",
        (false, true) => "true",
    }
}

/// The word for a property that exists once a time shows it: `true` when one does, `unknown`
/// when none does but a row has no time, `false` when every row has a time and none does.
fn occurs_word(shown: bool, complete: bool) -> &'static str {
    match (shown, complete) {
        (true, _) => "true",
        (false, false) => "unknown",
        (false, true) => "false",
    }
}

/// Whether a page's rows run newest first and oldest first (strictly): words and the row count,
/// no time. The times that exist decide what they can; a row without a time leaves the rest
/// `unknown`.
fn page_order_line(rows: usize, stamps: &[i64]) -> String {
    let complete = stamps.len() == rows;
    let descending = holds_word(stamps.windows(2).any(|pair| pair[0] <= pair[1]), complete);
    let ascending = holds_word(stamps.windows(2).any(|pair| pair[0] >= pair[1]), complete);
    format!("page order: messages={rows} descending={descending} ascending={ascending}")
}

/// The output of `thread-history`: the key report of a page and its order line, or with a second
/// page both, the message counts, whether a time appears on both pages (an inclusive cursor would
/// repeat the boundary message) and whether the second page is entirely older than the first.
/// No time is printed.
fn thread_history_lines(
    first: &serde_json::Value,
    second: Option<&serde_json::Value>,
) -> Vec<String> {
    let (first_rows, first_stamps) = message_stamps(first);
    let Some(second) = second else {
        let mut lines = threads_key_report(first);
        lines.push(page_order_line(first_rows, &first_stamps));
        return lines;
    };
    let (second_rows, second_stamps) = message_stamps(second);
    let complete = first_rows == first_stamps.len() && second_rows == second_stamps.len();
    let overlap = occurs_word(
        second_stamps
            .iter()
            .any(|stamp| first_stamps.contains(stamp)),
        complete,
    );
    let second_older = match (first_stamps.iter().min(), second_stamps.iter().max()) {
        (Some(first_oldest), Some(second_newest)) => {
            holds_word(second_newest >= first_oldest, complete).to_owned()
        }
        _ if complete => "-".to_owned(),
        _ => "unknown".to_owned(),
    };
    let mut lines = vec!["-- first page".to_owned()];
    lines.extend(threads_key_report(first));
    lines.push(page_order_line(first_rows, &first_stamps));
    lines.push("-- second page".to_owned());
    lines.extend(threads_key_report(second));
    lines.push(page_order_line(second_rows, &second_stamps));
    lines.push(format!(
        "-- pages first={first_rows} second={second_rows} overlap={overlap} second-older={second_older}"
    ));
    lines
}

/// What `thread-history --to-end` saw while chaining pages: what the order, the boundaries and the
/// end of paging look like, as counts and booleans. No time or cursor is kept for printing.
struct Paging {
    limit: usize,
    pages: usize,
    messages: usize,
    not_descending: bool,
    not_older_across_pages: bool,
    overlap: bool,
    short_page: bool,
    /// Some page had a row without a time.
    incomplete: bool,
    stopped: &'static str,
    seen: BTreeSet<i64>,
    floor: Option<i64>,
}

impl Paging {
    fn new(limit: u32) -> Self {
        Self {
            limit: limit as usize,
            pages: 0,
            messages: 0,
            not_descending: false,
            not_older_across_pages: false,
            overlap: false,
            short_page: false,
            incomplete: false,
            stopped: "",
            seen: BTreeSet::new(),
            floor: None,
        }
    }

    /// Records one page (its row count and the times of its rows) and returns the cursor of the
    /// next page, or `None` when paging ends: an empty page, a page with a row without a time, a
    /// page that does not move the cursor, or the page cap. What the times that exist show is
    /// recorded before it stops.
    fn observe(&mut self, rows: usize, stamps: &[i64]) -> Option<i64> {
        self.pages += 1;
        self.messages += rows;
        if rows == 0 {
            self.stopped = "empty-page";
            return None;
        }
        self.short_page |= rows < self.limit;
        self.not_descending |= stamps.windows(2).any(|pair| pair[0] <= pair[1]);
        if let (Some(floor), Some(&newest)) = (self.floor, stamps.iter().max()) {
            self.not_older_across_pages |= newest >= floor;
        }
        // Overlap is a time a page shares with an earlier page, not one it repeats itself.
        self.overlap |= stamps.iter().any(|stamp| self.seen.contains(stamp));
        self.seen.extend(stamps);
        // A row without a time leaves the cursor unknown: paging cannot go on.
        if stamps.len() != rows {
            self.incomplete = true;
            self.stopped = "no-time";
            return None;
        }
        let oldest = *stamps.iter().min()?;
        if self.floor.is_some_and(|floor| oldest >= floor) {
            self.stopped = "no-progress";
            return None;
        }
        self.floor = Some(oldest);
        if self.pages >= THREAD_PAGE_CAP {
            self.stopped = "page-cap";
            return None;
        }
        Some(oldest)
    }

    fn lines(&self) -> Vec<String> {
        let end = if self.stopped == "empty-page" {
            "yes"
        } else {
            "no"
        };
        let complete = !self.incomplete;
        vec![format!(
            "-- paging pages={} messages={} end-reached={end} stopped={} short-page-before-end={} \
             descending={} older-across-pages={} overlap={}",
            self.pages,
            self.messages,
            self.stopped,
            self.short_page,
            holds_word(self.not_descending, complete),
            holds_word(self.not_older_across_pages, complete),
            occurs_word(self.overlap, complete)
        )]
    }
}

/// The refusal a history reply carries in one of its chat entries (`Chats[].Status`), inside an
/// envelope that says all is well: `wire::parse_history` reads it as an error too.
fn reply_refusal(reply: &serde_json::Value) -> Option<ProtoError> {
    chat_entries(reply)
        .iter()
        .find_map(|entry| check_status(entry).err())
}

/// A refusal in a closed set of words: a refused status's code and name (a name outside the
/// protocol's list is not shown) or the class of the failure. The server's reason is never part
/// of it.
fn refusal_words(error: &ProtoError) -> String {
    const NAMES: [&str; 5] = [
        "INTERNAL_ERROR",
        "ACCESS_DENIED",
        "MISCONFIGURATION",
        "ENTITY_NOT_FOUND",
        "unknown",
    ];
    match error {
        ProtoError::Protocol(text) => {
            let status = without_refusal_reason(text)
                .strip_prefix("status ")
                .and_then(|rest| rest.split_once(' '))
                .filter(|(code, name)| code.parse::<i64>().is_ok() && NAMES.contains(name));
            match status {
                Some((code, name)) => format!("refused status {code} {name}"),
                None => "refused (other protocol error)".to_owned(),
            }
        }
        ProtoError::Network(_) => "network error".to_owned(),
        _ => "other error".to_owned(),
    }
}

/// What the server answered to one derived-id read, in a closed set of words: the count of
/// messages or the refusal (`refusal_words`), also when only the chat entry carries it.
fn answer_kind(reply: &Result<serde_json::Value, ProtoError>) -> String {
    match reply {
        Ok(reply) => match reply_refusal(reply) {
            Some(refusal) => refusal_words(&refusal),
            None => match message_stamps(reply).0 {
                0 => "answers without messages".to_owned(),
                count => format!("answers with data messages={count}"),
            },
        },
        Err(error) => refusal_words(error),
    }
}

fn print_lines(lines: &[String]) {
    for line in lines {
        println!("{line}");
    }
}

/// The account's thread entries (`threads`): a read over the raw layer. With `--since-newest` or
/// `--after-newest` a second read follows, with `MinTimestamp` set to the newest `LastTsMcs` of
/// the first answer (or one past it); both reads carry the same filter flags. Nothing but the
/// reports reaches stdout (no connection banner).
async fn threads(args: ThreadsArgs) -> Result<(), Failure> {
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let limit = args.limit.unwrap_or(0);
    let first = client
        .threads_raw(
            args.min_timestamp,
            args.drop_parent,
            args.only_timestamps,
            args.drop_payload,
            limit,
        )
        .await
        .map_err(fail)?;
    print_lines(&threads_report_lines(&first));
    if args.limit.is_some() {
        let default = client
            .threads_raw(
                args.min_timestamp,
                args.drop_parent,
                args.only_timestamps,
                args.drop_payload,
                0,
            )
            .await
            .map_err(fail)?;
        println!("{}", threads_limit_line(&first, &default));
    }
    if args.since_newest || args.after_newest {
        let Some(newest) = newest_last_ts(&first) else {
            println!("-- re-read skipped: the first answer has no LastTsMcs");
            return Ok(());
        };
        let Some(cursor) = reread_cursor(newest, args.after_newest) else {
            println!("-- re-read skipped: no cursor past the newest LastTsMcs");
            return Ok(());
        };
        let second = client
            .threads_raw(
                Some(cursor),
                args.drop_parent,
                args.only_timestamps,
                args.drop_payload,
                limit,
            )
            .await
            .map_err(fail)?;
        print_lines(&threads_since_lines(&first, &second, args.after_newest));
    }
    Ok(())
}

/// The parent messages of the listed threads (`thread-parents`): the key report of the raw reply.
async fn thread_parents(ids: Vec<String>) -> Result<(), Failure> {
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let reply = client.thread_parents_raw(&ids).await.map_err(fail)?;
    print_lines(&threads_key_report(&reply));
    Ok(())
}

/// One history page of a chat: the raw reply, or the failure. A refusal carried by the chat entry
/// inside a successful envelope is a failure too, printed as its class only.
async fn history_page(
    client: &Client,
    chat: &str,
    before: Option<i64>,
    limit: u32,
) -> Result<serde_json::Value, Failure> {
    let page = client
        .history_raw(chat, before, limit)
        .await
        .map_err(fail)?;
    match reply_refusal(&page) {
        Some(refusal) => Err((1, format!("the history read: {}", refusal_words(&refusal)))),
        None => Ok(page),
    }
}

/// One history page of a thread, with `--next-page` two, with `--to-end` all of them
/// (`thread-history`): key reports, orders and paging booleans of the raw replies. A position is
/// resolved against the thread list read here; the id, the cursors and every time stay inside the
/// command.
async fn thread_history(args: ThreadHistoryArgs) -> Result<(), Failure> {
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let chat = match args.thread {
        ThreadSelector::Id(chat) => chat,
        ThreadSelector::Position(position) => {
            let listed = client
                .threads_raw(None, false, false, false, 0)
                .await
                .map_err(fail)?;
            let ids = entry_ids(&listed);
            println!("thread position={position} of {}", ids.len());
            match ids.get(position) {
                Some(id) if !id.is_empty() => (*id).to_owned(),
                Some(_) => return Err((1, format!("the thread at position {position} has no id"))),
                None => {
                    return Err((
                        1,
                        format!(
                            "no thread at position {position}: the list has {}",
                            ids.len()
                        ),
                    ));
                }
            }
        }
    };
    let first = history_page(&client, &chat, args.before, args.limit).await?;
    if args.to_end {
        print_lines(&thread_history_lines(&first, None));
        let mut paging = Paging::new(args.limit);
        let (rows, stamps) = message_stamps(&first);
        let mut cursor = paging.observe(rows, &stamps);
        while let Some(before) = cursor {
            let page = history_page(&client, &chat, Some(before), args.limit).await?;
            let (rows, stamps) = message_stamps(&page);
            cursor = paging.observe(rows, &stamps);
        }
        print_lines(&paging.lines());
        return Ok(());
    }
    if !args.next_page {
        print_lines(&thread_history_lines(&first, None));
        return Ok(());
    }
    let (rows, stamps) = message_stamps(&first);
    let Some(oldest) = stamps
        .iter()
        .min()
        .copied()
        .filter(|_| stamps.len() == rows)
    else {
        print_lines(&thread_history_lines(&first, None));
        return Err((
            1,
            "the first page has no message time to page from".to_owned(),
        ));
    };
    let second = history_page(&client, &chat, Some(oldest), args.limit).await?;
    print_lines(&thread_history_lines(&first, Some(&second)));
    Ok(())
}

/// One read of a thread id built here (`thread-derived`): the candidate at the given position,
/// the count of candidates and the answer in words. A failing session still ends the command.
async fn thread_derived(args: ThreadDerivedArgs) -> Result<(), Failure> {
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let listed = client
        .threads_raw(None, false, false, false, 0)
        .await
        .map_err(fail)?;
    let ids = entry_ids(&listed);
    let candidates: Vec<(String, bool)> = match args.kind {
        DerivedKind::Refused => refused_threads(&ids)
            .into_iter()
            .map(|id| (id.to_owned(), true))
            .collect(),
        DerivedKind::NoThread => {
            let chats = client.chat_list().await.map_err(fail)?;
            let known: BTreeSet<&str> = ids.iter().copied().collect();
            no_thread_candidates(
                chats.iter().map(|chat| {
                    let newest = chat.last_message.as_ref();
                    (
                        chat.id.as_str(),
                        newest.map(|message| message.timestamp),
                        newest.and_then(|message| message_thread_state(&message.raw)),
                    )
                }),
                &known,
            )
        }
    };
    println!("candidates={}", candidates.len());
    if args.kind == DerivedKind::NoThread {
        println!("{}", thread_state_line(&candidates));
    }
    if candidates.is_empty() {
        println!("answer: unavailable");
        return Ok(());
    }
    let Some((id, no_thread_known)) = candidates.get(args.position) else {
        return Err((
            1,
            format!(
                "no candidate at position {}: there are {}",
                args.position,
                candidates.len()
            ),
        ));
    };
    if !no_thread_known {
        println!("answer: unknown");
        return Ok(());
    }
    if args.kind == DerivedKind::Refused {
        let matches = thread_parts(id)
            .and_then(|parts| derived_thread_id(&parts.parent, parts.stamp))
            .is_some_and(|derived| derived == *id);
        println!("derivation-matches={matches}");
    }
    let reply = client.history_raw(id, None, HISTORY_CHUNK).await;
    if matches!(reply, Err(ProtoError::SessionExpired)) {
        return Err(fail(ProtoError::SessionExpired));
    }
    println!("answer: {}", answer_kind(&reply));
    Ok(())
}

/// How many listed threads `thread-rights` reads.
const RIGHTS_LISTED: usize = 3;

/// How many chats `thread-rights` pages through at most to find a thread the list does not name.
const RIGHTS_CHATS: usize = 20;

/// The thread of the newest of `messages` (oldest first) of `chat` that counts replies and whose
/// thread is not `listed`.
fn unlisted_thread(
    chat: &str,
    messages: &[WireMessage],
    listed: &BTreeSet<&str>,
) -> Option<String> {
    messages
        .iter()
        .rev()
        .filter(|message| message_thread_state(&message.raw) == Some(true))
        .filter_map(|message| derived_thread_id(chat, message.timestamp))
        .find(|id| !listed.contains(id.as_str()))
}

/// Looks for an unlisted thread in the chats' newest messages, then in their newest pages. A chat
/// whose page the server refuses is passed over.
async fn find_unlisted_thread(
    client: &Client,
    listed: &BTreeSet<&str>,
) -> Result<Option<String>, Failure> {
    let chats = client.chat_list().await.map_err(fail)?;
    let newest = chats.iter().find_map(|chat| {
        let message = chat.last_message.as_ref()?;
        unlisted_thread(&chat.id, std::slice::from_ref(message), listed)
    });
    if newest.is_some() {
        return Ok(newest);
    }
    for chat in chats.iter().take(RIGHTS_CHATS) {
        let page = match client.history(&chat.id, None).await {
            Ok(page) => page,
            Err(ProtoError::Protocol(_)) => continue,
            Err(e) => return Err(fail(e)),
        };
        let found = unlisted_thread(&chat.id, &page.messages, listed);
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// Whose record a `get_chats_info` answer holds, and its id when it is not the thread's.
fn record_owner<'a>(data: &'a serde_json::Value, thread: &str) -> (&'static str, Option<&'a str>) {
    let Some(record) = data.pointer("/chats/0") else {
        return ("nothing", None);
    };
    let Some(id) = record.get("chat_id").and_then(|id| id.as_str()) else {
        return ("a chat without an id", None);
    };
    if id == thread {
        return ("the thread", None);
    }
    let stamp = thread
        .rsplit_once('_')
        .and_then(|(_, stamp)| stamp.parse().ok());
    if stamp
        .and_then(|stamp| derived_thread_id(id, stamp))
        .as_deref()
        == Some(thread)
    {
        return ("the parent chat", Some(id));
    }
    ("another chat", Some(id))
}

/// What the two sources say of the account's rights in `thread`: booleans and key paths. `mask`
/// is the list entry's (`None` when it has none or the thread is not listed), `answer` the
/// `get_chats_info` data.
fn rights_lines(
    thread: &str,
    listed: bool,
    mask: Option<Rights>,
    answer: &Result<serde_json::Value, ProtoError>,
) -> Vec<String> {
    let words = |rights: Option<Rights>| rights.map_or_else(|| "unknown".to_owned(), rights_words);
    let mut lines = vec![
        format!("listed={listed}"),
        format!("list mask: {}", words(mask)),
    ];
    let data = match answer {
        Ok(data) => data,
        Err(e) => {
            lines.push(format!("get_chats_info: refused ({})", error_class(e)));
            return lines;
        }
    };
    let owner = record_owner(data, thread);
    let info = parse_chat_rights(data, thread);
    lines.push(format!("get_chats_info: {}", words(info)));
    lines.push(format!("record of: {}", owner.0));
    if let Some(id) = owner.1 {
        lines.push(format!(
            "its rights: {}",
            words(parse_chat_rights(data, id))
        ));
    }
    // Compared as printed: a right the lines do not show must not make them disagree.
    let agree = mask
        .zip(info)
        .map(|(mask, info)| rights_words(mask) == rights_words(info));
    lines.push(format!(
        "agree={}",
        agree.map_or_else(|| "unknown".to_owned(), |agree| agree.to_string())
    ));
    lines.extend(relation_shape(data).lines());
    lines
}

/// The key paths of the relation in the first record of a `get_chats_info` answer. A record
/// without one shows its top-level keys, an answer without a record its own.
fn relation_shape(data: &serde_json::Value) -> Shape {
    let Some(record) = data.pointer("/chats/0") else {
        return top_level_shape(data);
    };
    let mut shape = Shape::scrubbed();
    for key in ["relations", "chat_member", "rights", "role", "role_version"] {
        if let Some(value) = record.get(key) {
            shape.add(&format!("chats[0].{key}"), value);
        }
    }
    if shape.kinds.is_empty() {
        return top_level_shape(record);
    }
    shape
}

/// Reads the account's rights in a few threads from both sources (`rights_lines`).
async fn thread_rights() -> Result<(), Failure> {
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let list = client
        .threads_raw(None, false, false, false, 0)
        .await
        .map_err(fail)?;
    // Every id of the answer, also of an entry the row parser refuses.
    let listed: BTreeSet<&str> = entry_ids(&list).into_iter().collect();
    println!("listed threads={}", listed.len());
    let (rows, _) = parse_threads(&list);
    let count = |has: fn(Rights) -> bool| {
        rows.iter()
            .filter_map(|r| r.rights)
            .filter(|r| has(*r))
            .count()
    };
    println!(
        "list masks: rows={} with-mask={} join={} leave={}",
        rows.len(),
        count(|_| true),
        count(|r| r.join),
        count(|r| r.leave)
    );
    let mut picked: Vec<(String, bool, Option<Rights>)> = rows
        .into_iter()
        .take(RIGHTS_LISTED)
        .map(|row| (row.id, true, row.rights))
        .collect();
    match find_unlisted_thread(&client, &listed).await? {
        Some(id) => picked.push((id, false, None)),
        None => println!("unlisted thread: none found"),
    }
    for (n, (id, listed, mask)) in picked.iter().enumerate() {
        let answer = client.chat_info_raw(id).await;
        if let Err(e @ ProtoError::SessionExpired) = answer {
            return Err(fail(e));
        }
        println!("-- thread {}", n + 1);
        print_lines(&rights_lines(id, *listed, *mask, &answer));
    }
    Ok(())
}

/// The arguments after `buckets`: none, or `--keys` once (the form the task names; the output is
/// always the key report). Anything else is a usage error.
fn buckets_args(flags: &[&str]) -> bool {
    matches!(flags, [] | ["--keys"])
}

/// The buckets whose key paths `buckets` prints: the two the change reads. Any other bucket is
/// named and nothing more, because its keys may be ids (`chat_mutings` is keyed by chat id).
const DETAIL_BUCKETS: [&str; 2] = ["custom_user_statuses", "preferences"];

/// How many saved statuses a bucket record holds: the length of its `bucket_value.statuses`
/// array (the container key R7 observed).
fn saved_statuses_count(record: &serde_json::Value) -> Option<usize> {
    record
        .get("bucket_value")?
        .get("statuses")?
        .as_array()
        .map(|statuses| statuses.len())
}

/// The report of a `get_buckets` reply (`data` object `{buckets: [...]}`): `get_buckets
/// buckets=<n>`, the bucket names (a closed vocabulary: a name that is not a plain word prints as
/// `<other>`, a record without one as `<unnamed>`), whether the two detail buckets are present
/// (and how many saved statuses the first holds), the key paths of the reply's envelope, then the
/// key paths of each detail bucket's records. Only counts, names and shapes: no string value, and
/// a map key that is not a plain field name appears as `<key>`.
fn buckets_report(data: &serde_json::Value) -> Vec<String> {
    use serde_json::Value;
    let records = data.get("buckets").and_then(Value::as_array);
    let mut envelope = Shape::scrubbed();
    match data {
        Value::Object(map) => {
            for (key, value) in map {
                if key == "buckets" {
                    envelope.note(key, value);
                } else {
                    let key = envelope.key(key);
                    envelope.add(&key, value);
                }
            }
        }
        other => envelope.add("(root)", other),
    }
    let mut names = BTreeSet::new();
    let mut details: BTreeMap<&str, Shape> = BTreeMap::new();
    let mut saved = None;
    for record in records.into_iter().flatten() {
        let name = record.get("bucket_name").and_then(Value::as_str);
        names.insert(name.map_or_else(|| "<unnamed>".to_owned(), type_word));
        if let Some(detail) = DETAIL_BUCKETS.iter().find(|d| Some(**d) == name) {
            details
                .entry(*detail)
                .or_insert_with(Shape::scrubbed)
                .add_root(record);
            if *detail == "custom_user_statuses" {
                saved = saved_statuses_count(record).or(saved);
            }
        }
    }
    let count = records.map_or_else(|| "-".to_owned(), |records| records.len().to_string());
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let names = if names.is_empty() {
        "-".to_owned()
    } else {
        names.join(",")
    };
    let mut lines = vec![
        format!("get_buckets buckets={count}"),
        format!("buckets: {names}"),
    ];
    // What the app's reader makes of the saved statuses: how many it returns and how many it
    // leaves out. A reply it refuses (not a bucket reply, a list of the wrong type) has no counts.
    let counts = parse_saved_statuses(data).ok();
    for name in DETAIL_BUCKETS {
        let mut line = format!("{name}: present={}", details.contains_key(name));
        if name == "custom_user_statuses" {
            let dash = || "-".to_owned();
            let saved = saved.map_or_else(dash, |n| n.to_string());
            let parsed = counts
                .as_ref()
                .map_or_else(dash, |c| c.statuses.len().to_string());
            let skipped = counts.as_ref().map_or_else(dash, |c| c.skipped.to_string());
            line.push_str(&format!(
                " statuses={saved} parsed={parsed} skipped={skipped}"
            ));
        }
        lines.push(line);
    }
    lines.push("get_buckets envelope".to_owned());
    lines.extend(envelope.lines());
    for (name, shape) in &details {
        lines.push(format!("bucket {name}"));
        lines.extend(shape.lines());
    }
    lines
}

/// The account's buckets (`buckets`): one registry `get_buckets` read for every bucket, over the
/// raw layer. A read: nothing is written and no push socket is opened; nothing but the report
/// reaches stdout (no connection banner).
async fn buckets() -> Result<(), Failure> {
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    let data = client.buckets_raw(0).await.map_err(fail)?;
    for line in buckets_report(&data) {
        println!("{line}");
    }
    Ok(())
}

/// What `create-private <guid> [flags]` asks for.
#[derive(Debug, PartialEq, Eq)]
enum CreatePrivate<'a> {
    /// The confirmation flag is present: send the request.
    Send(&'a str),
    /// No flag: print the target and exit without a request.
    Refuse(&'a str),
}

/// `<guid>` alone refuses, `<guid> --confirm-create` sends; a blank guid or any other flag is a
/// usage error (`None`).
fn create_private_args<'a>(guid: &'a str, flags: &[&str]) -> Option<CreatePrivate<'a>> {
    if guid.trim().is_empty() {
        return None;
    }
    match flags {
        [] => Some(CreatePrivate::Refuse(guid)),
        ["--confirm-create"] => Some(CreatePrivate::Send(guid)),
        _ => None,
    }
}

fn refusal(guid: &str) -> String {
    format!(
        "create-private would open (creating it when missing) the private chat with {guid} on the real account; nothing was sent. Repeat with --confirm-create to send it"
    )
}

/// A creation that did not succeed, with the exit code that tells a safe repeat (1) from a
/// possible duplicate (3).
fn creation_failure(error: ManageError) -> Failure {
    match error {
        ManageError::NotSent(e) => (1, format!("not sent, nothing was created: {e}")),
        ManageError::Rejected(e) => (
            1,
            format!("rejected by the server, nothing was created: {e}"),
        ),
        ManageError::Unknown(e) => (
            3,
            format!(
                "outcome unknown, the chat may exist: check the web client before repeating: {e}"
            ),
        ),
    }
}

/// One `create_private_chat` (registry mutation with CSRF, sent once, never retried). Reached
/// only with `--confirm-create`. The raw reply is visible at `BT_LOG=yandex_proto::registry=trace`.
async fn create_private(guid: &str) -> Result<(), Failure> {
    creation_guard(write_only()?.as_deref())?;
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    eprintln!("creating the private chat with {guid}");
    match client
        .create_private_chat(guid)
        .await
        .map_err(creation_failure)?
    {
        Some(chat) => println!("created: chat {chat}"),
        None => println!("created: the reply names no chat id (look in the chat list)"),
    }
    Ok(())
}

/// What `create-chat <title> <guid>... [--confirm-create]` asks for.
#[derive(Debug, PartialEq, Eq)]
struct GroupPlan<'a> {
    title: &'a str,
    users: Vec<&'a str>,
    /// `--confirm-create` was given: send the request.
    confirmed: bool,
}

/// A blank or over-long title, no participant, a blank, repeated or flag-looking guid, or a
/// repeated `--confirm-create` is a usage error (`None`). `--confirm-create` may stand anywhere
/// among the guids.
fn create_chat_args<'a>(title: &'a str, rest: &[&'a str]) -> Option<GroupPlan<'a>> {
    if title.trim().is_empty() || title.chars().count() > MAX_CHAT_TITLE {
        return None;
    }
    let mut users: Vec<&str> = Vec::new();
    let mut confirmed = false;
    for arg in rest {
        if *arg == "--confirm-create" {
            if confirmed {
                return None;
            }
            confirmed = true;
        } else if arg.trim().is_empty() || arg.starts_with('-') || users.contains(arg) {
            return None;
        } else {
            users.push(*arg);
        }
    }
    (!users.is_empty()).then_some(GroupPlan {
        title,
        users,
        confirmed,
    })
}

/// The refusal printed without `--confirm-create`: everything that would be sent.
fn group_refusal(plan: &GroupPlan<'_>) -> String {
    let mut text = format!(
        "create-chat would create a group chat on the real account; nothing was sent.\n  title: {:?}\n  description: \"\"\n  channel: false\n  is_public: true\n  participants ({}):",
        plan.title,
        plan.users.len()
    );
    for user in &plan.users {
        text.push_str("\n    ");
        text.push_str(user);
    }
    text.push_str("\nRepeat with --confirm-create to send it");
    text
}

/// One `create_chat` (registry mutation with CSRF, sent once, never retried). Reached only with
/// `--confirm-create`. The raw reply is visible at `BT_LOG=yandex_proto::registry=trace`.
async fn create_chat(plan: GroupPlan<'_>) -> Result<(), Failure> {
    creation_guard(write_only()?.as_deref())?;
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    eprintln!(
        "creating the group chat with {} participant(s)",
        plan.users.len()
    );
    let users: Vec<String> = plan.users.iter().map(|user| (*user).to_owned()).collect();
    let created = client
        .create_chat(plan.title, &users)
        .await
        .map_err(creation_failure)?;
    match created.chat {
        Some(chat) => println!("created: chat {chat}"),
        None => println!("created: the reply names no chat id (look in the chat list)"),
    }
    if !created.refused.is_empty() {
        println!(
            "not added by the server ({}): {}",
            created.refused.len(),
            created.refused.join(", ")
        );
    }
    Ok(())
}

/// What `create-channel <title> [--confirm-create]` asks for.
#[derive(Debug, PartialEq, Eq)]
struct ChannelPlan<'a> {
    title: &'a str,
    /// `--confirm-create` was given: send the request.
    confirmed: bool,
}

/// A blank or over-long title, anything but `--confirm-create` after it (a channel has no
/// participants here, so a guid is an error), or a repeated flag is a usage error (`None`).
fn create_channel_args<'a>(title: &'a str, flags: &[&str]) -> Option<ChannelPlan<'a>> {
    if title.trim().is_empty() || title.chars().count() > MAX_CHAT_TITLE {
        return None;
    }
    match flags {
        [] => Some(ChannelPlan {
            title,
            confirmed: false,
        }),
        ["--confirm-create"] => Some(ChannelPlan {
            title,
            confirmed: true,
        }),
        _ => None,
    }
}

/// The refusal printed without `--confirm-create`: everything that would be sent.
fn channel_refusal(plan: &ChannelPlan<'_>) -> String {
    format!(
        "create-channel would create a channel on the real account; nothing was sent.\n  title: {:?}\n  description: \"\"\n  participants: none\n  channel: true\n  is_public: true (a public channel)\nRepeat with --confirm-create to send it",
        plan.title
    )
}

/// One `create_chat` with `channel: true` (registry mutation with CSRF, sent once, never
/// retried). Reached only with `--confirm-create`; the guard runs before the session is read.
/// The raw reply is visible at `BT_LOG=yandex_proto::registry=trace`.
async fn create_channel(plan: ChannelPlan<'_>) -> Result<(), Failure> {
    creation_guard(write_only()?.as_deref())?;
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    eprintln!("creating the channel");
    let created = client
        .create_channel(plan.title)
        .await
        .map_err(creation_failure)?;
    match created.chat {
        Some(chat) => println!("created: chat {chat}"),
        None => println!("created: the reply names no chat id (look in the chat list)"),
    }
    if !created.refused.is_empty() {
        println!(
            "the server listed {} error(s): {}",
            created.refused.len(),
            created.refused.join(", ")
        );
    }
    Ok(())
}

/// Where a status ends, as `status-set` states it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatusEnd {
    /// No end: the key is left out.
    Open,
    /// After this many minutes (at least 1).
    Minutes(u32),
    /// At the next local midnight.
    UntilMidnight,
}

impl StatusEnd {
    /// Whole seconds from now to the end, `None` for no end. `now_unix_secs` and the local
    /// `utc_offset_secs` matter for the midnight only, which is never 0 seconds away: at exactly
    /// midnight it is the following one (a 0 would mean no end).
    fn seconds(self, now_unix_secs: i64, utc_offset_secs: i32) -> Option<NonZeroU32> {
        match self {
            Self::Open => None,
            Self::Minutes(minutes) => minutes.checked_mul(60).and_then(NonZeroU32::new),
            Self::UntilMidnight => {
                let into_day = (now_unix_secs + i64::from(utc_offset_secs)).rem_euclid(86_400);
                NonZeroU32::new(u32::try_from(86_400 - into_day).ok()?)
            }
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Open => "no end (until it is changed)".to_owned(),
            Self::Minutes(1) => "after 1 minute".to_owned(),
            Self::Minutes(minutes) => format!("after {minutes} minutes"),
            Self::UntilMidnight => "at the next local midnight".to_owned(),
        }
    }
}

/// What `status-set <availability> [--minutes <n> | --until-midnight] [--confirm-status]` asks for.
#[derive(Debug, PartialEq, Eq)]
struct StatusPlan {
    availability: Availability,
    end: StatusEnd,
    /// `--confirm-status` was given: send the change.
    confirmed: bool,
}

/// An unknown availability word, a count that is not a positive whole number of minutes whose
/// seconds fit the wire, two ends, a repeated flag or any other flag is a usage error (`None`).
/// The flags may come in any order after the availability.
fn status_set_args(args: &[&str]) -> Option<StatusPlan> {
    let [word, rest @ ..] = args else {
        return None;
    };
    let mut flags = rest;
    let availability = match *word {
        "default" => Availability::Default,
        "away" => Availability::Away,
        "busy" => Availability::Busy,
        "dnd" => Availability::DoNotDisturb,
        _ => return None,
    };
    let mut end = None;
    let mut confirmed = false;
    loop {
        match flags {
            [] => break,
            ["--confirm-status", rest @ ..] if !confirmed => {
                confirmed = true;
                flags = rest;
            }
            ["--until-midnight", rest @ ..] if end.is_none() => {
                end = Some(StatusEnd::UntilMidnight);
                flags = rest;
            }
            ["--minutes", minutes, rest @ ..] if end.is_none() => {
                let minutes: u32 = minutes.parse().ok()?;
                if minutes == 0 || minutes.checked_mul(60).is_none() {
                    return None;
                }
                end = Some(StatusEnd::Minutes(minutes));
                flags = rest;
            }
            _ => return None,
        }
    }
    Some(StatusPlan {
        availability,
        end: end.unwrap_or(StatusEnd::Open),
        confirmed,
    })
}

/// The refusal printed without `--confirm-status`: everything that would be sent.
fn status_refusal(plan: &StatusPlan) -> String {
    let (word, notifications) = match plan.availability {
        Availability::Default => ("default", "on"),
        Availability::Away => ("away", "on"),
        Availability::Busy => ("busy", "on"),
        Availability::DoNotDisturb => ("do not disturb", "off"),
    };
    format!(
        "status-set would change the status of the real account, which its colleagues see; nothing was sent.\n  availability: {word}, notifications {notifications}\n  end: {}\nRepeat with --confirm-status to send it",
        plan.end.describe()
    )
}

/// A status has no chat that could match the variable, so any value refuses the change.
fn status_guard(allowed: Option<&str>) -> Result<(), Failure> {
    match allowed {
        Some(_) => Err((
            2,
            format!(
                "refusing to change the status: {WRITE_ONLY_VAR} is set, and a status has no chat that could match it; nothing was sent"
            ),
        )),
        None => Ok(()),
    }
}

struct SavedStatusPlan {
    entry: WireSavedStatus,
    remove_at: Option<u64>,
    confirmed: bool,
}

fn saved_status_args(args: &[&str]) -> Option<SavedStatusPlan> {
    let unconfirmed = args.strip_suffix(&["--confirm-bucket"]);
    let (remove_at, emoji, text) = match unconfirmed.unwrap_or(args) {
        ["add", emoji, text] => (None, *emoji, *text),
        ["remove", version, emoji, text] => (Some(version.parse().ok()?), *emoji, *text),
        _ => return None,
    };
    let entry = WireSavedStatus {
        availability: Availability::Default,
        notifications: Notifications::Enabled,
        custom: CustomStatus {
            text: text.to_owned(),
            emoji: emoji.to_owned(),
        },
    };
    CustomStatuses::validate_entry(&entry).ok()?;
    Some(SavedStatusPlan {
        entry,
        remove_at,
        confirmed: unconfirmed.is_some(),
    })
}

impl SavedStatusPlan {
    /// Undo only the exact entry appended by `add`, never a similar pre-existing one.
    fn edit(
        &self,
        version: u64,
        mut entries: Vec<WireSavedStatus>,
    ) -> Result<Vec<WireSavedStatus>, Failure> {
        if let Some(expected) = self.remove_at {
            if expected != version || entries.last() != Some(&self.entry) {
                return Err((1, "saved status list changed; nothing was sent".into()));
            }
            entries.pop();
        }
        if entries
            .iter()
            .any(|entry| entry.custom == self.entry.custom)
        {
            return Err((1, "duplicate saved status; nothing was sent".into()));
        }
        if self.remove_at.is_none() {
            entries.push(self.entry.clone());
        }
        Ok(entries)
    }
}

async fn read_saved_list(client: &Client) -> Result<(u64, Vec<WireSavedStatus>), ProtoError> {
    saved_status_snapshot(&client.buckets_raw(0).await?)
}

async fn saved_status_set(plan: SavedStatusPlan) -> Result<(), Failure> {
    status_guard(write_only()?.as_deref())?;
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    let (version, before) = read_saved_list(&client).await.map_err(|_| {
        (
            1,
            "cannot read the complete saved list; nothing was written".to_owned(),
        )
    })?;
    let count = before.len();
    let expected = plan.edit(version, before)?;
    let statuses = CustomStatuses::try_from(expected.clone()).map_err(fail)?;
    let reply = match client.set_saved_statuses(statuses, version).await {
        Ok(reply) => reply,
        Err(SavedStatusError::ListChanged) => {
            let refreshed = read_saved_list(&client).await.is_ok();
            return Err((
                1,
                format!(
                    "saved status list changed (object_version_is_mismatch); refreshed={refreshed}, edit dropped"
                ),
            ));
        }
        Err(SavedStatusError::Write(ManageError::Unknown(_))) => {
            return Err((
                3,
                "set_bucket outcome unknown; check the saved list before repeating".into(),
            ));
        }
        Err(SavedStatusError::Write(_)) => return Err((1, "saved list not changed".into())),
    };
    println!("set_bucket accepted before={count}");
    for line in top_level_shape(&reply).lines() {
        println!("{line}");
    }
    let (new_version, after) = read_saved_list(&client).await.map_err(|_| {
        (
            3,
            "set_bucket accepted; saved list read-back failed".to_owned(),
        )
    })?;
    if new_version <= version || after != expected {
        return Err((
            3,
            "set_bucket accepted; saved list changed or not confirmed".into(),
        ));
    }
    println!(
        "saved statuses={} version={new_version} verified=true",
        after.len()
    );
    Ok(())
}

/// What `mute <chat> on|off [--confirm-write]` asks for.
#[derive(Debug, PartialEq, Eq)]
struct MutePlan<'a> {
    chat: &'a str,
    /// `off` (the sound is off): the chat is muted. `on` unmutes it.
    muted: bool,
    /// `--confirm-write` was given: send the request.
    confirmed: bool,
}

/// A blank chat, a word other than `on` or `off`, or anything after the word but one
/// `--confirm-write` is `None`.
fn mute_args<'a>(chat: &'a str, rest: &[&str]) -> Option<MutePlan<'a>> {
    if chat.trim().is_empty() {
        return None;
    }
    let (word, confirmed) = match rest {
        [word] => (*word, false),
        [word, "--confirm-write"] => (*word, true),
        _ => return None,
    };
    let muted = match word {
        "off" => true,
        "on" => false,
        _ => return None,
    };
    Some(MutePlan {
        chat,
        muted,
        confirmed,
    })
}

/// What `mute` would do, without the chat's id.
fn mute_refusal(plan: &MutePlan<'_>) -> String {
    let (sound, muted) = if plan.muted {
        ("off", "muted")
    } else {
        ("on", "unmuted")
    };
    format!(
        "mute would turn the sound of one chat {sound} on the real account (a set_bucket on chat_mutings with that chat's key only, after one read of the bucket); nothing was sent.\n  the chat ends {muted}\nRepeat with --confirm-write to send it"
    )
}

/// Whether `text` is one machine word, `[a-z][a-z0-9_]*` of at most 64 characters.
fn is_machine_word(text: &str) -> bool {
    text.len() <= 64
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// An error of a change as it is printed: `<method> failed: <code>` when both are machine words,
/// else the class of the error, because the text can hold the server's own words.
fn shown_error(error: ProtoError) -> String {
    match error {
        ProtoError::SessionExpired => fail(error).1,
        ProtoError::Protocol(text)
            if text
                .split_once(" failed: ")
                .is_some_and(|(method, code)| is_machine_word(method) && is_machine_word(code)) =>
        {
            text
        }
        error => error_class(&error).to_owned(),
    }
}

/// A change of `what` that did not succeed, with the exit code that tells a safe repeat (1) from
/// a change that may have happened (3).
fn change_failure(error: ManageError, what: &str) -> Failure {
    let shown = shown_error;
    match error {
        ManageError::NotSent(e) => (1, format!("not sent, nothing was changed: {}", shown(e))),
        ManageError::Rejected(e) => (
            1,
            format!("rejected by the server, nothing was changed: {}", shown(e)),
        ),
        ManageError::Unknown(e) => (
            3,
            format!(
                "outcome unknown, {what} may have changed: check the web client before repeating: {}",
                shown(e)
            ),
        ),
    }
}

/// What `thread-join <thread>` or `thread-leave <thread>` asks for.
#[derive(Debug, PartialEq, Eq)]
struct SubscriptionPlan<'a> {
    thread: &'a str,
    /// Subscribe; else unsubscribe.
    join: bool,
    /// `--confirm-write` was given: send the request.
    confirmed: bool,
}

/// An id without the thread shape, or anything after it but one `--confirm-write`, is `None`.
fn subscription_args<'a>(join: bool, args: &[&'a str]) -> Option<SubscriptionPlan<'a>> {
    let (thread, confirmed) = match args {
        [thread] => (*thread, false),
        [thread, "--confirm-write"] => (*thread, true),
        _ => return None,
    };
    thread_parts(thread)?;
    Some(SubscriptionPlan {
        thread,
        join,
        confirmed,
    })
}

/// What the command would do, without the thread's id.
fn subscription_refusal(plan: &SubscriptionPlan<'_>) -> String {
    let (command, act, method) = if plan.join {
        ("thread-join", "subscribe the account to", "join_to_thread")
    } else {
        (
            "thread-leave",
            "unsubscribe the account from",
            "leave_thread",
        )
    };
    format!(
        "{command} would {act} one thread on the real account (one {method}); nothing was sent. Repeat with --confirm-write to send it"
    )
}

/// `join=<bool> leave=<bool> write=<bool> write-to-thread=<bool>`.
fn rights_words(rights: Rights) -> String {
    format!(
        "join={} leave={} write={} write-to-thread={}",
        rights.join, rights.leave, rights.write, rights.write_to_thread
    )
}

/// The line of an accepted change of the account's relation to a thread or chat.
fn accepted_line(rights: Option<Rights>) -> String {
    format!(
        "accepted, rights after the change: {}",
        rights.map_or_else(|| "unreadable".to_owned(), rights_words)
    )
}

/// One `join_to_thread` or `leave_thread` (registry mutation with CSRF, sent once, never
/// retried). Reached only with `--confirm-write`, after the guard.
async fn thread_subscription(plan: SubscriptionPlan<'_>) -> Result<(), Failure> {
    named_guard(write_only()?.as_deref(), plan.thread).map_err(|e| (2, e))?;
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    let answer = if plan.join {
        client.join_thread(plan.thread).await
    } else {
        client.leave_thread(plan.thread).await
    };
    let rights = answer.map_err(|e| change_failure(e, "the subscription"))?;
    println!("{}", accepted_line(rights));
    Ok(())
}

/// Whether `chat` can be the target of a change of a chat: not blank, not a flag and not a
/// thread id, whatever `BT_WRITE_ONLY_CHAT` names.
fn is_chat_target(chat: &str) -> bool {
    !chat.trim().is_empty() && !chat.starts_with('-') && !is_thread_id(chat)
}

/// What `edit-chat <chat> [--title T] [--description D] [--confirm-write]` asks for.
#[derive(Debug, PartialEq, Eq)]
struct ChatEditPlan<'a> {
    chat: &'a str,
    title: Option<&'a str>,
    /// `Some("")` clears the description.
    description: Option<&'a str>,
    /// `--confirm-write` was given: send the request.
    confirmed: bool,
}

/// The flags in any order, each at most once and at least one text; a text the client would
/// refuse is `None` as well.
fn edit_chat_args<'a>(args: &[&'a str]) -> Option<ChatEditPlan<'a>> {
    let (&chat, mut rest) = args.split_first()?;
    let mut plan = ChatEditPlan {
        chat,
        title: None,
        description: None,
        confirmed: false,
    };
    while !rest.is_empty() {
        rest = match rest {
            ["--title", title, tail @ ..] if plan.title.is_none() => {
                plan.title = Some(title);
                tail
            }
            ["--description", text, tail @ ..] if plan.description.is_none() => {
                plan.description = Some(text);
                tail
            }
            ["--confirm-write", tail @ ..] if !plan.confirmed => {
                plan.confirmed = true;
                tail
            }
            _ => return None,
        };
    }
    let named = plan.title.is_some() || plan.description.is_some();
    (is_chat_target(chat) && named && check_chat_texts(plan.title, plan.description).is_ok())
        .then_some(plan)
}

/// What `edit-chat` would do, without the chat's id and without the texts.
fn edit_chat_refusal(plan: &ChatEditPlan<'_>) -> String {
    let what = match (plan.title, plan.description) {
        (Some(_), Some(_)) => "the title and the description",
        (Some(_), None) => "the title",
        _ => "the description",
    };
    format!(
        "edit-chat would change {what} of one group on the real account, for everyone in it (one set_chat_info, after one read of the chat list); nothing was sent. Repeat with --confirm-write to send it"
    )
}

/// What was sent and the key paths of the reply's top level.
fn edit_chat_sent_report(plan: &ChatEditPlan<'_>, reply: &serde_json::Value) -> Vec<String> {
    let mut lines = vec![
        format!(
            "set_chat_info accepted title-given={} description-given={}",
            plan.title.is_some(),
            plan.description.is_some()
        ),
        "set_chat_info reply envelope".to_owned(),
    ];
    lines.extend(top_level_shape(reply).lines());
    lines
}

/// The chat in the list read again after the write: whether its version advanced and whether it
/// has the texts that were sent (the given ones, the others as they were). Booleans only.
fn edit_chat_after_report(plan: &ChatEditPlan<'_>, before: &WireChat, list: &[WireChat]) -> String {
    let Some(after) = list.iter().find(|entry| entry.id == plan.chat) else {
        return "chat list after: listed=false".to_owned();
    };
    let description = |chat: &WireChat| chat.description.clone().unwrap_or_default();
    let sent_description = plan
        .description
        .map_or_else(|| description(before), str::to_owned);
    format!(
        "chat list after: listed=true version-advanced={} title-as-sent={} description-as-sent={}",
        after.version > before.version,
        after.title.as_deref() == plan.title.or(before.title.as_deref()),
        description(after) == sent_description
    )
}

/// One list read, at most one `set_chat_info` built from it (registry mutation with CSRF, sent
/// once, never retried), one list read. Reached only with `--confirm-write`, after the guard.
async fn edit_chat(plan: ChatEditPlan<'_>) -> Result<(), Failure> {
    named_guard(write_only()?.as_deref(), plan.chat).map_err(|e| (2, e))?;
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let written = client
        .edit_chat_info(plan.chat, plan.title, plan.description)
        .await
        .map_err(|e| change_failure(e, "the chat's title or description"))?;
    let Some(ChatInfoWritten { before, reply }) = written else {
        println!("the chat already has these texts; nothing was sent");
        return Ok(());
    };
    print_lines(&edit_chat_sent_report(&plan, &reply));
    let list = client
        .chat_list()
        .await
        .map_err(|e| readback_failure(e, "the chat list"))?;
    println!("{}", edit_chat_after_report(&plan, &before, &list));
    Ok(())
}

/// What `leave <chat> [--confirm-leave]` asks for.
#[derive(Debug, PartialEq, Eq)]
struct LeavePlan<'a> {
    chat: &'a str,
    /// `--confirm-leave` was given: send the request.
    confirmed: bool,
}

fn leave_args<'a>(args: &[&'a str]) -> Option<LeavePlan<'a>> {
    let (chat, confirmed) = match args {
        [chat] => (*chat, false),
        [chat, "--confirm-leave"] => (*chat, true),
        _ => return None,
    };
    is_chat_target(chat).then_some(LeavePlan { chat, confirmed })
}

/// The rights the reply gives and the key paths of its top level.
fn leave_report(left: &ChatLeft) -> Vec<String> {
    let mut lines = vec![
        accepted_line(left.rights),
        "leave reply envelope".to_owned(),
    ];
    lines.extend(top_level_shape(&left.reply).lines());
    lines
}

/// One list read, at most one `leave` built from it (registry mutation with CSRF, sent once,
/// never retried), one list read. Reached only with `--confirm-leave`, after the guard.
async fn leave(plan: LeavePlan<'_>) -> Result<(), Failure> {
    named_guard(write_only()?.as_deref(), plan.chat).map_err(|e| (2, e))?;
    let (client, _events, _) = connect_silent(&load_session()?, ClientConfig::production()).await?;
    let left = client
        .leave_chat(plan.chat)
        .await
        .map_err(|e| change_failure(e, "the account's membership"))?;
    print_lines(&leave_report(&left));
    let list = client
        .chat_list()
        .await
        .map_err(|e| readback_failure(e, "the chat list"))?;
    println!(
        "chat list after: listed={}",
        list.iter().any(|entry| entry.id == plan.chat)
    );
    Ok(())
}

/// `<label> keys=<n> entry=<bool> mute=<bool> mute_mentions=<bool>` for `chat` in `mutings`:
/// counts and booleans, no id and no value other than those two flags.
fn muting_line(label: &str, mutings: &ChatMutings, chat: &str) -> String {
    let entry = mutings.get(chat);
    let flags = entry.unwrap_or_default();
    format!(
        "{label} keys={} entry={} mute={} mute_mentions={}",
        mutings.entry_count(),
        entry.is_some(),
        flags.mute,
        flags.mute_mentions
    )
}

/// The report of the bucket as read and of the write sent: the bucket before, what was sent
/// (the booleans only), the key paths of the reply's top level, and whether the reply carries the
/// record with a higher version. The reply's shape is not known yet (task 2.2 records it), so any
/// reply is reported, none is an error.
fn mute_sent_report(
    plan: &MutePlan<'_>,
    before: &ChatMutings,
    reply: &serde_json::Value,
) -> Vec<String> {
    let kept = before
        .get(plan.chat)
        .is_some_and(|entry| entry.mute_mentions);
    let envelope = top_level_shape(reply);
    let record = parse_chat_mutings(reply).ok();
    let mut lines = vec![
        muting_line("chat_mutings before:", before, plan.chat),
        format!("set_bucket sent muted={} mute_mentions={kept}", plan.muted),
        format!(
            "set_bucket reply record={} version-advanced={}",
            record.is_some(),
            record
                .as_ref()
                .is_some_and(|record| record.version() > before.version())
        ),
        "set_bucket reply envelope".to_owned(),
    ];
    lines.extend(envelope.lines());
    lines
}

/// The top-level keys of a reply and the kinds of their values, nothing below them.
fn top_level_shape(reply: &serde_json::Value) -> Shape {
    let mut envelope = Shape::scrubbed();
    match reply {
        serde_json::Value::Object(map) => {
            for (key, value) in map {
                let key = envelope.key(key);
                envelope.note(&key, value);
            }
        }
        other => envelope.note("(root)", other),
    }
    envelope
}

/// The bucket read again after the write: its counts and booleans, whether the version advanced
/// and whether it lost keys.
fn mute_after_report(plan: &MutePlan<'_>, before: &ChatMutings, after: &ChatMutings) -> String {
    format!(
        "{} version-advanced={} keys-dropped={}",
        muting_line("chat_mutings after:", after, plan.chat),
        after.version() > before.version(),
        after.entry_count() < before.entry_count()
    )
}

/// The exit code of a change whose write the server accepted and whose read-back then failed:
/// the change is applied (probably as asked), its state is not confirmed. Not 1 (nothing was
/// changed) and not 3 (the write's own outcome is unknown).
const READBACK_EXIT: u8 = 4;

/// The read of `what` after an accepted write failed. The write is not repeated; the user checks
/// the web client.
fn readback_failure(error: ProtoError, what: &str) -> Failure {
    let text = shown_error(error);
    (
        READBACK_EXIT,
        format!(
            "the write was accepted by the server, but reading {what} again failed, so the new state is not confirmed: check the web client before repeating: {text}"
        ),
    )
}

/// One read, one `set_bucket` built from that read (registry mutation with CSRF, sent once,
/// never retried, not even after a version conflict), one read: the report compares the bucket
/// the write was built from with the bucket afterwards. Reached only with `--confirm-write`,
/// after the guard.
async fn mute(plan: MutePlan<'_>) -> Result<(), Failure> {
    chat_write_guard(write_only()?.as_deref(), plan.chat).map_err(|e| (2, e))?;
    let (client, _events) =
        Client::start(&load_session()?, ClientConfig::production()).map_err(fail)?;
    let MuteWritten { before, reply } = client
        .set_chat_muted(plan.chat, plan.muted)
        .await
        .map_err(|e| change_failure(e, "the mute"))?;
    for line in mute_sent_report(&plan, &before, &reply) {
        println!("{line}");
    }
    let after = client
        .chat_mutings()
        .await
        .map_err(|e| readback_failure(e, "the bucket"))?;
    println!("{}", mute_after_report(&plan, &before, &after));
    Ok(())
}

/// The local offset from UTC as `date +%z` prints it (`+0300`, `-0530`), in seconds.
fn parse_utc_offset(text: &str) -> Option<i32> {
    let text = text.trim();
    let (sign, digits) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => return None,
    };
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = digits[..2].parse().ok()?;
    let minutes: i32 = digits[2..].parse().ok()?;
    (hours <= 23 && minutes <= 59).then_some(sign * (hours * 3600 + minutes * 60))
}

/// The seconds `end` lasts from now; only the midnight reads the clock and the local offset.
fn status_duration(end: StatusEnd) -> Result<Option<NonZeroU32>, Failure> {
    if end != StatusEnd::UntilMidnight {
        return Ok(end.seconds(0, 0));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| (1, format!("the system clock is before 1970: {e}")))?;
    let now = i64::try_from(now.as_secs()).map_err(|e| (1, format!("the system clock: {e}")))?;
    let output = std::process::Command::new("date")
        .arg("+%z")
        .output()
        .map_err(|e| {
            (
                1,
                format!("cannot read the local UTC offset (date +%z): {e}; use --minutes"),
            )
        })?;
    let offset = parse_utc_offset(&String::from_utf8_lossy(&output.stdout)).ok_or_else(|| {
        (
            1,
            "cannot read the local UTC offset (date +%z gave no +hhmm); use --minutes".to_owned(),
        )
    })?;
    Ok(end.seconds(now, offset))
}

/// The class of the `Status` an acknowledgement carries. The web client takes an absent `Status`
/// and `9` for success; the shared push parser refuses both, so the status probe reads the
/// acknowledgement itself and prints what it holds, for the live record to settle the rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AckStatus {
    Absent,
    Committed,
    Duplicate,
    PostprocCommitted,
    Other,
}

impl AckStatus {
    fn word(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Committed => "1",
            Self::Duplicate => "8",
            Self::PostprocCommitted => "9",
            Self::Other => "other",
        }
    }
}

/// What an acknowledgement holds, as closed words and booleans only: no reply value is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AckReport {
    status: AckStatus,
    message_info: bool,
    timestamp_mcs: bool,
}

/// Presence is the key's presence, whatever its value: a `null` or a string is reported as
/// present, and a `Status` that is present but not 1, 8 or 9 (a `null` included) is `other`.
fn ack_report(ack: &serde_json::Value) -> AckReport {
    let status = match ack.get("Status") {
        None => AckStatus::Absent,
        Some(value) => match value.as_i64() {
            Some(1) => AckStatus::Committed,
            Some(8) => AckStatus::Duplicate,
            Some(9) => AckStatus::PostprocCommitted,
            _ => AckStatus::Other,
        },
    };
    AckReport {
        status,
        message_info: ack.get("MessageInfo").is_some(),
        timestamp_mcs: ack.pointer("/MessageInfo/TimestampMcs").is_some(),
    }
}

impl AckReport {
    fn line(&self) -> String {
        format!(
            "ack status={} message-info={} timestamp-mcs={}",
            self.status.word(),
            self.message_info,
            self.timestamp_mcs
        )
    }

    /// Only a `Status` that is neither absent nor 1, 8 or 9 is a refusal; the class `other`
    /// stands for every other code, whose value is not printed.
    fn outcome(&self) -> Result<(), Failure> {
        match self.status {
            AckStatus::Other => Err((
                1,
                "the server refused the status change (Status other); nothing else is known"
                    .to_owned(),
            )),
            _ => Ok(()),
        }
    }
}

/// One `UserStatus` push, sent once and never retried. Reached only with `--confirm-status`; the
/// guard runs before the clock, the session or any connection. The acknowledgement is classified
/// here, not by `Client::push`: see [`AckStatus`]. The one stdout line is the ack report: the
/// connection's subscription id is a server value and is discarded, not printed.
async fn status_set(plan: StatusPlan) -> Result<(), Failure> {
    status_guard(write_only()?.as_deref())?;
    let duration = status_duration(plan.end)?;
    let session = load_session()?;
    let (client, _events, _subscription) =
        connect_silent(&session, ClientConfig::production()).await?;
    eprintln!(
        "changing the status, duration: {}",
        duration.map_or_else(|| "none".to_owned(), |s| format!("{s} s"))
    );
    let request = WriteRequest::SetStatus(StatusChange::builtin(plan.availability, duration));
    let report = ack_report(&client.push_raw(request).await.map_err(fail)?);
    println!("{}", report.line());
    report.outcome()
}

/// `status-watch` without `--seconds`.
const STATUS_WATCH_SECONDS: u32 = 30;

/// The longest `status-watch`.
const STATUS_WATCH_MAX_SECONDS: u32 = 3600;

/// How often `status-watch` subscribes again: a subscription lives 60 s (`TtlMcs`), so this
/// is renewed before it lapses.
const STATUS_WATCH_RENEW_SECONDS: u32 = 50;

/// The arguments after `status-watch`: none, or `--seconds <n>` once with `n` from 1 to 3600.
/// Anything else is a usage error (`None`).
fn status_watch_args(args: &[&str]) -> Option<u32> {
    match args {
        [] => Some(STATUS_WATCH_SECONDS),
        ["--seconds", seconds] => seconds
            .parse()
            .ok()
            .filter(|s| (1..=STATUS_WATCH_MAX_SECONDS).contains(s)),
        _ => None,
    }
}

/// The waits after each subscription of a watch of `seconds`: they add up to `seconds`, none
/// is longer than the renewal period, so there is one subscription per wait.
fn status_watch_schedule(seconds: u32) -> Vec<u32> {
    let mut waits = Vec::new();
    let mut left = seconds;
    while left > 0 {
        let wait = left.min(STATUS_WATCH_RENEW_SECONDS);
        waits.push(wait);
        left -= wait;
    }
    waits
}

/// The word `status-set` takes for an availability.
fn availability_word(availability: Availability) -> &'static str {
    match availability {
        Availability::Default => "default",
        Availability::Away => "away",
        Availability::Busy => "busy",
        Availability::DoNotDisturb => "dnd",
    }
}

/// What one subscription of `status-watch` prints: the entry count and, per entry, kinds and
/// booleans. Never a guid, a text, an emoji or a time; `own` says whether the entry is the
/// account's own.
fn watch_report(round: usize, entries: &[WireUserStatus], own_guid: &str) -> Vec<String> {
    let mut lines = vec![format!("subscribe {round} entries={}", entries.len())];
    for entry in entries {
        let status = &entry.status;
        lines.push(format!(
            "status own={} availability={} notifications={} duration={} custom={} set-at={}",
            entry.guid == own_guid,
            availability_word(status.availability),
            match status.notifications {
                Notifications::Enabled => "on",
                Notifications::Disabled => "off",
            },
            status.duration_secs.is_some(),
            status.custom.is_some(),
            status.set_at_micros.is_some(),
        ));
    }
    lines
}

/// Runs `round(k)` for `k` = 1, 2, ... at the times [`status_watch_schedule`] gives and ends
/// exactly `seconds` after it started. Each subscription lives 60 s from when it is sent, so the
/// waits run on one clock started before the first subscribe, never from when a reply arrived: a
/// slow reply cannot push the next subscribe past the lapse (one slower than a whole renewal
/// period makes the next one due at once). A round still pending at the end is cut there and the
/// watch ends normally; the first error ends it at once.
async fn watch_loop<F, Fut>(seconds: u32, mut round: F) -> Result<(), Failure>
where
    F: FnMut(usize) -> Fut,
    Fut: Future<Output = Result<(), Failure>>,
{
    let start = tokio::time::Instant::now();
    let end = start + Duration::from_secs(seconds.into());
    let mut due = start;
    for (k, wait) in status_watch_schedule(seconds).into_iter().enumerate() {
        match tokio::time::timeout_at(end, round(k + 1)).await {
            Ok(done) => done?,
            Err(_) => return Ok(()),
        }
        due += Duration::from_secs(wait.into());
        tokio::time::sleep_until(due).await;
    }
    Ok(())
}

/// Subscribes to the account's own status, keeps the connection for `seconds` and prints each
/// subscription's parsed reply as [`watch_report`] says. A read: nothing is written. No
/// subscription id reaches stdout (`connect_silent`); decoded pushes are not printed.
async fn status_watch(seconds: u32) -> Result<(), Failure> {
    let session = load_session()?;
    let own = session.identity.guid.clone();
    let (client, _events, _subscription) =
        connect_silent(&session, ClientConfig::production()).await?;
    let (client, own) = (&client, &own);
    watch_loop(seconds, |round| async move {
        let entries = client
            .subscribe_user_statuses(std::slice::from_ref(own))
            .await
            .map_err(fail)?;
        for line in watch_report(round, &entries, own) {
            println!("{line}");
        }
        Ok(())
    })
    .await
}

async fn common_chats(guid: &str) -> Result<(), Failure> {
    let session = load_session().map_err(|(code, _)| (code, "cannot load session".to_owned()))?;
    let failure = |e| (1, format!("common-chats: {}", error_class(&e)));
    let (client, _events) = Client::start(&session, ClientConfig::production()).map_err(failure)?;
    let data = client.common_chats_raw(guid).await.map_err(failure)?;
    println!("{}", common_chats_report(&data));
    Ok(())
}

/// Keep the raw row count distinct from the decoder's usable rows. Never print arbitrary
/// keys (maps may be keyed by id), type strings, or pagination tokens.
fn common_chats_report(data: &serde_json::Value) -> String {
    let mut shape = Shape::default();
    shape.note("data", data);
    let mut lines = Vec::new();
    let mut known = usize::from(data.get("chats").is_some());
    for key in [
        "page",
        "pages",
        "total",
        "total_count",
        "count",
        "limit",
        "more",
        "has_more",
        "next",
        "offset",
    ] {
        if let Some(value) = data.get(key) {
            known += 1;
            shape.note(key, value);
            match key {
                "more" | "has_more" if value.is_boolean() => lines.push(format!("{key}={value}")),
                "total" | "total_count" | "count" | "limit" | "page" | "pages"
                    if value.is_u64() =>
                {
                    lines.push(format!("{key}={value}"));
                }
                _ => {}
            }
        }
    }
    if let Some(fields) = data.as_object() {
        lines.push(format!("other_fields={}", fields.len() - known));
    }
    if let Some(chats) = data.get("chats") {
        shape.note("chats", chats);
    }
    if let (Some(rows), Ok(parsed)) = (data["chats"].as_array(), parse_common_chats(data)) {
        let (mut group, mut channel, mut private) = (0, 0, 0);
        for chat in &parsed {
            match yandex_proto::wire::namespace_of(&chat.chat) {
                Some(0) => group += 1,
                Some(1) => channel += 1,
                None if private_chat_guids(&chat.chat).is_some() => private += 1,
                _ => {}
            }
        }
        let unknown = rows.len() - group - channel - private;
        lines.push(format!(
            "rows={} parsed={} group={group} channel={channel} private={private} unknown={unknown}",
            rows.len(),
            parsed.len()
        ));
        let mut fields = BTreeMap::new();
        for row in rows {
            shape.note("chats[]", row);
            for key in [
                "chat_id",
                "name",
                "title",
                "avatar_id",
                "avatar",
                "members_count",
                "member_count",
                "type",
                "chat_type",
                "is_channel",
                "is_private",
            ] {
                if let Some(value) = row.get(key) {
                    *fields.entry(key).or_insert(0usize) += 1;
                    shape.note(key, value);
                }
            }
        }
        lines.extend(fields.into_iter().map(|(key, n)| format!("{key}={n}")));
    } else {
        lines.push("chats-array=false".to_owned());
    }
    lines.extend(shape.lines());
    lines.join("\n")
}

/// The arguments after `presence`.
#[derive(Debug, PartialEq, Eq)]
struct PresenceArgs<'a> {
    subject: KeysSubject<'a>,
    /// How long the connection is kept; `None` is one subscription and out.
    seconds: Option<u32>,
}

/// The arguments after `presence`: a guid or `--partner <private chat id>` (not both) and
/// `--seconds <n>` with `n` from 1 to 3600, each at most once, in any order. No person, a blank or
/// flag-looking guid, a malformed chat id or any other flag is a usage error (`None`).
fn presence_args<'a>(args: &[&'a str]) -> Option<PresenceArgs<'a>> {
    let mut subject = None;
    let mut seconds = None;
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        match arg {
            "--seconds" if seconds.is_none() => {
                seconds = Some(
                    args.next()?
                        .parse::<u32>()
                        .ok()
                        .filter(|s| (1..=STATUS_WATCH_MAX_SECONDS).contains(s))?,
                );
            }
            "--partner" if subject.is_none() => {
                let (partner, own) = private_chat_guids(args.next()?)?;
                subject = Some(KeysSubject::Partner { partner, own });
            }
            guid if subject.is_none() && !guid.starts_with('-') && !guid.trim().is_empty() => {
                subject = Some(KeysSubject::Guid(guid));
            }
            _ => return None,
        }
    }
    Some(PresenceArgs {
        subject: subject?,
        seconds,
    })
}

/// What one subscription of `presence` prints: the presence as a word (never a time) and the key
/// paths and value kinds of the reply, a key that is not a plain field name as `<key>`. Never a
/// guid, a name, a time or a text. A refused reply is the error.
fn presence_report(
    round: usize,
    reply: &serde_json::Value,
    asked: &str,
    local_now_micros: i64,
) -> Result<Vec<String>, ProtoError> {
    let word = presence_word(parse_presence(reply, asked, local_now_micros)?);
    let mut shape = Shape::scrubbed();
    shape.add_root(reply);
    let mut lines = vec![format!("subscribe {round} presence={word}")];
    lines.extend(shape.lines());
    Ok(lines)
}

fn presence_word(presence: WirePresence) -> &'static str {
    match presence {
        WirePresence::Online { .. } => "online",
        WirePresence::LastSeen(_) => "last-seen",
        WirePresence::Unknown => "unknown",
    }
}

async fn presence_pushes(
    mut events: XivaEvents,
    asked: &str,
    mut report: impl FnMut(&'static str),
) -> Result<(), Failure> {
    while let Some(event) = events.recv().await {
        match event {
            XivaEvent::Push(PushEvent::Presence { user, presence }) if user == asked => {
                report(presence_word(presence));
            }
            XivaEvent::SessionExpired => return Err(fail(ProtoError::SessionExpired)),
            _ => {}
        }
    }
    Err((1, "connection task stopped".to_owned()))
}

/// The local clock in microseconds, for a reply that carries none of its own.
fn local_now_micros() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_micros()).ok())
        .unwrap_or(0)
}

/// Subscribes to one person's presence, once or for `--seconds`, and prints each reply as
/// [`presence_report`] says. A read: nothing is written and no heartbeat is sent. No subscription
/// id reaches stdout (`connect_silent`). A server refusal is an answer worth recording: it is
/// printed and the watch goes on.
async fn presence(args: PresenceArgs<'_>) -> Result<(), Failure> {
    let session = load_session()?;
    let asked = match args.subject {
        KeysSubject::Guid(guid) => guid,
        KeysSubject::Partner { partner, own } => {
            if own != session.identity.guid {
                return Err((
                    2,
                    "refusing: the chat id is not a private chat of the signed-in account"
                        .to_owned(),
                ));
            }
            partner
        }
    };
    let (client, events, _subscription) =
        connect_silent(&session, ClientConfig::production()).await?;
    let client = &client;
    let round = |k: usize| async move {
        let label = format!("subscribe {k}");
        let lines = match client.subscribe_presence_raw(asked).await {
            Ok(reply) => presence_report(k, &reply, asked, local_now_micros()).map_err(fail)?,
            Err(error) => vec![refusal_line(&label, error)?],
        };
        for line in lines {
            println!("{line}");
        }
        Ok::<(), Failure>(())
    };
    match args.seconds {
        None => round(1).await,
        Some(seconds) => tokio::select! {
            result = watch_loop(seconds, round) => result,
            result = presence_pushes(events, asked, |word| println!("push presence={word}")) => result,
        },
    }
}

/// The arguments after `call-entries`.
#[derive(Debug, PartialEq, Eq)]
struct CallEntriesArgs {
    /// How many chats of the list are read; `None` is every chat.
    chats: Option<usize>,
}

/// The arguments after `call-entries`: none, or `--chats <n>` once with `n` at least 1. Anything
/// else is a usage error (`None`).
fn call_entries_args(args: &[&str]) -> Option<CallEntriesArgs> {
    match args {
        [] => Some(CallEntriesArgs { chats: None }),
        ["--chats", count] => Some(CallEntriesArgs {
            chats: Some(count.parse().ok().filter(|n| *n >= 1)?),
        }),
        _ => None,
    }
}

/// The system-message bodies that are call or meeting entries, in the order the report lists them.
const CALL_KINDS: [&str; 4] = [
    "CallInfo",
    "MeetingStartedMessage",
    "MeetingEndedMessage",
    "PersonalMeetingEndedMessage",
];
const CALL_STARTED: usize = 1;
const CALL_ENDED: usize = 2;

/// The enum fields whose values the report counts.
const CALL_ENUM_FIELDS: [&str; 3] = ["Reason", "Status", "CallType"];

/// An enum field's value as printed, from a closed vocabulary: `absent`, `number:<0 to 99>` or
/// `string:<ENUM_NAME>` (an upper-case name or a one or two digit string); anything else prints
/// as `<form>:<other>`, so a free-text value never reaches the output.
fn enum_word(value: Option<&serde_json::Value>) -> String {
    use serde_json::Value;
    let Some(value) = value else {
        return "absent".to_owned();
    };
    match value {
        Value::Number(number) => match number.as_i64().filter(|n| (0..=99).contains(n)) {
            Some(n) => format!("number:{n}"),
            None => "number:<other>".to_owned(),
        },
        Value::String(word) => {
            let bytes = word.as_bytes();
            let name = (1..=32).contains(&bytes.len())
                && bytes[0].is_ascii_uppercase()
                && bytes
                    .iter()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_');
            let digits = (1..=2).contains(&bytes.len()) && bytes.iter().all(u8::is_ascii_digit);
            if name || digits {
                format!("string:{word}")
            } else {
                "string:<other>".to_owned()
            }
        }
        other => format!("{}:<other>", json_type(other)),
    }
}

/// What the report keeps of one body kind.
#[derive(Debug, Default)]
struct CallKind {
    entries: usize,
    /// Pages that hold at least one entry of the kind.
    chats: usize,
    own: usize,
    other: usize,
    no_author: usize,
    /// Per key path of the system message: the entries that carry it and the kinds seen there.
    paths: BTreeMap<String, (usize, BTreeSet<String>)>,
    /// Per field of [`CALL_ENUM_FIELDS`]: the count of each printed word.
    enums: [BTreeMap<String, usize>; 3],
}

/// The counts of a `call-entries` run: no id, name, time or text is kept.
#[derive(Debug, Default)]
struct CallReport {
    pages: usize,
    unreadable: usize,
    messages: usize,
    kinds: [CallKind; 4],
    started_unmatched: usize,
    started_without_id: usize,
}

impl CallKind {
    /// Counts one entry: its sender (`own`: the account or another, `None` for none), the key
    /// paths of its system message and the words of its enum fields.
    fn add(
        &mut self,
        system: &serde_json::Value,
        body: Option<&serde_json::Value>,
        own: Option<bool>,
    ) {
        self.entries += 1;
        match own {
            Some(true) => self.own += 1,
            Some(false) => self.other += 1,
            None => self.no_author += 1,
        }
        let mut shape = Shape::scrubbed();
        shape.add_root(system);
        for (path, kinds) in shape.kinds {
            let (count, seen) = self.paths.entry(path).or_default();
            *count += 1;
            seen.extend(kinds);
        }
        for (words, field) in self.enums.iter_mut().zip(CALL_ENUM_FIELDS) {
            let word = enum_word(body.and_then(|body| body.get(field)));
            *words.entry(word).or_default() += 1;
        }
    }
}

/// The call body of one history row (`ServerMessage.ClientMessage.SystemMessage`): the position
/// of its kind in [`CALL_KINDS`] and the system message around it. A row of any other kind, with
/// no system message or with another system body is `None`.
fn call_system_message(row: &serde_json::Value) -> Option<(usize, &serde_json::Value)> {
    let system = row
        .get("ServerMessage")?
        .get("ClientMessage")?
        .get("SystemMessage")?;
    let object = system.as_object()?;
    let kind = CALL_KINDS
        .iter()
        .position(|kind| object.contains_key(*kind))?;
    Some((kind, system))
}

impl CallReport {
    /// Counts the call entries of one history reply; `own_guid` tells the account's rows from
    /// the others'.
    fn add_page(&mut self, page: &serde_json::Value, own_guid: &str) {
        use serde_json::Value;
        self.pages += 1;
        let mut seen = [false; CALL_KINDS.len()];
        for entry in chat_entries(page) {
            let rows = entry
                .get("Messages")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            self.messages += rows.len();
            // Started entries and ended entries as (MeetingId, time). The time stays inside this
            // function: it only orders a start against an end.
            let (mut started, mut ended) = (Vec::new(), Vec::new());
            for row in rows {
                let Some((index, system)) = call_system_message(row) else {
                    continue;
                };
                seen[index] = true;
                let body = system.get(CALL_KINDS[index]);
                let meeting = body
                    .and_then(|body| body.get("MeetingId"))
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty());
                let at = row
                    .get("ServerMessage")
                    .and_then(|message| message.get("ServerMessageInfo"))
                    .and_then(|info| info.get("Timestamp"))
                    .and_then(json_micros);
                match index {
                    CALL_STARTED => started.push((meeting, at)),
                    CALL_ENDED => ended.extend(meeting.map(|id| (id, at))),
                    _ => {}
                }
                let from = row
                    .get("ServerMessage")
                    .and_then(|message| message.get("ServerMessageInfo"))
                    .and_then(|info| info.get("From"))
                    .and_then(|from| from.get("Guid"))
                    .and_then(Value::as_str);
                self.kinds[index].add(system, body, from.map(|guid| guid == own_guid));
            }
            // A start is closed by an ended entry of its MeetingId that is later than it. When
            // either row has no time the order is unknown and the id alone closes it.
            for (meeting, started_at) in started {
                match meeting {
                    None => self.started_without_id += 1,
                    Some(id) => {
                        let closed = ended.iter().any(|&(ended_id, ended_at)| {
                            ended_id == id
                                && match (started_at, ended_at) {
                                    (Some(started), Some(ended)) => ended > started,
                                    _ => true,
                                }
                        });
                        self.started_unmatched += usize::from(!closed);
                    }
                }
            }
        }
        for (kind, seen) in self.kinds.iter_mut().zip(seen) {
            kind.chats += usize::from(seen);
        }
    }

    /// Counts a page that could not be read.
    fn add_unreadable(&mut self) {
        self.pages += 1;
        self.unreadable += 1;
    }

    /// The report: the totals, then per body kind its counts, sender split, key paths and enum
    /// words (and, for a started group call, how many have no ended entry).
    fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "call-entries chats={} unreadable={} messages={}",
            self.pages, self.unreadable, self.messages
        )];
        for (index, (name, kind)) in CALL_KINDS.iter().zip(&self.kinds).enumerate() {
            lines.push(format!(
                "{name} entries={} chats={}",
                kind.entries, kind.chats
            ));
            if kind.entries == 0 {
                continue;
            }
            lines.push(format!(
                "{name} author own={} other={} none={}",
                kind.own, kind.other, kind.no_author
            ));
            for (path, (count, kinds)) in &kind.paths {
                let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
                lines.push(format!(
                    "{name}\t{path}\t{count}/{}\t{}",
                    kind.entries,
                    kinds.join("|")
                ));
            }
            for (field, words) in CALL_ENUM_FIELDS.iter().zip(&kind.enums) {
                let words: Vec<String> = words
                    .iter()
                    .map(|(word, count)| format!("{word}={count}"))
                    .collect();
                lines.push(format!("{name} {field}: {}", words.join(" ")));
            }
            if index == CALL_STARTED {
                lines.push(format!(
                    "{name} unmatched={} of {} no-id={}",
                    self.started_unmatched, kind.entries, self.started_without_id
                ));
            }
        }
        lines
    }
}

/// Reads the newest history page of the first chats of the list and prints the call report
/// (`call-entries`). A read: nothing is written, no chat id reaches stdout (`connect_silent`).
async fn call_entries(args: CallEntriesArgs) -> Result<(), Failure> {
    let session = load_session()?;
    let own = session.identity.guid.clone();
    let (client, _events, _subscription) =
        connect_silent(&session, ClientConfig::production()).await?;
    let list = client.chat_list().await.map_err(fail)?;
    let take = args.chats.unwrap_or(list.len());
    let mut report = CallReport::default();
    for chat in list.iter().take(take) {
        match client.history_raw(&chat.id, None, HISTORY_CHUNK).await {
            Ok(page) if reply_refusal(&page).is_none() => report.add_page(&page, &own),
            Err(ProtoError::SessionExpired) => return Err(fail(ProtoError::SessionExpired)),
            _ => report.add_unreadable(),
        }
    }
    print_lines(&report.lines());
    if report.pages > 0 && report.unreadable == report.pages {
        return Err((1, "no chat's history could be read".to_owned()));
    }
    Ok(())
}

/// How many levels below a chat entry's top level a `MeetingInfo` key is looked for.
const MEETING_SEARCH_DEPTH: usize = 6;

/// Every `MeetingInfo` value under `value` with the key path it sits at, in map order: a map key
/// that is not a plain field name prints as `<key>` and an array's elements as `[]`. A found
/// value is not searched further, and nothing deeper than `depth` levels is looked at.
fn find_meeting_infos<'a>(
    value: &'a serde_json::Value,
    path: &str,
    depth: usize,
    found: &mut Vec<(String, &'a serde_json::Value)>,
) {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let shown = if is_field_name(key) {
                    key.as_str()
                } else {
                    "<key>"
                };
                let here = if path.is_empty() {
                    shown.to_owned()
                } else {
                    format!("{path}.{shown}")
                };
                if key == "MeetingInfo" {
                    found.push((here, child));
                } else if depth > 0 {
                    find_meeting_infos(child, &here, depth - 1, found);
                }
            }
        }
        Value::Array(items) if depth > 0 => {
            let here = format!("{path}[]");
            for item in items {
                find_meeting_infos(item, &here, depth - 1, found);
            }
        }
        _ => {}
    }
}

/// A participant count as printed: `absent`, `zero`, `positive` or `<other>` (not a number, or
/// negative), so that no count reaches the output.
fn participants_class(value: Option<&serde_json::Value>) -> &'static str {
    match value {
        None => "absent",
        Some(value) => match value.as_i64() {
            Some(0) => "zero",
            Some(n) if n > 0 => "positive",
            _ => "<other>",
        },
    }
}

/// The class of a meeting id's text, from a closed vocabulary: `digits`; `url-j-digits:<host>`
/// for exactly `https://<host>/j/<digits>` with the host `common` (`telemost.yandex.ru`),
/// `legal` (`telemost.360.yandex.ru`) or `other`; `url-other` for any other `http(s)://` text;
/// `word` for letters, digits, `_` and `-`; else `other`.
fn meeting_id_class(text: &str) -> &'static str {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if digits(text) {
        return "digits";
    }
    if let Some(rest) = text.strip_prefix("https://") {
        let host = rest
            .split_once("/j/")
            .filter(|(host, number)| !host.contains('/') && digits(number))
            .map(|(host, _)| host);
        return match host {
            Some("telemost.yandex.ru") => "url-j-digits:common",
            Some("telemost.360.yandex.ru") => "url-j-digits:legal",
            Some(_) => "url-j-digits:other",
            None => "url-other",
        };
    }
    if text.starts_with("http://") {
        return "url-other";
    }
    if text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        "word"
    } else {
        "other"
    }
}

/// A `MeetingId` as printed: `<class>/<length>` (the length in characters, `999+` above 999),
/// or `absent`, `not-string:<kind>` and `empty`. Never the value.
fn meeting_id_shape(id: Option<&serde_json::Value>) -> String {
    let Some(id) = id else {
        return "absent".to_owned();
    };
    let Some(text) = id.as_str() else {
        return format!("not-string:{}", json_type(id));
    };
    if text.is_empty() {
        return "empty".to_owned();
    }
    let length = text.chars().count();
    let length = if length > 999 {
        "999+".to_owned()
    } else {
        length.to_string()
    };
    format!("{}/{length}", meeting_id_class(text))
}

/// The chat kinds of the `kind with-meeting` line, in print order.
const MEETING_KINDS: [&str; 3] = ["Private", "Group", "Channel"];

/// The counts of a `meeting-info` run: no id, name, link, time or text is kept.
#[derive(Debug, Default)]
struct MeetingReport {
    entries: usize,
    /// Entries that carry at least one `MeetingInfo`.
    with_meeting: usize,
    /// Those entries per chat kind, indexed like [`MEETING_KINDS`].
    kinds: [usize; 3],
    /// The `MeetingInfo` values found (an entry may hold more than one).
    infos: usize,
    /// Where they were found: the key path of the `MeetingInfo` key in the entry.
    at: BTreeMap<String, usize>,
    /// Per key path of the values: how many carry it and the kinds seen there.
    paths: BTreeMap<String, (usize, BTreeSet<String>)>,
    status: BTreeMap<String, usize>,
    status_participants: BTreeMap<String, usize>,
    id_shapes: BTreeMap<String, usize>,
    /// Values whose `ChatId` is the id of the entry they sit in.
    chat_id_matches: usize,
}

/// `word=<n>` pairs of a histogram, or `-` when it is empty.
fn counts_line(counts: &BTreeMap<String, usize>) -> String {
    if counts.is_empty() {
        return "-".to_owned();
    }
    let pairs: Vec<String> = counts.iter().map(|(w, n)| format!("{w}={n}")).collect();
    pairs.join(" ")
}

impl MeetingReport {
    /// Counts one chat entry (`WireChat.raw`, the entry without its `Messages`).
    fn add(&mut self, chat: &WireChat) {
        self.entries += 1;
        let mut found = Vec::new();
        find_meeting_infos(&chat.raw, "", MEETING_SEARCH_DEPTH, &mut found);
        if found.is_empty() {
            return;
        }
        self.with_meeting += 1;
        self.kinds[match chat.kind {
            WireChatKind::Private => 0,
            WireChatKind::Group => 1,
            WireChatKind::Channel => 2,
        }] += 1;
        for (at, info) in found {
            self.infos += 1;
            *self.at.entry(at).or_default() += 1;
            let mut shape = Shape::scrubbed();
            shape.add("MeetingInfo", info);
            for (path, kinds) in shape.kinds {
                let (count, seen) = self.paths.entry(path).or_default();
                *count += 1;
                seen.extend(kinds);
            }
            let status = enum_word(info.get("Status"));
            let participants = participants_class(info.get("ParticipantsCount"));
            *self
                .status_participants
                .entry(format!("{status}/{participants}"))
                .or_default() += 1;
            *self.status.entry(status).or_default() += 1;
            *self
                .id_shapes
                .entry(meeting_id_shape(info.get("MeetingId")))
                .or_default() += 1;
            let own = info.get("ChatId").and_then(serde_json::Value::as_str);
            self.chat_id_matches += usize::from(own == Some(chat.id.as_str()));
        }
    }

    fn lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!(
                "meeting-info entries={} with-meeting={} infos={}",
                self.entries, self.with_meeting, self.infos
            ),
            format!("found at: {}", counts_line(&self.at)),
        ];
        let kinds: Vec<String> = MEETING_KINDS
            .iter()
            .zip(self.kinds)
            .map(|(name, count)| format!("{name}={count}"))
            .collect();
        lines.push(format!("kind with-meeting: {}", kinds.join(" ")));
        for (path, (count, kinds)) in &self.paths {
            let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
            lines.push(format!(
                "{path}\t{count}/{}\t{}",
                self.infos,
                kinds.join("|")
            ));
        }
        lines.push(format!("Status: {}", counts_line(&self.status)));
        lines.push(format!(
            "Status/ParticipantsCount: {}",
            counts_line(&self.status_participants)
        ));
        lines.push(format!("MeetingId shape: {}", counts_line(&self.id_shapes)));
        lines.push(format!(
            "ChatId equals the entry's id: {} of {}",
            self.chat_id_matches, self.infos
        ));
        lines
    }
}

/// The report of a `meeting-info` run over the account's chat list.
fn meeting_report(chats: &[WireChat]) -> Vec<String> {
    let mut report = MeetingReport::default();
    for chat in chats {
        report.add(chat);
    }
    report.lines()
}

/// Reads the chat list and prints how its entries carry a `MeetingInfo` (`meeting-info`). A
/// read: nothing is written, and no id, name, link, time or text reaches stdout (no connection
/// banner either).
async fn meeting_info() -> Result<(), Failure> {
    let (client, _events, _subscription) =
        connect_silent(&load_session()?, ClientConfig::production()).await?;
    let list = client.chat_list().await.map_err(fail)?;
    print_lines(&meeting_report(&list));
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UrlVariant {
    /// `MediaTarget::Original`: what the app's Download sends.
    Original,
    /// `MediaTarget::Playback`: the web client's `voicePlayUrl`.
    Plain,
}

impl UrlVariant {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "original" => Some(Self::Original),
            "plain" => Some(Self::Plain),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Plain => "plain",
        }
    }

    fn target(self, file_id: String) -> MediaTarget {
        match self {
            Self::Original => MediaTarget::Original { file_id },
            Self::Plain => MediaTarget::Playback { file_id },
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct DownloadFlags<'a> {
    /// 1-based position inside a gallery.
    item: Option<usize>,
    to: Option<&'a str>,
    url: Option<UrlVariant>,
}

fn download_flags<'a>(mut flags: &[&'a str]) -> Option<DownloadFlags<'a>> {
    let mut parsed = DownloadFlags::default();
    while let [name, value, rest @ ..] = flags {
        match *name {
            "--item" => parsed.item = Some(value.parse().ok().filter(|n| *n >= 1)?),
            "--to" => parsed.to = Some(value),
            "--url" => parsed.url = Some(UrlVariant::parse(value)?),
            _ => return None,
        }
        flags = rest;
    }
    flags.is_empty().then_some(parsed)
}

/// The file a download takes out of a message body: its position (from 1) among `count`.
#[derive(Debug, PartialEq, Eq)]
struct Chosen<'a> {
    file: &'a WireFile,
    position: usize,
    count: usize,
}

fn select_file(body: &WireBody, item: Option<usize>) -> Result<Chosen<'_>, String> {
    let single = |file| match item {
        None | Some(1) => Ok(Chosen {
            file,
            position: 1,
            count: 1,
        }),
        Some(n) => Err(format!("--item {n}: the message holds one file")),
    };
    match body {
        WireBody::File(file) | WireBody::Voice { file, .. } => single(file),
        WireBody::Video(video) => single(&video.file),
        WireBody::Image(image) => single(&image.file),
        WireBody::Gallery { items, .. } => {
            let position = item.unwrap_or(1);
            let image = position.checked_sub(1).and_then(|index| items.get(index));
            let image = image.ok_or_else(|| {
                format!(
                    "--item {position}: the gallery holds {} images",
                    items.len()
                )
            })?;
            Ok(Chosen {
                file: &image.file,
                position,
                count: items.len(),
            })
        }
        _ => Err("the message holds no file or image".to_owned()),
    }
}

/// The local name for a downloaded file. The server's name is untrusted: only its last path
/// component survives, without control characters, colons and leading dots; an unusable name
/// falls back to the last segment of the file id (which `MediaTarget::url` has validated).
fn local_name(file: &WireFile) -> String {
    const MAX_BYTES: usize = 200;
    let last = file
        .name
        .as_deref()
        .and_then(|name| name.rsplit(['/', '\\']).next())
        .unwrap_or("");
    let cleaned: String = last
        .chars()
        .map(|c| if c.is_control() || c == ':' { '_' } else { c })
        .collect();
    let mut name = cleaned.trim().trim_start_matches('.');
    while name.len() > MAX_BYTES {
        let mut cut = MAX_BYTES;
        while !name.is_char_boundary(cut) {
            cut -= 1;
        }
        name = &name[..cut];
    }
    if name.is_empty() {
        file.id.rsplit('/').next().unwrap_or("file").to_owned()
    } else {
        name.to_owned()
    }
}

/// Host and path of a URL: no scheme, no query, no fragment.
fn host_and_path(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['?', '#']).next().unwrap_or(rest)
}

fn open_new(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Creates `name` in `dir`; an existing entry of that name is an error and is left untouched.
fn create_destination(dir: &Path, name: &str) -> Result<File, String> {
    let path = dir.join(name);
    open_new(&path).map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => format!("refusing to overwrite {}", path.display()),
        kind => format!("cannot create {}: {kind}", path.display()),
    })
}

/// `create_destination` for a sample: the error names neither the directory nor the file.
fn create_sample(dir: &Path, name: &str) -> Result<File, String> {
    open_new(&dir.join(name)).map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => "sample already exists".to_owned(),
        kind => format!("cannot create the sample: {kind}"),
    })
}

fn error_class(error: &ProtoError) -> &'static str {
    match error {
        ProtoError::SessionExpired => "session-expired",
        ProtoError::Network(_) => "network",
        ProtoError::Protocol(_) => "protocol",
        ProtoError::NotFound => "not-found",
        ProtoError::Storage(_) => "storage",
        ProtoError::Commit { .. } => "commit",
    }
}

fn or_dash(value: Option<u64>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| v.to_string())
}

async fn download(chat: &str, timestamp: i64, flags: DownloadFlags<'_>) -> Result<(), Failure> {
    if let Some(variant) = flags.url {
        return sample_download(chat, timestamp, &flags, variant).await;
    }
    let dir = Path::new(flags.to.unwrap_or("."));
    if !dir.is_dir() {
        return Err((2, format!("--to {}: not a directory", dir.display())));
    }
    let (client, _events) = connect(&load_session()?, ClientConfig::production()).await?;
    let message = find_message(&client, chat, timestamp).await?;
    let chosen = select_file(&message.body, flags.item)
        .map_err(|e| (1, format!("message {timestamp}: {e}")))?;
    let target = MediaTarget::Original {
        file_id: chosen.file.id.clone(),
    };
    let url = target.url(&MediaConfig::production()).map_err(fail)?;
    let destination = dir.join(local_name(chosen.file));
    let mut out = create_destination(dir, &local_name(chosen.file)).map_err(|e| (1, e))?;
    let announced = Mutex::new(None);
    let progress = |_received: u64, total: Option<u64>| *announced.lock().unwrap() = total;
    let result = client.download_media(&target, &mut out, &progress).await;
    drop(out);
    let received = result.map_err(|e| {
        // A partial file under the final name would look like a finished download.
        let _ = fs::remove_file(&destination);
        let class = error_class(&e);
        (1, format!("download failed ({class}): {}", fail(e).1))
    })?;
    let content_length = *announced.lock().unwrap();
    println!(
        "message {timestamp}: item {} of {}",
        chosen.position, chosen.count
    );
    println!("saved: {}", destination.display());
    println!("received: {received} bytes");
    println!(
        "announced size (FileInfo.Size): {}",
        or_dash(chosen.file.size)
    );
    println!("content-length: {}", or_dash(content_length));
    let verdict = match chosen.file.size {
        Some(size) if size == received => "matches",
        Some(_) => "DIFFERS",
        None => "unknown",
    };
    println!("size check: {verdict}");
    // `download_media` returns only on a 2xx answer; the redirect target is in the debug log
    // (`BT_LOG=yandex_proto=debug`, field `landed`).
    println!("status: 2xx");
    println!("target: {}", host_and_path(&url));
    Ok(())
}

/// The sample directory of the research: it holds message content, so it must exist already
/// and be reachable by its owner only.
fn check_sample_dir(dir: &Path) -> Result<(), String> {
    let meta =
        fs::metadata(dir).map_err(|e| format!("--to: cannot read the directory: {}", e.kind()))?;
    if !meta.is_dir() {
        return Err("--to: not a directory".to_owned());
    }
    let owner_only = bt_platform::is_owner_only(dir)
        .map_err(|e| format!("--to: cannot read the directory's access: {}", e.kind()))?;
    if !owner_only {
        return Err("--to: the sample directory must be owner only".to_owned());
    }
    Ok(())
}

/// The file name of a sample: timestamp, position, URL variant and, when the server's name has
/// a short alphanumeric extension, that extension (a player may look at it). Nothing else of the
/// server's name is kept.
fn sample_name(timestamp: i64, chosen: &Chosen<'_>, variant: UrlVariant) -> String {
    let name = local_name(chosen.file);
    let extension = Path::new(&name)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| (1..=8).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric()));
    let stem = format!("{timestamp}-{}-{}", chosen.position, variant.label());
    match extension {
        Some(extension) => format!("{stem}.{extension}"),
        None => stem,
    }
}

/// Writes through to `inner` and hashes exactly what `inner` accepted.
struct Hashing<W> {
    inner: W,
    hash: Sha256,
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.hash.update(&buf[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// What `download --url` prints: exactly these fields, one per line, and nothing else.
fn sample_report(exchange: &Exchange, sha256: Option<&str>) -> String {
    let show = |value: Option<&str>| value.unwrap_or("-").to_owned();
    let disposition = if exchange.has_content_disposition {
        "present"
    } else {
        "absent"
    };
    format!(
        "status: {}\nlanded: {}\ncontent-type: {}\ncontent-length: {}\naccept-ranges: {}\ncontent-disposition: {disposition}\nreceived: {} bytes\nsha256: {}\n",
        exchange.status,
        exchange.landed_host,
        show(exchange.content_type.as_deref()),
        or_dash(exchange.content_length),
        show(exchange.accept_ranges.as_deref()),
        exchange.received,
        show(sha256),
    )
}

/// One request for `target` whose body goes to `dir/name` (never over an existing file) and
/// whose report goes to `report`. A non-2xx answer reads no body: the report is still written,
/// the file is removed and the result is a failure. A failed transfer leaves no file.
async fn save_sample(
    media: &MediaClient,
    target: &MediaTarget,
    dir: &Path,
    name: &str,
    report: &mut dyn Write,
) -> Result<(), Failure> {
    let mut out = Hashing {
        inner: create_sample(dir, name).map_err(|e| (1, e))?,
        hash: Sha256::new(),
    };
    let result = media.download_exchange(target, &mut out).await;
    let Hashing { inner, hash } = out;
    drop(inner);
    let exchange = result.map_err(|e| {
        // A partial file under the final name would look like a finished download.
        let _ = fs::remove_file(dir.join(name));
        let class = error_class(&e);
        (1, format!("download failed ({class}): {}", fail(e).1))
    })?;
    let succeeded = (200..300).contains(&exchange.status);
    let digest = succeeded.then(|| format!("{:x}", hash.finalize()));
    write!(report, "{}", sample_report(&exchange, digest.as_deref()))
        .and_then(|()| report.flush())
        .map_err(|e| (1, format!("cannot write the report: {}", e.kind())))?;
    if succeeded {
        return Ok(());
    }
    let _ = fs::remove_file(dir.join(name));
    Err(match exchange.status {
        401 => fail(ProtoError::SessionExpired),
        status => (1, format!("status {status}: no body was read")),
    })
}

/// `download --url`: one request for the chosen URL variant into the sample directory,
/// reported as the research needs it and nothing more (no path, no name, no query, no body,
/// no connection banner).
async fn sample_download(
    chat: &str,
    timestamp: i64,
    flags: &DownloadFlags<'_>,
    variant: UrlVariant,
) -> Result<(), Failure> {
    let dir = Path::new(flags.to.ok_or_else(|| {
        (
            2,
            "--url needs --to <sample directory> (existing, owner only)".to_owned(),
        )
    })?);
    check_sample_dir(dir).map_err(|e| (2, e))?;
    let session = load_session()?;
    let config = ClientConfig::production();
    let media = MediaClient::new(config.media.clone(), &config.http, session.cookies.clone())
        .map_err(fail)?;
    let (client, _events, _subscription) = connect_silent(&session, config).await?;
    let message = find_message(&client, chat, timestamp).await?;
    let chosen = select_file(&message.body, flags.item)
        .map_err(|e| (1, format!("message {timestamp}: {e}")))?;
    let target = variant.target(chosen.file.id.clone());
    let name = sample_name(timestamp, &chosen, variant);
    save_sample(&media, &target, dir, &name, &mut std::io::stdout()).await
}

async fn listen(watch: Option<&str>) -> Result<(), Failure> {
    let (client, mut events) = connect(&load_session()?, ClientConfig::production()).await?;
    if let Some(chat) = watch {
        client.watch_chats(vec![chat.to_owned()]);
    }
    while let Some(event) = events.recv().await {
        match event {
            XivaEvent::SessionExpired => return Err(fail(ProtoError::SessionExpired)),
            XivaEvent::Push(PushEvent::Presence { presence, .. }) => {
                println!("push presence={}", presence_word(presence));
            }
            XivaEvent::Push(push) => println!("{push:?}"),
            other => println!("{other:?}"),
        }
    }
    Ok(())
}

fn describe(message: &WireMessage) -> String {
    let author = message
        .from
        .as_ref()
        .and_then(|f| f.display_name.as_deref())
        .unwrap_or("?");
    let body = match &message.body {
        WireBody::Text(text) => text.clone(),
        other => format!("[{other:?}]"),
    };
    let flags = format!(
        "{}{}",
        if message.edited { " (edited)" } else { "" },
        if message.important {
            " (important)"
        } else {
            ""
        }
    );
    let reply = match &message.relation {
        Relation::Reply {
            quote, original, ..
        } => {
            let target = original
                .as_ref()
                .and_then(|o| o.timestamp)
                .map_or_else(|| "?".to_owned(), |t| t.to_string());
            format!(
                " (reply to {target}, quote {:?})",
                quote.as_deref().unwrap_or("")
            )
        }
        _ => String::new(),
    };
    format!(
        "{}\t{author}\t{body}{flags}{reply}{}",
        message.timestamp,
        reactions_note(message)
    )
}

/// The reaction state of a history row, as the server sent it: counts `code×count`, the version
/// and the recent reactors' codes. Empty when the row carried none of the three siblings.
fn reactions_note(message: &WireMessage) -> String {
    let Some(reactions) = &message.reactions else {
        return String::new();
    };
    let counts: Vec<String> = reactions
        .counts
        .iter()
        .map(|c| format!("{}x{}", c.code, c.count))
        .collect();
    let recent: Vec<String> = reactions
        .recent
        .iter()
        .map(|r| format!("{}:{}", r.user.as_deref().unwrap_or("?"), r.code))
        .collect();
    let version = reactions
        .version
        .map_or_else(|| "-".to_owned(), |v| v.to_string());
    format!(
        " (reactions [{}], version {version}, recent [{}])",
        counts.join(" "),
        recent.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use yandex_proto::wire::{WireChatKind, WireForwarded, WireRef};

    const GUID: &str = "c9a71201-70b5-992e-61f2-b27e2d3fc8fb";

    const SENTINEL: &str = "SENTINEL-must-not-be-printed";

    #[test]
    fn counter_lines_print_only_numbers_booleans_and_body_kinds() {
        let entry = serde_json::json!({
            "ChatId": SENTINEL,
            "Title": SENTINEL,
            "LastSeqNo": 91,
            "LastSeenByMeSeqNo": 90,
            "Muted": true,
            "Tags": [SENTINEL, 5],
            "Nested": { "Inner": 7 },
            "Nothing": null,
            "ChatInfo": { "Name": SENTINEL, "Version": 3, "IsPublic": false, "Admins": [SENTINEL] },
            "PrivateChatInfo": { "Partner": SENTINEL, "Flag": true },
        });
        let rows = [
            CounterRow {
                timestamp: 40,
                seq: Some(89),
                kind: body_kind(&WireBody::Text(SENTINEL.into())),
            },
            CounterRow {
                timestamp: 41,
                seq: None,
                kind: body_kind(&WireBody::System {
                    kind: SENTINEL.into(),
                    text: Some(SENTINEL.into()),
                }),
            },
            CounterRow {
                timestamp: 42,
                seq: Some(91),
                kind: body_kind(&WireBody::Other(SENTINEL.into())),
            },
        ];
        let mut lines = counter_lines(1, &entry, &rows);
        let text = lines.join("\n");
        assert!(!text.contains("SENTINEL"), "{text}");
        let rows_part = lines.split_off(lines.len() - 3);
        assert_eq!(
            rows_part,
            [
                "msg\t40\t89\ttext",
                "msg\t41\t-\tsystem",
                "msg\t42\t91\tother"
            ]
        );
        lines.sort();
        assert_eq!(
            lines,
            [
                "ChatInfo.IsPublic\tfalse",
                "ChatInfo.Version\t3",
                "LastSeenByMeSeqNo\t90",
                "LastSeqNo\t91",
                "Muted\ttrue",
                "PrivateChatInfo.Flag\ttrue",
                "unread\t1",
            ]
        );
    }

    #[test]
    fn thread_counters_show_the_thread_and_its_parent_and_no_text() {
        let thread = serde_json::json!({ "Chats": [{
            "ChatId": "SENTINEL",
            "Title": "SENTINEL",
            "LastTsMcs": 5,
            "LastSeqNo": 9,
            "LastSeenByMeSeqNo": 7,
            "Muted": true,
        }] });
        let row = &parse_threads(&thread).0[0];
        let parent = WireChat {
            id: "SENTINEL".into(),
            kind: WireChatKind::Group,
            title: Some("SENTINEL".into()),
            avatar_id: None,
            partner_guid: None,
            last_activity: None,
            unread: 4,
            muted: false,
            pinned: None,
            pin_action_ts: None,
            rights: None,
            version: None,
            description: None,
            last_message: None,
            raw: serde_json::json!({ "ChatId": "SENTINEL", "LastSeenByMeSeqNo": 31 }),
            meeting: None,
        };
        assert_eq!(
            thread_counter_lines(Some(row), Some(&parent)),
            [
                "listed\ttrue",
                "replies\t9",
                "read-position\t7",
                "unread\t2",
                "muted\ttrue",
                "parent-listed\ttrue",
                "parent-read-position\t31",
                "parent-unread\t4",
            ]
        );
        // A read position past the last reply is nothing unread.
        let ahead = WireThread {
            last_seen_seq: 12,
            ..row.clone()
        };
        assert_eq!(thread_counter_lines(Some(&ahead), None)[3], "unread\t0");
        assert_eq!(
            thread_counter_lines(None, None),
            ["listed\tfalse", "parent-listed\tfalse"]
        );
    }

    #[test]
    fn counter_lines_keep_the_newest_rows_oldest_first_and_survive_a_non_object_entry() {
        let rows: Vec<CounterRow> = (1..=20)
            .map(|n| CounterRow {
                timestamp: n,
                seq: Some(n + 100),
                kind: "text",
            })
            .collect();
        let lines = counter_lines(0, &serde_json::Value::Null, &rows);
        assert_eq!(lines.len(), 1 + COUNTER_ROWS);
        assert_eq!(lines[0], "unread\t0");
        assert_eq!(lines[1], "msg\t7\t107\ttext");
        assert_eq!(lines[COUNTER_ROWS], "msg\t20\t120\ttext");
        assert_eq!(
            counter_lines(3, &serde_json::Value::Null, &[]),
            ["unread\t3"]
        );
    }

    #[test]
    fn edit_in_rewrites_a_text_with_its_importance_and_refuses_any_other_body() {
        let mut original = message(Relation::None);
        original.body = WireBody::Text("old".into());
        original.important = true;
        assert_eq!(
            edit_request("t", &original, "new"),
            Ok(WriteRequest::Edit {
                chat: "t".into(),
                timestamp: original.timestamp,
                text: "new".into(),
                reply: None,
                important: true,
            })
        );
        for body in [
            WireBody::Other("SENTINEL".into()),
            WireBody::System {
                kind: "SENTINEL".into(),
                text: Some("SENTINEL".into()),
            },
            WireBody::Deleted,
            WireBody::Empty,
        ] {
            original.body = body;
            let error = edit_request("t", &original, "new").unwrap_err();
            assert!(error.contains("nothing was sent"), "{error}");
            assert!(!error.contains("SENTINEL"), "{error}");
        }
        // An attachment, as the wire carries it.
        let media = yandex_proto::wire::parse_server_message(
            &serde_json::json!({
                "ClientMessage": { "Plain": { "ChatId": "t", "MiscFile": {
                    "FileInfo": { "Id2": "file/1", "Name": "SENTINEL", "Size": 5 },
                } } },
                "ServerMessageInfo": { "Timestamp": 5 },
            }),
            None,
        )
        .unwrap();
        assert!(matches!(media.body, WireBody::File(_)), "{:?}", media.body);
        let error = edit_request("t", &media, "new").unwrap_err();
        assert!(error.contains("(file)"), "{error}");
        assert!(!error.contains("SENTINEL"), "{error}");
    }

    fn message(relation: Relation) -> WireMessage {
        WireMessage {
            chat: "c".into(),
            timestamp: 20,
            seq_no: None,
            version: None,
            payload_id: None,
            from: None,
            body: WireBody::Text("mine".into()),
            edited: false,
            important: false,
            relation,
            reactions: None,
            thread_state: None,
            raw: serde_json::Value::Null,
        }
    }

    fn original(timestamp: Option<i64>, body: WireBody) -> WireForwarded {
        WireForwarded {
            chat: None,
            timestamp,
            from: None,
            body,
        }
    }

    #[test]
    fn an_edit_repeats_the_stored_quote_not_the_current_text_of_the_original() {
        // The original was edited after the reply: the quote still shows the old text.
        let edited_since = Relation::Reply {
            quote: Some("old text".into()),
            reference: None,
            original: Some(original(Some(10), WireBody::Text("new text".into()))),
        };
        assert_eq!(
            stored_reply(&message(edited_since)),
            Ok(Some(ReplyRef {
                timestamp: 10,
                quote: Some("old text".into())
            }))
        );
        // The original was deleted: no original body, the quote and target still come from the reply.
        let deleted = Relation::Reply {
            quote: Some("old text".into()),
            reference: None,
            original: Some(original(Some(10), WireBody::Empty)),
        };
        assert_eq!(
            stored_reply(&message(deleted)),
            Ok(Some(ReplyRef {
                timestamp: 10,
                quote: Some("old text".into())
            }))
        );
        // A reference on the message wins over the snapshot for the target.
        let referenced = Relation::Reply {
            quote: Some("q".into()),
            reference: Some(WireRef {
                chat: None,
                timestamp: Some(7),
            }),
            original: Some(original(Some(10), WireBody::Empty)),
        };
        assert_eq!(
            stored_reply(&message(referenced)),
            Ok(Some(ReplyRef {
                timestamp: 7,
                quote: Some("q".into())
            }))
        );
    }

    #[test]
    fn stored_reply_keeps_no_quote_and_refuses_what_it_cannot_keep() {
        let no_quote = Relation::Reply {
            quote: None,
            reference: None,
            original: Some(original(Some(10), WireBody::Text("orig".into()))),
        };
        assert_eq!(
            stored_reply(&message(no_quote)),
            Ok(Some(ReplyRef {
                timestamp: 10,
                quote: None
            }))
        );
        assert_eq!(stored_reply(&message(Relation::None)), Ok(None));
        let unknown_target = Relation::Reply {
            quote: Some("q".into()),
            reference: None,
            original: None,
        };
        assert!(
            stored_reply(&message(unknown_target))
                .unwrap_err()
                .contains("--reply")
        );
        // A reply without a quote on the wire stays a whole-message reply: no quote is invented.
        let whole = Relation::Reply {
            quote: None,
            reference: None,
            original: Some(original(Some(10), WireBody::Empty)),
        };
        assert_eq!(
            stored_reply(&message(whole)),
            Ok(Some(ReplyRef {
                timestamp: 10,
                quote: None
            }))
        );
        assert!(
            stored_reply(&message(Relation::Forward { originals: vec![] }))
                .unwrap_err()
                .contains("forward")
        );
    }

    #[test]
    fn self_commands_act_on_the_self_chat_and_refuse_every_other_chat() {
        assert_eq!(
            resolve_self_chat(None, GUID).unwrap(),
            format!("{GUID}_{GUID}")
        );
        assert_eq!(
            resolve_self_chat(Some(&format!("{GUID}_{GUID}")), GUID).unwrap(),
            format!("{GUID}_{GUID}")
        );
        for other in [
            "0/0/some-group",
            "dc8fe606-16f9-97d9-4faf-3acb552a7764_c9a71201-70b5-992e-61f2-b27e2d3fc8fb",
            GUID,
            "",
        ] {
            let error = resolve_self_chat(Some(other), GUID).unwrap_err();
            assert!(error.contains("self chat only"), "{other}: {error}");
            // The chat asked for is not named: stderr is logged.
            assert!(
                other.is_empty() || !error.contains(other),
                "{other}: {error}"
            );
        }
    }

    #[test]
    fn send_flags_parse_in_any_order_and_reject_the_rest() {
        assert_eq!(send_flags(&[]), Some(SendFlags::default()));
        assert_eq!(
            send_flags(&["--reply", "17", "--payload", "p-1"]),
            Some(SendFlags {
                payload: Some("p-1"),
                reply: Some(17),
                chat: None
            })
        );
        assert_eq!(
            send_flags(&["--chat", "c"]),
            Some(SendFlags {
                chat: Some("c"),
                ..SendFlags::default()
            })
        );
        for bad in [
            &["--reply", "x"][..],
            &["--payload"],
            &["--unknown", "1"],
            &["--reply", "1", "stray"],
        ] {
            assert_eq!(send_flags(bad), None, "{bad:?}");
        }
        assert_eq!(
            edit_flags(&["--reply", "17"]),
            Some(EditFlags {
                send: SendFlags {
                    reply: Some(17),
                    ..SendFlags::default()
                },
                important: false,
            })
        );
        assert_eq!(edit_flags(&["--payload", "p"]), None);
        assert_eq!(edit_flags(&[]), Some(EditFlags::default()));
        assert_eq!(
            edit_flags(&["--important"]),
            Some(EditFlags {
                important: true,
                ..EditFlags::default()
            })
        );
        assert_eq!(
            edit_flags(&["--chat", "c", "--important", "--reply", "3"]),
            Some(EditFlags {
                send: SendFlags {
                    reply: Some(3),
                    chat: Some("c"),
                    payload: None
                },
                important: true,
            })
        );
        for bad in [
            &["--important", "x"][..],
            &["--reply", "--important"],
            &["--important", "--payload", "p"],
        ] {
            assert_eq!(edit_flags(bad), None, "{bad:?}");
        }
        assert_eq!(chat_flag(&[]), Some(None));
        assert_eq!(chat_flag(&["--chat", "c"]), Some(Some("c")));
        assert_eq!(chat_flag(&["c"]), None);
    }

    #[test]
    fn send_reply_takes_a_required_reply_and_an_optional_quote() {
        assert_eq!(
            reply_args(&["--reply", "17"]),
            Some(ReplyArgs {
                reply: 17,
                quote: None
            })
        );
        assert_eq!(
            reply_args(&["--quote", " a\nb ", "--reply", "17"]),
            Some(ReplyArgs {
                reply: 17,
                quote: Some(" a\nb ")
            })
        );
        for bad in [
            &[][..],
            &["--quote", "q"],
            &["--reply"],
            &["--reply", "x"],
            &["--reply", "1", "--quote"],
            &["--reply", "1", "--reply", "2"],
            &["--reply", "1", "--quote", "a", "--quote", "b"],
            &["--reply", "1", "--chat", "c"],
            &["--reply", "1", "stray"],
        ] {
            assert_eq!(reply_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn send_reply_is_listed_in_the_usage_as_a_guarded_write() {
        assert!(
            USAGE.contains("bt-probe send-reply <chat> <text> --reply <micros> [--quote <text>]")
        );
        assert!(USAGE.contains("send-reply sends a text reply"));
        assert!(USAGE.contains("unless the variable is set and equals <chat>"));
        assert!(USAGE.contains("may exceed 200 characters"));
    }

    #[test]
    fn react_self_takes_a_positive_code_or_remove() {
        assert_eq!(
            reaction_change("100101"),
            Some(ReactionChange::Set(100_101))
        );
        assert_eq!(reaction_change("remove"), Some(ReactionChange::Remove));
        for bad in [
            "",
            "0",
            "-5",
            "x",
            "1.5",
            "Remove",
            "remove ",
            "100101 ",
            "99999999999999999999",
        ] {
            assert_eq!(reaction_change(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn react_self_refuses_a_chat_other_than_the_self_chat() {
        // The command goes through `write_self`, so `resolve_self_chat` is what guards the chat.
        assert_eq!(chat_flag(&["--chat", "c"]), Some(Some("c")));
        let error = resolve_self_chat(Some("0/0/some-group"), GUID).unwrap_err();
        assert!(error.contains("self chat only"), "{error}");
        assert!(!error.contains("some-group"), "{error}");
        assert_eq!(
            resolve_self_chat(None, GUID).unwrap(),
            format!("{GUID}_{GUID}")
        );
    }

    #[test]
    fn a_history_row_lists_its_reactions_only_when_it_has_them() {
        use yandex_proto::wire::{WireReactionCount, WireReactions, WireReactor};
        let mut row = message(Relation::None);
        assert_eq!(describe(&row), "20\t?\tmine");
        row.reactions = Some(WireReactions {
            counts: vec![WireReactionCount {
                code: 100_101,
                count: 2,
            }],
            version: Some(3),
            recent: vec![WireReactor {
                user: Some("u".into()),
                code: 100_101,
                timestamp: None,
            }],
        });
        assert_eq!(
            describe(&row),
            "20\t?\tmine (reactions [100101x2], version 3, recent [u:100101])"
        );
        row.reactions = Some(WireReactions {
            version: Some(4),
            ..WireReactions::default()
        });
        assert_eq!(
            describe(&row),
            "20\t?\tmine (reactions [], version 4, recent [])"
        );
    }

    #[test]
    fn a_history_row_is_marked_important_only_when_the_flag_is_set() {
        let mut row = message(Relation::None);
        assert_eq!(describe(&row), "20\t?\tmine");
        row.important = true;
        assert_eq!(describe(&row), "20\t?\tmine (important)");
        row.edited = true;
        assert_eq!(describe(&row), "20\t?\tmine (edited) (important)");
    }

    #[test]
    fn a_video_history_row_is_described_with_its_hint() {
        use yandex_proto::wire::WireVideo;
        let mut row = message(Relation::None);
        row.body = WireBody::Video(WireVideo {
            file: WireFile {
                id: "disk/m".into(),
                name: Some("clip.mp4".into()),
                size: Some(5),
            },
            width: 1080,
            height: 1920,
            duration_ms: 42_000,
        });
        let line = describe(&row);
        assert!(line.starts_with("20\t?\t[Video("), "{line}");
        for part in ["width: 1080", "height: 1920", "duration_ms: 42000"] {
            assert!(line.contains(part), "{line}");
        }
    }

    fn chat(pinned: Option<i64>, pin_action_ts: Option<i64>) -> WireChat {
        WireChat {
            id: "c1".into(),
            kind: WireChatKind::Group,
            title: Some("Team".into()),
            avatar_id: None,
            partner_guid: None,
            last_activity: Some(500),
            unread: 2,
            muted: false,
            pinned,
            pin_action_ts,
            rights: None,
            version: None,
            description: None,
            last_message: None,
            raw: serde_json::Value::Null,
            meeting: None,
        }
    }

    #[test]
    fn a_chat_line_prints_the_pinned_timestamp_only_when_the_chat_has_a_pin() {
        assert_eq!(
            chat_line(&chat(None, None)),
            "c1\tGroup\tTeam\tunread=2\tts=500\t"
        );
        assert_eq!(
            chat_line(&chat(Some(123), Some(900))),
            "c1\tGroup\tTeam\tunread=2 pinned=123\tts=500\t"
        );
        // An unpin snapshot keeps its action time but is no pin.
        assert_eq!(
            chat_line(&chat(None, Some(900))),
            "c1\tGroup\tTeam\tunread=2\tts=500\t"
        );
        let mut muted = chat(Some(7), None);
        muted.muted = true;
        assert_eq!(
            chat_line(&muted),
            "c1\tGroup\tTeam\tunread=2 muted pinned=7\tts=500\t"
        );
    }

    fn chat_with_raw(raw: serde_json::Value) -> WireChat {
        let mut chat = chat(None, None);
        chat.raw = raw;
        chat
    }

    #[test]
    fn a_muted_chat_prints_muted_after_the_unread_count_and_a_plain_one_prints_nothing() {
        let mut muted = chat(None, None);
        muted.muted = true;
        let list = [chat(None, None), muted];
        let lines: Vec<String> = list.iter().map(chat_line).collect();
        assert_eq!(lines[0], "c1\tGroup\tTeam\tunread=2\tts=500\t");
        assert_eq!(lines[1], "c1\tGroup\tTeam\tunread=2 muted\tts=500\t");
    }

    #[test]
    fn the_key_report_counts_names_and_value_types_over_both_levels() {
        use serde_json::json;
        let list = [
            chat_with_raw(json!({
                "ChatId": "x", "Muted": true, "ChatInfo": {"Name": "secret", "Flags": 1}
            })),
            chat_with_raw(json!({
                "ChatId": "y", "Muted": 1, "LastTsMcs": 5,
                "ChatInfo": {"Name": "other"}
            })),
            chat_with_raw(json!({
                "ChatId": "z", "Muted": false, "PrivateChatInfo": {"Extra": null}
            })),
        ];
        let counts = key_counts(&list);
        assert_eq!(counts.entries, 3);
        assert_eq!(counts.top.keys["ChatId"].total, 3);
        assert_eq!(counts.top.keys["Muted"].total, 3);
        assert_eq!(counts.top.keys["Muted"].types["bool"], 2);
        assert_eq!(counts.top.keys["Muted"].types["number"], 1);
        assert_eq!(counts.top.keys["LastTsMcs"].total, 1);
        assert_eq!(counts.chat_info.entries, 2);
        assert_eq!(counts.chat_info.keys["Name"].total, 2);
        assert_eq!(counts.chat_info.keys["Flags"].total, 1);
        assert_eq!(counts.private_info.entries, 1);
        assert_eq!(counts.private_info.keys["Extra"].types["null"], 1);
        let report = key_report(&counts);
        assert_eq!(
            report,
            vec![
                "entries=3",
                "ChatId\t3\tstring=3",
                "ChatInfo\t2\tobject=2",
                "LastTsMcs\t1\tnumber=1",
                "Muted\t3\tbool=2,number=1",
                "PrivateChatInfo\t1\tobject=1",
                "ChatInfo entries=2",
                "Flags\t1\tnumber=1",
                "Name\t2\tstring=2",
                "PrivateChatInfo entries=1",
                "Extra\t1\tnull=1",
            ]
        );
        // Names and counts only: no value, title or id reaches the report.
        let text = report.join("\n");
        for value in ["secret", "other", "\"x\"", "x\t"] {
            assert!(!text.contains(value), "{value}");
        }
    }

    #[test]
    fn a_chat_without_chat_info_or_with_a_non_object_entry_adds_no_info_keys() {
        use serde_json::json;
        let list = [
            chat_with_raw(json!({"ChatId": "x"})),
            chat_with_raw(json!({"ChatId": "y", "ChatInfo": null})),
            chat_with_raw(serde_json::Value::Null),
        ];
        let counts = key_counts(&list);
        assert_eq!(counts.entries, 3);
        assert_eq!(counts.top.keys.len(), 2);
        assert_eq!(counts.top.keys["ChatInfo"].types["null"], 1);
        assert_eq!(counts.chat_info.entries, 0);
        assert!(counts.chat_info.keys.is_empty());
        assert_eq!(counts.private_info.entries, 0);
        let report = key_report(&counts);
        assert_eq!(
            report.last().map(String::as_str),
            Some("PrivateChatInfo entries=0")
        );
        assert_eq!(key_report(&key_counts(&[]))[0], "entries=0");
    }

    #[test]
    fn the_usage_text_lists_the_chats_keys_mode() {
        assert!(USAGE.contains("bt-probe me | chats [--keys]"));
        assert!(USAGE.contains("chats --keys prints"));
        assert!(USAGE.contains("chats prints `muted`"));
    }

    #[test]
    fn the_key_report_mode_prints_no_connection_banner() {
        assert!(ChatsMode::List.announces_connection());
        assert!(!ChatsMode::Keys.announces_connection());
        assert!(USAGE.contains("no connection banner"));
    }

    #[test]
    fn only_the_bare_chats_command_and_chats_keys_are_chat_modes() {
        assert_eq!(chats_mode(&[]), Some(ChatsMode::List));
        assert_eq!(chats_mode(&["--keys"]), Some(ChatsMode::Keys));
        for bad in [
            &["--key"][..],
            &["--keys", "--keys"],
            &["x"],
            &["--keys", "x"],
        ] {
            assert_eq!(chats_mode(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn create_private_refuses_without_the_flag_and_names_the_target() {
        assert_eq!(
            create_private_args(GUID, &[]),
            Some(CreatePrivate::Refuse(GUID))
        );
        assert_eq!(
            create_private_args(GUID, &["--confirm-create"]),
            Some(CreatePrivate::Send(GUID))
        );
        for bad in [
            &["--confirm"][..],
            &["--confirm-create", "--confirm-create"],
            &["--confirm-create", "x"],
            &["yes"],
        ] {
            assert_eq!(create_private_args(GUID, bad), None, "{bad:?}");
        }
        assert_eq!(create_private_args("  ", &["--confirm-create"]), None);
        assert_eq!(create_private_args("", &[]), None);
        let message = refusal(GUID);
        assert!(
            message.contains(GUID)
                && message.contains("nothing was sent")
                && message.contains("--confirm-create"),
            "{message}"
        );
    }

    #[test]
    fn create_chat_refuses_without_the_flag_and_prints_what_it_would_send() {
        let plan = create_chat_args("Team A", &[GUID, "g-2"]).unwrap();
        assert_eq!(
            plan,
            GroupPlan {
                title: "Team A",
                users: vec![GUID, "g-2"],
                confirmed: false
            }
        );
        let message = group_refusal(&plan);
        for needle in [
            "\"Team A\"",
            GUID,
            "g-2",
            "is_public: true",
            "channel: false",
            "nothing was sent",
            "--confirm-create",
        ] {
            assert!(message.contains(needle), "{needle}: {message}");
        }
        // The flag may stand anywhere among the guids.
        for rest in [
            &[GUID, "g-2", "--confirm-create"][..],
            &["--confirm-create", GUID, "g-2"],
            &[GUID, "--confirm-create", "g-2"],
        ] {
            assert_eq!(
                create_chat_args("Team A", rest),
                Some(GroupPlan {
                    title: "Team A",
                    users: vec![GUID, "g-2"],
                    confirmed: true
                })
            );
        }
    }

    #[test]
    fn a_write_limit_allows_only_the_chat_it_names() {
        let own = format!("{GUID}_{GUID}");
        assert_eq!(chat_write_guard(None, &own), Ok(()));
        assert_eq!(chat_write_guard(Some(&own), &own), Ok(()));
        let error = chat_write_guard(Some(&own), "0/0/some-group").unwrap_err();
        assert!(
            error.contains("BT_WRITE_ONLY_CHAT") && error.contains("nothing was sent"),
            "{error}"
        );
        // Neither the requested chat nor the allowed one is named: stderr is logged.
        assert!(
            !error.contains("some-group") && !error.contains(GUID),
            "{error}"
        );
    }

    #[test]
    fn send_reply_writes_only_to_the_chat_the_limit_names() {
        let chat = "0/0/private-chat";
        assert_eq!(named_guard(Some(chat), chat), Ok(()));
        for allowed in [Some("0/0/some-group"), Some(GUID), None] {
            let error = named_guard(allowed, chat).unwrap_err();
            assert!(
                error.contains("BT_WRITE_ONLY_CHAT") && error.contains("nothing was sent"),
                "{allowed:?}: {error}"
            );
            assert!(
                !error.contains("private-chat")
                    && !error.contains("some-group")
                    && !error.contains(GUID),
                "{allowed:?}: {error}"
            );
        }
    }

    #[test]
    fn the_limit_is_read_like_the_desktop_app_reads_it() {
        assert_eq!(parse_write_only(None), Ok(None));
        assert_eq!(
            parse_write_only(Some("0/0/c".into())),
            Ok(Some("0/0/c".into()))
        );
        for blank in ["", "  ", "\t"] {
            assert!(
                parse_write_only(Some(blank.into()))
                    .unwrap_err()
                    .contains("set but empty"),
                "{blank:?}"
            );
        }
    }

    #[test]
    fn self_writes_are_refused_before_connecting_when_the_limit_names_another_chat() {
        // `send-self`, `edit-self`, `delete-self`, `typing-self` and `react-self` all take their chat
        // from `guarded_self_chat` before the connection is made.
        let own = format!("{GUID}_{GUID}");
        assert_eq!(guarded_self_chat(None, GUID, None), Ok(own.clone()));
        assert_eq!(guarded_self_chat(None, GUID, Some(&own)), Ok(own.clone()));
        let (code, message) = guarded_self_chat(None, GUID, Some("0/0/some-group")).unwrap_err();
        assert_eq!(code, 2);
        assert!(
            message.contains("BT_WRITE_ONLY_CHAT") && message.contains("nothing was sent"),
            "{message}"
        );
        // `--chat` naming another chat stays an error of its own.
        let (code, message) =
            guarded_self_chat(Some("0/0/some-group"), GUID, Some("0/0/some-group")).unwrap_err();
        assert_eq!((code, message.contains("self chat only")), (2, true));
        assert!(!message.contains("some-group"), "{message}");
    }

    #[test]
    fn creation_is_refused_whenever_a_limit_is_set() {
        assert_eq!(creation_guard(None), Ok(()));
        for allowed in [format!("{GUID}_{GUID}"), "0/0/some-group".to_owned()] {
            let (code, message) = creation_guard(Some(&allowed)).unwrap_err();
            assert_eq!(code, 2, "{allowed}");
            assert!(
                message.contains("BT_WRITE_ONLY_CHAT") && message.contains("nothing was sent"),
                "{message}"
            );
            assert!(
                !message.contains("some-group") && !message.contains(GUID),
                "{message}"
            );
        }
    }

    #[test]
    fn create_chat_rejects_what_the_web_client_would_not_send() {
        let long = "x".repeat(MAX_CHAT_TITLE + 1);
        assert!(create_chat_args(&"x".repeat(MAX_CHAT_TITLE), &[GUID]).is_some());
        for (title, rest) in [
            ("", &[GUID][..]),
            ("  ", &[GUID]),
            (long.as_str(), &[GUID]),
            ("T", &[]),
            ("T", &["--confirm-create"]),
            ("T", &[GUID, GUID]),
            ("T", &[GUID, " "]),
            ("T", &[GUID, "--confirm"]),
            ("T", &[GUID, "--confirm-create", "--confirm-create"]),
        ] {
            assert_eq!(create_chat_args(title, rest), None, "{title:?} {rest:?}");
        }
    }

    #[test]
    fn create_channel_refuses_without_the_flag_and_prints_what_it_would_send() {
        let plan = create_channel_args("News", &[]).unwrap();
        assert_eq!(
            plan,
            ChannelPlan {
                title: "News",
                confirmed: false
            }
        );
        let message = channel_refusal(&plan);
        for needle in [
            "\"News\"",
            "description: \"\"",
            "participants: none",
            "channel: true",
            "is_public: true",
            "nothing was sent",
            "--confirm-create",
        ] {
            assert!(message.contains(needle), "{needle}: {message}");
        }
        assert_eq!(
            create_channel_args("News", &["--confirm-create"]),
            Some(ChannelPlan {
                title: "News",
                confirmed: true
            })
        );
    }

    #[test]
    fn create_channel_rejects_what_the_web_client_would_not_send() {
        let long = "x".repeat(MAX_CHAT_TITLE + 1);
        assert!(create_channel_args(&"x".repeat(MAX_CHAT_TITLE), &[]).is_some());
        for (title, rest) in [
            ("", &[][..]),
            ("  ", &[]),
            (long.as_str(), &[]),
            ("T", &[GUID]),
            ("T", &["--confirm-create", GUID]),
            ("T", &["--confirm"]),
            ("T", &["--confirm-create", "--confirm-create"]),
        ] {
            assert_eq!(create_channel_args(title, rest), None, "{title:?} {rest:?}");
        }
    }

    #[test]
    fn the_usage_text_names_create_channel_among_the_guarded_creations() {
        for needle in [
            "bt-probe create-channel <title> --confirm-create",
            "create-private / create-chat / create-channel (a new chat is never the named one)",
            "create-channel creates a channel named <title>",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }

    #[test]
    fn status_set_names_an_availability_and_at_most_one_end() {
        for (word, availability) in [
            ("default", Availability::Default),
            ("away", Availability::Away),
            ("busy", Availability::Busy),
            ("dnd", Availability::DoNotDisturb),
        ] {
            assert_eq!(
                status_set_args(&[word]),
                Some(StatusPlan {
                    availability,
                    end: StatusEnd::Open,
                    confirmed: false
                })
            );
        }
        assert_eq!(
            status_set_args(&["away", "--minutes", "30", "--confirm-status"]),
            Some(StatusPlan {
                availability: Availability::Away,
                end: StatusEnd::Minutes(30),
                confirmed: true
            })
        );
        assert_eq!(
            status_set_args(&["dnd", "--confirm-status", "--until-midnight"]),
            Some(StatusPlan {
                availability: Availability::DoNotDisturb,
                end: StatusEnd::UntilMidnight,
                confirmed: true
            })
        );
        // The largest count whose seconds still fit the wire's `u32`.
        assert!(status_set_args(&["busy", "--minutes", "71582788"]).is_some());
    }

    #[test]
    fn status_set_rejects_what_the_status_cannot_carry() {
        for args in [
            &[][..],
            &["sleepy"],
            &["--confirm-status"],
            &["away", "--minutes"],
            &["away", "--minutes", "0"],
            &["away", "--minutes", "-5"],
            &["away", "--minutes", "x"],
            &["away", "--minutes", "71582789"],
            &["away", "--minutes", "30", "--until-midnight"],
            &["away", "--minutes", "30", "--minutes", "5"],
            &["away", "--until-midnight", "--until-midnight"],
            &["away", "--confirm-status", "--confirm-status"],
            &["away", "--text", "hello"],
            &["away", "busy"],
        ] {
            assert_eq!(status_set_args(args), None, "{args:?}");
        }
    }

    /// «До конца дня»: whole seconds to the next local midnight, never 0 (which would mean "no
    /// end"): a choice made at exactly midnight ends at the following one.
    #[test]
    fn the_midnight_end_is_whole_seconds_to_the_next_local_midnight_and_never_zero() {
        const HOUR: i64 = 3600;
        let midnight_utc = 20_000 * 86_400;
        let seconds = |now: i64, offset: i32| {
            StatusEnd::UntilMidnight
                .seconds(now, offset)
                .map(std::num::NonZeroU32::get)
        };
        // 15:00 local at UTC+3 is 12:00 UTC.
        assert_eq!(seconds(midnight_utc + 12 * HOUR, 3 * 3600), Some(9 * 3600));
        // 23:59:59 local at UTC-5 is 04:59:59 UTC the next day.
        assert_eq!(
            seconds(midnight_utc + 86_400 + 5 * HOUR - 1, -5 * 3600),
            Some(1)
        );
        // Exactly local midnight.
        assert_eq!(seconds(midnight_utc, 0), Some(86_400));
        assert_eq!(seconds(midnight_utc - 3 * HOUR, 3 * 3600), Some(86_400));
        // Before the epoch the day still divides the same way.
        assert_eq!(seconds(-1, 0), Some(1));
    }

    #[test]
    fn the_other_ends_need_no_clock() {
        let seconds = |end: StatusEnd| end.seconds(0, 0).map(std::num::NonZeroU32::get);
        assert_eq!(seconds(StatusEnd::Open), None);
        assert_eq!(seconds(StatusEnd::Minutes(30)), Some(1800));
        assert_eq!(seconds(StatusEnd::Minutes(71_582_788)), Some(4_294_967_280));
    }

    #[test]
    fn status_set_without_the_flag_prints_what_it_would_send() {
        let plan = status_set_args(&["dnd", "--minutes", "30"]).unwrap();
        assert!(!plan.confirmed);
        let message = status_refusal(&plan);
        for needle in [
            "do not disturb",
            "notifications off",
            "30 minutes",
            "colleagues",
            "nothing was sent",
            "--confirm-status",
        ] {
            assert!(message.contains(needle), "{needle}: {message}");
        }
        let plain = status_refusal(&StatusPlan {
            availability: Availability::Away,
            end: StatusEnd::Open,
            confirmed: false,
        });
        assert!(plain.contains("away"), "{plain}");
        assert!(plain.contains("notifications on"), "{plain}");
        assert!(plain.contains("no end"), "{plain}");
    }

    #[test]
    fn saved_status_probe_only_removes_its_exact_addition_at_the_confirmed_version() {
        let emoji = "\u{2615}";
        let add = saved_status_args(&["add", emoji, "SENTINEL", "--confirm-bucket"]).unwrap();
        let remove =
            saved_status_args(&["remove", "17", emoji, "SENTINEL", "--confirm-bucket"]).unwrap();
        assert!(saved_status_args(&["add", emoji, "text", "--confirm-write"]).is_none());
        assert!(saved_status_args(&["add", emoji, " ", "--confirm-bucket"]).is_none());
        assert!(saved_status_args(&["add", "x", "text", "--confirm-bucket"]).is_none());
        assert!(saved_status_args(&["remove", emoji, "text", "--confirm-bucket"]).is_none());
        let mut original = add.entry.clone();
        original.custom.text = "keep".into();
        original.availability = Availability::Busy;
        let before = vec![original];
        let after = add.edit(16, before.clone()).unwrap();
        assert_eq!(after, [before[0].clone(), add.entry.clone()]);
        assert!(add.edit(17, after.clone()).is_err());
        assert!(remove.edit(16, after.clone()).is_err());
        assert!(remove.edit(18, after.clone()).is_err());
        assert!(remove.edit(17, before.clone()).is_err());
        let mut changed = after.clone();
        changed[1].notifications = Notifications::Disabled;
        assert!(remove.edit(17, changed).is_err());
        assert_eq!(remove.edit(17, after).unwrap(), before);
    }

    #[test]
    fn mute_takes_a_chat_a_word_and_only_the_confirm_flag() {
        let plan = |muted, confirmed| MutePlan {
            chat: "c",
            muted,
            confirmed,
        };
        // `off` is the sound off: the chat is muted.
        assert_eq!(mute_args("c", &["off"]), Some(plan(true, false)));
        assert_eq!(mute_args("c", &["on"]), Some(plan(false, false)));
        assert_eq!(
            mute_args("c", &["off", "--confirm-write"]),
            Some(plan(true, true))
        );
        assert_eq!(
            mute_args("c", &["on", "--confirm-write"]),
            Some(plan(false, true))
        );
        let refused: [&[&str]; 8] = [
            &[],
            &["--confirm-write"],
            &["maybe"],
            &["ON"],
            &["off", "--confirm-create"],
            &["off", "--confirm-write", "--confirm-write"],
            &["--confirm-write", "off"],
            &["off", "on"],
        ];
        for rest in refused {
            assert_eq!(mute_args("c", rest), None, "{rest:?}");
        }
        assert_eq!(mute_args("", &["off"]), None);
        assert_eq!(mute_args("  ", &["off"]), None);
    }

    #[test]
    fn mute_without_the_flag_prints_the_plan_and_no_id() {
        for (muted, word) in [(true, "muted"), (false, "unmuted")] {
            let message = mute_refusal(&MutePlan {
                chat: "SENTINEL-CHAT",
                muted,
                confirmed: false,
            });
            for needle in ["nothing was sent", "--confirm-write", "chat_mutings", word] {
                assert!(message.contains(needle), "{needle}: {message}");
            }
            assert!(!message.contains("SENTINEL"), "{message}");
        }
    }

    #[test]
    fn a_failed_change_is_one_for_not_changed_and_three_for_unknown() {
        let protocol =
            || ProtoError::Protocol("set_bucket failed: object_version_is_mismatch".into());
        let (code, text) = change_failure(ManageError::NotSent(protocol()), "the mute");
        assert_eq!(code, 1);
        assert!(text.contains("nothing was changed"), "{text}");
        let (code, text) = change_failure(ManageError::Rejected(protocol()), "the mute");
        assert_eq!(code, 1);
        assert!(text.contains("object_version_is_mismatch"), "{text}");
        let (code, text) = change_failure(ManageError::Unknown(protocol()), "the mute");
        assert_eq!(code, 3);
        assert!(text.contains("the mute may have changed"), "{text}");
        assert!(text.contains("check the web client"), "{text}");
    }

    /// The write was accepted and only the read-back failed: neither 1 (nothing changed) nor 3
    /// (the write's outcome is unknown) is true, so it has its own code.
    #[test]
    fn a_failed_read_back_after_an_accepted_write_has_its_own_exit_code() {
        for error in [
            ProtoError::SessionExpired,
            ProtoError::Protocol("get_buckets failed: bad_request".into()),
            ProtoError::Network("connection closed".into()),
        ] {
            let (code, text) = readback_failure(error, "the bucket");
            assert_eq!(code, READBACK_EXIT);
            assert!(![1, 2, 3].contains(&code), "{code}");
            for needle in ["accepted", "not confirmed", "check the web client"] {
                assert!(text.contains(needle), "{needle}: {text}");
            }
            assert!(!text.contains("nothing was changed"), "{text}");
        }
        assert!(USAGE.contains(&format!("exit code {READBACK_EXIT}")));
    }

    /// A change that starts with a socket read can fail with the server's own words. A code is
    /// shown only when it is one machine word after `<method> failed: `; any other text, a
    /// close reason and an overload's details become the class of the error.
    #[test]
    fn a_failed_change_prints_a_machine_code_or_a_class_and_no_server_text() {
        let long = "s".repeat(65);
        for text in [
            "ENTITY_NOT_FOUND (4): sentinel",
            "set_chat_info failed: sentinel group title",
            "set_chat_info failed: sentinel: title",
            "set_chat_info failed: Sentinel",
            "set_chat_info failed: 7sentinel",
            "set_chat_info failed: _sentinel",
            "set_chat_info failed: ",
            &format!("set_chat_info failed: {long}"),
            "sentinel title failed: sentinel",
            "sentinel",
        ] {
            let error = || ProtoError::Protocol(text.to_owned());
            for failure in [
                change_failure(ManageError::NotSent(error()), "the chat"),
                change_failure(ManageError::Rejected(error()), "the chat"),
                change_failure(ManageError::Unknown(error()), "the chat"),
                readback_failure(error(), "the chat list"),
            ] {
                let shown = failure.1;
                assert!(shown.ends_with(": protocol"), "{text}: {shown}");
                assert!(
                    !shown.contains("entinel") && !shown.contains(&long),
                    "{shown}"
                );
            }
        }
        let network = || ProtoError::Network("closed: sentinel".into());
        for (_, shown) in [
            change_failure(ManageError::NotSent(network()), "the chat"),
            change_failure(ManageError::Unknown(network()), "the chat"),
            readback_failure(network(), "the chat list"),
            write_failure(network()),
        ] {
            assert!(shown.contains("network"), "{shown}");
            assert!(!shown.contains("sentinel"), "{shown}");
        }
        let code = "s".repeat(64);
        for code in ["object_version_is_mismatch", "e2", &code] {
            let error = ProtoError::Protocol(format!("set_chat_info failed: {code}"));
            let (_, shown) = change_failure(ManageError::Rejected(error), "the chat");
            assert!(
                shown.ends_with(&format!("set_chat_info failed: {code}")),
                "{shown}"
            );
        }
    }

    /// The transport logs the server's close reason above `debug`, so the writes to a named
    /// target keep every log but the probe's own error, whatever `BT_LOG` says.
    #[test]
    fn the_named_writes_log_nothing_but_the_probes_own_error() {
        let base = || yandex_proto::log::parse_filter(Some("trace")).unwrap();
        let restricted = command_filter(&["common-chats", "g"], base()).to_string();
        for command in [
            "edit-chat",
            "leave",
            "thread-join",
            "thread-leave",
            "send-to",
            "edit-in",
            "react-in",
        ] {
            let filter = command_filter(&[command, "0/0/c"], base()).to_string();
            assert_eq!(filter, restricted, "{command}");
        }
    }

    #[test]
    fn edit_chat_takes_a_chat_and_at_least_one_text() {
        let plan = |title, description, confirmed| ChatEditPlan {
            chat: "0/0/c",
            title,
            description,
            confirmed,
        };
        let accepted: [(&[&str], ChatEditPlan<'_>); 5] = [
            (&["0/0/c", "--title", "T"], plan(Some("T"), None, false)),
            (
                &["0/0/c", "--description", "", "--confirm-write"],
                plan(None, Some(""), true),
            ),
            (
                &[
                    "0/0/c",
                    "--confirm-write",
                    "--description",
                    "D",
                    "--title",
                    "T",
                ],
                plan(Some("T"), Some("D"), true),
            ),
            // The word after `--title` is the title, so it confirms nothing.
            (
                &["0/0/c", "--title", "--confirm-write"],
                plan(Some("--confirm-write"), None, false),
            ),
            (&["0/0/c", "--title", "-T"], plan(Some("-T"), None, false)),
        ];
        for (args, expected) in accepted {
            assert_eq!(edit_chat_args(args), Some(expected), "{args:?}");
        }
        let long_title = "\u{44f}".repeat(MAX_CHAT_TITLE + 1);
        let long_description = "\u{44f}".repeat(501);
        let refused: [&[&str]; 15] = [
            &[],
            &["0/0/c"],
            &["0/0/c", "--confirm-write"],
            &["0/0/c", "--title"],
            &["0/0/c", "--title", " "],
            &["0/0/c", "--title", &long_title],
            &["0/0/c", "--description", &long_description],
            &["0/0/c", "--title", "T", "--title", "U"],
            &["0/0/c", "--description", "D", "--description", "D"],
            &[
                "0/0/c",
                "--title",
                "T",
                "--confirm-write",
                "--confirm-write",
            ],
            &["0/0/c", "--title", "T", "--confirm-leave"],
            &["0/0/c", "--title", "T", "extra"],
            &[" ", "--title", "T"],
            &["--title", "T", "--confirm-write"],
            &["100/0/c_1784000000001001", "--title", "T"],
        ];
        for args in refused {
            assert_eq!(edit_chat_args(args), None, "{args:?}");
        }
    }

    #[test]
    fn edit_chat_without_the_flag_names_the_fields_and_no_id_or_text() {
        for (title, description, what) in [
            (Some("SENTINEL"), None, "change the title of"),
            (None, Some("SENTINEL"), "change the description of"),
            (
                Some("SENTINEL"),
                Some("SENTINEL"),
                "change the title and the description of",
            ),
        ] {
            let message = edit_chat_refusal(&ChatEditPlan {
                chat: "SENTINEL-CHAT",
                title,
                description,
                confirmed: false,
            });
            for needle in ["nothing was sent", "--confirm-write", "set_chat_info", what] {
                assert!(message.contains(needle), "{needle}: {message}");
            }
            assert!(!message.contains("SENTINEL"), "{message}");
        }
    }

    /// Key paths and booleans: no id, text or version reaches the report.
    #[test]
    fn the_edit_chat_report_prints_key_paths_and_booleans_and_nothing_else() {
        use serde_json::json;
        let list = |title: &str, description: &str, version: i64| {
            yandex_proto::wire::parse_chat_list(
                &json!({ "Chats": [{
                    "ChatId": "SENTINEL-CHAT",
                    "ChatInfo": { "Name": title, "Description": description, "Version": version },
                }]}),
                &[],
            )
            .unwrap()
        };
        let plan = ChatEditPlan {
            chat: "SENTINEL-CHAT",
            title: Some("SENTINEL-NEW"),
            description: None,
            confirmed: true,
        };
        let before = &list("SENTINEL-OLD", "SENTINEL-TEXT", 987_001)[0];
        let mut lines = edit_chat_sent_report(
            &plan,
            &json!({ "chat_id": "SENTINEL-CHAT", "version": 987_002, "SENTINEL-KEY": {} }),
        );
        assert!(lines.contains(
            &"set_chat_info accepted title-given=true description-given=false".to_owned()
        ));
        assert!(lines.contains(&"chat_id\tstring".to_owned()));
        assert!(lines.contains(&"version\tnumber".to_owned()));
        for (after, expected) in [
            (
                list("SENTINEL-NEW", "SENTINEL-TEXT", 987_002),
                "chat list after: listed=true version-advanced=true title-as-sent=true description-as-sent=true",
            ),
            (
                list("SENTINEL-OLD", "", 987_001),
                "chat list after: listed=true version-advanced=false title-as-sent=false description-as-sent=false",
            ),
            (vec![], "chat list after: listed=false"),
        ] {
            let line = edit_chat_after_report(&plan, before, &after);
            assert_eq!(line, expected);
            lines.push(line);
        }
        for line in &lines {
            assert!(
                !line.contains("SENTINEL") && !line.contains("987"),
                "{line}"
            );
        }
    }

    #[test]
    fn leave_takes_a_chat_and_only_its_own_flag() {
        let plan = |confirmed| LeavePlan {
            chat: "0/0/c",
            confirmed,
        };
        assert_eq!(leave_args(&["0/0/c"]), Some(plan(false)));
        assert_eq!(leave_args(&["0/0/c", "--confirm-leave"]), Some(plan(true)));
        let refused: [&[&str]; 7] = [
            &[],
            &[" "],
            &["--confirm-leave"],
            &["0/0/c", "--confirm-write"],
            &["0/0/c", "--confirm-leave", "--confirm-leave"],
            &["0/0/c", "0/0/d"],
            &["100/0/c_1784000000001001", "--confirm-leave"],
        ];
        for args in refused {
            assert_eq!(leave_args(args), None, "{args:?}");
        }
    }

    /// Rights as booleans, key paths and one boolean of the list: no id or value of the reply.
    #[test]
    fn the_leave_report_prints_rights_and_key_paths_and_no_value() {
        use serde_json::json;
        let left = |rights| ChatLeft {
            rights,
            role: Some("SENTINEL".to_owned()),
            version: Some(987_008),
            reply: json!({
                "rights": ["SENTINEL"], "role": "SENTINEL", "version": 987_008, "SENTINEL-KEY": 1,
            }),
        };
        let joinable = Rights {
            join: true,
            ..Rights::default()
        };
        let mut lines = leave_report(&left(Some(joinable)));
        assert_eq!(
            lines[0],
            "accepted, rights after the change: join=true leave=false write=false write-to-thread=false"
        );
        assert!(lines.contains(&"role\tstring".to_owned()), "{lines:?}");
        lines.extend(leave_report(&left(None)));
        assert!(lines.contains(&"accepted, rights after the change: unreadable".to_owned()));
        for line in &lines {
            assert!(
                !line.contains("SENTINEL") && !line.contains("987"),
                "{line}"
            );
        }
    }

    /// The report of a mute is counts, booleans and key paths: an id, a key or a value of the
    /// bucket, of the reply or of another bucket never reaches it.
    #[test]
    fn the_mute_report_prints_counts_and_booleans_and_nothing_else() {
        use serde_json::json;
        let bucket = |version: u64, entries: serde_json::Value| {
            parse_chat_mutings(&json!({"buckets": [
                {"bucket_name": "folders", "version": 1, "bucket_value": {"SENTINEL-FOLDER": "SENTINEL-VALUE"}},
                {"bucket_name": "chat_mutings", "version": version, "bucket_value": entries},
            ]}))
            .unwrap()
        };
        let plan = MutePlan {
            chat: "SENTINEL-CHAT",
            muted: true,
            confirmed: true,
        };
        let before = bucket(
            7,
            json!({"SENTINEL-CHAT": {"mute": false, "mute_mentions": true},
                   "SENTINEL-OTHER": {"mute": true, "mute_mentions": false}}),
        );
        let after = bucket(
            8,
            json!({"SENTINEL-CHAT": {"mute": true, "mute_mentions": true},
                   "SENTINEL-OTHER": {"mute": true, "mute_mentions": false}}),
        );
        let reply = json!({
            "buckets": [{"bucket_name": "SENTINEL-NAME", "version": 8, "bucket_value": "SENTINEL-VALUE"}],
            "SENTINEL-EXTRA": "SENTINEL-VALUE",
            "note": 1,
        });
        let mut lines = mute_sent_report(&plan, &before, &reply);
        // The reply names no chat_mutings record here: reported, not an error.
        assert!(lines.contains(&"set_bucket reply record=false version-advanced=false".to_owned()));
        assert!(lines.contains(
            &"chat_mutings before: keys=2 entry=true mute=false mute_mentions=true".to_owned()
        ));
        assert!(lines.contains(&"set_bucket sent muted=true mute_mentions=true".to_owned()));
        assert!(lines.iter().any(|line| line.starts_with("buckets\t")));
        assert!(lines.contains(&"note\tnumber".to_owned()));
        assert!(lines.contains(&"<key>\tstring".to_owned()));
        lines.push(mute_after_report(&plan, &before, &after));
        assert_eq!(
            lines.last().unwrap(),
            "chat_mutings after: keys=2 entry=true mute=true mute_mentions=true version-advanced=true keys-dropped=false"
        );
        // A reply that carries the record reports a higher version.
        let record =
            json!({"buckets": [{"bucket_name": "chat_mutings", "version": 8, "bucket_value": {}}]});
        let with_record = mute_sent_report(&plan, &before, &record);
        assert!(
            with_record.contains(&"set_bucket reply record=true version-advanced=true".to_owned())
        );
        // A dropped key is reported.
        let dropped = mute_after_report(&plan, &before, &bucket(8, json!({})));
        assert!(dropped.ends_with("keys-dropped=true"), "{dropped}");
        for line in lines.iter().chain(&with_record) {
            assert!(!line.contains("SENTINEL"), "{line}");
        }
    }

    #[test]
    fn the_local_offset_is_read_from_the_plus_hhmm_word() {
        for (text, seconds) in [
            ("+0300\n", 10_800),
            ("-0530", -19_800),
            ("+0000", 0),
            ("+0545", 20_700),
        ] {
            assert_eq!(parse_utc_offset(text), Some(seconds), "{text:?}");
        }
        for text in ["", "0300", "+03", "+0360", "+2400", "UTC", "+03:00"] {
            assert_eq!(parse_utc_offset(text), None, "{text:?}");
        }
    }

    /// The web client treats an absent `Status` and `9` as success; the shared push parser does
    /// not, so the status probe reports what the acknowledgement holds and leaves the rule to the
    /// caller that reads the record.
    #[test]
    fn the_ack_report_names_the_status_class_and_which_fields_are_present() {
        use serde_json::json;
        let cases = [
            (
                json!({ "Status": 1, "MessageInfo": { "TimestampMcs": 5 } }),
                "ack status=1 message-info=true timestamp-mcs=true",
            ),
            (
                json!({ "Status": 8, "MessageInfo": { "TimestampMcs": 5 } }),
                "ack status=8 message-info=true timestamp-mcs=true",
            ),
            (
                json!({ "MessageInfo": { "TimestampMcs": 5 } }),
                "ack status=absent message-info=true timestamp-mcs=true",
            ),
            (
                json!({ "Status": null }),
                "ack status=other message-info=false timestamp-mcs=false",
            ),
            (
                json!({ "Status": 9 }),
                "ack status=9 message-info=false timestamp-mcs=false",
            ),
            (
                json!({ "Status": 1 }),
                "ack status=1 message-info=false timestamp-mcs=false",
            ),
            (
                json!({ "Status": 1, "MessageInfo": { "SeqNo": 3 } }),
                "ack status=1 message-info=true timestamp-mcs=false",
            ),
            (
                json!({ "Status": 1, "MessageInfo": { "TimestampMcs": "5" } }),
                "ack status=1 message-info=true timestamp-mcs=true",
            ),
            (
                json!({ "Status": 1, "MessageInfo": { "TimestampMcs": null } }),
                "ack status=1 message-info=true timestamp-mcs=true",
            ),
            (
                json!({ "Status": 1, "MessageInfo": 7 }),
                "ack status=1 message-info=true timestamp-mcs=false",
            ),
            (
                json!({ "Status": 1, "MessageInfo": null }),
                "ack status=1 message-info=true timestamp-mcs=false",
            ),
            (
                json!({ "Status": 15 }),
                "ack status=other message-info=false timestamp-mcs=false",
            ),
            (
                json!({ "Status": "1" }),
                "ack status=other message-info=false timestamp-mcs=false",
            ),
            (
                json!({}),
                "ack status=absent message-info=false timestamp-mcs=false",
            ),
        ];
        for (body, line) in cases {
            assert_eq!(ack_report(&body).line(), line, "{body}");
        }
    }

    #[test]
    fn only_an_other_status_makes_the_status_probe_fail() {
        use serde_json::json;
        for body in [
            json!({ "Status": 1, "MessageInfo": { "TimestampMcs": 5 } }),
            json!({ "Status": 8 }),
            json!({ "Status": 9 }),
            json!({ "MessageInfo": { "TimestampMcs": 5 } }),
            json!({}),
        ] {
            assert_eq!(ack_report(&body).outcome(), Ok(()), "{body}");
        }
        let (code, message) = ack_report(&json!({ "Status": 15 })).outcome().unwrap_err();
        assert_eq!(code, 1);
        assert!(message.contains("refused"), "{message}");
    }

    #[test]
    fn the_ack_report_prints_no_value_from_the_reply() {
        let body = serde_json::json!({
            "Status": 1,
            "RequestId": "sentinel-request",
            "Detail": "sentinel-detail",
            "MessageInfo": { "TimestampMcs": 1_795_444_073_973_086_i64, "SeqNo": 777_001 },
        });
        let line = ack_report(&body).line();
        for sentinel in ["sentinel", "1795444073973086", "777001"] {
            assert!(!line.contains(sentinel), "{line}");
        }
        let (_, message) =
            ack_report(&serde_json::json!({ "Status": 15, "Detail": "sentinel-detail" }))
                .outcome()
                .unwrap_err();
        assert!(!message.contains("sentinel"), "{message}");
    }

    /// A status has no chat that could match the variable, so any value refuses it.
    #[test]
    fn any_write_limit_refuses_a_status_change() {
        assert!(status_guard(None).is_ok());
        for limit in ["0/0/some-chat", "a status has no chat", "x"] {
            let (code, message) = status_guard(Some(limit)).unwrap_err();
            assert_eq!(code, 2);
            assert!(message.contains("BT_WRITE_ONLY_CHAT"), "{message}");
            assert!(message.contains("nothing was sent"), "{message}");
        }
    }

    #[test]
    fn the_usage_text_names_status_set_as_a_guarded_write() {
        for needle in [
            "bt-probe status-set <availability> [--minutes <n> | --until-midnight] --confirm-status",
            "status-set changes the status the account's colleagues see",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }

    #[test]
    fn status_watch_takes_an_optional_number_of_seconds() {
        assert_eq!(status_watch_args(&[]), Some(STATUS_WATCH_SECONDS));
        assert_eq!(status_watch_args(&["--seconds", "90"]), Some(90));
        assert_eq!(status_watch_args(&["--seconds", "1"]), Some(1));
        assert_eq!(status_watch_args(&["--seconds", "3600"]), Some(3600));
        for bad in [
            &["--seconds"][..],
            &["--seconds", "0"],
            &["--seconds", "3601"],
            &["--seconds", "x"],
            &["--seconds", "-1"],
            &["--seconds", "5", "--seconds", "6"],
            &["--seconds", "5", "stray"],
            &["5"],
            &["--confirm-status"],
            &["--text", "hello"],
        ] {
            assert_eq!(status_watch_args(bad), None, "{bad:?}");
        }
    }

    /// The subscription lives 60 s, so a longer watch subscribes again before it lapses; the
    /// waits add up to what was asked for and none is longer than the renewal period.
    #[test]
    fn a_long_watch_renews_the_subscription_before_it_lapses() {
        assert_eq!(status_watch_schedule(1), [1]);
        assert_eq!(status_watch_schedule(30), [30]);
        assert_eq!(status_watch_schedule(50), [50]);
        assert_eq!(status_watch_schedule(51), [50, 1]);
        assert_eq!(status_watch_schedule(120), [50, 50, 20]);
        for seconds in [1, 49, 50, 51, 100, 101, 3599, 3600] {
            let waits = status_watch_schedule(seconds);
            assert_eq!(waits.iter().sum::<u32>(), seconds, "{seconds}");
            assert!(
                waits
                    .iter()
                    .all(|w| (1..=STATUS_WATCH_RENEW_SECONDS).contains(w)),
                "{seconds}: {waits:?}"
            );
        }
    }

    #[test]
    fn the_watch_report_names_kinds_and_booleans_and_never_a_value() {
        use std::num::NonZeroU32;
        use yandex_proto::wire::{WireOwnStatus, WireUserStatus};
        use yandex_proto::write::{CustomStatus, Notifications};
        let entries = [
            WireUserStatus {
                guid: "sentinel-own-guid".into(),
                status: WireOwnStatus {
                    availability: Availability::Away,
                    notifications: Notifications::Disabled,
                    duration_secs: NonZeroU32::new(1800),
                    custom: Some(CustomStatus {
                        text: "sentinel-text".into(),
                        emoji: "sentinel-emoji".into(),
                    }),
                    set_at_micros: Some(1_795_444_073_973_086),
                    server_time_micros: Some(1_795_444_074_000_000),
                },
            },
            WireUserStatus {
                guid: "sentinel-other-guid".into(),
                status: WireOwnStatus {
                    availability: Availability::Default,
                    notifications: Notifications::Enabled,
                    duration_secs: None,
                    custom: None,
                    set_at_micros: None,
                    server_time_micros: None,
                },
            },
        ];
        let lines = watch_report(1, &entries, "sentinel-own-guid");
        assert_eq!(
            lines,
            [
                "subscribe 1 entries=2",
                "status own=true availability=away notifications=off duration=true custom=true set-at=true",
                "status own=false availability=default notifications=on duration=false custom=false set-at=false",
            ]
        );
        let text = lines.join("\n");
        for sentinel in ["sentinel", "1795444073973086", "1800"] {
            assert!(!text.contains(sentinel), "{text}");
        }
        assert_eq!(watch_report(2, &[], "g"), ["subscribe 2 entries=0"]);
        let words: Vec<_> = [
            Availability::Default,
            Availability::Away,
            Availability::Busy,
            Availability::DoNotDisturb,
        ]
        .into_iter()
        .map(availability_word)
        .collect();
        assert_eq!(words, ["default", "away", "busy", "dnd"]);
    }

    #[test]
    fn the_usage_text_names_status_watch_as_a_read() {
        for needle in [
            "bt-probe status-watch [--seconds <n>]",
            "status-watch is read-only",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }

    #[test]
    fn common_chats_report_counts_kinds_and_fields_without_echoing_data() {
        let data = serde_json::json!({
            "chats": [
                {"chat_id": "0/0/secret", "name": "secret", "avatar_id": "secret", "members_count": 77},
                {"chat_id": "1/0/secret", "type": "secret"},
                {"chat_id": "secret_me"},
                {"secret": "secret"}
            ],
            "total": 6, "limit": 4, "has_more": true, "next": "secret",
            "page": 1, "pages": 2, "secret": "secret"
        });
        let report = common_chats_report(&data);
        for expected in [
            "rows=4",
            "parsed=3",
            "group=1",
            "channel=1",
            "private=1",
            "unknown=1",
            "chat_id=3",
            "name=1",
            "avatar_id=1",
            "members_count=1",
            "total=6",
            "page=1",
            "pages=2",
            "other_fields=1",
            "limit=4",
            "has_more=true",
        ] {
            assert!(report.contains(expected), "{report}");
        }
        assert!(!report.contains("secret") && !report.contains("77"));
        assert!(counts_only(&["common-chats", "secret"]));
    }

    #[test]
    fn presence_takes_a_person_and_an_optional_number_of_seconds() {
        let guid = |g| KeysSubject::Guid(g);
        assert_eq!(
            presence_args(&["g1"]),
            Some(PresenceArgs {
                subject: guid("g1"),
                seconds: None
            })
        );
        assert_eq!(
            presence_args(&["g1", "--seconds", "90"]),
            Some(PresenceArgs {
                subject: guid("g1"),
                seconds: Some(90)
            })
        );
        assert_eq!(
            presence_args(&["--seconds", "1", "g1"]),
            Some(PresenceArgs {
                subject: guid("g1"),
                seconds: Some(1)
            })
        );
        assert_eq!(
            presence_args(&["--partner", "peer_me", "--seconds", "3600"]),
            Some(PresenceArgs {
                subject: KeysSubject::Partner {
                    partner: "peer",
                    own: "me"
                },
                seconds: Some(3600)
            })
        );
    }

    #[test]
    fn presence_refuses_anything_that_is_not_one_person_and_one_valid_duration() {
        for bad in [
            &[][..],
            &["--seconds", "5"],
            &["g1", "g2"],
            &["g1", "--partner", "peer_me"],
            &["--partner"],
            &["--partner", "no-separator"],
            &["--partner", "a_b_c"],
            &["--partner", "0/0/group"],
            &["", "--seconds", "5"],
            &["  "],
            &["--own"],
            &["--confirm-write"],
            &["g1", "--seconds"],
            &["g1", "--seconds", "0"],
            &["g1", "--seconds", "3601"],
            &["g1", "--seconds", "x"],
            &["g1", "--seconds", "-1"],
            &["g1", "--seconds", "5", "--seconds", "6"],
            &["g1", "stray"],
        ] {
            assert_eq!(presence_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_presence_report_prints_a_word_and_the_shape_and_never_a_value() {
        use serde_json::json;
        const BEAT: i64 = 1_795_444_073_973_086;
        let reply = json!({
            "CurrentTime": BEAT + 10_000_000,
            "LastMessage": {
                "ClientMessage": { "Heartbeat": { "Type": 2, "OnlineUntil": 300 } },
                "ServerMessageInfo": {
                    "From": { "Guid": "sentinel-guid", "DisplayName": "sentinel-name" },
                    "Timestamp": BEAT,
                },
            },
            "LastMessages": [],
            "Map": { "0f1e2d3c4b5a69788796a5b4c3d2e1f0": 1 },
            "RequestId": "sentinel-request-id",
        });
        let lines = presence_report(2, &reply, "sentinel-guid", 0).unwrap();
        assert_eq!(lines[0], "subscribe 2 presence=online");
        let shape = lines[1..].join("\n");
        for path in [
            "CurrentTime\tnumber",
            "LastMessage.ClientMessage.Heartbeat.OnlineUntil\tnumber",
            "LastMessage.ClientMessage.Heartbeat.Type\tnumber",
            "LastMessage.ServerMessageInfo.From.Guid\tstring",
            "LastMessage.ServerMessageInfo.Timestamp\tnumber",
            "LastMessages\tarray[0]",
            "Map.<key>\tnumber",
            "RequestId\tstring",
        ] {
            assert!(shape.lines().any(|l| l == path), "{path}\n{shape}");
        }
        let text = lines.join("\n");
        for sentinel in [
            "sentinel",
            "1795444073973086",
            "1795444083973086",
            "300\n",
            "0f1e2d3c",
        ] {
            assert!(!text.contains(sentinel), "{sentinel}\n{text}");
        }
    }

    #[test]
    fn the_presence_report_words_cover_the_three_outcomes_and_a_refusal_is_an_error() {
        use serde_json::json;
        let beat = |at: i64| {
            json!({
                "CurrentTime": 1_795_444_700_000_000_i64,
                "LastMessage": {
                    "ClientMessage": { "Heartbeat": { "Type": 2 } },
                    "ServerMessageInfo": { "From": { "Guid": "g" }, "Timestamp": at },
                },
            })
        };
        let word = |reply: &serde_json::Value| {
            presence_report(1, reply, "g", 0).unwrap()[0]
                .split_once(' ')
                .map(|(_, rest)| rest.to_owned())
                .unwrap()
        };
        assert_eq!(word(&beat(1_795_444_690_000_000)), "1 presence=online");
        assert_eq!(word(&beat(1_795_444_000_000_000)), "1 presence=last-seen");
        assert_eq!(word(&json!({ "RequestId": "r" })), "1 presence=unknown");
        assert!(presence_report(1, &json!({ "Status": 4 }), "g", 0).is_err());
    }

    #[tokio::test]
    async fn presence_watch_reports_only_the_asked_person_as_a_word() {
        let (send, events) = tokio::sync::mpsc::unbounded_channel();
        for user in ["someone-else", "asked", "someone-else"] {
            send.send(XivaEvent::Push(PushEvent::Presence {
                user: user.into(),
                presence: WirePresence::Online {
                    last_seen: 123,
                    until: 60_000_123,
                },
            }))
            .unwrap();
        }
        drop(send);
        let mut words = Vec::new();
        let result = presence_pushes(events, "asked", |word| words.push(word)).await;
        assert_eq!(words, ["online"]);
        assert!(result.is_err(), "the socket stopped before the deadline");
    }

    #[test]
    fn the_usage_text_names_presence_as_a_read() {
        for needle in [
            "bt-probe presence <guid> | --partner <private chat id> [--seconds <n>]",
            "presence is read-only",
            "the heartbeat as a request does not exist",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }

    /// `presence` turns the transport's `debug` on (the key paths of an ignored push are logged
    /// there) whatever `BT_LOG` says, and no other command's filter changes.
    #[test]
    fn presence_lifts_the_transport_to_debug_and_no_other_command_changes_the_filter() {
        let base = || yandex_proto::log::parse_filter(Some("warn")).unwrap();
        assert!(
            command_filter(&["presence", "g"], base())
                .to_string()
                .contains("yandex_proto::xiva=debug")
        );
        for args in [&["status-watch"][..], &["chats"], &["media", "c", "files"]] {
            assert_eq!(
                command_filter(args, base()).to_string(),
                base().to_string(),
                "{args:?}"
            );
        }
        assert!(counts_only(&["presence", "g"]));
    }

    /// Runs `watch_loop` under paused time with every subscribe taking `reply_secs` to be
    /// answered; returns when each subscribe was sent and how long the whole watch took, in
    /// seconds from its start.
    async fn timed_watch(seconds: u32, reply_secs: u64) -> (Vec<u64>, u64) {
        let start = tokio::time::Instant::now();
        let sent = std::sync::Mutex::new(Vec::new());
        watch_loop(seconds, |_round| {
            sent.lock().unwrap().push(start.elapsed().as_secs());
            async move {
                tokio::time::sleep(Duration::from_secs(reply_secs)).await;
                Ok(())
            }
        })
        .await
        .unwrap();
        (sent.into_inner().unwrap(), start.elapsed().as_secs())
    }

    /// The subscription lives 60 s from the moment it is sent, so a renewal is timed from the
    /// start of the watch, not from when the previous reply arrived: a slow reply (the connect
    /// timeout allows 20 s and more) must not push the next subscribe past the 60 s. And the
    /// watch ends at exactly `--seconds`, whatever a reply still pending then is doing.
    #[tokio::test(start_paused = true)]
    async fn renewals_are_sent_on_the_watch_clock_and_the_watch_ends_at_its_deadline() {
        for reply_secs in [0, 1, 15, 29] {
            let (sent, total) = timed_watch(120, reply_secs).await;
            assert_eq!(sent, [0, 50, 100], "replies after {reply_secs} s");
            assert_eq!(total, 120, "replies after {reply_secs} s");
        }
        let (sent, total) = timed_watch(30, 15).await;
        assert_eq!((sent, total), (vec![0], 30));
        // A reply slower than a whole renewal period: the next subscribe is due at once, and
        // the one still pending at the end is cut there.
        let (sent, total) = timed_watch(120, 55).await;
        assert_eq!(sent, [0, 55, 110]);
        assert_eq!(total, 120);
    }

    /// A reply that never comes ends the watch at its deadline, normally: the transport's own
    /// request timeout is not the watch's business.
    #[tokio::test(start_paused = true)]
    async fn a_reply_that_never_comes_does_not_hold_the_watch_past_its_end() {
        let (sent, total) = timed_watch(30, 100_000).await;
        assert_eq!((sent, total), (vec![0], 30));
        let (sent, total) = timed_watch(1, 100_000).await;
        assert_eq!((sent, total), (vec![0], 1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_subscription_ends_the_watch_at_once() {
        let start = tokio::time::Instant::now();
        let mut rounds = 0;
        let result = watch_loop(120, |round| {
            rounds = round;
            async move {
                if round == 2 {
                    Err((1, "refused".to_owned()))
                } else {
                    Ok(())
                }
            }
        })
        .await;
        assert_eq!(result, Err((1, "refused".to_owned())));
        assert_eq!(rounds, 2);
        assert_eq!(start.elapsed().as_secs(), 50, "no wait after the failure");
    }

    #[test]
    fn only_an_unknown_outcome_warns_about_a_duplicate() {
        let e = || ProtoError::Network("boom".into());
        assert_eq!(creation_failure(ManageError::NotSent(e())).0, 1);
        assert_eq!(creation_failure(ManageError::Rejected(e())).0, 1);
        let (code, message) = creation_failure(ManageError::Unknown(e()));
        assert_eq!(code, 3);
        assert!(message.contains("may exist"), "{message}");
    }
}

#[cfg(test)]
mod download_tests {
    use super::*;
    use yandex_proto::wire::WireImage;

    fn file(id: &str, name: Option<&str>) -> WireFile {
        WireFile {
            id: id.into(),
            name: name.map(Into::into),
            size: Some(5),
        }
    }

    fn image(id: &str) -> WireImage {
        WireImage {
            file: file(id, None),
            width: 1,
            height: 1,
            animated: false,
        }
    }

    #[test]
    fn download_flags_parse_in_any_order_and_reject_the_rest() {
        assert_eq!(download_flags(&[]), Some(DownloadFlags::default()));
        assert_eq!(
            download_flags(&["--to", "/tmp/x", "--item", "3"]),
            Some(DownloadFlags {
                item: Some(3),
                to: Some("/tmp/x"),
                url: None
            })
        );
        assert_eq!(
            download_flags(&["--item", "1"]),
            Some(DownloadFlags {
                item: Some(1),
                to: None,
                url: None
            })
        );
        for bad in [
            &["--item", "0"][..],
            &["--item", "x"],
            &["--item", "-1"],
            &["--item"],
            &["--to"],
            &["--unknown", "1"],
            &["--item", "1", "stray"],
        ] {
            assert_eq!(download_flags(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn select_file_takes_the_file_or_the_nth_image_and_refuses_the_rest() {
        let one = file("disk/a", Some("a.bin"));
        let body = WireBody::File(one.clone());
        assert_eq!(
            select_file(&body, None),
            Ok(Chosen {
                file: &one,
                position: 1,
                count: 1
            })
        );
        assert!(
            select_file(&body, Some(2))
                .unwrap_err()
                .contains("one file")
        );
        let single = WireBody::Image(image("disk/i"));
        assert_eq!(select_file(&single, Some(1)).unwrap().file.id, "disk/i");
        assert!(select_file(&single, Some(2)).is_err());
        let gallery = WireBody::Gallery {
            items: vec![image("disk/1"), image("disk/2"), image("disk/3")],
            text: None,
        };
        let third = select_file(&gallery, Some(3)).unwrap();
        assert_eq!(
            (third.file.id.as_str(), third.position, third.count),
            ("disk/3", 3, 3)
        );
        assert_eq!(select_file(&gallery, None).unwrap().file.id, "disk/1");
        assert!(
            select_file(&gallery, Some(4))
                .unwrap_err()
                .contains("holds 3 images")
        );
        assert!(
            select_file(
                &WireBody::Gallery {
                    items: vec![],
                    text: None
                },
                None
            )
            .is_err()
        );
        for other in [
            WireBody::Text("t".into()),
            WireBody::Deleted,
            WireBody::Empty,
        ] {
            assert!(
                select_file(&other, None)
                    .unwrap_err()
                    .contains("no file or image"),
                "{other:?}"
            );
        }
    }

    #[test]
    fn local_names_cannot_leave_the_directory() {
        let name = |raw: Option<&str>| local_name(&file("disk/0a1b-2c", raw));
        assert_eq!(name(Some("report.pdf")), "report.pdf");
        assert_eq!(name(Some("../../.ssh/x")), "x");
        assert_eq!(name(Some("a/b\\c.txt")), "c.txt");
        assert_eq!(name(Some("a\nb:c")), "a_b_c");
        assert_eq!(name(Some("..hidden")), "hidden");
        for unusable in [
            None,
            Some(""),
            Some("."),
            Some(".."),
            Some("dir/"),
            Some("  "),
        ] {
            assert_eq!(name(unusable), "0a1b-2c", "{unusable:?}");
        }
        let long = "я".repeat(150) + ".txt";
        let cut = name(Some(&long));
        assert!(
            cut.len() <= 200 && cut.chars().all(|c| c == 'я'),
            "{} bytes",
            cut.len()
        );
    }

    #[test]
    fn the_printed_target_has_host_and_path_only() {
        let url = MediaTarget::Original {
            file_id: "disk/0a1b-2c".into(),
        }
        .url(&MediaConfig::production())
        .unwrap();
        assert_eq!(
            host_and_path(&url),
            "files.messenger.yandex.ru/file_shortterm/disk/0a1b-2c"
        );
        assert_eq!(host_and_path("https://h/p?token=secret#frag"), "h/p");
        assert_eq!(host_and_path("h/p"), "h/p");
    }

    #[test]
    fn an_existing_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.bin"), b"keep").unwrap();
        let error = create_destination(dir.path(), "a.bin").unwrap_err();
        assert!(error.contains("refusing to overwrite"), "{error}");
        assert_eq!(std::fs::read(dir.path().join("a.bin")).unwrap(), b"keep");
        assert!(create_destination(dir.path(), "b.bin").is_ok());
        assert!(create_destination(dir.path(), "b.bin").is_err());
    }

    #[test]
    fn every_error_has_a_class() {
        assert_eq!(error_class(&ProtoError::Storage("x".into())), "storage");
        assert_eq!(error_class(&ProtoError::NotFound), "not-found");
        assert_eq!(error_class(&ProtoError::SessionExpired), "session-expired");
        assert_eq!(error_class(&ProtoError::Network("n".into())), "network");
        assert_eq!(error_class(&ProtoError::Protocol("p".into())), "protocol");
    }

    #[test]
    fn a_refusal_fails_without_the_servers_reason() {
        // The live `list_reactions` refusal of a channel: `ErrorInfo.Message`, no `Details`.
        let refused = yandex_proto::wire::check_status(&serde_json::json!({
            "ErrorInfo": { "Message": "server-secret-reason", "WorkerId": 1 },
            "Status": 4
        }))
        .unwrap_err();
        assert_eq!(
            fail(refused.clone()),
            (
                1,
                "unexpected server response: status 4 ENTITY_NOT_FOUND".to_owned()
            )
        );
        // The download failure line embeds the same text.
        assert!(!fail(refused).1.contains("server-secret-reason"));
        assert_eq!(
            fail(ProtoError::Protocol("search: no data".into())).1,
            "unexpected server response: search: no data"
        );
    }

    #[test]
    fn the_url_flag_names_one_of_two_variants() {
        for (name, variant) in [
            ("original", UrlVariant::Original),
            ("plain", UrlVariant::Plain),
        ] {
            assert_eq!(
                download_flags(&["--url", name]),
                Some(DownloadFlags {
                    url: Some(variant),
                    ..DownloadFlags::default()
                })
            );
            assert_eq!(variant.label(), name);
        }
        assert_eq!(
            download_flags(&["--to", "/s", "--url", "plain", "--item", "2"]),
            Some(DownloadFlags {
                item: Some(2),
                to: Some("/s"),
                url: Some(UrlVariant::Plain)
            })
        );
        for bad in [
            &["--url", "Plain"][..],
            &["--url", ""],
            &["--url", "attach"],
            &["--url"],
            &["--url", "plain", "stray"],
        ] {
            assert_eq!(download_flags(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn each_variant_asks_for_its_own_target() {
        let id = || "disk/0a1b-2c".to_owned();
        let url = |variant: UrlVariant| {
            variant
                .target(id())
                .url(&MediaConfig::production())
                .unwrap()
        };
        assert!(url(UrlVariant::Original).ends_with("/file_shortterm/disk/0a1b-2c?attach=true"));
        assert!(url(UrlVariant::Plain).ends_with("/file_shortterm/disk/0a1b-2c"));
    }

    #[test]
    fn select_file_accepts_a_voice_message() {
        let voice = file("disk/v", Some("voice.ogg"));
        let body = WireBody::Voice {
            file: voice.clone(),
            duration: Some(12),
            waveform: None,
        };
        assert_eq!(
            select_file(&body, None),
            Ok(Chosen {
                file: &voice,
                position: 1,
                count: 1
            })
        );
        assert!(select_file(&body, Some(1)).is_ok());
        assert!(
            select_file(&body, Some(2))
                .unwrap_err()
                .contains("one file")
        );
    }

    #[test]
    fn select_file_accepts_a_video_and_names_it_as_the_file_arm_does() {
        use yandex_proto::wire::WireVideo;
        let video = WireVideo {
            file: file("disk/m", Some("../clip.mp4")),
            width: 1080,
            height: 1920,
            duration_ms: 42_000,
        };
        let body = WireBody::Video(video.clone());
        assert_eq!(
            select_file(&body, None),
            Ok(Chosen {
                file: &video.file,
                position: 1,
                count: 1
            })
        );
        assert!(select_file(&body, Some(1)).is_ok());
        assert!(
            select_file(&body, Some(2))
                .unwrap_err()
                .contains("one file")
        );
        // Same local name as the file arm gives the same `FileInfo`.
        let plain = WireBody::File(video.file.clone());
        let name = |body| local_name(select_file(body, None).unwrap().file);
        assert_eq!(name(&body), "clip.mp4");
        assert_eq!(name(&body), name(&plain));
    }

    #[test]
    fn the_hashing_writer_hashes_what_it_wrote() {
        let mut out = Hashing {
            inner: Vec::new(),
            hash: Sha256::new(),
        };
        out.write_all(b"a").unwrap();
        out.write_all(b"bc").unwrap();
        assert_eq!(out.inner, b"abc");
        assert_eq!(
            format!("{:x}", out.hash.finalize()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn an_existing_sample_is_refused_without_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("1-1-plain.ogg"), b"keep").unwrap();
        let error = create_sample(dir.path(), "1-1-plain.ogg").unwrap_err();
        assert_eq!(error, "sample already exists");
        assert_eq!(
            std::fs::read(dir.path().join("1-1-plain.ogg")).unwrap(),
            b"keep"
        );
        let missing = create_sample(&dir.path().join("missing"), "x").unwrap_err();
        assert!(
            missing.starts_with("cannot create the sample: "),
            "{missing}"
        );
        assert!(!missing.contains("missing"), "{missing}");
    }

    #[test]
    fn the_report_has_exactly_the_research_fields() {
        let exchange = Exchange {
            status: 200,
            landed_host: "storage.example".into(),
            content_type: Some("audio/ogg".into()),
            content_length: Some(6),
            accept_ranges: None,
            has_content_disposition: true,
            received: 6,
        };
        assert_eq!(
            sample_report(&exchange, Some("ab")),
            "status: 200\nlanded: storage.example\ncontent-type: audio/ogg\ncontent-length: 6\naccept-ranges: -\ncontent-disposition: present\nreceived: 6 bytes\nsha256: ab\n"
        );
    }

    /// Answers the i-th connection with `responses[i]`; returns the base URL.
    fn serve_each(responses: Vec<String>) -> String {
        use std::io::Read;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0u8; 4096]);
                let _ = stream.write_all(response.as_bytes());
            }
        });
        base
    }

    fn media_at(base: &str) -> MediaClient {
        let config = MediaConfig {
            files_base: base.into(),
            avatars_base: base.into(),
        };
        MediaClient::new(config, &yandex_proto::HttpSettings::default(), vec![]).unwrap()
    }

    #[tokio::test]
    async fn a_sample_is_saved_and_reported_with_nothing_else() {
        let base = serve_each(vec![
            "HTTP/1.1 200 OK\r\ncontent-type: audio/ogg\r\naccept-ranges: bytes\r\ncontent-disposition: attachment; filename=\"secret-name.ogg\"\r\nset-cookie: s=secret\r\ncontent-length: 3\r\nconnection: close\r\n\r\nabc".into(),
            "HTTP/1.1 403 Forbidden\r\ncontent-length: 11\r\nconnection: close\r\n\r\ndenied-BODY".into(),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let media = media_at(&base);
        let target = MediaTarget::Playback {
            file_id: "disk/u".into(),
        };
        let mut report = Vec::new();
        save_sample(&media, &target, dir.path(), "1-1-plain.ogg", &mut report)
            .await
            .unwrap();
        assert_eq!(
            String::from_utf8(report).unwrap(),
            "status: 200\nlanded: 127.0.0.1\ncontent-type: audio/ogg\ncontent-length: 3\naccept-ranges: bytes\ncontent-disposition: present\nreceived: 3 bytes\nsha256: ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n"
        );
        assert_eq!(
            std::fs::read(dir.path().join("1-1-plain.ogg")).unwrap(),
            b"abc"
        );

        // A refusal: the report names the status, no body is kept, the exit is a failure.
        let mut report = Vec::new();
        let failure = save_sample(&media, &target, dir.path(), "1-1-refused", &mut report)
            .await
            .unwrap_err();
        assert_eq!(failure, (1, "status 403: no body was read".to_owned()));
        assert_eq!(
            String::from_utf8(report).unwrap(),
            "status: 403\nlanded: 127.0.0.1\ncontent-type: -\ncontent-length: 11\naccept-ranges: -\ncontent-disposition: absent\nreceived: 0 bytes\nsha256: -\n"
        );
        assert!(!dir.path().join("1-1-refused").exists());

        // An existing sample stops the run before any request, naming neither dir nor file.
        let mut report = Vec::new();
        let failure = save_sample(&media, &target, dir.path(), "1-1-plain.ogg", &mut report)
            .await
            .unwrap_err();
        assert_eq!(failure, (1, "sample already exists".to_owned()));
        assert!(report.is_empty());
    }

    #[test]
    fn only_a_private_existing_directory_is_a_sample_directory() {
        let dir = tempfile::tempdir().unwrap();
        // A fresh temporary directory is `0700` on Unix and has inherited access on Windows.
        if cfg!(windows) {
            assert!(
                check_sample_dir(dir.path())
                    .unwrap_err()
                    .contains("owner only")
            );
        }
        bt_platform::ensure_private_dir(dir.path()).unwrap();
        assert_eq!(check_sample_dir(dir.path()), Ok(()));
        assert!(check_sample_dir(&dir.path().join("missing")).is_err());
        let plain = dir.path().join("file");
        std::fs::write(&plain, b"x").unwrap();
        assert!(check_sample_dir(&plain).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_sample_directory_open_to_group_or_others_is_refused() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let set = |mode| std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(mode));
        set(0o700).unwrap();
        assert_eq!(check_sample_dir(dir.path()), Ok(()));
        for mode in [0o750, 0o705, 0o755, 0o777] {
            set(mode).unwrap();
            assert!(
                check_sample_dir(dir.path())
                    .unwrap_err()
                    .contains("owner only"),
                "{mode:o}"
            );
        }
    }

    #[test]
    fn a_sample_name_shows_no_server_name_but_a_short_extension() {
        let name = |raw: Option<&str>, position, variant| {
            let one = file("disk/0a1b-2c", raw);
            let chosen = Chosen {
                file: &one,
                position,
                count: 3,
            };
            sample_name(1700000000123456, &chosen, variant)
        };
        assert_eq!(
            name(Some("My secret voice.ogg"), 1, UrlVariant::Plain),
            "1700000000123456-1-plain.ogg"
        );
        assert_eq!(
            name(Some("clip.MP4"), 2, UrlVariant::Original),
            "1700000000123456-2-original.MP4"
        );
        for unusable in [
            Some("noextension"),
            Some("a.toolongextension"),
            Some("a.o g"),
            Some("a.ö"),
            Some("a."),
            Some(".hidden"),
            None,
        ] {
            assert_eq!(
                name(unusable, 1, UrlVariant::Original),
                "1700000000123456-1-original",
                "{unusable:?}"
            );
        }
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;

    const ALL: [SearchEntity; 3] = [
        SearchEntity::Messages,
        SearchEntity::Users,
        SearchEntity::Chats,
    ];

    #[test]
    fn search_defaults_to_every_entity_and_the_app_limit() {
        assert_eq!(
            search_flags(&[]),
            Some(SearchFlags {
                entities: ALL.to_vec(),
                limit: SEARCH_LIMIT
            })
        );
    }

    #[test]
    fn search_flags_parse_in_any_order() {
        let expected = Some(SearchFlags {
            entities: vec![SearchEntity::Chats, SearchEntity::Messages],
            limit: 3,
        });
        assert_eq!(
            search_flags(&["--entities", "chats,messages", "--limit", "3"]),
            expected
        );
        assert_eq!(
            search_flags(&["--limit", "3", "--entities", "chats,messages"]),
            expected
        );
        assert_eq!(
            search_flags(&["--limit", "25"]),
            Some(SearchFlags {
                entities: ALL.to_vec(),
                limit: 25
            })
        );
    }

    #[test]
    fn search_flags_reject_unknown_repeated_and_malformed_input() {
        for bad in [
            &["--entities", "contacts"][..],
            &["--entities", "messages,contacts"],
            &["--entities", "messages,messages"],
            &["--entities", ""],
            &["--entities", "messages,"],
            &["--entities"],
            &["--limit", "0"],
            &["--limit", "-1"],
            &["--limit", "x"],
            &["--limit"],
            &["--limit", "1", "--limit", "2"],
            &["--entities", "users", "--entities", "chats"],
            &["--page", "2"],
            &["--limit", "1", "stray"],
        ] {
            assert_eq!(search_flags(bad), None, "{bad:?}");
        }
    }
}

#[cfg(test)]
mod search_chat_tests {
    use serde_json::json;
    use yandex_proto::search::parse_in_chat;

    use super::*;

    const SENTINEL: &str = "SENTINEL-4f9c";

    #[test]
    fn the_arguments_are_a_chat_a_query_that_may_be_empty_and_at_most_one_important_flag() {
        assert_eq!(
            search_chat_args(&["0/0/c", "word"]),
            Some(SearchChatArgs {
                chat: "0/0/c".into(),
                query: "word".into(),
                important_only: false
            })
        );
        assert_eq!(
            search_chat_args(&["0/0/c", "", "--important"]),
            Some(SearchChatArgs {
                chat: "0/0/c".into(),
                query: String::new(),
                important_only: true
            })
        );
        for bad in [
            &[][..],
            &["0/0/c"],
            &["", "word"],
            &["0/0/c", "word", "--important", "--important"],
            &["0/0/c", "word", "--limit", "3"],
            &["0/0/c", "word", "stray"],
        ] {
            assert_eq!(search_chat_args(bad), None, "{bad:?}");
        }
    }

    fn item(chat: &str, ts: i64, body: serde_json::Value) -> serde_json::Value {
        let mut plain = json!({ "ChatId": chat });
        plain
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        json!({ "data": {
            "ClientMessage": { "Plain": plain },
            "ServerMessageInfo": { "Timestamp": ts, "From": { "Guid": SENTINEL, "DisplayName": SENTINEL } },
        }})
    }

    fn text(chat: &str, ts: i64) -> serde_json::Value {
        item(chat, ts, json!({ "Text": { "MessageText": SENTINEL } }))
    }

    fn reply(items: Vec<serde_json::Value>, limit: u64) -> InChatReply {
        let data = json!({ "messages": {
            "items": items, "total": items.len(), "limit": limit, "page": 1, "pages": 1,
        }});
        parse_in_chat(&data, SENTINEL).unwrap()
    }

    #[test]
    fn the_report_is_counts_and_booleans() {
        let items = vec![
            text(SENTINEL, 1_234_567_890),
            item(
                SENTINEL,
                1_234_567_880,
                json!({ "Sticker": { "Id": SENTINEL } }),
            ),
            text(SENTINEL, 1_234_567_870),
            text("0/22/other", 1_234_567_860),
            json!({ "entity": "message" }),
        ];
        assert_eq!(
            in_chat_report(&reply(items, 5), 5),
            [
                "search-chat items=5 hits=3 foreign=1 skipped=1 limit=5 full=true",
                "search-chat envelope total=5 limit=5 page=1 pages=1",
                "search-chat order newest-first=true",
                "search-chat bodies text=2 other=1",
            ]
        );
    }

    #[test]
    fn a_short_reply_is_not_full_and_the_order_is_named_only_when_it_is_seen() {
        let line = |lines: Vec<String>, at: usize| lines[at].clone();
        let up = reply(vec![text(SENTINEL, 1), text(SENTINEL, 2)], 10);
        assert_eq!(
            line(in_chat_report(&up, 10), 2),
            "search-chat order newest-first=false"
        );
        assert!(line(in_chat_report(&up, 10), 0).ends_with("limit=10 full=false"));
        let one = reply(vec![text(SENTINEL, 1)], 10);
        assert_eq!(
            line(in_chat_report(&one, 10), 2),
            "search-chat order newest-first=unknown"
        );
        let mixed = reply(
            vec![text(SENTINEL, 2), text(SENTINEL, 3), text(SENTINEL, 1)],
            10,
        );
        assert_eq!(
            line(in_chat_report(&mixed, 10), 2),
            "search-chat order newest-first=unknown"
        );
        let none = reply(vec![], 10);
        assert_eq!(
            line(in_chat_report(&none, 10), 0),
            "search-chat items=0 hits=0 foreign=0 skipped=0 limit=10 full=false"
        );
    }

    #[test]
    fn no_id_name_time_or_text_reaches_the_report() {
        let items = vec![text(SENTINEL, 1_234_567_890), text(SENTINEL, 1_234_567_880)];
        let report = in_chat_report(&reply(items, 2), 2).join("\n");
        assert!(!report.to_lowercase().contains("sentinel"), "{report}");
        assert!(!report.contains("1234567"), "{report}");
    }

    #[test]
    fn the_usage_text_lists_search_chat_as_a_counts_only_read_the_write_limit_does_not_gate() {
        for needle in [
            "bt-probe search-chat <chat> <query> [--important]",
            "search-chat is read-only",
            "BT_WRITE_ONLY_CHAT does not apply",
            "never an id, name, time, text or the query",
            "BT_LOG cannot lift this ceiling",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }
}

#[cfg(test)]
mod search_chat_log_tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, LazyLock, Mutex};

    use serde_json::json;
    use tracing::Dispatch;
    use tracing::subscriber::NoSubscriber;
    use yandex_proto::session::{Identity, Session};

    use super::*;

    const SENTINEL: &str = "SENTINEL-4f9c";

    /// A second dispatcher that lives as long as the process: with exactly one registered,
    /// a callsite first hit by a thread without a default is cached as disabled for all threads,
    /// and a capture installed by a test running at the same time would miss the record.
    static ANCHOR: LazyLock<Dispatch> = LazyLock::new(|| Dispatch::new(NoSubscriber::default()));

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);

    impl Capture {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
        }
    }

    impl Write for Capture {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl MakeWriter<'_> for Capture {
        type Writer = Capture;

        fn make_writer(&self) -> Capture {
            self.clone()
        }
    }

    /// An HTTP stub that answers its one request with `body`; returns its base URL.
    fn serve(body: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut vec![0u8; 16384]);
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        });
        base
    }

    /// A client over a stub that answers its one request with `reply`, and the capture of what the
    /// probe's logger writes, with `BT_LOG` asking for everything (`trace`), while the guard lives.
    fn logged_client(
        reply: String,
        counts_only: bool,
    ) -> (tracing::subscriber::DefaultGuard, Client, Capture) {
        LazyLock::force(&ANCHOR);
        let base = serve(reply);
        let mut config = ClientConfig::production();
        config.xiva.base_url = "ws://127.0.0.1:1/v2".into();
        config.registry.api_url = format!("{base}/api/");
        config.registry.csrf_url = format!("{base}/csrf/");
        let session = Session {
            cookies: vec![],
            identity: Identity {
                uid: None,
                guid: "g".into(),
                display_name: None,
            },
        };
        let capture = Capture::default();
        let filter = yandex_proto::log::parse_filter(Some("trace")).unwrap();
        let guard =
            tracing::subscriber::set_default(logger(filter, counts_only, capture.clone(), false));
        let (client, _events) = Client::start(&session, config).unwrap();
        (guard, client, capture)
    }

    /// What the probe's logger writes during one real `search_in_chat` against the stub when
    /// `BT_LOG` asks for everything (`trace`).
    async fn log_of_one_search(counts_only: bool) -> String {
        let reply = json!({ "status": "ok", "data": { "messages": {
            "items": [{ "data": {
                "ClientMessage": { "Plain": { "ChatId": SENTINEL, "Text": { "MessageText": SENTINEL } } },
                "ServerMessageInfo": { "Timestamp": 1_234_567_890_i64 },
            }}],
            "total": 1, "limit": 100, "page": 1, "pages": 1,
        }}})
        .to_string();
        let (_guard, client, capture) = logged_client(reply, counts_only);
        let found = client
            .search_in_chat(SENTINEL, SENTINEL, IN_CHAT_SEARCH_LIMIT, true)
            .await
            .unwrap();
        assert_eq!(found.hits.len(), 1);
        capture.text()
    }

    /// The same for one real `media_raw` read of the links list, whose reply carries a name, an
    /// address, a title and a time.
    async fn log_of_one_media_read(counts_only: bool) -> String {
        let reply = json!({ "status": "ok", "data": {
            "info": { "has_prev": false },
            "messages": [{ "ServerMessage": {
                "ClientMessage": { "Plain": { "ChatId": SENTINEL, "Text": { "MessageText": SENTINEL } } },
                "ServerMessageInfo": { "Timestamp": 1_234_567_890_i64, "From": { "Guid": SENTINEL, "DisplayName": SENTINEL } },
            }}],
            "metadata": [{ "links": [format!("https://{SENTINEL}.example")], "preview": { "title": SENTINEL } }],
        }})
        .to_string();
        let (_guard, client, capture) = logged_client(reply, counts_only);
        let data = client
            .media_raw(SENTINEL, MediaKind::Link, None, MEDIA_PAGE)
            .await
            .unwrap();
        assert_eq!(data["messages"].as_array().unwrap().len(), 1);
        capture.text()
    }

    #[test]
    fn only_the_commands_that_print_counts_are_counts_only() {
        assert!(counts_only(&["search-chat", "0/0/c", "q"]));
        assert!(counts_only(&["search-chat"]));
        assert!(counts_only(&["saved-status-set", "add"]));
        assert!(counts_only(&["media", "0/0/c", "files"]));
        assert!(counts_only(&["media"]));
        assert!(counts_only(&["thread-rights"]));
        assert!(counts_only(&["thread-counters", "100/0/c"]));
        assert!(counts_only(&["edit-chat", "0/0/c"]));
        assert!(counts_only(&["leave", "0/0/c"]));
        for other in [&[][..], &["search", "q"], &["history", "0/0/c"], &["me"]] {
            assert!(!counts_only(other), "{other:?}");
        }
    }

    /// The control: without the ceiling `BT_LOG=trace` does put the whole reply on the log, so
    /// the test below proves the ceiling and not a quiet registry.
    #[tokio::test]
    async fn without_the_ceiling_trace_logs_the_whole_reply_body() {
        let log = log_of_one_search(false).await;
        assert!(log.contains(SENTINEL), "{log}");
        assert!(log.contains("1234567890"), "{log}");
    }

    #[tokio::test]
    async fn search_chat_logs_no_id_time_or_text_even_at_trace() {
        let log = log_of_one_search(true).await;
        assert!(!log.to_lowercase().contains("sentinel"), "{log}");
        assert!(!log.contains("1234567890"), "{log}");
        assert!(!log.contains("registry reply body"), "{log}");
        // The ceiling is `debug`, not silence: the exchange record still shows.
        assert!(log.contains("registry exchange"), "{log}");
    }

    #[tokio::test]
    async fn without_the_ceiling_trace_logs_the_whole_media_reply_body() {
        let log = log_of_one_media_read(false).await;
        assert!(log.contains(SENTINEL), "{log}");
        assert!(log.contains("1234567890"), "{log}");
    }

    #[tokio::test]
    async fn media_logs_no_id_name_address_title_or_time_even_at_trace() {
        let log = log_of_one_media_read(true).await;
        assert!(!log.to_lowercase().contains("sentinel"), "{log}");
        assert!(!log.contains("1234567890"), "{log}");
        assert!(!log.contains("registry reply body"), "{log}");
        assert!(log.contains("registry exchange"), "{log}");
    }
}

#[cfg(test)]
mod media_tests {
    use super::*;
    use serde_json::{Value as Json, json};

    const SENTINEL: &str = "SENTINEL-media-value";
    const CHAT: &str = "0/0/SENTINEL-chat";

    fn row(chat: &str, ts: i64, body: Json) -> Json {
        let mut plain = json!({ "ChatId": chat });
        plain
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        json!({ "ServerMessage": {
            "ClientMessage": { "Plain": plain },
            "ServerMessageInfo": { "Timestamp": ts, "From": { "Guid": SENTINEL, "DisplayName": SENTINEL } },
        }})
    }

    fn file_row(chat: &str, ts: i64) -> Json {
        row(
            chat,
            ts,
            json!({ "MiscFile": { "FileInfo": { "Id2": SENTINEL, "Name": SENTINEL, "Size": 777_777 } } }),
        )
    }

    fn text_row(chat: &str, ts: i64) -> Json {
        row(chat, ts, json!({ "Text": { "MessageText": SENTINEL } }))
    }

    fn report(kind: MediaKind, data: &Json) -> (MediaPage, String) {
        let page = parse_media_list(data, CHAT, kind).unwrap();
        let text = media_report(kind, MEDIA_PAGE, &page, data).join("\n");
        (page, text)
    }

    fn assert_counts_only(text: &str) {
        assert!(!text.to_lowercase().contains("sentinel"), "{text}");
        for digits in ["1111111111", "2222222222", "3333333333", "777777"] {
            assert!(!text.contains(digits), "{text}");
        }
    }

    #[test]
    fn the_arguments_are_a_chat_a_list_and_each_flag_once_in_any_order() {
        let ok = |rest: &[&str]| media_args(rest);
        assert_eq!(
            ok(&["0/0/c", "files"]),
            Some(MediaArgs {
                chat: "0/0/c".into(),
                kind: MediaKind::File,
                limit: MEDIA_PAGE,
                next_page: false,
            })
        );
        assert_eq!(
            ok(&["0/0/c", "links", "--next-page", "--limit", "7"]),
            Some(MediaArgs {
                chat: "0/0/c".into(),
                kind: MediaKind::Link,
                limit: 7,
                next_page: true,
            })
        );
        assert_eq!(ok(&["c", "media"]).unwrap().kind, MediaKind::Media);
        assert_eq!(ok(&["c", "important"]).unwrap().kind, MediaKind::Important);
        for bad in [
            &[][..],
            &["c"],
            &["c", "pictures"],
            &["", "files"],
            &["c", "files", "--limit"],
            &["c", "files", "--limit", "0"],
            &["c", "files", "--limit", "-1"],
            &["c", "files", "--limit", "x"],
            &["c", "files", "--limit", "5", "--limit", "6"],
            &["c", "files", "--next-page", "--next-page"],
            &["c", "files", "--all"],
            &["c", "files", "extra"],
        ] {
            assert_eq!(media_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_files_report_counts_items_and_keeps_every_value_out() {
        let data = json!({
            "info": { "has_prev": true },
            "messages": [
                text_row(CHAT, 1_111_111_111),
                file_row(CHAT, 2_222_222_222),
                file_row("0/0/SENTINEL-other", 3_333_333_333),
                file_row(CHAT, 3_333_333_334),
            ],
        });
        let (_, text) = report(MediaKind::File, &data);
        assert_counts_only(&text);
        for line in [
            "media files rows=4 items=2 foreign=1 skipped=1 limit=40 full=false",
            "media files info has-prev=true has-next=absent more=true",
            "media files wire order oldest-first=true metadata=absent",
            "media files files=2 named=2 sized=2 senders=2 forwarded=0",
            "media files envelope",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}\n{text}");
        }
        assert!(text.contains("messages[].ServerMessage"), "{text}");
    }

    #[test]
    fn a_links_report_counts_addresses_titles_and_the_metadata_alignment() {
        let data = json!({
            "info": { "has_prev": false, "has_next": false },
            "messages": [text_row(CHAT, 1_111_111_111), text_row(CHAT, 2_222_222_222)],
            "metadata": [
                { "links": [format!("https://{SENTINEL}.example"), "https://b.example"], "preview": [{ "url": format!("https://{SENTINEL}.example"), "title": SENTINEL }, {}] },
                { "links": [] },
            ],
        });
        let (_, text) = report(MediaKind::Link, &data);
        assert_counts_only(&text);
        for line in [
            "media links rows=2 items=2 foreign=0 skipped=1 limit=40 full=false",
            "media links info has-prev=false has-next=false more=false",
            "media links wire order oldest-first=true metadata=parallel",
            "media links addresses=2 titled=1 messages=1",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}\n{text}");
        }
    }

    #[test]
    fn a_pictures_report_counts_the_body_kinds_of_the_messages() {
        let data = json!({
            "info": {},
            "messages": [text_row(CHAT, 1_111_111_111), file_row(CHAT, 2_222_222_222)],
            "metadata": [{}],
        });
        let (_, text) = report(MediaKind::Media, &data);
        assert_counts_only(&text);
        for line in [
            "media media info has-prev=absent has-next=absent more=false",
            "media media wire order oldest-first=true metadata=shorter",
            "media media messages=2 text=1 image=0 gallery=0 file=1 other=0 important=0",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}\n{text}");
        }
    }

    #[test]
    fn the_wire_order_and_the_metadata_are_named_for_every_case() {
        assert_eq!(oldest_first(&[1, 2, 3]), "true");
        assert_eq!(oldest_first(&[3, 2, 1]), "false");
        assert_eq!(oldest_first(&[1, 3, 2]), "unknown");
        assert_eq!(oldest_first(&[1]), "unknown");
        assert_eq!(oldest_first(&[]), "unknown");
        let with = |metadata: Json| json!({ "messages": [1, 2], "metadata": metadata });
        assert_eq!(metadata_word(&json!({ "messages": [1, 2] })), "absent");
        assert_eq!(metadata_word(&with(json!([1, 2]))), "parallel");
        assert_eq!(metadata_word(&with(json!([1]))), "shorter");
        assert_eq!(metadata_word(&with(json!([1, 2, 3]))), "longer");
    }

    #[test]
    fn the_next_page_line_says_whether_every_row_is_older_than_the_first_pages_oldest() {
        let first =
            json!({ "messages": [file_row(CHAT, 2_222_222_222), file_row(CHAT, 3_333_333_333)] });
        let first_page = parse_media_list(&first, CHAT, MediaKind::File).unwrap();
        assert_eq!(first_page.next_pivot(), Some(2_222_222_221));
        let line = |data: &Json| {
            let page = parse_media_list(data, CHAT, MediaKind::File).unwrap();
            media_next_report(MediaKind::File, &first_page, &page, data)
        };
        let older =
            json!({ "info": { "has_prev": false }, "messages": [file_row(CHAT, 1_111_111_111)] });
        let text = line(&older);
        assert_eq!(
            text,
            "media files next-page rows=1 items=1 foreign=0 skipped=0 has-prev=false older-only=true"
        );
        assert_counts_only(&text);
        // A page that repeats the pivot row or newer ones is not older-only.
        let overlap = json!({ "messages": [file_row(CHAT, 2_222_222_222)] });
        assert!(line(&overlap).ends_with("older-only=false"));
        let empty = json!({ "messages": [] });
        assert!(line(&empty).ends_with("older-only=unknown"));
    }
}

#[cfg(test)]
mod reactors_tests {
    use super::*;

    fn parsed(args: &[&str]) -> Option<ReactorsArgs> {
        reactors_args(args)
    }

    #[test]
    fn reactors_takes_a_chat_and_a_timestamp_and_defaults_to_the_first_page() {
        assert_eq!(
            parsed(&["chat-1", "1700000000000000"]),
            Some(ReactorsArgs {
                chat: "chat-1".to_owned(),
                timestamp: 1_700_000_000_000_000,
                before: None,
                limit: REACTORS_PAGE,
            })
        );
    }

    #[test]
    fn reactors_flags_parse_in_any_order() {
        let expected = Some(ReactorsArgs {
            chat: "c".to_owned(),
            timestamp: 5,
            before: Some(3),
            limit: 7,
        });
        assert_eq!(
            parsed(&["c", "5", "--before", "3", "--limit", "7"]),
            expected
        );
        assert_eq!(
            parsed(&["c", "5", "--limit", "7", "--before", "3"]),
            expected
        );
        assert_eq!(
            parsed(&["c", "5", "--limit", "7"]),
            Some(ReactorsArgs {
                chat: "c".to_owned(),
                timestamp: 5,
                before: None,
                limit: 7,
            })
        );
    }

    #[test]
    fn a_missing_timestamp_is_a_usage_error() {
        assert_eq!(parsed(&[]), None);
        assert_eq!(parsed(&["c"]), None);
        assert_eq!(parsed(&["c", "--limit", "7"]), None);
    }

    #[test]
    fn bad_numbers_and_unknown_or_repeated_flags_are_usage_errors() {
        for bad in [
            &["c", "x"][..],
            &["c", ""],
            &["c", "1.5"],
            &["c", "5", "--before"],
            &["c", "5", "--before", "x"],
            &["c", "5", "--before", "1", "--before", "2"],
            &["c", "5", "--limit"],
            &["c", "5", "--limit", "0"],
            &["c", "5", "--limit", "-1"],
            &["c", "5", "--limit", "x"],
            &["c", "5", "--limit", "1", "--limit", "2"],
            &["c", "5", "--mode", "0"],
            &["c", "5", "--page", "2"],
            &["c", "5", "stray"],
            &["c", "5", "--limit", "1", "stray"],
        ] {
            assert_eq!(parsed(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_usage_text_lists_reactors_as_a_read() {
        assert!(
            USAGE.contains("bt-probe reactors <chat> <micros> [--before <micros>] [--limit <n>]")
        );
        assert!(USAGE.contains("reactors is read-only"));
        assert!(USAGE.contains("BT_WRITE_ONLY_CHAT does not apply"));
    }
}

#[cfg(test)]
mod user_keys_tests {
    use super::*;
    use serde_json::json;

    const SENTINEL: &str = "SENTINEL-VALUE";

    fn parsed<'a>(args: &[&'a str]) -> Option<UserKeys<'a>> {
        user_keys_args(args)
    }

    fn record() -> serde_json::Value {
        json!({
            "guid": SENTINEL,
            "display_name": SENTINEL,
            "n": 3,
            "flag": true,
            "status": null,
            "tags": [],
            "contacts": [
                { "type": "email", "value": SENTINEL, "default": true },
                { "type": "phone", "value": null }
            ],
            "org": { "name": SENTINEL, "deep": { "x": [[1], [2, 3]] } }
        })
    }

    #[test]
    fn the_shape_lists_every_path_with_its_kinds_and_merges_array_elements() {
        let lines = users_report("get_users_data", &json!({ "users": [record()] }));
        let expected = [
            "get_users_data users=1",
            "contacts\tarray[2]",
            "contacts[]\tobject",
            "contacts[].default\tbool",
            "contacts[].type\tstring",
            "contacts[].value\tnull|string",
            "display_name\tstring",
            "flag\tbool",
            "guid\tstring",
            "n\tnumber",
            "org\tobject",
            "org.deep\tobject",
            "org.deep.x\tarray[2]",
            "org.deep.x[]\tarray[1]|array[2]",
            "org.deep.x[][]\tnumber",
            "org.name\tstring",
            "status\tnull",
            "tags\tarray[0]",
            "contacts[].type words: email,phone",
            "get_users_data envelope",
            "users\tarray[1]",
        ];
        assert_eq!(lines, expected);
    }

    #[test]
    fn records_are_merged_and_the_envelope_keeps_the_keys_around_them() {
        let data = json!({
            "users": [{ "guid": "a", "x": 1 }, { "guid": "b", "x": null, "y": [] }],
            "next": "cursor",
            "meta": { "total": 2 }
        });
        assert_eq!(
            users_report("get_users_data", &data),
            [
                "get_users_data users=2",
                "guid\tstring",
                "x\tnull|number",
                "y\tarray[0]",
                "get_users_data envelope",
                "meta\tobject",
                "meta.total\tnumber",
                "next\tstring",
                "users\tarray[2]",
            ]
        );
    }

    #[test]
    fn no_string_value_reaches_the_output_except_the_contact_type_words() {
        let mut lines = users_report("get_users_data", &json!({ "users": [record()] }));
        lines.extend(users_report("unknown", &json!([record()])));
        lines.extend(whoami_report(
            &json!({
                "UserInfo": { "Guid": SENTINEL, "DisplayName": SENTINEL, "Email": SENTINEL },
                "UserStatusInfo": { "UserStatus": { "CustomStatus": { "Text": SENTINEL } } }
            }),
            "another-guid",
        ));
        let text = lines.join("\n");
        assert!(!text.contains(SENTINEL), "{text}");
        assert!(!text.to_lowercase().contains("sentinel"), "{text}");
        assert!(
            text.contains("contacts[].type words: email,phone"),
            "{text}"
        );
    }

    #[test]
    fn a_contact_type_that_is_not_a_plain_word_prints_as_other() {
        let data = json!({ "users": [{ "contacts": [
            { "type": "email" },
            { "type": "Free text SENTINEL" },
            { "type": "" },
            { "type": "x".repeat(33) },
            { "type": 7 },
        ] }] });
        let text = users_report("get_users_data", &data).join("\n");
        assert!(
            text.contains("contacts[].type words: <other>,email"),
            "{text}"
        );
        assert!(text.contains("contacts[].type\tnumber|string"), "{text}");
        assert!(
            !text.contains("SENTINEL") && !text.contains("xxxx"),
            "{text}"
        );
    }

    #[test]
    fn records_without_contact_types_print_no_words_line_and_untyped_ones_print_a_dash() {
        let none = users_report("get_users_data", &json!({ "users": [{ "guid": "a" }] }));
        assert!(!none.iter().any(|line| line.contains("words")));
        let empty = users_report(
            "get_users_data",
            &json!({ "users": [{ "contacts": [{ "type": null }] }] }),
        );
        assert!(
            empty.contains(&"contacts[].type words: -".to_owned()),
            "{empty:?}"
        );
    }

    #[test]
    fn an_unknown_guid_prints_the_envelope_and_the_users_length() {
        assert_eq!(
            users_report("unknown", &json!({ "users": [] })),
            ["unknown users=0", "unknown envelope", "users\tarray[0]"]
        );
        assert_eq!(
            users_report("unknown", &json!({ "users": null, "error": { "code": 1 } })),
            [
                "unknown users=-",
                "unknown envelope",
                "error\tobject",
                "error.code\tnumber",
                "users\tnull",
            ]
        );
        assert_eq!(
            users_report("unknown", &json!([])),
            ["unknown users=0", "unknown envelope", "(root)\tarray[0]"]
        );
        assert_eq!(
            users_report("unknown", &json!("text")),
            ["unknown users=-", "unknown envelope", "(root)\tstring"]
        );
    }

    #[test]
    fn the_whoami_report_says_whether_the_reply_names_the_guid_asked() {
        let reply = json!({ "UserInfo": { "Guid": "g-1", "Uid": 5 }, "CurrentTime": 1 });
        assert_eq!(
            whoami_report(&reply, "g-1"),
            [
                "whoami",
                "UserInfo.Guid == asked: true",
                "CurrentTime\tnumber",
                "UserInfo\tobject",
                "UserInfo.Guid\tstring",
                "UserInfo.Uid\tnumber",
            ]
        );
        assert_eq!(
            whoami_report(&reply, "g-2")[1],
            "UserInfo.Guid == asked: false"
        );
        let no_guid = json!({ "UserInfo": { "Guid": null } });
        assert_eq!(
            whoami_report(&no_guid, "g-1")[1],
            "UserInfo.Guid == asked: false"
        );
        assert_eq!(
            whoami_report(&json!({}), "g-1")[1],
            "UserInfo.Guid == asked: false"
        );
    }

    #[test]
    fn a_server_refusal_is_a_line_and_any_other_error_fails_the_run() {
        let refused = refusal_line(
            "whoami",
            ProtoError::Protocol("status 4 ENTITY_NOT_FOUND: SENTINEL reason".into()),
        );
        assert_eq!(
            refused.unwrap(),
            "whoami refused: unexpected server response: status 4 ENTITY_NOT_FOUND"
        );
        let refused = refusal_line(
            "unknown",
            ProtoError::Protocol("get_users_data failed: user_not_found".into()),
        );
        assert_eq!(
            refused.unwrap(),
            "unknown refused: unexpected server response: get_users_data failed: user_not_found"
        );
        assert_eq!(
            refusal_line("whoami", ProtoError::Network("offline".into()))
                .unwrap_err()
                .0,
            1
        );
        assert!(refusal_line("unknown", ProtoError::SessionExpired).is_err());
    }

    #[test]
    fn a_broken_reply_fails_the_run_instead_of_reading_as_a_refusal() {
        for broken in [
            "RequestId of the reply does not match",
            "get_users_data reply has no data",
            "get_users_data returned HTTP 200 with a non-JSON body",
            "transport error 1 unknown",
            "csrf-token response has no token",
            "get_users_data failed: unknown",
            "get_users_data failed: ",
            "status",
            "status x NAME",
        ] {
            let result = refusal_line("whoami", ProtoError::Protocol(broken.into()));
            assert_eq!(result.unwrap_err().0, 1, "{broken}");
        }
    }

    #[test]
    fn an_overloads_details_never_reach_the_failure_text() {
        let overloaded = ProtoError::Network("server overloaded: SENTINEL-details".into());
        let (code, text) = refusal_line("whoami", overloaded).unwrap_err();
        assert_eq!(code, 1);
        assert!(text.contains("server overloaded"), "{text}");
        assert!(!text.contains("SENTINEL"), "{text}");
        let (_, text) = fail(ProtoError::Network("server overloaded: SENTINEL".into()));
        assert!(!text.contains("SENTINEL"), "{text}");
        let (_, text) = fail(ProtoError::Network("connection refused".into()));
        assert!(text.contains("connection refused"), "{text}");
    }

    #[test]
    fn a_private_chat_id_gives_the_partner_and_own_guid() {
        assert_eq!(private_chat_guids("p-1_o-2"), Some(("p-1", "o-2")));
        for bad in [
            "", "_", "p_", "_o", "p_o_x", "p-1", "0/0/chat", "p/1_o", "p _o", "p_ o",
        ] {
            assert_eq!(private_chat_guids(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn user_keys_arguments_parse_in_any_order() {
        let guid = Some(KeysSubject::Guid("g-1"));
        let partner = Some(KeysSubject::Partner {
            partner: "p-1",
            own: "o-2",
        });
        let case = |subject, whoami, unknown| {
            Some(UserKeys {
                subject,
                whoami,
                unknown,
            })
        };
        assert_eq!(parsed(&["g-1"]), case(guid, false, false));
        assert_eq!(parsed(&["--whoami", "g-1", "--unknown"]), {
            case(Some(KeysSubject::Guid("g-1")), true, true)
        });
        assert_eq!(
            parsed(&["--partner", "p-1_o-2"]),
            case(partner, false, false)
        );
        assert_eq!(
            parsed(&["--unknown", "--partner", "p-1_o-2", "--whoami"]),
            case(
                Some(KeysSubject::Partner {
                    partner: "p-1",
                    own: "o-2"
                }),
                true,
                true
            )
        );
        assert_eq!(parsed(&["--unknown"]), case(None, false, true));
    }

    #[test]
    fn malformed_user_keys_arguments_are_usage_errors() {
        for bad in [
            &[][..],
            &["--whoami"],
            &["--whoami", "--unknown"],
            &["--partner"],
            &["--partner", "no-separator"],
            &["--partner", "p_o_x"],
            &["--partner", "0/0/group"],
            &["--partner", "--whoami"],
            &["--partner", "p_o", "g-1"],
            &["g-1", "--partner", "p_o"],
            &["g-1", "g-2"],
            &["--partner", "p_o", "--partner", "q_o"],
            &["g-1", "--whoami", "--whoami"],
            &["g-1", "--unknown", "--unknown"],
            &["g-1", "--confirm"],
            &["--guid", "g-1"],
            &["  "],
            &[""],
        ] {
            assert_eq!(parsed(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_usage_text_lists_user_keys_as_a_shapes_only_read() {
        assert!(USAGE.contains(
            "bt-probe user-keys <guid> | --partner <private chat id> [--whoami] [--unknown]"
        ));
        assert!(USAGE.contains("user-keys is read-only"));
        assert!(USAGE.contains("never values"));
    }
}

#[cfg(test)]
mod threads_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn threads_flags_parse_into_the_request_fields_in_any_order() {
        let plain = ThreadsArgs {
            min_timestamp: None,
            drop_parent: false,
            since_newest: false,
            after_newest: false,
            only_timestamps: false,
            drop_payload: false,
            limit: None,
        };
        assert_eq!(threads_args(&[]), Some(plain));
        assert_eq!(
            threads_args(&["--keys", "--min-ts", "1784117592261029", "--drop-parent"]),
            Some(ThreadsArgs {
                min_timestamp: Some(1_784_117_592_261_029),
                drop_parent: true,
                since_newest: false,
                after_newest: false,
                only_timestamps: false,
                drop_payload: false,
                limit: None,
            })
        );
        assert_eq!(
            threads_args(&["--drop-parent", "--min-ts", "0"]),
            Some(ThreadsArgs {
                min_timestamp: Some(0),
                drop_parent: true,
                since_newest: false,
                after_newest: false,
                only_timestamps: false,
                drop_payload: false,
                limit: None,
            })
        );
    }

    #[test]
    fn threads_resync_flags_parse_into_their_own_fields_in_any_order() {
        let parsed = threads_args(&["--drop-payload", "--keys", "--only-timestamps"]).unwrap();
        assert!(parsed.only_timestamps && parsed.drop_payload);
        assert!(!parsed.drop_parent && !parsed.since_newest && !parsed.after_newest);
        let only = threads_args(&["--only-timestamps"]).unwrap();
        assert!(only.only_timestamps && !only.drop_payload);
        let payload = threads_args(&["--drop-payload"]).unwrap();
        assert!(payload.drop_payload && !payload.only_timestamps);
        // The web client's resync form: both flags, the parent flag and the cursor past the newest.
        let resync = threads_args(&[
            "--only-timestamps",
            "--drop-payload",
            "--drop-parent",
            "--after-newest",
        ])
        .unwrap();
        assert!(resync.only_timestamps && resync.drop_payload && resync.drop_parent);
        assert!(resync.after_newest && !resync.since_newest && resync.min_timestamp.is_none());
        for bad in [
            &["--only-timestamps", "--only-timestamps"][..],
            &["--drop-payload", "--drop-payload"],
            &["--only-timestamps", "x"],
            &["--drop-payload", "1"],
        ] {
            assert_eq!(threads_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn threads_limit_is_a_positive_integer_once_and_absent_by_default() {
        assert_eq!(threads_args(&[]).unwrap().limit, None);
        assert_eq!(threads_args(&["--limit", "50"]).unwrap().limit, Some(50));
        let mixed = threads_args(&["--only-timestamps", "--limit", "1000", "--after-newest"]);
        let mixed = mixed.unwrap();
        assert_eq!(mixed.limit, Some(1000));
        assert!(mixed.only_timestamps && mixed.after_newest);
        assert_eq!(
            threads_args(&["--limit", "301", "--keys"]),
            threads_args(&["--keys", "--limit", "301"])
        );
        for bad in [
            &["--limit"][..],
            &["--limit", "0"],
            &["--limit", "-1"],
            &["--limit", "x"],
            &["--limit", "1.5"],
            &["--limit", "4294967296"],
            &["--limit", "1", "--limit", "2"],
        ] {
            assert_eq!(threads_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_limit_compare_line_counts_both_answers_shared_ids_and_the_prefix_without_an_id() {
        let entry = |id: &str| json!({ "ChatId": format!("0/0/MARKER-{id}_1") });
        let reply =
            |ids: &[&str]| json!({ "Chats": ids.iter().map(|id| entry(id)).collect::<Vec<_>>() });
        let default = reply(&["a", "b", "c", "d"]);
        let line = threads_limit_line(&reply(&["a", "b"]), &default);
        assert_eq!(
            line,
            "-- compare to the default limit limited=2 default=4 ids shared=2 prefix=true"
        );
        let line = threads_limit_line(&reply(&["b", "a"]), &default);
        assert_eq!(
            line,
            "-- compare to the default limit limited=2 default=4 ids shared=2 prefix=false"
        );
        let line = threads_limit_line(&reply(&["a", "z", "c", "d", "e"]), &default);
        assert_eq!(
            line,
            "-- compare to the default limit limited=5 default=4 ids shared=3 prefix=false"
        );
        assert!(!line.contains("MARKER"), "{line}");
        let none = threads_limit_line(&json!({ "Status": 0 }), &json!({ "Status": 0 }));
        assert_eq!(
            none,
            "-- compare to the default limit limited=0 default=0 ids shared=0 prefix=true"
        );
    }

    #[test]
    fn threads_rejects_a_non_numeric_value_and_unknown_or_repeated_flags() {
        for bad in [
            &["--min-ts"][..],
            &["--min-ts", "x"],
            &["--min-ts", "1.5"],
            &["--min-ts", "-3"],
            &["--min-ts", "1", "--min-ts", "2"],
            &["--keys", "--keys"],
            &["--drop-parent", "--drop-parent"],
            &["--before", "5"],
            &["stray"],
        ] {
            assert_eq!(threads_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn thread_parents_takes_one_or_more_ids_and_no_flag() {
        assert_eq!(
            thread_parents_args(&["a_1", "0/0/b_2"]),
            Some(vec!["a_1".to_owned(), "0/0/b_2".to_owned()])
        );
        for bad in [&[][..], &["--keys"], &["a_1", "-x"], &["a_1", " "], &[""]] {
            assert_eq!(thread_parents_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn thread_history_flags_become_the_history_request_fields() {
        assert_eq!(
            thread_history_args(&["0/0/c_5"]),
            Some(ThreadHistoryArgs {
                thread: ThreadSelector::Id("0/0/c_5".to_owned()),
                before: None,
                limit: HISTORY_CHUNK,
                next_page: false,
                to_end: false,
            })
        );
        let expected = Some(ThreadHistoryArgs {
            thread: ThreadSelector::Id("0/0/c_5".to_owned()),
            before: Some(1_784_117_592_261_029),
            limit: 7,
            next_page: false,
            to_end: false,
        });
        assert_eq!(
            thread_history_args(&[
                "0/0/c_5",
                "--before",
                "1784117592261029",
                "--limit",
                "7",
                "--keys"
            ]),
            expected
        );
        assert_eq!(
            thread_history_args(&[
                "0/0/c_5",
                "--keys",
                "--limit",
                "7",
                "--before",
                "1784117592261029"
            ]),
            expected
        );
    }

    #[test]
    fn thread_history_rejects_a_missing_id_bad_numbers_and_unknown_or_repeated_flags() {
        for bad in [
            &[][..],
            &["--keys"],
            &["c", "--before"],
            &["c", "--before", "x"],
            &["c", "--limit", "0"],
            &["c", "--limit", "-1"],
            &["c", "--limit", "x"],
            &["c", "--limit", "1", "--limit", "2"],
            &["c", "--before", "1", "--before", "2"],
            &["c", "--keys", "--keys"],
            &["c", "--mode", "1"],
            &["c", "d"],
            &[" "],
        ] {
            assert_eq!(thread_history_args(bad), None, "{bad:?}");
        }
    }

    /// A reply shaped like a thread list, with marker strings where a real one has an id, a
    /// title or a text, and ids as the keys of a map.
    fn marked_reply() -> serde_json::Value {
        json!({
            "Chats": [
                {
                    "ChatId": "0/0/MARKER-ID_1784117592261029",
                    "LastTsMcs": 1784117592261029_i64,
                    "Muted": false,
                    "ThreadParentMessage": { "Text": "MARKER-TEXT", "From": { "Guid": "MARKER-GUID" } },
                    "ByChat": { "0/0/MARKER-KEY": 1, "c9a71201-70b5-992e-61f2-b27e2d3fc8fb": 2 },
                },
                { "ChatId": "0/0/other", "LastTsMcs": 5, "Title": "MARKER-TITLE" },
            ],
            "Status": 0,
        })
    }

    #[test]
    fn the_keys_report_has_paths_and_kinds_and_no_string_value_or_id_key() {
        let lines = threads_key_report(&marked_reply());
        let text = lines.join("\n");
        assert!(!text.contains("MARKER"), "{text}");
        assert!(!text.contains("c9a71201"), "{text}");
        assert_eq!(lines[0], "entries=2");
        for wanted in [
            "Chats\tarray[2]",
            "Chats[].ChatId\tstring",
            "Chats[].LastTsMcs\tnumber",
            "Chats[].Muted\tbool",
            "Chats[].ThreadParentMessage.Text\tstring",
            "Chats[].ThreadParentMessage.From.Guid\tstring",
            "Chats[].ByChat.<key>\tnumber",
        ] {
            assert!(lines.iter().any(|l| l == wanted), "{wanted}: {text}");
        }
    }

    #[test]
    fn the_keys_report_of_a_reply_without_chats_says_so() {
        assert_eq!(threads_key_report(&json!({ "Status": 0 }))[0], "entries=-");
        assert_eq!(threads_key_report(&json!({ "Chats": [] }))[0], "entries=0");
    }

    /// A `history` reply of a thread: marker strings where a real one has a text, an author, a
    /// file name or an id.
    fn marked_history_reply() -> serde_json::Value {
        json!({
            "Messages": [{
                "ChatId": "0/0/MARKER-THREAD",
                "Timestamp": 1784117592261029_i64,
                "Text": "MARKER-TEXT",
                "From": { "Guid": "MARKER-GUID", "DisplayName": "MARKER-AUTHOR" },
                "File": { "Name": "MARKER-FILE.png", "Size": 3 },
            }],
            "Status": 0,
        })
    }

    #[test]
    fn the_output_has_one_mode_with_or_without_keys_and_prints_no_value_or_number() {
        // `--keys` is not an input of the output: the parsed arguments are the same without it,
        // and the commands print `threads_key_report` and nothing else.
        assert_eq!(threads_args(&["--keys"]), threads_args(&[]));
        assert_eq!(
            thread_history_args(&["c", "--keys"]),
            thread_history_args(&["c"])
        );
        for reply in [marked_reply(), marked_history_reply()] {
            let text = threads_key_report(&reply).join("\n");
            for secret in [
                "MARKER",
                "c9a71201",
                "1784117592261029",
                "0/0/",
                "false",
                "true",
            ] {
                assert!(!text.contains(secret), "{secret}: {text}");
            }
        }
        let lines = threads_key_report(&marked_history_reply());
        for wanted in [
            "Messages\tarray[1]",
            "Messages[].Text\tstring",
            "Messages[].From.DisplayName\tstring",
            "Messages[].File.Size\tnumber",
        ] {
            assert!(lines.iter().any(|l| l == wanted), "{wanted}: {lines:?}");
        }
    }

    #[test]
    fn the_usage_text_lists_the_thread_commands_as_reads_the_write_limit_does_not_gate() {
        for needle in [
            "bt-probe threads [--keys] [--min-ts <micros> | --since-newest | --after-newest] [--drop-parent] [--only-timestamps] [--drop-payload]",
            "bt-probe thread-parents <id>...",
            "bt-probe thread-history <id> | --thread <n> [--before <micros> | --next-page | --to-end] [--limit <n>] [--keys]",
            "threads, thread-parents and thread-history are read-only",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }
}

#[cfg(test)]
mod thread_chain_tests {
    use super::*;
    use serde_json::json;

    const NEWEST: i64 = 1_784_117_592_261_999;
    const OLDER: i64 = 1_784_117_592_261_111;

    #[test]
    fn threads_since_newest_is_a_flag_that_excludes_an_explicit_min_ts() {
        let parsed = threads_args(&["--keys", "--since-newest", "--drop-parent"]).unwrap();
        assert!(parsed.since_newest && parsed.drop_parent && parsed.min_timestamp.is_none());
        assert!(!threads_args(&["--min-ts", "5"]).unwrap().since_newest);
        for bad in [
            &["--since-newest", "--min-ts", "5"][..],
            &["--min-ts", "5", "--since-newest"],
            &["--since-newest", "--since-newest"],
            &["--since-newest", "5"],
        ] {
            assert_eq!(threads_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn threads_after_newest_excludes_an_explicit_min_ts_and_the_exact_re_read() {
        let parsed = threads_args(&["--keys", "--after-newest", "--drop-parent"]).unwrap();
        assert!(parsed.after_newest && parsed.drop_parent && !parsed.since_newest);
        assert!(parsed.min_timestamp.is_none());
        assert!(!threads_args(&["--since-newest"]).unwrap().after_newest);
        for bad in [
            &["--after-newest", "--min-ts", "5"][..],
            &["--min-ts", "5", "--after-newest"],
            &["--after-newest", "--since-newest"],
            &["--since-newest", "--after-newest"],
            &["--after-newest", "--after-newest"],
            &["--after-newest", "5"],
        ] {
            assert_eq!(threads_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_re_read_cursor_is_the_newest_time_or_one_past_it() {
        assert_eq!(reread_cursor(NEWEST, false), Some(NEWEST));
        assert_eq!(reread_cursor(NEWEST, true), Some(NEWEST + 1));
        assert_eq!(reread_cursor(i64::MAX, true), None);
        assert_eq!(reread_cursor(i64::MAX, false), Some(i64::MAX));
    }

    #[test]
    fn thread_history_takes_a_list_position_and_a_next_page_flag() {
        assert_eq!(
            thread_history_args(&["--thread", "3", "--next-page", "--limit", "5", "--keys"]),
            Some(ThreadHistoryArgs {
                thread: ThreadSelector::Position(3),
                before: None,
                limit: 5,
                next_page: true,
                to_end: false,
            })
        );
        assert_eq!(
            thread_history_args(&["--thread", "0"]),
            Some(ThreadHistoryArgs {
                thread: ThreadSelector::Position(0),
                before: None,
                limit: HISTORY_CHUNK,
                next_page: false,
                to_end: false,
            })
        );
        // The id form takes the new flag too; the old flags keep their meaning.
        assert_eq!(
            thread_history_args(&["c", "--next-page"]).map(|a| a.next_page),
            Some(true)
        );
        assert_eq!(
            thread_history_args(&["--thread", "2", "--before", "9"]).map(|a| a.before),
            Some(Some(9))
        );
    }

    #[test]
    fn thread_history_rejects_a_bad_position_a_second_selector_and_a_cursor_with_next_page() {
        for bad in [
            &["--thread"][..],
            &["--thread", "x"],
            &["--thread", "-1"],
            &["--thread", "+1"],
            &["--thread", "1.5"],
            &["--thread", ""],
            &["--thread", "1", "c"],
            &["c", "--thread", "1"],
            &["--thread", "1", "--thread", "2"],
            &["--thread", "1", "--next-page", "--before", "5"],
            &["--thread", "1", "--before", "5", "--next-page"],
            &["--thread", "1", "--next-page", "--next-page"],
            &["--thread", "1", "--limit", "0"],
        ] {
            assert_eq!(thread_history_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn thread_derived_takes_a_kind_and_a_position_only() {
        assert_eq!(
            thread_derived_args(&["refused", "0"]),
            Some(ThreadDerivedArgs {
                kind: DerivedKind::Refused,
                position: 0
            })
        );
        assert_eq!(
            thread_derived_args(&["no-thread", "12"]),
            Some(ThreadDerivedArgs {
                kind: DerivedKind::NoThread,
                position: 12
            })
        );
        for bad in [
            &[][..],
            &["refused"],
            &["refused", "x"],
            &["refused", "-1"],
            &["refused", "1", "2"],
            &["other", "1"],
            &["0/0/c_5", "1"],
        ] {
            assert_eq!(thread_derived_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_newest_last_ts_is_the_largest_number_or_digit_string_of_the_entries() {
        let reply = json!({ "Chats": [
            { "ChatId": "a", "LastTsMcs": OLDER },
            { "ChatId": "b", "LastTsMcs": NEWEST.to_string() },
            { "ChatId": "c" },
            { "ChatId": "d", "LastTsMcs": "x" },
        ] });
        assert_eq!(newest_last_ts(&reply), Some(NEWEST));
        assert_eq!(
            newest_last_ts(&json!({ "Chats": [{ "ChatId": "a" }] })),
            None
        );
        assert_eq!(newest_last_ts(&json!({ "Status": 0 })), None);
    }

    const STAMP: &str = "1784117592261029";

    #[test]
    fn a_thread_id_is_parsed_into_its_parent_by_radix_ten_and_derived_back() {
        let group = thread_parts(&format!("100/0/uuid-1_{STAMP}")).unwrap();
        assert_eq!(group.prefix, 0);
        assert_eq!(group.parent, "0/0/uuid-1");
        assert_eq!(group.stamp, 1_784_117_592_261_029);
        assert_eq!(
            thread_parts(&format!("101/0/u_{STAMP}")).unwrap().parent,
            "1/0/u"
        );
        let private = thread_parts(&format!("110/0/g1_g2_{STAMP}")).unwrap();
        assert_eq!((private.prefix, private.parent.as_str()), (10, "g1_g2"));
        let other = thread_parts(&format!("142/7/u_{STAMP}")).unwrap();
        assert_eq!((other.prefix, other.parent.as_str()), (42, "42/7/u"));
        for id in [
            format!("100/0/uuid_{STAMP}"),
            format!("110/0/g1_g2_{STAMP}"),
            format!("105/3/u_{STAMP}"),
            format!("142/7/u_{STAMP}"),
        ] {
            let parts = thread_parts(&id).unwrap();
            assert_eq!(derived_thread_id(&parts.parent, parts.stamp), Some(id));
        }
        for bad in [
            "100/0/x_123".to_owned(),
            "0/0/x".to_owned(),
            "g1_g2".to_owned(),
            format!("200/0/x_{STAMP}"),
            format!("1000/0/x_{STAMP}"),
            format!("100/x/u_{STAMP}"),
            format!("100/0/_{STAMP}"),
            format!("100/0/u_{STAMP}0"),
            String::new(),
        ] {
            assert!(thread_parts(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_derived_id_needs_a_16_digit_stamp_and_a_namespace_below_100() {
        assert_eq!(
            derived_thread_id("5/0/u", 1_784_117_592_261_029).as_deref(),
            Some("105/0/u_1784117592261029")
        );
        assert_eq!(derived_thread_id("0/0/u", 12), None);
        assert_eq!(derived_thread_id("100/0/u", 1_784_117_592_261_029), None);
        assert_eq!(derived_thread_id("x/0/u", 1_784_117_592_261_029), None);
    }

    #[test]
    fn the_radix_two_refusal_is_a_namespace_with_a_digit_other_than_0_and_1() {
        let refused = |id: &str| thread_parts(id).is_some_and(|p| thread_prefix_refused(&p));
        assert!(refused(&format!("105/0/u_{STAMP}")));
        assert!(refused(&format!("142/0/u_{STAMP}")));
        assert!(refused(&format!("115/0/u_{STAMP}")));
        for fine in ["100", "101", "111", "110"] {
            assert!(!refused(&format!("{fine}/0/u_{STAMP}")), "{fine}");
        }
    }

    #[test]
    fn only_the_threads_of_a_refused_namespace_are_candidates_of_the_refused_read() {
        let a = format!("105/0/u_{STAMP}");
        let b = format!("100/0/u_{STAMP}");
        let c = format!("142/0/u_{STAMP}");
        let ids = [a.as_str(), b.as_str(), "junk", c.as_str()];
        assert_eq!(refused_threads(&ids), [a.as_str(), c.as_str()]);
    }

    #[test]
    fn the_no_thread_candidates_are_derivable_parents_whose_thread_the_list_does_not_name() {
        let known_id = format!("100/0/known_{STAMP}");
        let known: BTreeSet<&str> = BTreeSet::from([known_id.as_str()]);
        let chats = [
            ("0/0/known", Some(1_784_117_592_261_029), Some(false)),
            ("0/0/fresh", Some(1_784_117_592_261_030), Some(false)),
            ("0/0/silent", None, Some(false)),
            // A parent whose state the message does not say: a candidate, but not a known one.
            ("g1_g2", Some(1_784_117_592_261_031), None),
            ("5/0/hidden", Some(1_784_117_592_261_032), Some(false)),
            ("1/0/chan", Some(1_784_117_592_261_033), Some(false)),
            // The thread exists although the account's list does not name it.
            ("0/0/threaded", Some(1_784_117_592_261_034), Some(true)),
        ];
        // The parents known to have no thread come first, the unknown ones after them.
        assert_eq!(
            no_thread_candidates(chats, &known),
            [
                ("100/0/fresh_1784117592261030".to_owned(), true),
                ("101/0/chan_1784117592261033".to_owned(), true),
                ("110/0/g1_g2_1784117592261031".to_owned(), false),
            ]
        );
    }

    #[test]
    fn the_thread_state_line_counts_the_known_and_the_unknown_candidates_only() {
        let candidates = [
            ("MARKER_a".to_owned(), true),
            ("MARKER_b".to_owned(), true),
            ("MARKER_c".to_owned(), false),
        ];
        let line = thread_state_line(&candidates);
        assert_eq!(line, "thread-state: known=2 unknown=1");
        assert!(!line.contains("MARKER"));
        assert_eq!(thread_state_line(&[]), "thread-state: known=0 unknown=0");
    }

    #[test]
    fn the_thread_ids_line_counts_shapes_and_says_whether_a_parent_is_hidden() {
        let hidden = format!("105/0/MARKER_{STAMP}");
        let shown = format!("100/0/MARKER_{STAMP}");
        let line = thread_ids_line([hidden.as_str(), shown.as_str(), "MARKER", "0/0/c_5", ""]);
        assert_eq!(line, "thread ids: shaped=2 other=3 parent-hidden=yes");
        let line = thread_ids_line([shown.as_str()]);
        assert_eq!(line, "thread ids: shaped=1 other=0 parent-hidden=no");
        assert_eq!(
            thread_ids_line([]),
            "thread ids: shaped=0 other=0 parent-hidden=no"
        );
        for namespace in ["105", "115", "195"] {
            let id = format!("{namespace}/0/c_{STAMP}");
            assert!(thread_ids_line([id.as_str()]).ends_with("parent-hidden=yes"));
        }
        for namespace in ["110", "101", "142"] {
            let id = format!("{namespace}/0/c_{STAMP}");
            assert!(thread_ids_line([id.as_str()]).ends_with("parent-hidden=no"));
        }
    }

    /// Marker strings and numbers in every field a real entry has, the thread-shaped id included.
    fn marked_entries(ids: &[&str], last: &[i64]) -> serde_json::Value {
        let entries: Vec<_> = ids
            .iter()
            .zip(last)
            .map(|(id, last)| {
                json!({
                    "ChatId": id,
                    "LastTsMcs": last,
                    "HistoryStartTsMcs": 1_784_117_592_000_001_i64,
                    "LastSeqNo": 4242,
                    "Muted": false,
                    "Title": "MARKER-TITLE",
                    "ThreadParentMessage": { "Text": "MARKER-TEXT", "From": { "Guid": "MARKER-GUID" } },
                })
            })
            .collect();
        json!({ "Chats": entries, "Status": 0 })
    }

    fn assert_no_value(text: &str) {
        for secret in [
            "MARKER",
            "1784117592",
            "4242",
            "100/",
            "105/",
            "0/0/",
            "MinTimestamp",
        ] {
            assert!(!text.contains(secret), "{secret}: {text}");
        }
    }

    #[test]
    fn the_threads_report_adds_the_id_shape_line_and_prints_no_id_time_or_text() {
        let a = format!("105/0/MARKER-A_{STAMP}");
        let b = format!("100/0/MARKER-B_{STAMP}");
        let reply = marked_entries(&[&a, &b], &[NEWEST, OLDER]);
        let lines = threads_report_lines(&reply);
        let text = lines.join("\n");
        assert_no_value(&text);
        assert_eq!(lines[0], "entries=2");
        assert_eq!(
            lines.last().map(String::as_str),
            Some("thread ids: shaped=2 other=0 parent-hidden=yes")
        );
        assert!(lines.iter().any(|l| l == "Chats[].LastTsMcs\tnumber"));
    }

    #[test]
    fn the_re_read_reports_both_counts_and_whether_the_second_is_smaller() {
        let a = format!("100/0/MARKER-A_{STAMP}");
        let b = format!("100/0/MARKER-B_{STAMP}");
        let c = format!("100/0/MARKER-C_{STAMP}");
        let first = marked_entries(&[&a, &b, &c], &[NEWEST, OLDER, OLDER]);
        let second = marked_entries(&[&a], &[NEWEST]);
        let lines = threads_since_lines(&first, &second, false);
        let text = lines.join("\n");
        assert_no_value(&text);
        assert_eq!(lines[0], "-- re-read from the newest LastTsMcs");
        assert_eq!(lines[1], "entries=1");
        assert_eq!(
            lines.last().map(String::as_str),
            Some("-- compare first=3 second=1 fewer=true")
        );
        let same = threads_since_lines(&second, &second, false);
        assert_eq!(
            same.last().map(String::as_str),
            Some("-- compare first=1 second=1 fewer=false")
        );
        let after = threads_since_lines(&first, &second, true);
        assert_eq!(after[0], "-- re-read from one past the newest LastTsMcs");
        assert_no_value(&after.join("\n"));
        assert_eq!(
            after.last().map(String::as_str),
            Some("-- compare first=3 second=1 fewer=true")
        );

        // The shared-id count tells the same entries again from a different page, by number only.
        let shared = |lines: &[String]| lines.iter().any(|l| l == "-- ids shared=1");
        assert!(shared(&lines) && shared(&after) && shared(&same));
        let other = marked_entries(&[&b, &c], &[OLDER, OLDER]);
        let disjoint = threads_since_lines(&second, &other, true);
        assert!(
            disjoint.iter().any(|l| l == "-- ids shared=0"),
            "{disjoint:?}"
        );
        assert_no_value(&disjoint.join("\n"));
    }

    /// A thread history reply: marker text everywhere, one row per timestamp.
    fn marked_page(stamps: &[i64]) -> serde_json::Value {
        let rows: Vec<_> = stamps
            .iter()
            .map(|ts| {
                json!({ "ServerMessage": {
                    "ClientMessage": { "Plain": {
                        "ChatId": "100/0/MARKER-THREAD_1784117592261029",
                        "Text": { "MessageText": "MARKER-TEXT" },
                    } },
                    "ServerMessageInfo": {
                        "Timestamp": ts,
                        "From": { "Guid": "MARKER-GUID", "DisplayName": "MARKER-AUTHOR" },
                    },
                } })
            })
            .collect();
        json!({ "Chats": [{ "ChatId": "100/0/MARKER-THREAD_1784117592261029", "Messages": rows }], "Status": 0 })
    }

    #[test]
    fn the_message_stamps_are_counted_per_row_and_the_oldest_is_the_page_cursor() {
        let page = marked_page(&[
            1_784_117_592_261_500,
            1_784_117_592_261_100,
            1_784_117_592_261_900,
        ]);
        let (rows, stamps) = message_stamps(&page);
        assert_eq!(rows, 3);
        assert_eq!(stamps.iter().min(), Some(&1_784_117_592_261_100));
        assert_eq!(message_stamps(&json!({ "Status": 0 })), (0, Vec::new()));
        // A row without a timestamp counts as a row and gives no stamp.
        let (rows, stamps) = message_stamps(&json!({ "Chats": [{ "Messages": [{}, {
            "ServerMessage": { "ServerMessageInfo": { "Timestamp": "1784117592261100" } }
        }] }] }));
        assert_eq!((rows, stamps), (2, vec![1_784_117_592_261_100]));
    }

    #[test]
    fn two_pages_report_both_key_reports_the_sizes_and_whether_they_overlap() {
        let first = marked_page(&[1_784_117_592_261_500, 1_784_117_592_261_300]);
        let disjoint = marked_page(&[1_784_117_592_261_200]);
        let lines = thread_history_lines(&first, Some(&disjoint));
        let text = lines.join("\n");
        assert_no_value(&text);
        assert!(!text.contains("THREAD"), "{text}");
        assert_eq!(lines[0], "-- first page");
        assert!(lines.iter().any(|l| l == "-- second page"));
        assert_eq!(
            lines.iter().filter(|l| l.starts_with("entries=")).count(),
            2
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "Chats[].Messages[].ServerMessage\tobject")
        );
        assert_eq!(
            lines.last().map(String::as_str),
            Some("-- pages first=2 second=1 overlap=false second-older=true")
        );
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.starts_with("page order: "))
                .count(),
            2
        );
        let overlapping = marked_page(&[1_784_117_592_261_300, 1_784_117_592_261_200]);
        let lines = thread_history_lines(&first, Some(&overlapping));
        assert_eq!(
            lines.last().map(String::as_str),
            Some("-- pages first=2 second=2 overlap=true second-older=false")
        );
        let empty = marked_page(&[]);
        let lines = thread_history_lines(&first, Some(&empty));
        assert_eq!(
            lines.last().map(String::as_str),
            Some("-- pages first=2 second=0 overlap=false second-older=-")
        );
    }

    #[test]
    fn one_page_prints_the_key_report_and_whether_it_runs_newest_first() {
        let page = marked_page(&[1_784_117_592_261_500, 1_784_117_592_261_400]);
        let mut expected = threads_key_report(&page);
        expected.push("page order: messages=2 descending=true ascending=false".to_owned());
        assert_eq!(thread_history_lines(&page, None), expected);
    }

    #[test]
    fn the_page_order_line_says_whether_a_page_runs_newest_first_or_oldest_first() {
        assert_eq!(
            page_order_line(3, &[5, 4, 3]),
            "page order: messages=3 descending=true ascending=false"
        );
        assert_eq!(
            page_order_line(3, &[3, 4, 5]),
            "page order: messages=3 descending=false ascending=true"
        );
        assert_eq!(
            page_order_line(3, &[5, 3, 4]),
            "page order: messages=3 descending=false ascending=false"
        );
        assert_eq!(
            page_order_line(0, &[]),
            "page order: messages=0 descending=true ascending=true"
        );
    }

    #[test]
    fn to_end_chains_the_pages_and_excludes_a_cursor_or_a_second_page_flag() {
        assert_eq!(
            thread_history_args(&["--thread", "1", "--to-end", "--limit", "5"]),
            Some(ThreadHistoryArgs {
                thread: ThreadSelector::Position(1),
                before: None,
                limit: 5,
                next_page: false,
                to_end: true,
            })
        );
        for bad in [
            &["c", "--to-end", "--before", "5"][..],
            &["c", "--before", "5", "--to-end"],
            &["c", "--to-end", "--next-page"],
            &["c", "--next-page", "--to-end"],
            &["c", "--to-end", "--to-end"],
        ] {
            assert_eq!(thread_history_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn paging_walks_to_an_empty_page_and_records_order_boundaries_and_the_short_page() {
        let mut paging = Paging::new(3);
        assert_eq!(paging.observe(3, &[900, 800, 700]), Some(700));
        assert_eq!(paging.observe(2, &[600, 500]), Some(500));
        assert_eq!(paging.observe(0, &[]), None);
        assert_eq!(
            paging.lines(),
            [
                "-- paging pages=3 messages=5 end-reached=yes stopped=empty-page \
              short-page-before-end=true descending=true older-across-pages=true overlap=false"
            ]
        );
    }

    #[test]
    fn an_inclusive_cursor_and_an_unordered_page_show_in_the_booleans() {
        let mut paging = Paging::new(3);
        assert_eq!(paging.observe(3, &[700, 800, 900]), Some(700));
        assert_eq!(paging.observe(3, &[700, 600, 500]), Some(500));
        assert_eq!(paging.observe(0, &[]), None);
        assert_eq!(
            paging.lines(),
            [
                "-- paging pages=3 messages=6 end-reached=yes stopped=empty-page \
              short-page-before-end=false descending=false older-across-pages=false overlap=true"
            ]
        );
    }

    /// A message of `chat` whose thread holds `replies` messages.
    fn parent_message(chat: &str, timestamp: i64, replies: i64) -> WireMessage {
        yandex_proto::wire::parse_server_message(
            &json!({
                "ClientMessage": { "Plain": { "ChatId": chat, "Text": { "MessageText": "MARKER" } } },
                "ServerMessageInfo": {
                    "Timestamp": timestamp,
                    "ThreadState": { "LastSeqNo": replies },
                },
            }),
            None,
        )
        .unwrap()
    }

    #[test]
    fn the_unlisted_thread_is_the_newest_with_replies_that_the_list_does_not_name() {
        let page = [
            parent_message("0/0/c", OLDER, 2),
            parent_message("0/0/c", NEWEST, 3),
            parent_message("0/0/c", NEWEST + 1, 0),
        ];
        let newest = format!("100/0/c_{NEWEST}");
        let older = format!("100/0/c_{OLDER}");
        let pick =
            |listed: &[&str]| unlisted_thread("0/0/c", &page, &listed.iter().copied().collect());
        assert_eq!(pick(&[]), Some(newest.clone()));
        assert_eq!(pick(&[&newest]), Some(older.clone()));
        assert_eq!(pick(&[&newest, &older]), None);
    }

    #[test]
    fn the_rights_report_compares_both_sources_and_prints_no_id_or_value() {
        let id = format!("100/0/MARKER_{NEWEST}");
        let mask = Some(Rights::from_mask(1 << 1 | 1 << 3));
        let answer = |names: serde_json::Value| {
            Ok(json!({ "chats": [{
                "chat_id": id,
                "name": "MARKER",
                "relations": { "rights": names, "role": "MARKER", "version": 4242, "0/0/MARKER": 1 },
            }] }))
        };
        let same = rights_lines(
            &id,
            true,
            mask,
            &answer(json!(["leave", "write", "MARKER"])),
        );
        assert_eq!(
            same,
            [
                "listed=true",
                "list mask: join=false leave=true write=true write-to-thread=false",
                "get_chats_info: join=false leave=true write=true write-to-thread=false",
                "record of: the thread",
                "agree=true",
                "chats[0].relations\tobject",
                "chats[0].relations.<key>\tnumber",
                "chats[0].relations.rights\tarray[3]",
                "chats[0].relations.rights[]\tstring",
                "chats[0].relations.role\tstring",
                "chats[0].relations.version\tnumber",
            ]
        );
        assert_no_value(&same.join("\n"));
        let differs = rights_lines(&id, true, mask, &answer(json!(["join"])));
        assert_eq!(differs[4], "agree=false");
        // An unlisted thread has no mask to agree with.
        let unlisted = rights_lines(&id, false, None, &answer(json!(["join"])));
        assert_eq!(unlisted[..2], ["listed=false", "list mask: unknown"]);
        assert_eq!(unlisted[4], "agree=unknown");
        // The rights of the parent chat are not taken for the thread's.
        let parent = Ok(json!({ "chats": [{ "chat_id": "0/0/MARKER", "rights": ["leave"] }] }));
        let parent = rights_lines(&id, true, mask, &parent);
        assert_eq!(
            parent[2..6],
            [
                "get_chats_info: unknown",
                "record of: the parent chat",
                "its rights: join=false leave=true write=false write-to-thread=false",
                "agree=unknown",
            ]
        );
        assert_no_value(&parent.join("\n"));
    }

    #[test]
    fn a_rights_answer_without_a_relation_shows_its_keys_and_a_refusal_its_class() {
        let bare = Ok(json!({ "chats": [{ "chat_id": "MARKER", "name": "MARKER" }] }));
        assert_eq!(
            rights_lines("100/0/x", false, None, &bare)[2..],
            [
                "get_chats_info: unknown",
                "record of: another chat",
                "its rights: unknown",
                "agree=unknown",
                "chat_id\tstring",
                "name\tstring"
            ]
        );
        let empty = Ok(json!({ "chats": [] }));
        assert_eq!(
            rights_lines("100/0/x", false, None, &empty).last().unwrap(),
            "chats\tarray[0]"
        );
        let refused = Err(ProtoError::Protocol(
            "get_chats_info failed: MARKER".to_owned(),
        ));
        assert_eq!(
            rights_lines("100/0/x", false, None, &refused)
                .last()
                .unwrap(),
            "get_chats_info: refused (protocol)"
        );
    }

    #[test]
    fn a_page_that_does_not_move_the_cursor_ends_paging_without_reaching_the_end() {
        let mut paging = Paging::new(3);
        assert_eq!(paging.observe(3, &[900, 800, 700]), Some(700));
        assert_eq!(paging.observe(3, &[900, 800, 700]), None);
        let line = &paging.lines()[0];
        assert!(
            line.contains("end-reached=no stopped=no-progress"),
            "{line}"
        );
    }

    #[test]
    fn the_page_cap_and_a_page_without_times_stop_paging_without_the_end() {
        let mut paging = Paging::new(1);
        for n in 0..THREAD_PAGE_CAP {
            let next = paging.observe(1, &[10_000 - n as i64]);
            assert_eq!(next.is_some(), n + 1 < THREAD_PAGE_CAP, "{n}");
        }
        let line = &paging.lines()[0];
        assert!(line.contains("end-reached=no stopped=page-cap"), "{line}");
        let mut paging = Paging::new(2);
        assert_eq!(paging.observe(2, &[]), None);
        let line = &paging.lines()[0];
        assert!(line.contains("end-reached=no stopped=no-time"), "{line}");
    }

    #[test]
    fn a_row_without_a_time_leaves_order_and_cursor_unknown() {
        let mixed = json!({ "Chats": [{ "Messages": [
            { "ServerMessage": { "ServerMessageInfo": { "Timestamp": 1_784_117_592_261_500_i64 } } },
            {},
        ] }] });
        let (rows, stamps) = message_stamps(&mixed);
        assert_eq!((rows, stamps.len()), (2, 1));
        assert_eq!(
            page_order_line(rows, &stamps),
            "page order: messages=2 descending=unknown ascending=unknown"
        );
        let mut paging = Paging::new(2);
        assert_eq!(paging.observe(rows, &stamps), None);
        let line = &paging.lines()[0];
        assert!(line.contains("end-reached=no stopped=no-time"), "{line}");
        assert!(
            line.contains("descending=unknown older-across-pages=unknown overlap=unknown"),
            "{line}"
        );
        let older = marked_page(&[1_784_117_592_261_100]);
        let lines = thread_history_lines(&mixed, Some(&older));
        assert!(
            lines
                .last()
                .is_some_and(|l| l.ends_with("overlap=unknown second-older=unknown")),
            "{lines:?}"
        );
        // A violation among the times that exist is decided whatever the missing row says.
        assert_eq!(
            page_order_line(3, &[800, 900]),
            "page order: messages=3 descending=false ascending=unknown"
        );
    }

    #[test]
    fn a_time_repeated_inside_one_page_is_bad_order_not_a_cursor_overlap() {
        let mut paging = Paging::new(3);
        assert_eq!(paging.observe(3, &[900, 900, 800]), Some(800));
        assert_eq!(paging.observe(2, &[700, 600]), Some(600));
        assert_eq!(paging.observe(0, &[]), None);
        assert_eq!(
            paging.lines(),
            [
                "-- paging pages=3 messages=5 end-reached=yes stopped=empty-page \
                 short-page-before-end=true descending=false older-across-pages=true overlap=false"
            ]
        );
    }

    #[test]
    fn a_page_with_a_missing_time_still_reports_what_its_other_times_decide() {
        let mut paging = Paging::new(3);
        assert_eq!(paging.observe(3, &[900, 800, 700]), Some(700));
        // The row without a time sits between 800 and 900 in the reply.
        assert_eq!(paging.observe(3, &[800, 900]), None);
        assert_eq!(
            paging.lines(),
            [
                "-- paging pages=2 messages=6 end-reached=no stopped=no-time \
                 short-page-before-end=false descending=false older-across-pages=false overlap=true"
            ]
        );
        // Nothing among the existing times contradicts anything: undecided, not true.
        let mut paging = Paging::new(3);
        assert_eq!(paging.observe(3, &[900, 800, 700]), Some(700));
        assert_eq!(paging.observe(3, &[600, 500]), None);
        assert_eq!(
            paging.lines(),
            [
                "-- paging pages=2 messages=6 end-reached=no stopped=no-time \
                 short-page-before-end=false descending=unknown older-across-pages=unknown overlap=unknown"
            ]
        );
    }

    #[test]
    fn a_chat_entry_refusal_in_a_page_is_found_whatever_the_envelope_says() {
        let page = json!({ "Status": 0, "Chats": [{
            "ChatId": "100/0/MARKER_1784117592261029",
            "Status": 4,
            "ErrorInfo": { "Message": "MARKER reason" },
        }] });
        let refusal = reply_refusal(&page).unwrap();
        assert_eq!(refusal_words(&refusal), "refused status 4 ENTITY_NOT_FOUND");
        assert!(reply_refusal(&marked_page(&[5])).is_none());
        assert!(reply_refusal(&json!({ "Status": 0 })).is_none());
    }

    #[test]
    fn a_threads_state_is_known_only_when_the_message_says_its_last_seq_no() {
        let with =
            |state: serde_json::Value| json!({ "ServerMessageInfo": { "ThreadState": state } });
        assert_eq!(
            message_thread_state(&with(json!({ "LastSeqNo": 3 }))),
            Some(true)
        );
        assert_eq!(
            message_thread_state(&with(json!({ "LastSeqNo": "3" }))),
            Some(true)
        );
        assert_eq!(
            message_thread_state(&with(json!({ "LastSeqNo": 0 }))),
            Some(false)
        );
        // Missing or unreadable state is unknown, not "no thread".
        assert_eq!(message_thread_state(&with(json!({}))), None);
        assert_eq!(
            message_thread_state(&with(json!({ "LastSeqNo": "x" }))),
            None
        );
        assert_eq!(
            message_thread_state(&with(json!({ "LastSeqNo": -1 }))),
            None
        );
        assert_eq!(
            message_thread_state(&json!({ "ServerMessageInfo": {} })),
            None
        );
        assert_eq!(message_thread_state(&json!({})), None);
    }

    #[test]
    fn an_answer_is_one_of_a_closed_set_of_words_and_never_the_server_reason() {
        let data = Ok(marked_page(&[1_784_117_592_261_500, 1_784_117_592_261_400]));
        assert_eq!(answer_kind(&data), "answers with data messages=2");
        assert_eq!(
            answer_kind(&Ok(json!({ "Status": 0 }))),
            "answers without messages"
        );
        let refused = |text: &str| answer_kind(&Err(ProtoError::Protocol(text.to_owned())));
        assert_eq!(
            refused("status 4 ENTITY_NOT_FOUND: MARKER reason 100/0/x"),
            "refused status 4 ENTITY_NOT_FOUND"
        );
        assert_eq!(
            refused("status 2 ACCESS_DENIED"),
            "refused status 2 ACCESS_DENIED"
        );
        assert_eq!(
            refused("status 9 unknown: MARKER"),
            "refused status 9 unknown"
        );
        assert_eq!(
            refused("status 4 MARKER_NAME"),
            "refused (other protocol error)"
        );
        assert_eq!(refused("MARKER garbage"), "refused (other protocol error)");
        assert_eq!(
            answer_kind(&Err(ProtoError::Network("MARKER".into()))),
            "network error"
        );
    }

    #[test]
    fn a_refusal_carried_by_the_chat_entry_is_a_refusal_not_an_empty_answer() {
        // `history` errors can be per chat: the envelope is fine and the entry says 4.
        let entry = |status: i64| {
            Ok(json!({ "Status": 0, "Chats": [{
                "ChatId": "100/0/MARKER_1784117592261029",
                "Status": status,
                "ErrorInfo": { "Message": "MARKER reason" },
            }] }))
        };
        assert_eq!(answer_kind(&entry(4)), "refused status 4 ENTITY_NOT_FOUND");
        assert_eq!(answer_kind(&entry(2)), "refused status 2 ACCESS_DENIED");
        assert_eq!(answer_kind(&entry(5)), "network error");
        assert_eq!(answer_kind(&entry(0)), "answers without messages");
    }

    #[test]
    fn chats_keys_ends_with_the_thread_id_shape_line_and_keeps_the_key_report() {
        let chat = |id: &str| WireChat {
            id: id.to_owned(),
            kind: yandex_proto::wire::WireChatKind::Group,
            title: None,
            avatar_id: None,
            partner_guid: None,
            last_activity: None,
            unread: 0,
            muted: false,
            pinned: None,
            pin_action_ts: None,
            rights: None,
            version: None,
            description: None,
            last_message: None,
            raw: json!({ "ChatId": "MARKER" }),
            meeting: None,
        };
        let thread = format!("100/0/MARKER_{STAMP}");
        let list = [chat("0/0/a"), chat(&thread), chat("g1_g2")];
        let lines = chats_keys_output(&list);
        let report = key_report(&key_counts(&list));
        assert_eq!(lines[..report.len()], report[..]);
        assert_eq!(
            &lines[report.len()..],
            ["thread ids: shaped=1 other=2 parent-hidden=no"]
        );
        assert!(!lines.join("\n").contains("1784117592"));
    }

    #[test]
    fn the_usage_text_lists_the_chaining_flags_and_thread_derived() {
        for needle in [
            "bt-probe thread-derived refused|no-thread <n>",
            "--since-newest",
            "--after-newest",
            "--only-timestamps",
            "--drop-payload",
            "--next-page",
            "--thread <n>",
            "thread-derived is read-only",
            "chats --keys also prints `thread ids:",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }
}

#[cfg(test)]
mod buckets_tests {
    use super::*;
    use serde_json::json;

    const SENTINEL: &str = "SENTINEL-VALUE";

    /// A `get_buckets` reply with sentinel strings wherever a real account holds user data: the
    /// saved statuses' text and emoji (in the shape R7 observed: `bucket_value.statuses[]`, one
    /// entry with a string notification mode the parser drops), a preference's value, a chat id
    /// as a map key, a bucket named by free text and an envelope string.
    fn marked_reply() -> serde_json::Value {
        json!({
            "buckets": [
                {
                    "bucket_name": "custom_user_statuses",
                    "bucket_value": { "statuses": [
                        { "text": SENTINEL, "emoji": SENTINEL, "availability": 1, "notification_mode": 0 },
                        { "text": SENTINEL, "emoji": SENTINEL, "availability": 3, "notification_mode": "DISABLED" },
                    ] },
                    "version": 5,
                },
                {
                    "bucket_name": "preferences",
                    "data": { "telemost_auto_status": true, "theme": SENTINEL },
                    "version": 2,
                },
                {
                    "bucket_name": "chat_mutings",
                    "data": { "0/0/SENTINEL-CHAT": { "mute": true } },
                    "version": 1,
                },
                { "bucket_name": "Free text SENTINEL", "data": {}, "version": 1 },
            ],
            "max_version": 5,
            "note": SENTINEL,
        })
    }

    #[test]
    fn buckets_takes_no_argument_but_the_keys_flag_which_changes_nothing() {
        assert!(buckets_args(&[]));
        assert!(buckets_args(&["--keys"]));
        for bad in [
            &["--keys", "--keys"][..],
            &["--version", "3"],
            &["--set"],
            &["stray"],
            &["--keys", "stray"],
        ] {
            assert!(!buckets_args(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_report_counts_the_buckets_names_them_and_shows_the_two_the_change_reads() {
        assert_eq!(
            buckets_report(&marked_reply()),
            [
                "get_buckets buckets=4",
                "buckets: <other>,chat_mutings,custom_user_statuses,preferences",
                "custom_user_statuses: present=true statuses=2 parsed=1 skipped=1",
                "preferences: present=true",
                "get_buckets envelope",
                "buckets\tarray[4]",
                "max_version\tnumber",
                "note\tstring",
                "bucket custom_user_statuses",
                "bucket_name\tstring",
                "bucket_value\tobject",
                "bucket_value.statuses\tarray[2]",
                "bucket_value.statuses[]\tobject",
                "bucket_value.statuses[].availability\tnumber",
                "bucket_value.statuses[].emoji\tstring",
                "bucket_value.statuses[].notification_mode\tnumber|string",
                "bucket_value.statuses[].text\tstring",
                "version\tnumber",
                "bucket preferences",
                "bucket_name\tstring",
                "data\tobject",
                "data.telemost_auto_status\tbool",
                "data.theme\tstring",
                "version\tnumber",
            ]
        );
    }

    #[test]
    fn no_string_value_status_text_emoji_preference_or_chat_id_reaches_the_output() {
        let text = buckets_report(&marked_reply()).join("\n");
        assert!(!text.to_lowercase().contains("sentinel"), "{text}");
        assert!(!text.contains("0/0/"), "{text}");
        // A bucket that is not one of the two is named and nothing more: its keys may be ids.
        assert!(!text.contains("bucket chat_mutings"), "{text}");
        assert!(!text.contains("mute"), "{text}");
    }

    #[test]
    fn a_reply_without_the_buckets_says_so_and_a_bucket_without_statuses_prints_a_dash() {
        assert_eq!(
            buckets_report(&json!({ "max_version": 0 })),
            [
                "get_buckets buckets=-",
                "buckets: -",
                "custom_user_statuses: present=false statuses=- parsed=- skipped=-",
                "preferences: present=false",
                "get_buckets envelope",
                "max_version\tnumber",
            ]
        );
        let lines = buckets_report(&json!({ "buckets": [
            { "bucket_name": "custom_user_statuses", "bucket_value": {}, "version": 1 },
            { "data": {}, "version": 1 },
        ] }));
        assert_eq!(lines[0], "get_buckets buckets=2");
        assert_eq!(lines[1], "buckets: <unnamed>,custom_user_statuses");
        assert_eq!(
            lines[2],
            "custom_user_statuses: present=true statuses=- parsed=0 skipped=0"
        );
    }

    #[test]
    fn the_counts_are_read_from_the_bucket_value_key_only_and_add_up() {
        let entry = |availability: serde_json::Value| json!({ "text": "t", "emoji": "e", "availability": availability, "notification_mode": 0 });
        let reply = |entries: Vec<serde_json::Value>| {
            json!({ "buckets": [{
                "bucket_name": "custom_user_statuses",
                "bucket_value": { "statuses": entries },
                "version": 1,
            }] })
        };
        // Two usable entries, one outside 0-3, one a string, one empty object, one past the
        // fifth: parsed and skipped add up to the raw count.
        let lines = buckets_report(&reply(vec![
            entry(json!(1)),
            entry(json!(7)),
            entry(json!("1")),
            json!({}),
            entry(json!(2)),
            entry(json!(0)),
        ]));
        assert_eq!(
            lines[2],
            "custom_user_statuses: present=true statuses=6 parsed=2 skipped=4"
        );
        // The record is read from `bucket_value` (R7), not from another container key.
        let reply = json!({ "buckets": [{
            "bucket_name": "custom_user_statuses",
            "data": { "statuses": [{}, {}, {}] },
            "version": 1,
        }] });
        assert_eq!(
            buckets_report(&reply)[2],
            "custom_user_statuses: present=true statuses=- parsed=0 skipped=0"
        );
        // A list of the wrong type is a shape the parser refuses: no counts, not a zero.
        let reply = json!({ "buckets": [{
            "bucket_name": "custom_user_statuses",
            "bucket_value": { "statuses": "SENTINEL-VALUE" },
            "version": 1,
        }] });
        assert_eq!(
            buckets_report(&reply)[2],
            "custom_user_statuses: present=true statuses=- parsed=- skipped=-"
        );
    }

    #[test]
    fn the_usage_text_lists_buckets_as_a_shapes_only_read_the_write_limit_does_not_gate() {
        for needle in [
            "bt-probe buckets [--keys]",
            "buckets is read-only",
            "BT_WRITE_ONLY_CHAT does not apply",
            "`parsed=<n>`",
            "`skipped=<n>`",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }
}

#[cfg(test)]
mod call_entries_tests {
    use super::*;
    use serde_json::{Value, json};

    const SENTINEL: &str = "SENTINEL-VALUE";
    const OWN: &str = "own-guid";
    const OTHER: &str = "other-guid";

    /// A history row at `timestamp` whose system message is `system`, sent by `from` (a guid,
    /// none for a row without a sender).
    fn call_row_at(timestamp: i64, from: Option<&str>, system: Value) -> Value {
        let mut info = json!({ "Timestamp": timestamp });
        if let Some(guid) = from {
            info["From"] = json!({ "Guid": guid, "DisplayName": SENTINEL });
        }
        json!({ "ServerMessage": {
            "ClientMessage": { "SystemMessage": system },
            "ServerMessageInfo": info,
        } })
    }

    /// `call_row_at` at a fixed time, for rows whose order does not matter.
    fn call_row(from: Option<&str>, system: Value) -> Value {
        call_row_at(1_000_000, from, system)
    }

    /// A history reply of one chat.
    fn page(rows: Vec<Value>) -> Value {
        json!({ "Chats": [{ "ChatId": SENTINEL, "Messages": rows }] })
    }

    fn report(pages: &[Value]) -> Vec<String> {
        let mut report = CallReport::default();
        for page in pages {
            report.add_page(page, OWN);
        }
        report.lines()
    }

    #[test]
    fn call_entries_takes_no_argument_or_one_chat_count_from_one() {
        assert_eq!(
            call_entries_args(&[]),
            Some(CallEntriesArgs { chats: None })
        );
        assert_eq!(
            call_entries_args(&["--chats", "5"]),
            Some(CallEntriesArgs { chats: Some(5) })
        );
        for bad in [
            &["--chats"][..],
            &["--chats", "0"],
            &["--chats", "-1"],
            &["--chats", "x"],
            &["--chats", "1", "--chats", "2"],
            &["--chats", "5", "stray"],
            &["stray"],
            &["--keys"],
        ] {
            assert_eq!(call_entries_args(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_small_history_reports_counts_authors_paths_and_enum_words() {
        let lines = report(&[page(vec![
            call_row(
                Some(OWN),
                json!({ "CallInfo": { "CallGuid": SENTINEL, "Status": 1, "Duration": 30 } }),
            ),
            call_row(
                Some(OTHER),
                json!({ "PersonalMeetingEndedMessage": {
                    "MeetingId": SENTINEL, "Reason": "TIMEOUT", "DurationSeconds": 0 } }),
            ),
            call_row(
                Some(OWN),
                json!({ "PersonalMeetingEndedMessage": {
                    "MeetingId": SENTINEL, "Reason": 2, "CallType": "AUDIO", "DurationSeconds": 312 } }),
            ),
        ])]);
        let expected = [
            "call-entries chats=1 unreadable=0 messages=3",
            "CallInfo entries=1 chats=1",
            "CallInfo author own=1 other=0 none=0",
            "CallInfo\tCallInfo\t1/1\tobject",
            "CallInfo\tCallInfo.CallGuid\t1/1\tstring",
            "CallInfo\tCallInfo.Duration\t1/1\tnumber",
            "CallInfo\tCallInfo.Status\t1/1\tnumber",
            "CallInfo Reason: absent=1",
            "CallInfo Status: number:1=1",
            "CallInfo CallType: absent=1",
            "MeetingStartedMessage entries=0 chats=0",
            "MeetingEndedMessage entries=0 chats=0",
            "PersonalMeetingEndedMessage entries=2 chats=1",
            "PersonalMeetingEndedMessage author own=1 other=1 none=0",
            "PersonalMeetingEndedMessage\tPersonalMeetingEndedMessage\t2/2\tobject",
            "PersonalMeetingEndedMessage\tPersonalMeetingEndedMessage.CallType\t1/2\tstring",
            "PersonalMeetingEndedMessage\tPersonalMeetingEndedMessage.DurationSeconds\t2/2\tnumber",
            "PersonalMeetingEndedMessage\tPersonalMeetingEndedMessage.MeetingId\t2/2\tstring",
            "PersonalMeetingEndedMessage\tPersonalMeetingEndedMessage.Reason\t2/2\tnumber|string",
            "PersonalMeetingEndedMessage Reason: number:2=1 string:TIMEOUT=1",
            "PersonalMeetingEndedMessage Status: absent=2",
            "PersonalMeetingEndedMessage CallType: absent=1 string:AUDIO=1",
        ];
        assert_eq!(lines, expected);
    }

    #[test]
    fn a_started_group_call_without_an_ended_entry_of_its_id_is_unmatched() {
        let started = |id: Option<&str>, from: Option<&str>| {
            let body = id.map_or_else(|| json!({}), |id| json!({ "MeetingId": id }));
            call_row(from, json!({ "MeetingStartedMessage": body }))
        };
        let lines = report(&[page(vec![
            started(Some("g-1"), Some(OTHER)),
            started(Some("g-2"), Some(OWN)),
            call_row_at(
                2_000_000,
                None,
                json!({ "MeetingEndedMessage": { "MeetingId": "g-2" } }),
            ),
            started(None, Some(OTHER)),
            // An ended entry of another id does not match g-1.
            call_row(
                None,
                json!({ "MeetingEndedMessage": { "MeetingId": "g-3" } }),
            ),
        ])]);
        assert!(
            lines.contains(&"MeetingStartedMessage unmatched=1 of 3 no-id=1".to_owned()),
            "{lines:#?}"
        );
        assert!(
            lines.contains(&"MeetingStartedMessage author own=1 other=2 none=0".to_owned()),
            "{lines:#?}"
        );
        assert!(
            lines.contains(&"MeetingEndedMessage author own=0 other=0 none=2".to_owned()),
            "{lines:#?}"
        );
        assert!(
            !lines.iter().any(|l| l.starts_with("CallInfo unmatched")),
            "{lines:#?}"
        );
    }

    #[test]
    fn a_started_entry_is_matched_within_its_own_page_only() {
        let started = call_row(
            Some(OTHER),
            json!({ "MeetingStartedMessage": { "MeetingId": "g-1" } }),
        );
        let ended = call_row(
            None,
            json!({ "MeetingEndedMessage": { "MeetingId": "g-1" } }),
        );
        let lines = report(&[page(vec![started]), page(vec![ended])]);
        assert!(
            lines.contains(&"MeetingStartedMessage unmatched=1 of 1 no-id=0".to_owned()),
            "{lines:#?}"
        );
        // Two pages, each holding one kind: the chat counts are per kind.
        assert!(lines.contains(&"call-entries chats=2 unreadable=0 messages=2".to_owned()));
        assert!(lines.contains(&"MeetingStartedMessage entries=1 chats=1".to_owned()));
        assert!(lines.contains(&"MeetingEndedMessage entries=1 chats=1".to_owned()));
    }

    #[test]
    fn only_an_ended_entry_later_than_the_start_closes_it_whatever_the_row_order() {
        let id = json!({ "MeetingId": "g-1" });
        let started = |at| call_row_at(at, Some(OTHER), json!({ "MeetingStartedMessage": id }));
        let ended = |at| call_row_at(at, None, json!({ "MeetingEndedMessage": id }));
        let unmatched = |rows: Vec<Value>| {
            let lines = report(&[page(rows)]);
            lines
                .into_iter()
                .find(|line| line.starts_with("MeetingStartedMessage unmatched="))
                .unwrap()
        };
        // An older end of the same id does not close a newer start (a server that sends the
        // newest row first or last gives the same answer).
        let open = "MeetingStartedMessage unmatched=1 of 1 no-id=0";
        assert_eq!(unmatched(vec![ended(1), started(2)]), open);
        assert_eq!(unmatched(vec![started(2), ended(1)]), open);
        // A later end closes it.
        let closed = "MeetingStartedMessage unmatched=0 of 1 no-id=0";
        assert_eq!(unmatched(vec![started(1), ended(2)]), closed);
        assert_eq!(unmatched(vec![ended(2), started(1)]), closed);
        // An end at the very time of the start is not later.
        assert_eq!(unmatched(vec![started(3), ended(3)]), open);
        // The same id started again after an end: the second start is open, the first closed.
        assert_eq!(
            unmatched(vec![started(1), ended(2), started(3)]),
            "MeetingStartedMessage unmatched=1 of 2 no-id=0"
        );
    }

    #[test]
    fn rows_that_are_not_call_entries_are_only_counted_as_messages() {
        let text = json!({ "ServerMessage": {
            "ClientMessage": { "Plain": { "ChatId": SENTINEL, "Text": { "MessageText": SENTINEL } } },
            "ServerMessageInfo": { "Timestamp": 5 },
        } });
        let lines = report(&[page(vec![
            text,
            call_row(Some(OTHER), json!({ "ParticipantsChangedDiffV2": {} })),
            json!({ "ServerMessage": { "ServerMessageInfo": { "Timestamp": 7, "Deleted": true } } }),
        ])]);
        assert_eq!(lines[0], "call-entries chats=1 unreadable=0 messages=3");
        for kind in CALL_KINDS {
            assert!(
                lines.contains(&format!("{kind} entries=0 chats=0")),
                "{kind}: {lines:#?}"
            );
        }
        assert_eq!(lines.len(), 5, "{lines:#?}");
    }

    #[test]
    fn unreadable_pages_and_replies_without_chats_are_counted_not_fatal() {
        let mut report = CallReport::default();
        report.add_unreadable();
        report.add_page(&json!({ "Chats": [] }), OWN);
        report.add_page(&json!({ "status": "ok" }), OWN);
        assert_eq!(
            report.lines()[0],
            "call-entries chats=3 unreadable=1 messages=0"
        );
    }

    #[test]
    fn a_body_with_nothing_readable_is_still_a_counted_entry() {
        let lines = report(&[page(vec![
            call_row(Some(OTHER), json!({ "PersonalMeetingEndedMessage": {} })),
            call_row(Some(OTHER), json!({ "CallInfo": SENTINEL })),
        ])]);
        assert!(lines.contains(&"PersonalMeetingEndedMessage entries=1 chats=1".to_owned()));
        assert!(lines.contains(&"CallInfo entries=1 chats=1".to_owned()));
        assert!(
            lines.contains(&"PersonalMeetingEndedMessage Reason: absent=1".to_owned()),
            "{lines:#?}"
        );
        assert!(
            lines.contains(&"CallInfo\tCallInfo\t1/1\tstring".to_owned()),
            "{lines:#?}"
        );
    }

    #[test]
    fn enum_words_come_from_a_closed_vocabulary() {
        let word = |value: Value| enum_word(Some(&value));
        assert_eq!(enum_word(None), "absent");
        assert_eq!(word(json!(0)), "number:0");
        assert_eq!(word(json!(5)), "number:5");
        assert_eq!(word(json!(99)), "number:99");
        assert_eq!(word(json!(100)), "number:<other>");
        assert_eq!(word(json!(-1)), "number:<other>");
        assert_eq!(word(json!(1.5)), "number:<other>");
        assert_eq!(word(json!("USER_DISCONNECTED")), "string:USER_DISCONNECTED");
        assert_eq!(word(json!("2")), "string:2");
        assert_eq!(word(json!("123")), "string:<other>");
        assert_eq!(word(json!("declined")), "string:<other>");
        assert_eq!(word(json!("SENTINEL-VALUE")), "string:<other>");
        assert_eq!(word(json!("A".repeat(33))), "string:<other>");
        assert_eq!(word(json!("")), "string:<other>");
        assert_eq!(word(json!(true)), "bool:<other>");
        assert_eq!(word(json!(null)), "null:<other>");
        assert_eq!(word(json!({ "x": 1 })), "object:<other>");
        assert_eq!(word(json!([1])), "array:<other>");
    }

    #[test]
    fn no_id_name_time_or_text_reaches_the_output() {
        let body = |kind: &str| {
            json!({
                "ChatId": SENTINEL,
                "PayloadId": SENTINEL,
                kind: {
                    "MeetingId": SENTINEL,
                    "CallGuid": SENTINEL,
                    "Reason": SENTINEL,
                    "Status": SENTINEL,
                    "CallType": SENTINEL,
                    "DurationSeconds": SENTINEL,
                    "Duration": 123_456_789_i64,
                    "SENTINEL-KEY-0123456789abcdef": SENTINEL,
                    "Names": [SENTINEL, { "DisplayName": SENTINEL }],
                },
                "GenericMessage": { "MessageText": SENTINEL },
            })
        };
        let rows: Vec<Value> = CALL_KINDS
            .iter()
            .flat_map(|kind| {
                [
                    call_row(Some(OWN), body(kind)),
                    call_row(Some(OTHER), body(kind)),
                ]
            })
            .collect();
        let text = report(&[page(rows)]).join("\n");
        assert!(!text.to_lowercase().contains("sentinel"), "{text}");
        assert!(!text.contains(OWN) && !text.contains(OTHER), "{text}");
        assert!(!text.contains("123456789"), "{text}");
        // The shapes still show.
        assert!(text.contains("DurationSeconds"), "{text}");
        assert!(text.contains("<key>"), "{text}");
        assert!(text.contains("Reason: string:<other>=2"), "{text}");
    }

    #[test]
    fn the_usage_text_lists_call_entries_as_a_counts_only_read_the_write_limit_does_not_gate() {
        for needle in [
            "bt-probe call-entries [--chats <n>]",
            "call-entries is read-only",
            "BT_WRITE_ONLY_CHAT does not apply",
            "No id, name, time or text is printed",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }
}

#[cfg(test)]
mod meeting_info_tests {
    use super::*;
    use serde_json::{Value, json};

    const SENTINEL: &str = "SENTINEL-VALUE";
    /// An id as the report must never print it.
    const ID: &str = "98765432101234";

    fn entry(id: &str, kind: WireChatKind, raw: Value) -> WireChat {
        WireChat {
            id: id.to_owned(),
            kind,
            title: Some(SENTINEL.to_owned()),
            avatar_id: None,
            partner_guid: None,
            last_activity: Some(500),
            unread: 0,
            muted: false,
            pinned: None,
            pin_action_ts: None,
            rights: None,
            version: None,
            description: None,
            last_message: None,
            raw,
            meeting: None,
        }
    }

    #[test]
    fn a_small_list_reports_counts_key_paths_status_and_id_shapes() {
        let url = "https://telemost.yandex.ru/j/12345678901234";
        let list = [
            entry(
                "c1",
                WireChatKind::Group,
                json!({ "ChatId": "c1", "Title": SENTINEL, "MeetingInfo": {
                    "MeetingId": ID, "ChatId": "c1", "Status": 1, "Version": 5,
                    "CreateTimestamp": 1_234_567, "ParticipantsCount": 2,
                    "MaxParticipantsCount": 100, "IsVideoCall": true } }),
            ),
            entry(
                "c2",
                WireChatKind::Private,
                json!({ "MeetingInfo": {
                    "MeetingId": url, "ChatId": SENTINEL, "Status": "ACTIVE",
                    "ParticipantsCount": 0 } }),
            ),
            entry(
                "c3",
                WireChatKind::Group,
                json!({ "ChatId": "c3", "Title": SENTINEL }),
            ),
        ];
        let expected = [
            "meeting-info entries=3 with-meeting=2 infos=2".to_owned(),
            "found at: MeetingInfo=2".to_owned(),
            "kind with-meeting: Private=1 Group=1 Channel=0".to_owned(),
            "MeetingInfo\t2/2\tobject".to_owned(),
            "MeetingInfo.ChatId\t2/2\tstring".to_owned(),
            "MeetingInfo.CreateTimestamp\t1/2\tnumber".to_owned(),
            "MeetingInfo.IsVideoCall\t1/2\tbool".to_owned(),
            "MeetingInfo.MaxParticipantsCount\t1/2\tnumber".to_owned(),
            "MeetingInfo.MeetingId\t2/2\tstring".to_owned(),
            "MeetingInfo.ParticipantsCount\t2/2\tnumber".to_owned(),
            "MeetingInfo.Status\t2/2\tnumber|string".to_owned(),
            "MeetingInfo.Version\t1/2\tnumber".to_owned(),
            "Status: number:1=1 string:ACTIVE=1".to_owned(),
            "Status/ParticipantsCount: number:1/positive=1 string:ACTIVE/zero=1".to_owned(),
            format!(
                "MeetingId shape: digits/{}=1 url-j-digits:common/{}=1",
                ID.len(),
                url.len()
            ),
            "ChatId equals the entry's id: 1 of 2".to_owned(),
        ];
        assert_eq!(meeting_report(&list), expected);
    }

    #[test]
    fn a_list_without_a_meeting_reports_zero_counts_and_dashes() {
        let list = [
            entry("c1", WireChatKind::Group, json!({ "ChatId": "c1" })),
            entry("c2", WireChatKind::Channel, Value::Null),
        ];
        assert_eq!(
            meeting_report(&list),
            [
                "meeting-info entries=2 with-meeting=0 infos=0",
                "found at: -",
                "kind with-meeting: Private=0 Group=0 Channel=0",
                "Status: -",
                "Status/ParticipantsCount: -",
                "MeetingId shape: -",
                "ChatId equals the entry's id: 0 of 0",
            ]
        );
        assert_eq!(
            meeting_report(&[])[0],
            "meeting-info entries=0 with-meeting=0 infos=0"
        );
    }

    #[test]
    fn a_meeting_info_is_found_wherever_the_entry_nests_it_and_named_by_its_scrubbed_path() {
        let info = json!({ "MeetingId": ID, "Status": 2 });
        let list = [
            entry(
                "c1",
                WireChatKind::Group,
                json!({ "ChatInfo": { "MeetingInfo": info } }),
            ),
            entry(
                "c2",
                WireChatKind::Group,
                json!({ "Extra": [{ "MeetingInfo": info }, { "MeetingInfo": info }] }),
            ),
            entry(
                "c3",
                WireChatKind::Group,
                json!({ "0123456789abcdef0123456789abcdef": { "MeetingInfo": info },
                        "SENTINEL-KEY": { "MeetingInfo": info } }),
            ),
            // The value of a found MeetingInfo is not searched again.
            entry(
                "c4",
                WireChatKind::Group,
                json!({ "MeetingInfo": { "MeetingInfo": info } }),
            ),
        ];
        let lines = meeting_report(&list);
        assert_eq!(lines[0], "meeting-info entries=4 with-meeting=4 infos=6");
        assert_eq!(
            lines[1],
            "found at: <key>.MeetingInfo=2 ChatInfo.MeetingInfo=1 Extra[].MeetingInfo=2 MeetingInfo=1"
        );
    }

    #[test]
    fn a_meeting_info_that_is_not_an_object_is_still_a_counted_find_of_its_own_kind() {
        let list = [
            entry("c1", WireChatKind::Group, json!({ "MeetingInfo": null })),
            entry(
                "c2",
                WireChatKind::Group,
                json!({ "MeetingInfo": SENTINEL }),
            ),
        ];
        let lines = meeting_report(&list);
        assert_eq!(lines[0], "meeting-info entries=2 with-meeting=2 infos=2");
        assert!(lines.contains(&"MeetingInfo\t2/2\tnull|string".to_owned()));
        assert!(lines.contains(&"Status: absent=2".to_owned()), "{lines:#?}");
        assert!(lines.contains(&"MeetingId shape: absent=2".to_owned()));
    }

    #[test]
    fn the_id_shape_is_a_closed_class_and_a_length_never_the_value() {
        let shape = |value: Value| meeting_id_shape(Some(&value));
        assert_eq!(meeting_id_shape(None), "absent");
        assert_eq!(shape(json!(5)), "not-string:number");
        assert_eq!(shape(json!(null)), "not-string:null");
        assert_eq!(shape(json!("")), "empty");
        assert_eq!(shape(json!("123")), "digits/3");
        assert_eq!(shape(json!("abc-DEF_9")), "word/9");
        assert_eq!(
            shape(json!("https://telemost.yandex.ru/j/777")),
            "url-j-digits:common/32"
        );
        assert_eq!(
            shape(json!("https://telemost.360.yandex.ru/j/777")),
            "url-j-digits:legal/36"
        );
        assert_eq!(
            shape(json!("https://elsewhere.example/j/777")),
            "url-j-digits:other/31"
        );
        // A link of another form, whatever its host, is `url-other`.
        for other in [
            "https://telemost.yandex.ru/j/777?x=1",
            "https://telemost.yandex.ru/j/",
            "https://telemost.yandex.ru/j/7a",
            "https://telemost.yandex.ru/x/777",
            "https://a/b/j/777",
            "https://",
            "http://telemost.yandex.ru/j/777",
        ] {
            assert_eq!(
                shape(json!(other)),
                format!("url-other/{}", other.len()),
                "{other}"
            );
        }
        // Anything else is `other`; the length counts characters, and a long id prints `999+`.
        assert_eq!(shape(json!("a b")), "other/3");
        assert_eq!(shape(json!("яндекс")), "other/6");
        assert_eq!(shape(json!("a/b")), "other/3");
        assert_eq!(shape(json!("1".repeat(999))), "digits/999");
        assert_eq!(shape(json!("1".repeat(1000))), "digits/999+");
    }

    #[test]
    fn the_participant_count_prints_as_a_class() {
        let class = |value: Value| participants_class(Some(&value));
        assert_eq!(participants_class(None), "absent");
        assert_eq!(class(json!(0)), "zero");
        assert_eq!(class(json!(1)), "positive");
        assert_eq!(class(json!(250)), "positive");
        assert_eq!(class(json!(-1)), "<other>");
        assert_eq!(class(json!(1.5)), "<other>");
        assert_eq!(class(json!("2")), "<other>");
        assert_eq!(class(json!(null)), "<other>");
    }

    #[test]
    fn status_words_come_from_the_closed_vocabulary_of_the_call_report() {
        let list = [entry(
            "c1",
            WireChatKind::Group,
            json!({ "MeetingInfo": { "Status": SENTINEL, "ParticipantsCount": 3 } }),
        )];
        let lines = meeting_report(&list);
        assert!(
            lines.contains(&"Status: string:<other>=1".to_owned()),
            "{lines:#?}"
        );
        assert!(lines.contains(&"Status/ParticipantsCount: string:<other>/positive=1".to_owned()));
    }

    #[test]
    fn no_id_name_link_time_or_text_reaches_the_output() {
        let hostile = |id: Value| {
            json!({
                "ChatId": SENTINEL,
                "Title": SENTINEL,
                "SENTINEL-KEY-0123456789abcdef": SENTINEL,
                "MeetingInfo": {
                    "MeetingId": id,
                    "ChatId": SENTINEL,
                    "Status": SENTINEL,
                    "ParticipantsCount": SENTINEL,
                    "CreateTimestamp": 123_456_789_i64,
                    "SENTINEL-KEY-0123456789abcdef": SENTINEL,
                    "Participants": [SENTINEL, { "DisplayName": SENTINEL }],
                },
            })
        };
        let list: Vec<WireChat> = [
            json!(ID),
            json!(SENTINEL),
            json!("https://telemost.yandex.ru/j/98765432101234"),
            json!("https://evil-SENTINEL.example/j/98765432101234"),
            json!("https://telemost.yandex.ru/j/98765432101234?token=SENTINEL"),
            json!({ "MeetingId": SENTINEL }),
        ]
        .into_iter()
        .map(|id| entry(SENTINEL, WireChatKind::Group, hostile(id)))
        .collect();
        let text = meeting_report(&list).join("\n");
        assert!(!text.to_lowercase().contains("sentinel"), "{text}");
        assert!(
            !text.contains(ID) && !text.contains("98765432101234"),
            "{text}"
        );
        assert!(!text.contains("123456789"), "{text}");
        assert!(!text.contains("telemost"), "{text}");
        assert!(!text.contains("evil"), "{text}");
        // The shapes still show.
        assert!(text.contains("MeetingInfo.CreateTimestamp"), "{text}");
        assert!(text.contains("MeetingInfo.<key>"), "{text}");
    }

    #[test]
    fn the_usage_text_lists_meeting_info_as_a_counts_only_read_the_write_limit_does_not_gate() {
        for needle in [
            "bt-probe meeting-info",
            "meeting-info is read-only",
            "BT_WRITE_ONLY_CHAT does not apply",
            "never an id, name, link, time or text",
        ] {
            assert!(USAGE.contains(needle), "{needle}");
        }
    }
}
