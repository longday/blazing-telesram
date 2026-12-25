# Own status checks, 2026-12-25

## Gate S

`28e7558`: macOS release and all-target builds, formatting and Windows x86_64 MSVC `cargo xwin check` passed. Desktop: 1,187 passed on macOS, 1,184 passed and one ignored on Linux. Two engine tests counted the new status read as an unrelated event. Two Linux tests exceeded their single deadline for 300 SQLite updates. The combined S/P gate below includes the fixes: wait for both initial snapshots before asserting a quiet stream and check each successive live update. S and P ship together rather than publishing the failing intermediate test suite.

## Gate P

`5ce21ab`: macOS and Linux workspace builds and tests passed. macOS: 1,199 + 396 + 9 + 367 + 189 + 32 + 39 passed. Linux arm64: 1,196 + 396 + 12 + 367 + 189 + 32 + 39 passed, one ignored. Formatting, Windows x86_64 MSVC check and Clippy passed (nine baseline warnings). `e8d80e1`: 27 own-status tests passed on Linux including the fifth saved choice at 850 × 560.

The read set stayed at the current baseline of ten, not the earlier nine: `get_media_messages` already exists. `get_buckets` is a read, `set_bucket` is not. Five client message variants, two manage methods, no added lint allowances. The guarded probe also passed all macOS protocol tests (373 + 190 + 33 + 39); no live bucket write was made.

Strict validation passes for this change. `openspec validate --all --strict` has one unrelated failure in `restructure-chat-info-panel` (long requirement, 33/34 passed).
