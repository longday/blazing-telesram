# Common chats — registry read (0.4)

2026-12-28, macOS VM, `bt-probe common-chats` from `016143d`. Separate runtime with the signed-in session, writes restricted to a nonexistent chat. A throwaway Rust test invoked the probe binary for each subject, then was removed. The subjects were chosen inside the guest: a member of a loaded group, a colleague with a private chat whose reply was empty, and the account. No identifiers or raw replies were saved.

| Subject | Answer | Rows | Parsed | Groups | Channels | Private | Unknown |
|---|---|---:|---:|---:|---:|---:|---:|
| Shared group | yes | 23 | 23 | 23 | 0 | 0 | 0 |
| Empty result | yes | 0 | 0 | 0 | 0 | 0 | 0 |
| Account | yes | 0 | 0 | 0 | 0 | 0 | 0 |

`data` had only `chats` (array). Among the inspected fields all 23 rows had string `chat_id`, string `name` and numeric `members_count`; 14 had string `avatar_id`. The request had only `common_with`. Neither a limit nor a cursor, total or page flag was observed. This does not establish an unlimited server response. `synthetic-common-chats.json` is a reduced synthetic reconstruction of these observed fields, not a raw capture.

## Amendments

Go. D4 and the requirement count returned groups, not a presumed total. No artificial limit or «+». Preserve order, skip non-group namespaces, fall back to initials without an avatar. No request for the account or a deleted person. Treat a failed read like an empty section, not a failed card.

## R-app (3.3, 2026-12-28)

Guarded macOS release with a fresh cache. On `34f7868`, opening two different cards showed last seen and a common-group count on each; two registry reads for two openings. Selecting a loaded group closed the card. On the combined `409c8a5` build, the same selection closed the card and a history read followed. Scrolling the other card reached Media and Important below the groups without moving the header or footer. No account writes observed. Empty replies and inactive rows were checked in GPUI tests, not inferred from a screenshot.
