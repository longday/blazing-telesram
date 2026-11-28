# Research: replies and quotes in the real history (task 0.3)

Date 2026-11-28. Read-only scan of the app account's whole history; later sections (0.4, 0.6, 4.2) are appended here. Nothing was written to the account: `BT_WRITE_ONLY_CHAT` was set to a name that exists nowhere, and the only commands run were `bt-probe chats` and `bt-probe history <chat> [--before <micros>]`. **Names, guids, chat ids and message text stay in the VM and are not recorded here**: only counts, key names, value types, lengths and years/months.

## Method

- VM `bt-vm`, own tree `~/bt/src-TsR03` (`cargo build --locked --offline --release -p yandex-proto --bin bt-probe`), session `~/bt/.runtime`, `BT_LOG=yandex_proto::xiva=trace`. The raw `history` reply frames (`reply frame ... method=history body=<json>`) were parsed by a throwaway Python script that lived only in the VM. The script kept everything in memory; one short exploration run before it saved the raw output of a single chat in a `0700` scratch directory. The tree, the scratch directory and the script are deleted (checked). Per chat: the newest page, then `--before <oldest timestamp of the page>` until the footer says `reached_start=true` (page size 50), three chats in parallel.
- **Coverage:** 117 chats (44 Private, 71 Group, 2 Channel), **all 117 reached their start**, 643 pages, **28 489 rows**, 0 skipped, 0 failed, 223 rows with `Deleted` (they are inside the counts below, not excluded). (MP 0.1 saw 28 455 rows in the same 117 chats earlier the same day.) The scan ran three times: the first two (the second with more counters) agree on every number they share; the third (same chats, 28 489 rows, 55 Quote rows again) only compared the Quote rows whose original has no `Text` with `Gallery.Text` (added after review: the first two passes left those 5 rows uncompared).
- Row buckets: no `Plain` (system and other kinds) 2 266; `Plain` without `ForwardedMessageRefs`, `ForwardedMessageStyles` and `ForwardedMessages` 24 778; **reply** (those keys or `ForwardedMessages[]` present **and** own content: text, image, gallery, file, voice, sticker or poll) **1 369**; **forward without own content** 76.
- "Own" = `ServerMessageInfo.From.Guid` equals the session's guid. "CP" = `Plain.CustomPayload` is present.
- **The original's text** is `ForwardedMessages[0].Payload.Text.MessageText`; `ForwardedMessageRefs` was never needed (see below).

## What the history rows look like (answers the `ForwardedMessageStyles` question)

1. **`ForwardedMessageRefs` is absent from every one of the 1 445 reply and forward rows** (0 of 1 445). The reference to the original comes only as `ForwardedMessages[]` (siblings of `ClientMessage` in `ServerMessage`; entry keys `Payload`, `ServerMessageInfo`, sometimes `Type` and `MentionedUsers`). So for rows read from the server `wire.rs::relation` gets `reference: None` and the original from `ForwardedMessages[0]`; the reply's link is `ForwardedMessages[0].ServerMessageInfo.Timestamp`.
2. **`ForwardedMessageStyles` is either absent or `[{Quote}]`; `[]` and `[{}]` never occur** (0 of 1 445 rows). Counts, whole history:

| Kind | Sender | `ForwardedMessageStyles` | CP | Rows |
|---|---|---|---|---|
| reply | other | absent | CP / no CP | 837 / 118 |
| reply | other | `[{Quote}]` | CP | 18 |
| reply | own | absent | CP / no CP | 289 / 70 |
| reply | own | `[{Quote}]` | CP / no CP | 34 / 3 |
| forward without own content | any | absent | | 76 |

   The style list, when present, has **exactly one entry and that entry has exactly one key, `Quote`, a string** (55 of 55; no extra key, no empty `Quote`, no list of more than one entry). `Plain` keys of such a reply: `ChatId`, `PayloadId`, `Text` (`{MessageText}` only), `ForwardedMessageStyles`, plus `CustomPayload` (present on 52 of the 55 rows) and, in 2 of the 44 middle/end fragments, `UrlPreviewDisabled`. `Text` never has a sibling of `MessageText` (1 328 of 1 328 replies with text, 41 have none): the wire has no entity or style list, the markdown lives in the string.
3. **So the history does not show what the web client sends for a plain reply.** research-bundle.md says web 3.7.4 sends `[{}]` (3.6.3 `[]`) for a reply without a fragment; the history returns **no `ForwardedMessageStyles` key** for **1 314 of 1 369** replies (96 %), 1 126 of them with CP (origin 27 or 28 except at most one row). The shape sent cannot be recovered from a history row; whether the server drops it on storing or when serving, and whether a push frame carries `[{}]`, is for 0.4 (raw `listen --watch` of a web-sent plain reply) [INFERENCE: no reply row with `[]` or `[{}]` exists, so the server normalises it away somewhere].
4. **App-sent replies.** The app writes `Meta.Origin` 27, no `CustomPayload`, a 36-character `PayloadId` and always a `Quote` (`write.rs`). The only replies in the history with own + no CP + Origin 27: **1** (2026-11). It comes back as `[{Quote}]`; `Plain` keys `ChatId`, `ForwardedMessageStyles`, `PayloadId`, `Text`; the `Quote` is 13 characters and **equal to the original** (13 characters, so the 200-cut does not show); own text 12 characters; not edited. No other app-sent reply is distinguishable [INFERENCE: earlier test replies were deleted, or sent as other shapes]. So for "app vs others": **app `[{Quote}]` (1 row, a whole-message quote); web client plain reply = key absent (1 126 rows with CP, origin 27/28); web client fragment = `[{Quote}]`.** Origin is not unique to the app (27 is the web client's id and what the app sends); no CP plus origin 27 is the only marker.
5. **`Meta.Origin` of all 1 369 replies**: 27: 799, 28: 379, 26: 98, 7: 64, 200: 28, 67: 1. Rows with a `Quote`: 27: 32 of 799, 28: 21 of 379, 200: 2 of 28, **26, 7 and 67: 0 of 163**. Origin 26, 7, 200 and 67 rows carry no `CustomPayload` (except one origin-67 row). Meaning of the numbers is not stated anywhere in the repository [unknown]; origin 200 sent two fragment quotes, so a client other than the web one (27, 28) also writes `[{Quote}]`.
6. **`ForwardedMessages[]` entry `Type`** (read by nothing in `wire.rs`): on the entries of rows **with** a `Quote` it is `3` on 19 of 55 and absent on 36; on the entries of the other replies (own content, no style list: 1 335 entries) `1` on 308, `2` on 10, absent on 1 017; on the entries of forwards without own content `2` on 9 of 97, absent on 88. `Type` 3 occurs only with a `Quote` but is absent on two thirds of the Quote rows, so it cannot be relied on to tell a fragment [INFERENCE about its meaning].

## Quote against the original (unknown (5))

**Replies with a `Quote` string: 55 of 1 369 (4 %); first month 2026-06, none in the 557 replies before it.** Per month (Quote / plain replies): 2026-06 3/93, 07 15/124, 08 8/120, 09 10/122, 10 8/169, 11 11/129.

| Class (`Quote` against the original's `Text.MessageText`) | Rows | own / other |
|---|---|---|
| exact substring **not at the start** of the original (middle 34, end 10) | 44 | 30 / 14 |
| exact substring **from the start**, shorter than the original (a fragment that begins at the first character) | 5 | 2 / 3 |
| **whole** (`Quote` equals the original) | 1 | 1 / 0 (the app-sent one) |
| exact substring of the **Gallery caption** (`Plain.Gallery.Text`; the original is a `Gallery` with one item and a caption, no `Text`): one occurrence in 4 captions, two in 1 | 5 | 4 / 1 |
| `Quote` equal to the first 200 characters of a longer original (the app's cut) | 0 | |
| `Quote` after trim, case or whitespace normalisation matches but the raw string does not | 0 | |
| **non-substring** | **0** | |
| empty `Quote` | 0 | |

So **54 fragment quotes** of 55 (49 against `Text.MessageText` and 5 against `Gallery.Text`; 36 own, 18 other). The 49: 10 chats, 43 in Private chats and 6 in Group; by origin 27: 27, 28: 20, 200: 2; by month 2026-06 2, 07 12, 08 7, 09 10, 10 8, 11 10; 3 of the 49 replies were edited afterwards and still carry their `Quote`. The 5 caption fragments: 4 own (origin 27 three times, 28 once) and 1 other (27); the same `Plain` key set (`ChatId`, `CustomPayload`, `ForwardedMessageStyles`, `PayloadId`, `Text`), the same one-key style entry; every Gallery original has the same payload keys (`ChatId`, `CustomPayload`, `Gallery`, `PayloadId`; `Gallery` = `Items` (1 item each) and `Text`). **Every one of the 55 Quote rows is thus accounted for: 54 fragments, 1 whole, 0 non-substring.** (First pass of the scan counted the 5 Gallery rows as "original not text" and did not compare them; a second pass with the same chats and 28 489 rows compared them with the caption, see above.)

Shapes of the fragments (counted, no content; the statistics below that are marked "49" were taken over the text originals only, the five caption fragments are given separately):

- **Distinct shapes: one style entry shape** (`{Quote}`). Among the 44 middle/end fragments three `Plain` key sets, differing only by `CustomPayload` (absent on 2: origin 200) and `UrlPreviewDisabled` (2); the 5 from-the-start fragments all have `CustomPayload` and their other keys were not tallied. `ServerMessage` keys (from five sampled rows): `ClientMessage`, `ForwardedMessages`, `ServerMessageInfo`, `ReadsVersion` and (when set) the reaction keys; `ServerMessageInfo` keys: `From`, `SeqNo`, `Timestamp`, `Version`, `PrevTimestamp`, `LastEditTimestamp` (the 3 edited), `ThreadState` (seen on the origin-200 sample). The `ForwardedMessages` entry has `Payload` (`ChatId`, `PayloadId`, `Text`, `CustomPayload`) and `ServerMessageInfo` (and sometimes `Type`, item 6).
- **Length:** 4 to 208 characters (the five caption fragments are 10, 16, 17, 23 and 61 characters); of the 49: median 20, 38 are 40 characters or fewer (so 42 of 54); one is **208 characters (over 200), from the web client (origin 27, own, CP), stored and returned uncut**, original 784 characters with 9 newlines (the quote itself lies inside one line). Quote length against the original's: 1 % to 70 %, median 13 % (49). 14 are one word, 35 have two or more; 39 contain non-ASCII characters, **none an emoji or other astral character** (49); 10 start or end with a non-alphanumeric character; 3 contain `. ` / `! ` / `? ` (a sentence boundary) (49).
- **Newlines: none of the 55 quotes has a `\n`.** 21 of the 49 text originals do contain one (and 21 are over 200 characters, 3 over 1000); all 5 Gallery captions contain one (1 to 19 newlines; 73 to 1 748 characters); but every quote lies inside **one line** of its original: **no multi-line fragment exists in the history**, so unknown (3) for newlines has no observation here. **No leading or trailing whitespace in any of the 55**, consistent with the web client's `trim` (research-bundle.md); whether the server trims is not shown (the web client trims first).
- **Ambiguity:** each of the 49 text-original quotes occurs **exactly once** in its original (exact and case-insensitive). Of the 5 caption quotes, **one occurs twice** (exact match, 17 characters) in its caption, the other four once: the web client's "highlight every occurrence" had to choose nothing, and a repeated fragment does exist in the real data (the wire carries no offset).
- **Markdown:** the originals are **raw markdown strings** (11 of the 49 text originals contain a mark: `**`, `__`, `~~`, `++`, a backtick, `](` or a line-start `> `; marks in the five captions were not tallied). **3 of the 55 quotes contain a mark** (1 of the 49, 2 of the 5 caption quotes; same mark set as above); **2** of the 49 have a mark character just outside or just inside their edge (not tallied for the captions). All 54 fragments are exact substrings of the raw original (or raw caption), so the web converter's output (marks re-emitted around a selection, research-bundle.md) never differed from the raw substring in this data; but with only a handful of selections that touch or contain a mark this does not test the `**hello**` case (a selection inside a bold span whose marks lie outside it) and **proves nothing about it**: 0.4 must send one.
- The reply's own text is never the original's (0 of 49 text-original fragments quote one's own message with the same text).

Whole-message replies from the web client carry **no `Quote` at all** (1 314 rows; 1 146 of them have a text original, 160 of those longer than 200 characters and 220 with a newline). A reader therefore must show the original's `preview_text` for them, which the app already does (`yandex_backend.rs`).

## Consequences for 0.4, 0.6, 0.7 (decisions stay with them)

1. **0.4 must run.** Gate of tasks.md: fewer than three distinct fragment shapes (one style-entry shape; the `Plain` variants differ only by CP and `UrlPreviewDisabled`) **and** none with a newline (the one over 200 characters exists). Needed observations: a fragment with `\n` (also with a blank line), several over 200 characters (the web client sends them uncut; the 208 is one example), a selection **inside** a bold/italic/code span and one crossing a mark, a selection that occurs twice in the original (one such quote exists in a caption, but the wire cannot tell which occurrence), a plain web reply read both from `history` and from a raw `listen --watch` push (is `[{}]` visible anywhere), the `Type` value of a fragment row.
2. **0.6 stays needed** for unknown (2): every one of the 54 real fragment quotes is an exact substring, so the history cannot say whether the server validates; and for the app-sent forms (whole, trimmed, padded, 250 characters).
3. **For 0.7 / D9:** (a) `is_fragment` ("the quote differs from the first 200 characters of the original") classifies all 54 as fragments and the one app-sent whole reply as whole; no real row is the app's 200-cut, so the rule's old-reply branch is not exercised by the real data. For a Gallery original the "original text" the rule compares with is the **caption** (`Gallery.Text`): 5 of the 54 fragments, so the adapter's text of a gallery original (2.4) must be its caption, not `preview_text`. (b) A fragment that begins at the first character of a short original is a prefix, not a whole quote, **5 of 54**: the rule handles them (quote shorter than `original[..200]`). (c) The wire has **no key for a fragment but `Quote`**, confirmed on 55 rows; nothing else needs a decoder in `wire.rs` (2.3 has no work from this scan). (d) The app's writer sends `[{Quote}]` for every reply while the web client's plain reply leaves **no trace** in the history: whether an app whole-message reply should stop sending `Quote` is still 0.6's question (the web reader shows any `Quote` as a fragment block, research-bundle.md); in the real history the one app-sent row is shown by the app as a whole.
4. **Reading side:** `ForwardedMessageRefs` never arrives in history rows (item 1), so `Relation::Reply.reference` is `None` there and everything keyed on it (the quote's link to the original) must use `original.timestamp`; check that the fragment code does not need the reference.

# Live: replies in forms (i)–(v) and web-client selections (tasks 0.6 and 0.4)

Date 2026-11-28, one live session, branch `ts/live`. Only the private test chat with the admin account was written to (`BT_WRITE_ONLY_CHAT` = that chat). **No names, no guids and no text beyond our own `TSL-…` strings and generated filler words are recorded**; every disposable message was deleted afterwards (checked: `history` shows 0 live rows of ours; the web client shows the 14 web-sent ones as "Deleted 14 messages").

## Method

- **Originals** were created through the app's own composer (release build, VM `bt-vm`), not by replying to existing messages: **A** = 299 characters, 4 lines (line 4 contains `**bold words here**`, line 4 and 5 are filler); **B** = 55 characters, one line with `**bold**`. A second copy of A (A2) was created later for the highlight checks.
- **0.6:** the app account sent replies with `bt-probe send-reply <chat> <text> --reply <micros> --quote <string>`; each reply's own text is `TSL-<form>`. Each was read back with `bt-probe history` (all `FULLY_COMMITTED`, `Meta.Origin` of an app-sent row, no `CustomPayload`).
- **0.4:** the admin account's web client (Orca browser tab, messenger signed in as admin) selected fragments with a **real mouse drag**, opened the context menu with a right click and chose «Цитировать» (the menu offers «Цитировать» and «Скопировать выделенный текст»; no popup appeared on mouse-up in this automation). Raw shapes were read from `bt-probe history` and from `listen --watch` (`BT_LOG=yandex_proto::xiva=trace`); the two agree.
- Tools: `bt-probe` and the app only in the VM; the VM tree, the helper scripts, the listen output and every screenshot were deleted afterwards.

## 0.6 — what the server does with the app-sent forms (unknown (2))

Every reply came back as `ForwardedMessageStyles=[{Quote}]` (one entry, one key) and `ForwardedMessages[0].Type=3`, except the empty one. "Quote sent" and "stored" are lengths in characters.

| Form | Quote sent | Stored | Note |
|---|---|---|---|
| (i) fragment: one word | 4 | 4 | verbatim |
| (i) fragment: three lines | 169 | 169 | `\n` kept |
| (i) 250 characters, an exact substring of A | 250 | 250 | `\n` kept, not cut |
| (ii) not a substring of the original | 42 | 42 | **accepted, not validated against the original** |
| (iii) padded `"   kilo   "` | 10 | 10 | **not trimmed** |
| (iii) `"\nkilo\n"` | 6 | 6 | **not trimmed** |
| (iv) empty `""` (key present, value empty) | `[{"Quote":""}]` | `ForwardedMessageStyles` key **absent** | stored as a plain reply, `Type=1` |
| 1000 characters | 1000 | 1000 | no cut |
| 5000 characters | 5000 | 5000 | no limit hit (not probed higher) |
| (v) whole, uncut, = A | 299 | 299 | equals the original |
| bold fragment `**bold words here**` | 19 | 19 | marks kept |
| partial mark `words here** and filler` | 23 | 23 | unbalanced marks kept |
| the app's default, long original (200-cut) | 200 | 200 | the cut ends with whitespace |
| the app's default, short original B | 55 | 55 | equals the original |
| 10 / 8 / 7 lines, blank lines | 80 / 63 / 55 / 22 | same | `\n` kept |

**Verdict for unknown (2):** the server stores a `Quote` **verbatim**. It does not validate against the original, does not trim, does not cut (up to 5000 characters tried), and keeps newlines; **only an empty `Quote` is dropped** (the whole style list disappears). History rows and push rows carry no `ForwardedMessageRefs` (`refs=None`); the `ForwardedMessages` entry keys are `Payload`, `ServerMessageInfo`, `Type`; `ServerMessage` keys `ClientMessage`, `ForwardedMessages`, `ReadsCount`, `ReadsVersion`, `SeenByPartnerMcs`, `ServerMessageInfo`, `ShowReadsCount`; a push row carries `ClientMessage`, `ForwardedMessages`, `ServerMessageInfo` only; `ServerMessageInfo` keys `From`, `PrevTimestamp`, `SeqNo`, `Timestamp`, `Version`; app-sent `Plain` keys `ChatId`, `ForwardedMessageStyles`, `PayloadId`, `Text`.

## 0.6 — how the web client shows them (display and link)

- Every `Quote` is shown as a quote block with the original author's name as title and a quote icon, **also the whole-message one the app sends** (so a whole-message app reply looks like a fragment reply in the web client) and the 200-cut (shown cut, with the unbalanced `**` visible).
- The quote is rendered as **markdown** (`**bold**` is shown bold; a quote of `**bold words here**` is shown as bold text without the marks). Newlines and blank lines are kept; padding spaces and a leading newline are shown; the 5000-character quote is shown whole.
- **A quote of 7 lines or fewer is shown whole; 8 or more lines are cut after 7 lines and end with `...`** (checked with 8 and 10 lines; 7 is whole).
- The empty quote (key dropped by the server) is a plain one-line reply preview with an ellipsis.
- **Link to the original** (a click on the quote block). **Re-run 2026-11-28 (second live session, branch `ts/live2`)**: a fresh original A (299 characters, the same text) was followed by six filler replies (`TSL-fill1..6`, 299-character whole quotes, about 900 px of chat) and then the forms below, all sent from the app account with `send-reply --quote`. The admin web chat was scrolled to the bottom, so **the original was off-screen (above the six fillers) at every click**; each quote block was clicked once, a screenshot taken about 0.4 s and again about 1.2 s after the click, then the chat returned to the bottom.

| Form (quote) | Jumped to the original | Text highlighted in the original (green, at ≈0.4 s) |
|---|---|---|
| single word `kilo` (control) | **yes** | **yes**, the word |
| three lines (169, exact substring, `\n`) | **yes** | **yes**, the three lines |
| 250 characters, multi-line, starts mid-line (exact substring) | **yes** | **yes**, the whole 250-character span |
| padded `"   kilo   "` (10) | **yes** | **yes**, the word `kilo` only (the padding is ignored) |
| non-substring (42) | **yes** | **no**; only the whole row gets the green background |
| complete marked span `**bold words here**` (19; an exact substring of the raw original, marks included; the rendered text has `bold words here`) | **yes** | **yes**, the bold words `bold words here` (marks ignored) |

  - **Not tested here:** a re-emitted partial span such as `**words**` or `with **bold words**` (the 0.4 web-sent quotes that are **not** substrings of the raw original); the jump and highlight for those stay unknown and must be kept apart from the complete marked span above for D9. The "non-substring" row is a plain unrelated string, not a re-emitted span.
  - The row of the original always gets a green background on the jump (also for the non-substring); the text highlight is **short**: visible at ≈0.4 s, **gone at ≈1.2 s**.
  - **This corrects the first session's table** (and the text above it): there the original was in view and the screenshots were taken ≥ 0.7 s after the click plus screenshot latency, so a highlight that fades within about a second was missed; "not highlighted" for multi-line, padded and bold-marked quotes in that session was a **timing artefact**, not behaviour. In the first session the single-word highlight was still visible at ≈2.4 s; that single observation is not reproduced here (the highlight was gone at ≈1.2 s), so its lifetime is only known to be a second or two. [INFERENCE: the web client looks the quote up in the rendered text of the original after trimming and ignoring markup; a string that is not in the text (non-substring) gets the row highlight only.]

## 0.4 — what the web client sends for selections (D9)

All web-sent rows (history and push) have `CustomPayload` decoding to `{"service": {"serviceName": "WEB"}}`, `ForwardedMessageStyles=[{Quote}]`, `ForwardedMessages[0].Type=3` and **no `ForwardedMessageRefs`**. Selections in A and B:

| Selection | Stored `Quote` | Note |
|---|---|---|
| word pair inside line 2 | 9 characters | substring |
| three lines, from the middle of line 1 to the end of line 3 | 163 | **`\n` kept**, substring |
| from the first word to the end (over 200) | 293 | **uncut**; 289 characters of the original plus 4 `**` the converter re-emitted; `\n` kept; substring of the raw original |
| the whole text of A | 299 | **equal to the raw original** including the `**` marks |
| the whole bold span `bold words here` | `**bold words here**` (19) | marks re-emitted |
| part of the bold span, `words` | `**words**` (9) | **not a substring of the raw original** |
| from outside the bold span into it, `with bold words` | `with **bold words**` (19) | **not a substring** |
| across a line break, `yankee zulu` + `fourth line` | 23 | `\n` kept |
| a repeated word pair that occurs several times in A | 13 | stored once; **the wire has no offset**, the occurrence is not identifiable |
| a selection with spaces around it | trimmed (`alpha`, 5) | **the web client trims before sending** |
| B: `plain message with a bold` | `plain message with a **bold**` (29) | not a substring |
| B: `bold` | `**bold**` (8) | not a substring |
| B whole | 55 | equal to B's raw text |
| plain «Ответить» (no selection) | **no `ForwardedMessageStyles` key**, no `Refs` | `Type=1` |

Findings:

1. **Newlines and blank lines are sent verbatim** inside a `Quote` (unknown (3) for newlines is answered: the web client sends `\n`, the server stores it).
2. **No length cap in the web client** (293 characters over the 200 of the app, 299 whole) and none in the server (see 0.6).
3. **Inside a markup span the web converter re-emits the marks** around the selection (`**words**`), so a web quote can be **a non-substring of the raw original** (unknown (4)): the real history had 0 such rows only because few selections touched a mark. A reader that looks the quote up in the original by exact match fails on those.
4. **A plain web reply is stored and pushed with no style key at all** — `[{}]` (research-bundle.md) is not visible in the push, in `history` or anywhere else; the server normalises it away [INFERENCE]. The same happens to an empty `Quote` from the app (0.6).
5. **A selection that occurs several times** is stored as the bare string; no offset or occurrence index exists on the wire.
6. A whole-text selection yields **a quote equal to the original**, i.e. the web client itself sends the "whole" shape in that case; the quote is therefore indistinguishable from the app's whole-message reply.
7. The push of a web quote carries no `ReadsCount` / `SeenByPartnerMcs` (history rows have them).

## Outcome for D9 and 0.7

- **Server:** stores any `Quote` verbatim; the only thing it changes is dropping an empty one. It cannot be relied on to validate or to tell a fragment from a whole quote.
- **Web client (the reader on the other side):** shows any `Quote` as a markdown fragment block with a 7-line cap; clicking it **jumps to the original for every form tested** (also with the original off-screen), highlights the matching text (multi-line, trimmed, a complete marked span with its marks ignored) for ~1 s, and only the row background for an unrelated string. Re-emitted partial spans (`**words**`, not a raw substring) were **not** tested for jump or highlight.
- **For the app's whole-message reply** (0.7's decision): a `Quote` equal to the original (or its 200-cut) is displayed as a **fragment block** in the web client (confirmed live), and the 200-cut is shown cut with its partial `**`. If the app wants the web client to show a plain reply preview, it must **omit `Quote`** (as the web client does for a plain reply); `Type=3` accompanies any `Quote`, `Type=1` its absence.
- **For the reader in the app** (is_fragment / original lookup): a quote can be a non-substring of the original (marks re-emitted), can contain `\n`, can equal the original exactly, can be a 200-cut, and can occur more than once; none of that needs a validity check on the server side.
- Live sessions: 0.6 and 0.4 ran in the first session (`ts/live`); the link check was repeated in a second (`ts/live2`) with the original off-screen. Both slots are released; every disposable message of both sessions was deleted.

# Live: hand check of the app in the VM (task 4.2)

Run `ts/live42` (agent TsLive42): release build of `origin/main` at `9a2567e`; app in `bt-vm`, `BT_WRITE_ONLY_CHAT` = the private admin↔app chat, admin side = the web client. Input was synthesised with CGEvents (`osascript` JXA) in the VM; clipboard via `pbpaste`. Disposable messages: A (325 chars, 4 lines, `**bold words here**` on line 2), B, F1 (30 lines), plus replies R1, Q1, Q2, Q3 from the app and C, W1, W2, W3 from the admin web client. Everything is booleans and shapes; no names, no text beyond `TSL42-…` tags. Screenshots were deleted at the end (none kept).

## Text selection

| Check | Result |
| --- | --- |
| Drag inside one message | highlights the range; Cmd+C gives the bare substring (30 chars, a substring of A) — true |
| Double click | selects the word — true |
| Triple click | selects the paragraph (a soft-wrapped line 1 whole, line 3 exactly) — true |
| Shift+click | extends a non-empty selection and keeps the anchor (274 chars, 2 newlines, a substring of A) — true |
| Escape | clears; Cmd+C afterwards leaves the clipboard unchanged — true |
| Cmd+A, Cmd+C (timeline focus) | 4 visible-message blocks, each `Name, DD.MM.YYYY HH:MM` header, blank-line separators — true |
| Cmd+A, Cmd+C (composer focus) | copies the composer text — true |
| Drag across A→B→C→F1 with autoscroll | list scrolled while the pointer was below it, stopped after release; copy = 4 blocks with headers, first starts mid-A, last ends mid-F1 — true |
| Press in the bubble padding left of the text | starts no selection (menu then has no «Цитировать») — observation, not a defect |

## Quotes sent from the app (read back with `bt-probe history`)

| Message | How | `ForwardedMessageStyles` | `Quote` | `Type` | Notes |
| --- | --- | --- | --- | --- | --- |
| R1 | «Ответить» (whole) | absent (`styles_key` false) | — | 1 | `orig_len` 325; plain keys `ChatId, PayloadId, Text` |
| Q1 | fragment `kilo` of A via «Цитировать» | present, one entry, key `Quote` only | 4 chars, no newline, substring of A | 3 | plain keys add `ForwardedMessageStyles` |
| Q3 | drag from `alpha` to the end of A, «Цитировать» | present, key `Quote` only | **317 chars sent whole, uncut** (> 200), with `\n` and `**`, a substring of A | 3 | a fragment longer than 200 is not cut — true |
| Q2 | whole text of A selected (copy confirmed 325 chars = A), «Цитировать» | absent | — | 1 | the bar is the plain reply bar (author only, no «Цитата ·»); a whole selection degrades to a whole-message reply (D9) — true |

- «Цитировать» is present only when a selection exists; with none the menu is Ответить / Скопировать текст / Выбрать / Редактировать / Удалить. With a selection the menu is Цитировать / Ответить / Скопировать выделенное / Выбрать / Редактировать / Удалить; «Скопировать выделенное» copies the fragment exactly.
- Quote bar «Цитата · {author}», 2 lines, ellipsis for the long fragment; the selection is cleared and the composer focused. **Escape cancels the quote bar and the whole-reply bar and keeps the draft** — true (bar gone, draft text intact on screen); that nothing was sent is [INFERENCE] (no history read between the Escape and the later deletions; the timeline showed no new bubble).
- The sidebar draft preview shows the quote text (and for a whole reply the original's text) as «Черновик: …» — observation, same for both forms.
- Admin web client: R1 and Q2 = one-line preview with no quote icon; Q1, Q3 = quote block with the quote icon and the fragment (Q3 with all four lines). Clicking the Q1 quote block jumped to A with the matching text `kilo` highlighted (green); clicking the R1 preview jumped to A too — true.
- In the app: R1 and Q2 show as a one-line preview, Q1 a fragment block, Q3 a block clamped to 3 lines with «…» — true.

## Edits (menu «Редактировать»)

- R1 edited: `styles_key` still false, `Type` 1, `edited` true, `orig_len` 325 — the whole reply stays without a quote — true.
- Q3 edited: `Quote` **identical byte for byte** before and after (317 chars, `\n` and `**` included), `Type` 3, `edited` true — true. (Q1 was not edited; Q3 is the harder case.)

## The web client's quotes seen in the app

| Message | Selection in the web client | `Quote` on the wire | Shown in the app |
| --- | --- | --- | --- |
| W1 | `words` inside the bold span of A line 2 | `**words**` (9 chars, not a substring of A) | block with the raw `**words**`, marks not rendered — true |
| W2 | four lines of F1 (selection began mid-line: `-F1 filler line 22` … line 25) | 90 chars, 3 `\n`, substring of F1 | 3-line clamp with «…», newlines kept — true |
| W3 | A from `alpha` to the end | **317 chars**, 3 `\n`, `**bold words here**` raw, a substring of A (equal to the app's Q3) | block clamped to 3 lines with «…» — true |

W2 was taken from F1, not A: the web scroll helper did not reach A for that selection; the shape (newlines, a substring of an app message) is what was asked. The jump/highlight of a re-emitted `**words**` quote in the web client was not checked (limit; unchanged from 0.4).

## Message mode

- Cmd+click on a bubble enters the mode: the bar «Выбрано: 1», «Скопировать», «Удалить», «×» — true. **Harness gotcha:** CGEvents carrying only the Cmd flag leave the app with Cmd stuck, so later clicks became Cmd+clicks and entered the mode by accident; real modifier key events (keycode 55 for Cmd, 56 for Shift) around the click fixed it. This is a test-harness effect, not an app defect.
- A plain click toggles (a foreign message: «Выбрано: 2»); **«Удалить» is disabled as soon as a foreign message is marked** — true. Shift+click marks the range from the anchor (4 messages, count 4) — true.
- «Скопировать» with 4 marked messages: 4 blocks, each with the header regex `^.+, \d\d\.\d\d\.\d{4} \d\d:\d\d$` and one line of text (the quote text is not copied) — true; the mode stays after copying.
- Cmd+A in the mode marks all eligible messages (11 with the foreign ones, 7 after the admin deleted its four; deleted-placeholders are not marked); «Скопировать» then gave 11 blocks, none missing — true.
- Escape leaves the mode; **a draft typed before the mode was intact** after entering and leaving it (composer text unchanged, sidebar «Черновик» unchanged) — true.
- The menu «Выбрать» enters the mode with that message marked (count 1) — true.
- Deletion: with the 7 own messages marked «Удалить» opens «Удалить 7 сообщений?» (text: deleted for all participants); confirmed; the history read back showed no live `TSL42` row — true. The admin deleted C, W1, W2, W3 in the web client (each «Удалить сообщение?» → OK); the app showed them as «Сообщение удалено» live — true.

## Closing step: unread number

- After the tests, fresh start of the app: the chat row showed **3** unread (the server counter; deleted admin messages do not lower it).
- One disposable message `TSL42-U1` sent from the app in that chat, deleted through «Удалить» of the message menu, app restarted: **0** (no badge) — true. So an own message sent from the app clears the server counter (the app's own `seen` was not involved) [INFERENCE for the mechanism].

## Limits

- No voice message in the chat (not tested). RTL text, ligatures, combining characters, emoji clusters and Retina (2×) were not tested; the screen is 1440×900 at 1:1.
- A mouse-down on a bubble's padding does not select (observation, not specified).
- Quote jump/highlight of `**words**` in the web client not tested.
- Notification banners covered the top-right corner during the run (clicks avoided that region).
- Cleanup: the VM dir `~/bt/src-TsLive42`, `~/bt/ts42` and all screenshots deleted; the app stopped. No live `TSL42` message remained on either side (history shows none; the web client shows only deleted-placeholders).
