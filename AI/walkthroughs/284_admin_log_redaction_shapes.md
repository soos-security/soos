# Walkthrough 284 — Broader `soos-admin logs` Redaction and Control-Character Filtering

- **Date**: 2026-12-03
- **Issue**: GitHub #496 `ADMN-02` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/admin-log-redaction`

## 1. Context & Objectives

`soos-admin logs` presents a redacted view, but its filter missed compound keys
(`access_token=`, `client_secret=`), JSON-quoted keys (`"password":"x"`), every `Bearer` after
the first, `Authorization: Basic`, and base64 secrets (keys, push `auth`/`p256dh`), and it
wrote control characters straight to the terminal.

## 2. Changes (`crates/admin-cli`)

- `redact.rs`: `COMPOUND_SECRET_KEYS` (`access_token`, `refresh_token`, `auth_token`,
  `id_token`, `api_token`, `client_secret`, `api_key`, `apikey`, `private_key`, `credential`,
  `cookie`); the delimiter scan skips one closing quote of a quoted key; `redact_auth_scheme`
  redacts every `Bearer <token>` and, on lines mentioning `authorization`, every
  `Basic <credential>`; `redact_long_base64` redacts runs of at least 40 base64/base64url
  characters mixing upper case, lower case and digits (`/` excluded, so paths, UUIDs and hex
  digests are kept); `sanitize_log_line` replaces C0/C1 controls and bidi overrides with `?`.
- `logs.rs`: both output paths (file and journal) write through `sanitize_log_line`.
- The `_` key boundary rule is unchanged (contract #229: `ébypass=` stays intact), and
  `Authorization: Bearer [REDACTED]` keeps its scheme word (contract #229).

## 3. Tests

`crates/admin-cli/tests/redact_shapes_tests.rs`: compound keys, JSON-quoted keys, every Bearer
token, Basic credentials, base64url and base64 keys are redacted; paths, UUIDs and ordinary
`key=value` daemon lines are kept; control characters are neutralized; both output paths use
the sanitizer.

## 4. Limits

E-mail logins, IP addresses and host names are still shown: they are diagnostic context,
not credentials. Redaction stays a defence in depth; the daemon logs no secret by design.
