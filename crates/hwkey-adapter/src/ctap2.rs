//! CTAP2 command encoding and response decoding (CTAP 2.1 §6), pure and bounded.
//!
//! Only what soos needs: `authenticatorGetInfo`, `authenticatorMakeCredential` (ES256,
//! `credProtect`), `authenticatorGetAssertion` and the `authenticatorClientPIN` subcommands of
//! the PIN/UV auth protocols 1 and 2. The CBOR is the workspace's `ciborium` (already reviewed
//! under `deny.toml`): requests are built in CTAP2 canonical order (keys sorted, definite
//! lengths, shortest integers), responses are read with a recursion limit from a message that
//! CTAPHID already bounds to [`crate::ctaphid::MAX_MESSAGE_LEN`] bytes. Every malformed answer
//! is [`AuthenticatorError::Protocol`]; nothing here carries or prints a value.

use ciborium::value::{Integer, Value};
use soos_hwkey::{rp_id_hash, CredentialId, PublicKey, FLAG_AT, FLAG_ED, FLAG_UP, FLAG_UV, RP_ID};

use crate::authenticator::{AuthenticatorError, PinUvAuthParam};

/// `authenticatorMakeCredential`.
pub const CMD_MAKE_CREDENTIAL: u8 = 0x01;
/// `authenticatorGetAssertion`.
pub const CMD_GET_ASSERTION: u8 = 0x02;
/// `authenticatorGetInfo`.
pub const CMD_GET_INFO: u8 = 0x04;
/// `authenticatorClientPIN`.
pub const CMD_CLIENT_PIN: u8 = 0x06;

/// `clientPIN` subcommand `getPinRetries`.
pub const PIN_GET_RETRIES: u8 = 0x01;
/// `clientPIN` subcommand `getKeyAgreement`.
pub const PIN_GET_KEY_AGREEMENT: u8 = 0x02;
/// `clientPIN` subcommand `getPinToken` (CTAP 2.0).
pub const PIN_GET_PIN_TOKEN: u8 = 0x05;
/// `clientPIN` subcommand `getPinUvAuthTokenUsingPinWithPermissions` (CTAP 2.1).
pub const PIN_GET_TOKEN_WITH_PERMISSIONS: u8 = 0x09;
/// Token permission `mc` (makeCredential).
pub const PERMISSION_MAKE_CREDENTIAL: u8 = 0x01;
/// Token permission `ga` (getAssertion).
pub const PERMISSION_GET_ASSERTION: u8 = 0x02;

/// COSE algorithm ES256.
pub const COSE_ES256: i64 = -7;
/// COSE algorithm `ECDH-ES+HKDF-256` of the PIN key agreement.
pub const COSE_ECDH_ES_HKDF_256: i64 = -25;
/// `credProtect` level 2: `userVerificationOptionalWithCredentialIDList`.
pub const CRED_PROTECT_LEVEL: u8 = 2;
/// Recursion limit of the response decoder (CTAP2 answers nest at most 4 deep).
pub const MAX_CBOR_DEPTH: usize = 16;

/// The `rp.name` soos sends at enrolment.
const RP_NAME: &str = "soos";
/// The `pubKeyCredParams.type`.
const PUBLIC_KEY_TYPE: &str = "public-key";

fn int(value: i64) -> Value {
    Value::Integer(Integer::from(value))
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn bytes(value: &[u8]) -> Value {
    Value::Bytes(value.to_vec())
}

/// `CMD || CBOR(map)`.
fn command(cmd: u8, map: Vec<(Value, Value)>) -> Result<Vec<u8>, AuthenticatorError> {
    let mut out = vec![cmd];
    ciborium::ser::into_writer(&Value::Map(map), &mut out)
        .map_err(|_| AuthenticatorError::Protocol)?;
    Ok(out)
}

/// Splits a CTAP2 response into its status and body; a non-zero status is mapped.
///
/// # Errors
/// [`AuthenticatorError::from_ctap_status`] of the status, or [`AuthenticatorError::Protocol`]
/// for an empty response.
pub fn split_status(response: &[u8]) -> Result<&[u8], AuthenticatorError> {
    let (&status, body) = response.split_first().ok_or(AuthenticatorError::Protocol)?;
    if status != 0 {
        return Err(AuthenticatorError::from_ctap_status(status));
    }
    Ok(body)
}

/// Decodes one CBOR item from `input` with the recursion limit; returns it and the rest.
fn decode_item(input: &[u8]) -> Result<(Value, &[u8]), AuthenticatorError> {
    let mut rest = input;
    let value: Value = ciborium::de::from_reader_with_recursion_limit(&mut rest, MAX_CBOR_DEPTH)
        .map_err(|_| AuthenticatorError::Protocol)?;
    Ok((value, rest))
}

/// Decodes a response body that must be exactly one CBOR map.
fn decode_map(body: &[u8]) -> Result<Vec<(Value, Value)>, AuthenticatorError> {
    let (value, rest) = decode_item(body)?;
    if !rest.is_empty() {
        return Err(AuthenticatorError::Protocol);
    }
    match value {
        Value::Map(map) => Ok(map),
        _ => Err(AuthenticatorError::Protocol),
    }
}

fn get_int(map: &[(Value, Value)], key: i64) -> Option<&Value> {
    map.iter().find_map(|(k, v)| match k {
        Value::Integer(i) if i128::from(*i) == i128::from(key) => Some(v),
        _ => None,
    })
}

fn get_text<'a>(map: &'a [(Value, Value)], key: &str) -> Option<&'a Value> {
    map.iter().find_map(|(k, v)| match k {
        Value::Text(t) if t == key => Some(v),
        _ => None,
    })
}

fn as_bytes(value: Option<&Value>) -> Result<&[u8], AuthenticatorError> {
    match value {
        Some(Value::Bytes(b)) => Ok(b),
        _ => Err(AuthenticatorError::Protocol),
    }
}

fn as_i64(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Integer(i)) => i64::try_from(*i).ok(),
        _ => None,
    }
}

fn as_map(value: Option<&Value>) -> Option<&[(Value, Value)]> {
    match value {
        Some(Value::Map(m)) => Some(m),
        _ => None,
    }
}

/// What `authenticatorGetInfo` told about the key (only the fields soos uses).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthenticatorInfo {
    /// `options.clientPin`: `Some(true)` when a PIN is set, `Some(false)` when supported but
    /// not set, `None` when the key has no PIN support.
    pub client_pin: Option<bool>,
    /// `options.pinUvAuthToken` (CTAP 2.1 token with permissions).
    pub pin_uv_auth_token: bool,
    /// `extensions` lists `credProtect`.
    pub cred_protect: bool,
    /// `pinUvAuthProtocols`, in the key's order of preference.
    pub pin_protocols: Vec<u8>,
}

impl AuthenticatorInfo {
    /// The PIN/UV auth protocol soos uses with this key: 2 when offered, else 1, else none.
    #[must_use]
    pub fn pin_protocol(&self) -> Option<u8> {
        if self.pin_protocols.contains(&2) {
            Some(2)
        } else if self.pin_protocols.contains(&1) || self.client_pin.is_some() {
            // CTAP 2.0 keys may omit the list: protocol 1 is implied by clientPin.
            Some(1)
        } else {
            None
        }
    }
}

/// `authenticatorGetInfo` request (no parameters).
#[must_use]
pub fn encode_get_info() -> Vec<u8> {
    vec![CMD_GET_INFO]
}

/// Decodes the body of an `authenticatorGetInfo` answer.
///
/// # Errors
/// [`AuthenticatorError::Protocol`].
pub fn decode_get_info(body: &[u8]) -> Result<AuthenticatorInfo, AuthenticatorError> {
    let map = decode_map(body)?;
    let mut info = AuthenticatorInfo::default();
    if let Some(Value::Array(extensions)) = get_int(&map, 2) {
        info.cred_protect = extensions
            .iter()
            .any(|e| matches!(e, Value::Text(t) if t == "credProtect"));
    }
    if let Some(options) = as_map(get_int(&map, 4)) {
        info.client_pin = match get_text(options, "clientPin") {
            Some(Value::Bool(set)) => Some(*set),
            _ => None,
        };
        info.pin_uv_auth_token =
            matches!(get_text(options, "pinUvAuthToken"), Some(Value::Bool(true)));
    }
    if let Some(Value::Array(protocols)) = get_int(&map, 6) {
        info.pin_protocols = protocols
            .iter()
            .filter_map(|p| as_i64(Some(p)))
            .filter_map(|p| u8::try_from(p).ok())
            .take(8)
            .collect();
    }
    Ok(info)
}

/// One `authenticatorMakeCredential` of soos: rp `pam://soos`, ES256 only, `credProtect` 2,
/// not resident, user verification through the PIN token.
#[derive(Clone, Copy)]
pub struct MakeCredentialRequest<'a> {
    /// The enrolment challenge.
    pub client_data_hash: [u8; 32],
    /// The WebAuthn user handle (the random key id; never the account name).
    pub user_id: &'a [u8],
    /// The account name.
    pub user_name: &'a str,
    /// The PIN holder's parameter (required: soos enrols only with the PIN).
    pub pin_uv_auth: &'a PinUvAuthParam,
}

impl std::fmt::Debug for MakeCredentialRequest<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MakeCredentialRequest(<redacted>)")
    }
}

/// Encodes an `authenticatorMakeCredential` command.
///
/// # Errors
/// [`AuthenticatorError::Protocol`] on an encoder failure.
pub fn encode_make_credential(
    request: &MakeCredentialRequest<'_>,
) -> Result<Vec<u8>, AuthenticatorError> {
    let pin = request.pin_uv_auth;
    command(
        CMD_MAKE_CREDENTIAL,
        vec![
            (int(1), bytes(&request.client_data_hash)),
            (
                int(2),
                Value::Map(vec![
                    (text("id"), text(RP_ID)),
                    (text("name"), text(RP_NAME)),
                ]),
            ),
            (
                int(3),
                Value::Map(vec![
                    (text("id"), bytes(request.user_id)),
                    (text("name"), text(request.user_name)),
                    (text("displayName"), text(request.user_name)),
                ]),
            ),
            (
                int(4),
                Value::Array(vec![Value::Map(vec![
                    (text("alg"), int(COSE_ES256)),
                    (text("type"), text(PUBLIC_KEY_TYPE)),
                ])]),
            ),
            (
                int(6),
                Value::Map(vec![(
                    text("credProtect"),
                    int(i64::from(CRED_PROTECT_LEVEL)),
                )]),
            ),
            (int(7), Value::Map(vec![(text("rk"), Value::Bool(false))])),
            (int(8), bytes(pin.as_bytes())),
            (int(9), int(i64::from(pin.protocol()))),
        ],
    )
}

/// A credential the key created; redacted in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct MadeCredential {
    /// The credential id.
    pub credential_id: CredentialId,
    /// The ES256 public key.
    pub public_key: PublicKey,
    /// The signature counter at creation.
    pub sign_count: u32,
    /// The authenticator data flags.
    pub flags: u8,
    /// The `credProtect` level the key reported, if any.
    pub cred_protect: Option<u8>,
}

impl std::fmt::Debug for MadeCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MadeCredential")
            .field("flags", &self.flags)
            .field("cred_protect", &self.cred_protect)
            .finish_non_exhaustive()
    }
}

/// Fixed-size head of attested `authenticatorData`: rpIdHash, flags, counter, AAGUID, length.
const ATTESTED_HEAD_LEN: usize = 32 + 1 + 4 + 16 + 2;

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], AuthenticatorError> {
    if input.len() < n {
        return Err(AuthenticatorError::Protocol);
    }
    let (head, rest) = input.split_at(n);
    *input = rest;
    Ok(head)
}

/// Parses a COSE_Key `{1: 2, 3: alg, -1: 1, -2: x, -3: y}` (EC2, P-256) into SEC1 bytes.
///
/// # Errors
/// [`AuthenticatorError::Protocol`].
pub fn cose_p256_to_sec1(map: &[(Value, Value)], alg: i64) -> Result<[u8; 65], AuthenticatorError> {
    let ok = as_i64(get_int(map, 1)) == Some(2)
        && as_i64(get_int(map, 3)) == Some(alg)
        && as_i64(get_int(map, -1)) == Some(1);
    if !ok {
        return Err(AuthenticatorError::Protocol);
    }
    let x: &[u8; 32] = as_bytes(get_int(map, -2))?
        .try_into()
        .map_err(|_| AuthenticatorError::Protocol)?;
    let y: &[u8; 32] = as_bytes(get_int(map, -3))?
        .try_into()
        .map_err(|_| AuthenticatorError::Protocol)?;
    let mut point = [0u8; 65];
    let (tag, coords) = point.split_at_mut(1);
    tag.copy_from_slice(&[0x04]);
    let (px, py) = coords.split_at_mut(32);
    px.copy_from_slice(x);
    py.copy_from_slice(y);
    Ok(point)
}

/// Encodes a SEC1 uncompressed P-256 point as the platform COSE_Key of the PIN key agreement.
///
/// # Errors
/// [`AuthenticatorError::Protocol`] when `point` is not 65 bytes `0x04 || x || y`.
pub fn sec1_to_cose_key_agreement(point: &[u8]) -> Result<Value, AuthenticatorError> {
    let (tag, coords) = point.split_first().ok_or(AuthenticatorError::Protocol)?;
    if *tag != 0x04 || coords.len() != 64 {
        return Err(AuthenticatorError::Protocol);
    }
    let (x, y) = coords.split_at(32);
    Ok(Value::Map(vec![
        (int(1), int(2)),
        (int(3), int(COSE_ECDH_ES_HKDF_256)),
        (int(-1), int(1)),
        (int(-2), bytes(x)),
        (int(-3), bytes(y)),
    ]))
}

/// Decodes the body of an `authenticatorMakeCredential` answer: checks the soos `rpIdHash`
/// and the attested data, extracts the ES256 key, the credential id and the `credProtect`
/// output. The attestation statement is not verified (the owner enrols a key they hold, as
/// root, on a terminal; ADR 2026-12-12 "Physical Security Key Transport and Enrolment").
///
/// # Errors
/// [`AuthenticatorError::Protocol`].
pub fn decode_make_credential(body: &[u8]) -> Result<MadeCredential, AuthenticatorError> {
    let map = decode_map(body)?;
    let mut data = as_bytes(get_int(&map, 2))?;
    if data.len() < ATTESTED_HEAD_LEN {
        return Err(AuthenticatorError::Protocol);
    }
    let hash = take(&mut data, 32)?;
    if hash != rp_id_hash() {
        return Err(AuthenticatorError::Protocol);
    }
    let flags = *take(&mut data, 1)?
        .first()
        .ok_or(AuthenticatorError::Protocol)?;
    let counter: [u8; 4] = take(&mut data, 4)?
        .try_into()
        .map_err(|_| AuthenticatorError::Protocol)?;
    if flags & FLAG_AT == 0 {
        return Err(AuthenticatorError::Protocol);
    }
    let _aaguid = take(&mut data, 16)?;
    let len_bytes: [u8; 2] = take(&mut data, 2)?
        .try_into()
        .map_err(|_| AuthenticatorError::Protocol)?;
    let id = take(&mut data, usize::from(u16::from_be_bytes(len_bytes)))?;
    let credential_id = CredentialId::new(id).map_err(|_| AuthenticatorError::Protocol)?;
    let (cose, rest) = decode_item(data)?;
    let Value::Map(cose) = cose else {
        return Err(AuthenticatorError::Protocol);
    };
    let point = cose_p256_to_sec1(&cose, COSE_ES256)?;
    let public_key = PublicKey::from_sec1(&point).map_err(|_| AuthenticatorError::Protocol)?;
    let cred_protect = if flags & FLAG_ED != 0 {
        let (extensions, tail) = decode_item(rest)?;
        if !tail.is_empty() {
            return Err(AuthenticatorError::Protocol);
        }
        let Value::Map(extensions) = extensions else {
            return Err(AuthenticatorError::Protocol);
        };
        as_i64(get_text(&extensions, "credProtect")).and_then(|v| u8::try_from(v).ok())
    } else {
        if !rest.is_empty() {
            return Err(AuthenticatorError::Protocol);
        }
        None
    };
    Ok(MadeCredential {
        credential_id,
        public_key,
        sign_count: u32::from_be_bytes(counter),
        flags,
        cred_protect,
    })
}

impl MadeCredential {
    /// Whether the key confirmed the touch (UP) and the PIN (UV) and applied `credProtect` 2.
    #[must_use]
    pub fn meets_enrolment_policy(&self) -> bool {
        self.flags & FLAG_UP != 0
            && self.flags & FLAG_UV != 0
            && self.cred_protect == Some(CRED_PROTECT_LEVEL)
    }
}

/// Encodes an `authenticatorGetAssertion` command (`up` as requested, never `uv`: user
/// verification goes through the PIN token).
///
/// # Errors
/// [`AuthenticatorError::Protocol`] on an empty allow list or an encoder failure.
pub fn encode_get_assertion(
    request: &crate::authenticator::AssertionRequest<'_>,
) -> Result<Vec<u8>, AuthenticatorError> {
    if request.allow_list.is_empty() {
        return Err(AuthenticatorError::Protocol);
    }
    let allow = request
        .allow_list
        .iter()
        .map(|id| {
            Value::Map(vec![
                (text("id"), bytes(id)),
                (text("type"), text(PUBLIC_KEY_TYPE)),
            ])
        })
        .collect();
    let mut map = vec![
        (int(1), text(request.rp_id)),
        (int(2), bytes(&request.client_data_hash)),
        (int(3), Value::Array(allow)),
        (
            int(5),
            Value::Map(vec![(text("up"), Value::Bool(request.user_presence))]),
        ),
    ];
    if let Some(pin) = request.pin_uv_auth {
        map.push((int(6), bytes(pin.as_bytes())));
        map.push((int(7), int(i64::from(pin.protocol()))));
    }
    command(CMD_GET_ASSERTION, map)
}

/// Decodes the body of an `authenticatorGetAssertion` answer. When the key omits the
/// credential (allowed for a one-entry allow list), the only allowed id is used.
///
/// # Errors
/// [`AuthenticatorError::Protocol`].
pub fn decode_get_assertion(
    body: &[u8],
    allow_list: &[&[u8]],
) -> Result<crate::authenticator::RawAssertion, AuthenticatorError> {
    let map = decode_map(body)?;
    let credential_id = match as_map(get_int(&map, 1)) {
        Some(credential) => as_bytes(get_text(credential, "id"))?.to_vec(),
        None => match allow_list {
            [only] => only.to_vec(),
            _ => return Err(AuthenticatorError::Protocol),
        },
    };
    if !allow_list.contains(&credential_id.as_slice()) {
        return Err(AuthenticatorError::Protocol);
    }
    let authenticator_data = as_bytes(get_int(&map, 2))?.to_vec();
    let signature = as_bytes(get_int(&map, 3))?.to_vec();
    Ok(crate::authenticator::RawAssertion {
        credential_id,
        authenticator_data,
        signature,
    })
}

/// Encodes `clientPIN.getKeyAgreement`.
///
/// # Errors
/// [`AuthenticatorError::Protocol`] on an encoder failure.
pub fn encode_get_key_agreement(protocol: u8) -> Result<Vec<u8>, AuthenticatorError> {
    command(
        CMD_CLIENT_PIN,
        vec![
            (int(1), int(i64::from(protocol))),
            (int(2), int(i64::from(PIN_GET_KEY_AGREEMENT))),
        ],
    )
}

/// Encodes `clientPIN.getPinRetries` (spends no retry).
///
/// # Errors
/// [`AuthenticatorError::Protocol`] on an encoder failure.
pub fn encode_get_pin_retries(protocol: u8) -> Result<Vec<u8>, AuthenticatorError> {
    command(
        CMD_CLIENT_PIN,
        vec![
            (int(1), int(i64::from(protocol))),
            (int(2), int(i64::from(PIN_GET_RETRIES))),
        ],
    )
}

/// Decodes the `pinRetries` (key `0x03`, `0..=255`) of a `getPinRetries` answer.
///
/// # Errors
/// [`AuthenticatorError::Protocol`] when it is missing, out of range or not an integer.
pub fn decode_pin_retries(body: &[u8]) -> Result<u8, AuthenticatorError> {
    let map = decode_map(body)?;
    as_i64(get_int(&map, 3))
        .and_then(|retries| u8::try_from(retries).ok())
        .ok_or(AuthenticatorError::Protocol)
}

/// Decodes the key's key-agreement public key (SEC1 uncompressed).
///
/// # Errors
/// [`AuthenticatorError::Protocol`].
pub fn decode_key_agreement(body: &[u8]) -> Result<[u8; 65], AuthenticatorError> {
    let map = decode_map(body)?;
    let cose = as_map(get_int(&map, 1)).ok_or(AuthenticatorError::Protocol)?;
    cose_p256_to_sec1(cose, COSE_ECDH_ES_HKDF_256)
}

/// Encodes the PIN token request: `getPinUvAuthTokenUsingPinWithPermissions` when the key
/// supports it (scoped to `permissions` and the soos rp id), else `getPinToken`.
///
/// # Errors
/// [`AuthenticatorError::Protocol`].
pub fn encode_get_pin_token(
    protocol: u8,
    platform_key: &[u8],
    pin_hash_enc: &[u8],
    permissions: Option<u8>,
) -> Result<Vec<u8>, AuthenticatorError> {
    let key = sec1_to_cose_key_agreement(platform_key)?;
    let sub = if permissions.is_some() {
        PIN_GET_TOKEN_WITH_PERMISSIONS
    } else {
        PIN_GET_PIN_TOKEN
    };
    let mut map = vec![
        (int(1), int(i64::from(protocol))),
        (int(2), int(i64::from(sub))),
        (int(3), key),
        (int(6), bytes(pin_hash_enc)),
    ];
    if let Some(permissions) = permissions {
        map.push((int(9), int(i64::from(permissions))));
        map.push((int(0x0a), text(RP_ID)));
    }
    command(CMD_CLIENT_PIN, map)
}

/// Decodes the encrypted PIN token.
///
/// # Errors
/// [`AuthenticatorError::Protocol`].
pub fn decode_pin_token(body: &[u8]) -> Result<Vec<u8>, AuthenticatorError> {
    let map = decode_map(body)?;
    let token = as_bytes(get_int(&map, 2))?;
    if token.is_empty() || token.len() > 64 {
        return Err(AuthenticatorError::Protocol);
    }
    Ok(token.to_vec())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "unit test")]

    use super::*;

    #[test]
    fn requests_use_canonical_cbor() {
        // getKeyAgreement for protocol 2: {1: 2, 2: 2}.
        assert_eq!(
            encode_get_key_agreement(2).unwrap(),
            [CMD_CLIENT_PIN, 0xa2, 0x01, 0x02, 0x02, 0x02]
        );
        assert_eq!(encode_get_info(), [CMD_GET_INFO]);
    }
}
