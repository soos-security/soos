# Walkthrough 377 — Fixed-length Web Push bodies

- **Date**: 2026-12-12
- **Issue**: GitHub #602 "[RPSH-01] Push metadata discloses alert details and the PC identity to the push
  operator" (security review 2026-11-10, tracking #477) — **Branch**: `fix/push-metadata-minimization-slice`
- **Owner decisions**: no section for #602 in the decisions of 2026-12-10; decided under the owner's standing
  instruction (the fix the issue recommends, then the safest remaining option).
- **ADR**: 2026-12-12 "Fixed-Length Web Push Bodies"
- **Matrix criteria**: PMP1–PMP4

## 1. Finding

A notification is encrypted end to end (RFC 8291), but `webpush::encrypt` built one record of
`plaintext ‖ 0x02` without padding, so the body was always the plaintext plus 103 bytes. In the default
`detailed` preview mode the plaintext contains labels and enums of different lengths ("sudo, root" against
"lock screen, your account") and the decimal counts. A push operator could therefore tell, from the size alone,
which kind of failed-password attempt happened and roughly how many. The documentation said the operator sees
"only its size, time and the PC's public address".

## 2. Change

- `crates/web-crypto/src/lib.rs`: `PADDED_RECORD_PLAINTEXT_BYTES` (1025 = the 1024-byte plaintext bound plus the
  delimiter) and `PUSH_ENCRYPTED_BODY_BYTES` (1127 = 86-byte header + 1025 + 16-byte tag), with compile-time
  checks against `PUSH_RECORD_SIZE` and `soos_push_protocol::MAX_PUSH_BODY_BYTES`. `soos-remote` re-exports both.
- `crates/web-crypto/src/webpush.rs`: a private `seal` builds `plaintext ‖ 0x02` and zero-fills it up to a
  requested length (RFC 8188 section 2) before AES-128-GCM. `encrypt` (the only production path, used by
  `crates/remote/src/push.rs`) seals to `PADDED_RECORD_PLAINTEXT_BYTES`; `encrypt_with` keeps sealing without
  padding, because the RFC 8291 Appendix A known answer pins its exact 144-byte body.
- `Docs/REMOTE_COMPANION.md`: section 2d now lists what the push operator does see (time, the fixed size, the
  `Topic` of the message kind, urgency, TTL, the VAPID `sub` and key, the address) and how to keep the host name
  out of the VAPID JWT (`vapid_subject = "mailto:..."`); the residual list says the same.
- `Docs/WEB_CRYPTO_CRATE.md`: the two constants, the padded `encrypt` and the two new tests.

## 3. Tests (written first, red before the change)

| Row | Test | What it proves |
|---|---|---|
| PMP1 | `webpush_tests::test_pmp1_encrypt_pads_every_body_to_one_length` | plaintexts of 0 to 1024 bytes all give 1127-byte bodies that decrypt exactly; 1025 bytes is still refused |
| PMP2 | `webpush_tests::test_pmp2_padding_is_rfc8188_zero_padding_after_the_delimiter` | same header and ciphertext prefix as the unpadded RFC primitive; both decrypt |
| PMP3 | `it::push_padding_tests::test_pmp3_every_push_payload_encrypts_to_one_body_length` | the issue's regression test: every alert (both preview modes, every source, account, kind, counts 1 and 999), back-online, activity and test payload gives one body length |
| PMP4 | `remote_push_contract::test_pmp4_bodies_are_padded_and_the_push_metadata_is_documented` | no other production caller of `encrypt_with`; `encrypt` pads; the documentation lists the real metadata |

No existing test assertion changed. The RFC known answer (RMC63) and the bound test still pass because the
maximum plaintext already filled the padded record.

## 4. What remains of #602

- **Topic per message kind.** The `Topic` header still names the kind (`soosalerts`, `soosonline`,
  `soosactivity`, `soostest`). Other fixed values would not help (the source is public); the follow-up is an
  opaque per-install value per kind, for example derived from the VAPID key, which keeps the collapse of pending
  messages per kind.
- **VAPID `sub` default.** Kept as `https://<rp_id>`: a generic default risks Apple's `403 BadJwtToken` and a
  silent loss of iPhone notifications. The documentation tells the owner how to replace it.

## 5. Commands

```sh
cargo test --locked -p soos-web-crypto --all-features
cargo test --locked -p soos-remote --all-features --test it -- push_padding_tests:: push_tests:: push_server_tests::
cargo test --locked -p soos-invariants --all-features
```
