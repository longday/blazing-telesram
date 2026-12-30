# Own status checks, 2026-12-25

## Gate S

`28e7558`: macOS release and all-target builds, formatting and Windows x86_64 MSVC `cargo xwin check` passed. Desktop: 1,187 passed on macOS, 1,184 passed and one ignored on Linux. Two engine tests counted the new status read as an unrelated event. Two Linux tests exceeded their single deadline for 300 SQLite updates. The combined S/P gate below includes the fixes: wait for both initial snapshots before asserting a quiet stream and check each successive live update. S and P ship together rather than publishing the failing intermediate test suite.

## Gate P

`5ce21ab`: macOS and Linux workspace builds and tests passed. macOS: 1,199 + 396 + 9 + 367 + 189 + 32 + 39 passed. Linux arm64: 1,196 + 396 + 12 + 367 + 189 + 32 + 39 passed, one ignored. Formatting, Windows x86_64 MSVC check and Clippy passed (nine baseline warnings). `e8d80e1`: 27 own-status tests passed on Linux including the fifth saved choice at 850 × 560.

The read set stayed at the current baseline of ten, not the earlier nine: `get_media_messages` already exists. `get_buckets` is a read, `set_bucket` is not. Five client message variants, two manage methods, no added lint allowances. The guarded probe also passed all macOS protocol tests (373 + 190 + 33 + 39); no live bucket write was made.

Strict validation passes for this change. `openspec validate --all --strict` has one unrelated failure in `restructure-chat-info-panel` (long requirement, 33/34 passed).

## Gate E

2026-12-30, macOS VM: build, formatting and `cargo test --workspace` passed, 2,638 tests. Clippy gave the baseline warnings only, none in the new code. `SET_BUCKET_METHODS` is exactly `["set_bucket"]`; its two variants name `chat_mutings` (sound, from `restructure-chat-info-panel`) and `custom_user_statuses`. The read and manage sets were not touched by this unit. Not run: Linux and the Windows cross-check.

Reviewed in four rounds; every finding was fixed except one, kept as a known limitation: an account whose registry has no `custom_user_statuses` record cannot save its first status from the app. The save is refused with a reason, because what the server does with a write to a missing record was never observed.

## Final

`main` had not moved since the unit's base (`41ce075`), so the run of Gate E is the run of the merged code. `openspec validate --all --strict` passes.
