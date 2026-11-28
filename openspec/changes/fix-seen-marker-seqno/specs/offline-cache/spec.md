# Spec Delta

## ADDED Requirements

### Requirement: Cached messages keep their sequence number
A cached message SHALL keep the sequence number the server gave it, so that a read report for a cached message can name it without a request. Cache entries written before sequence numbers were kept SHALL load as messages without one; they SHALL NOT be dropped, rewritten or reported as read until a copy with the number arrives.

#### Scenario: Sequence number survives a restart
- **GIVEN** a chat whose history was loaded from the server
- **WHEN** the client is restarted offline and the chat is opened
- **THEN** each server-confirmed cached message still has its sequence number

#### Scenario: Cache written before sequence numbers were kept
- **GIVEN** a cache written before sequence numbers were kept
- **WHEN** the client starts
- **THEN** its messages load and show as before, without a sequence number, and none is lost
