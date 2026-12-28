# Proposal

## Why

The user showed the official web client's card of a colleague, «Пользователь» (2026-11-30), and asked that what the app lacks be described in tasks. The app's card (`user_card.rs`, capability `user-card`) shows the avatar, the name, four lines (position, department, e-mail, nickname) and the buttons «Копировать ID», «Написать», «Закрыть». Compared with the web client (gap table `restructure-chat-info-panel/research.md` R1, rows 11-23) it lacks:

- **presence**: the online dot and «В сети» (#43); the spec forbids it today (`user-card` «What the card never shows»);
- **«Звонок» and «Видео»** (#48, an issue with no change): nothing exists, and it is not known what a desktop client could do (R2.5);
- **«Ещё»**: the web client's overflow menu, which holds report, block, clear history and hide chat, all of them writes (R2.2);
- the rows **«Медиа, файлы и ссылки»** and **«Важные сообщения»** of the person's chat (the lists are `add-chat-content-lists`);
- **«Общие чаты N»** with the list (#44);
- a card that **scrolls** and has a title, and the web's wording **«Подразделение»** where the app says «Отдел».

This change describes all of it, with the research first wherever the wire is unknown. **Calls and video are in scope**: not the media stack in this change, but the research that decides what can be built and the follow-up change it gates (unit K).

## What Changes

- **Unit A: the card's layout and wording** (read-only, no new request): a title «Пользователь», a body that scrolls, the label «Подразделение». The row of action tiles is introduced by the first follow-up that adds a second working action (design D2).
- **Unit R: presence** (gated by research and a live read): the dot on the avatar and the line «В сети» / last-seen text, only when the server says so, for the card on screen (#43).
- **Unit G: «Общие чаты N»** (gated by a live read): the group chats the account shares with the person, as the server lists them; a row opens that chat (#44).
- **Unit C: rows «Медиа, файлы и ссылки» and «Важные сообщения»** of the person's private chat: close the card, open that chat and show the view in its panel (uses `add-chat-content-lists`).
- **Unit K: calls, video and «Ещё»: research and decision only.** Static research of the protocol and the web client's media stack (what starting a call does on the wire, what a desktop client needs), a reads-only live observation of the call events the account receives, and a decision record. Only if the record says go are follow-up changes proposed: `add-calls-from-card` (first slice per #48: call events in the timeline and handing the meeting to the browser; **no** microphone or camera code without its own design) and one change per «Ещё» item the user wants. **No code of unit K ships in this change**, and the card shows no «Звонок», «Видео» or «Ещё» tile until a follow-up implements one (rule 2).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `user-card`: «What the card shows» (labels named), «What the card never shows» (presence moves out of the list), requirements added: «Card layout», «Presence», «Common chats», «Content rows».

## Impact

- Unit A: `crates/desktop/src/user_card.rs`, `desktop.rs` (the card's scroll container, if it needs one), `tests.rs`. The label change touches the tests that read «Отдел».
- Unit R: `crates/yandex-proto` (a per-person presence subscribe form that `SubscribeChat` cannot express, `presence.rs` and its module line in `lib.rs`; **`wire.rs` `decode_push` and `xiva.rs`**, because the heartbeat of another person arrives as a push that today is classed `Ignored` and dropped; `client.rs`, `bin/bt-probe.rs`, fixtures, `README.md`); `crates/chat-core` (`backend.rs` `LiveEvent`, `client.rs`, `model.rs`: a presence state in the card's details); `crates/desktop` (`yandex_backend.rs`: the adapter's exhaustive push match; `store.rs`, `user_card.rs`, `desktop.rs`, `tests.rs`: card and an end-to-end heartbeat test). `heartbeat` stays a forbidden **request**: the client only reads other people's.
- Unit G: `yandex-proto` (`get_chats_info` with `common_with` on `ALLOWED_METHODS` on purpose, with its exact-list test; `common_chats.rs` and its module line in `lib.rs`), then the same chain as unit R without the push.
- Unit C: `user_card.rs`, `desktop.rs`, `info_panel.rs` (a way to open the panel at a given `InfoView`), `tests.rs`.
- Unit K: only `research-calls.md`, `research-more.md` and the proposals it creates.
- **File overlaps:** `user_card.rs` is held by no open claim at the time of writing; `desktop.rs`, `info_panel.rs`, `tests.rs`, `store.rs`, the chat-core files are held or edited by the sibling changes and the MENU unit C: tasks «Precondition» and «Order». This proposal does not edit `DEPENDENCIES.md`: the Integrator adds the section when it is merged.

## Non-goals

- **A WebRTC stack, capture of the microphone or camera, screen sharing, a call window**, in this change. They are decided by unit K and, if wanted, built by a later change.
- Report, block, clear-history or hide-chat implementations (unit K lists them and decides what to propose).
- Editing the person's data, adding them to contacts, the card for a bot's commands, several employments (#42), opening the card from more places (#41).
- The person's status text writing (#65) and own-status display (#65).
- Presence in the chat list or the header (only the card; #43's other places stay with #43).

## Follow-ups

- `add-calls-from-card` and the per-item «Ещё» changes, only after unit K's decision.
- #41, #42, #65.

## Decisions

1. **Calls and video are researched here, built elsewhere.** Why: the signalling is a few registry and socket calls, but the media is WebRTC with the vendor's client library (R2.5) and this repository has no media stack or device permission handling; a promise to build it from a static read would be a guess. The research is cheap and reads only; its decision record is what makes the follow-up change possible. The first slice, if approved, is the one #48 already names.
2. **«Ещё» is a menu of writes, so it is research and per-item changes.** Why: report, block, clear history and hide each change the account's state, some irreversibly; each needs its own request, confirmation and live check, like the writes in `restructure-chat-info-panel`. A menu with no item is not drawn.
3. **Presence only from the server, only while the card is open.** Why: #43's rule (a wrong «в сети» is worse than none) and `user-card`'s privacy requirement (memory only, forgotten with the card).
4. **«Подразделение» replaces «Отдел».** Why: the web client's word for the same field; one reads the card against the other. The archived design chose «Отдел» without a reason recorded beyond brevity (O2).
5. **The person's media and importance rows open the private chat's panel instead of drawing a second list in the card.** Why: one implementation of each list (`add-chat-content-lists`), and the card stays small. Cost: the card closes when a row is used. A person without a private chat in the loaded list has no row: there is no chat to read (O3).
6. **Tiles appear only for working features.** «Написать» stays the existing button until a second working action exists; the change that adds it draws the tile row (design D2). Why: no one-tile row, no disabled tile, no restyle without a reason (rule 2).

## Open Questions

- **O1** Calls: is the link hand-off (open the meeting in the browser) acceptable as the first slice, or must calls be in-app (default: hand-off, in-app only if unit K says it is feasible and the user wants it)?
- **O2** Rename «Отдел» to «Подразделение» (default yes)?
- **O3** Should the card's media and importance rows exist for a person with no private chat (they would show nothing)? Default: no.
- **O4 decided (0.5):** show the dot and «В сети» or locally formatted last seen from the server heartbeat. No custom status. Hidden presence, gender and explicit offline pushes remain unconfirmed.
- **O5** The «Чат» label (the web client's) instead of «Написать» (default: keep «Написать», the spec's word).
- **O6** Which «Ещё» items, if any, does the user want built (report / block / clear history / hide)? Default: none until asked.
