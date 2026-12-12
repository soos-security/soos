//! An in-memory CTAP2 security key behind the [`HidDevice`] seam: it reassembles the reports
//! the transport writes, answers `CTAPHID_INIT`, `CTAPHID_CBOR` (getInfo, clientPIN with the
//! PIN/UV auth protocols 1 and 2, makeCredential, getAssertion) and counts `CTAPHID_CANCEL`.
//! Scripts make it misbehave: keepalives, silence, raw reports, a foreign INIT answer first.

use std::collections::VecDeque;
use std::time::Instant;

use ciborium::value::{Integer, Value};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use sha2::{Digest, Sha256};
use soos_hwkey::{rp_id_hash, FLAG_AT, FLAG_ED, FLAG_UP, FLAG_UV, RP_ID};
use soos_hwkey_adapter::ctaphid::{
    encode_message, BROADCAST_CID, CMD_CANCEL, CMD_CBOR, CMD_INIT, CMD_KEEPALIVE,
    KEEPALIVE_UP_NEEDED, REPORT_LEN,
};
use soos_hwkey_adapter::pin_protocol::{authenticate, PlatformKey};
use soos_hwkey_adapter::transport::HidDevice;
use soos_hwkey_adapter::AuthenticatorError;

pub const FAKE_CID: u32 = 0x0a0b_0c0d;
pub const FAKE_PIN: &str = "482913";

fn int(v: i64) -> Value {
    Value::Integer(Integer::from(v))
}

fn text(v: &str) -> Value {
    Value::Text(v.to_owned())
}

fn get(map: &[(Value, Value)], key: i64) -> Option<&Value> {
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

fn bytes_of(v: Option<&Value>) -> Vec<u8> {
    match v {
        Some(Value::Bytes(b)) => b.clone(),
        _ => Vec::new(),
    }
}

fn int_of(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Integer(i)) => i64::try_from(*i).ok(),
        _ => None,
    }
}

fn cbor(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::ser::into_writer(value, &mut out).unwrap();
    out
}

fn cose_point(point: &[u8], alg: i64) -> Value {
    Value::Map(vec![
        (int(1), int(2)),
        (int(3), int(alg)),
        (int(-1), int(1)),
        (int(-2), Value::Bytes(point[1..33].to_vec())),
        (int(-3), Value::Bytes(point[33..65].to_vec())),
    ])
}

/// The software CTAP2 key.
pub struct SoftCtap {
    pub signing: SigningKey,
    pub credential_id: Vec<u8>,
    pub pin: String,
    pub pin_set: bool,
    pub retries: u8,
    pub protocols: Vec<u8>,
    pub agreement: PlatformKey,
    pub token: [u8; 32],
    pub token_protocol: Option<u8>,
    pub counter: u32,
    pub touch: bool,
    pub cred_protect_ext: bool,
    pub enrolled: bool,
    pub made: usize,
}

impl SoftCtap {
    pub fn new(seed: u8) -> Self {
        Self {
            signing: SigningKey::from_slice(&[seed; 32]).unwrap(),
            credential_id: vec![seed; 48],
            pin: FAKE_PIN.to_owned(),
            pin_set: true,
            retries: 8,
            protocols: vec![2, 1],
            agreement: PlatformKey::from_bytes(&[seed.wrapping_add(1); 32]).unwrap(),
            token: [0x5a; 32],
            token_protocol: None,
            counter: 0,
            touch: true,
            cred_protect_ext: true,
            enrolled: true,
            made: 0,
        }
    }

    pub fn public_key(&self) -> Vec<u8> {
        self.signing
            .verifying_key()
            .to_sec1_point(false)
            .as_bytes()
            .to_vec()
    }

    fn status(code: u8) -> Vec<u8> {
        vec![code]
    }

    fn ok(body: &Value) -> Vec<u8> {
        let mut out = vec![0];
        out.extend(cbor(body));
        out
    }

    /// `status || body` of one CTAP2 command.
    pub fn handle(&mut self, request: &[u8]) -> Vec<u8> {
        let Some((&cmd, body)) = request.split_first() else {
            return Self::status(0x01);
        };
        let map = if body.is_empty() {
            Vec::new()
        } else {
            match ciborium::de::from_reader::<Value, _>(body) {
                Ok(Value::Map(map)) => map,
                _ => return Self::status(0x12),
            }
        };
        match cmd {
            0x04 => self.get_info(),
            0x06 => self.client_pin(&map),
            0x01 => self.make_credential(&map),
            0x02 => self.get_assertion(&map),
            _ => Self::status(0x01),
        }
    }

    fn get_info(&self) -> Vec<u8> {
        let mut extensions = Vec::new();
        if self.cred_protect_ext {
            extensions.push(text("credProtect"));
        }
        Self::ok(&Value::Map(vec![
            (
                int(1),
                Value::Array(vec![text("FIDO_2_0"), text("FIDO_2_1")]),
            ),
            (int(2), Value::Array(extensions)),
            (int(3), Value::Bytes(vec![0; 16])),
            (
                int(4),
                Value::Map(vec![
                    (text("clientPin"), Value::Bool(self.pin_set)),
                    (text("pinUvAuthToken"), Value::Bool(true)),
                ]),
            ),
            (
                int(6),
                Value::Array(self.protocols.iter().map(|p| int(i64::from(*p))).collect()),
            ),
        ]))
    }

    fn client_pin(&mut self, map: &[(Value, Value)]) -> Vec<u8> {
        let protocol = u8::try_from(int_of(get(map, 1)).unwrap_or(0)).unwrap_or(0);
        if !self.protocols.contains(&protocol) {
            return Self::status(0x02);
        }
        match int_of(get(map, 2)) {
            Some(2) => Self::ok(&Value::Map(vec![(
                int(1),
                cose_point(&self.agreement.public_sec1(), -25),
            )])),
            Some(5 | 9) => {
                if self.retries == 0 {
                    return Self::status(0x32);
                }
                let Some(Value::Map(cose)) = get(map, 3) else {
                    return Self::status(0x14);
                };
                let mut point = vec![4];
                point.extend(bytes_of(get(cose, -2)));
                point.extend(bytes_of(get(cose, -3)));
                let shared = self.agreement.agree(protocol, &point).unwrap();
                let pin_hash_enc = bytes_of(get(map, 6));
                let decrypted = shared.decrypt(&pin_hash_enc).unwrap();
                let expected = &Sha256::digest(self.pin.as_bytes())[..16];
                if decrypted.as_slice() != expected {
                    self.retries -= 1;
                    return Self::status(if self.retries == 0 { 0x32 } else { 0x31 });
                }
                self.retries = 8;
                self.token_protocol = Some(protocol);
                let token = shared.encrypt(&[7; 16], &self.token).unwrap();
                Self::ok(&Value::Map(vec![(int(2), Value::Bytes(token))]))
            }
            _ => Self::status(0x02),
        }
    }

    fn check_pin_param(
        &self,
        map: &[(Value, Value)],
        cdh: &[u8],
        param_key: i64,
    ) -> Result<bool, u8> {
        let param = bytes_of(get(map, param_key));
        if param.is_empty() {
            return Ok(false);
        }
        let protocol = u8::try_from(int_of(get(map, param_key + 1)).unwrap_or(0)).unwrap_or(0);
        if self.token_protocol != Some(protocol) {
            return Err(0x33);
        }
        let expected = authenticate(protocol, &self.token, cdh).unwrap();
        if expected.as_bytes() != param.as_slice() {
            return Err(0x33);
        }
        Ok(true)
    }

    fn make_credential(&mut self, map: &[(Value, Value)]) -> Vec<u8> {
        let cdh = bytes_of(get(map, 1));
        let rp_ok =
            matches!(get(map, 2), Some(Value::Map(rp)) if get_text(rp, "id") == Some(&text(RP_ID)));
        if !rp_ok {
            return Self::status(0x01);
        }
        match self.check_pin_param(map, &cdh, 8) {
            Ok(true) => {}
            Ok(false) => return Self::status(0x36),
            Err(code) => return Self::status(code),
        }
        if !self.touch {
            return Self::status(0x2f);
        }
        let cred_protect = matches!(get(map, 6), Some(Value::Map(ext)) if int_of(get_text(ext, "credProtect")) == Some(2));
        let mut flags = FLAG_UP | FLAG_UV | FLAG_AT;
        if cred_protect {
            flags |= FLAG_ED;
        }
        let mut auth_data = rp_id_hash().to_vec();
        auth_data.push(flags);
        auth_data.extend_from_slice(&self.counter.to_be_bytes());
        auth_data.extend_from_slice(&[0; 16]);
        auth_data.extend_from_slice(&(self.credential_id.len() as u16).to_be_bytes());
        auth_data.extend_from_slice(&self.credential_id);
        auth_data.extend(cbor(&cose_point(&self.public_key(), -7)));
        if cred_protect {
            auth_data.extend(cbor(&Value::Map(vec![(text("credProtect"), int(2))])));
        }
        self.enrolled = true;
        self.made += 1;
        Self::ok(&Value::Map(vec![
            (int(1), text("none")),
            (int(2), Value::Bytes(auth_data)),
            (int(3), Value::Map(vec![])),
        ]))
    }

    fn get_assertion(&mut self, map: &[(Value, Value)]) -> Vec<u8> {
        if get(map, 1) != Some(&text(RP_ID)) {
            return Self::status(0x2e);
        }
        let cdh = bytes_of(get(map, 2));
        let allowed = matches!(get(map, 3), Some(Value::Array(list)) if list.iter().any(|e| matches!(e, Value::Map(m) if bytes_of(get_text(m, "id")) == self.credential_id)));
        if !allowed || !self.enrolled {
            return Self::status(0x2e);
        }
        let up = !matches!(get(map, 5), Some(Value::Map(o)) if get_text(o, "up") == Some(&Value::Bool(false)));
        let uv = match self.check_pin_param(map, &cdh, 6) {
            Ok(uv) => uv,
            Err(code) => return Self::status(code),
        };
        if up && !self.touch {
            return Self::status(0x2f);
        }
        let mut flags = 0;
        if up {
            flags |= FLAG_UP;
        }
        if uv {
            flags |= FLAG_UV;
        }
        self.counter += 1;
        let mut auth_data = rp_id_hash().to_vec();
        auth_data.push(flags);
        auth_data.extend_from_slice(&self.counter.to_be_bytes());
        let mut message = auth_data.clone();
        message.extend_from_slice(&cdh);
        let signature: Signature = self.signing.sign(&message);
        Self::ok(&Value::Map(vec![
            (
                int(1),
                Value::Map(vec![
                    (text("id"), Value::Bytes(self.credential_id.clone())),
                    (text("type"), text("public-key")),
                ]),
            ),
            (int(2), Value::Bytes(auth_data)),
            (int(3), Value::Bytes(signature.to_der().as_bytes().to_vec())),
        ]))
    }
}

/// How the fake HID device answers.
#[derive(Default)]
pub struct Script {
    /// Answer INIT for another nonce first.
    pub foreign_init_first: bool,
    /// The channel id the INIT answer allocates (default [`FAKE_CID`]).
    pub init_cid: Option<u32>,
    /// Bytes of the INIT answer (default 17).
    pub init_len: Option<usize>,
    /// Ignore INIT entirely.
    pub mute_init: bool,
    /// Keepalives (UPNEEDED) before every CBOR answer.
    pub keepalives: usize,
    /// Answer CBOR requests with keepalives only.
    pub silent: bool,
    /// Raw report lists answering the next CBOR requests instead of the key.
    pub raw: VecDeque<Vec<[u8; REPORT_LEN]>>,
    /// Interleave a report of another channel before every answer.
    pub foreign_channel_noise: bool,
    /// The key disappears when it receives a CBOR request.
    pub remove_on_cbor: bool,
}

/// The fake device.
pub struct FakeHid {
    pub key: SoftCtap,
    pub script: Script,
    outbox: VecDeque<[u8; REPORT_LEN]>,
    incoming: Option<(u32, u8, usize, Vec<u8>)>,
    pub cancels: usize,
    pub removed: bool,
    pub requests: Vec<u8>,
}

impl FakeHid {
    pub fn new(key: SoftCtap) -> Self {
        Self {
            key,
            script: Script::default(),
            outbox: VecDeque::new(),
            incoming: None,
            cancels: 0,
            removed: false,
            requests: Vec::new(),
        }
    }

    fn queue(&mut self, cid: u32, cmd: u8, payload: &[u8]) {
        self.outbox
            .extend(encode_message(cid, cmd, payload).unwrap());
    }

    fn on_message(&mut self, cid: u32, cmd: u8, payload: Vec<u8>) {
        match cmd {
            CMD_INIT if cid == BROADCAST_CID => {
                if self.script.mute_init {
                    return;
                }
                if self.script.foreign_init_first {
                    let mut other = vec![0xee; 8];
                    other.extend_from_slice(&0x1111_1111u32.to_be_bytes());
                    other.extend_from_slice(&[2, 1, 0, 0, 5]);
                    self.queue(BROADCAST_CID, CMD_INIT, &other);
                }
                let mut answer = payload[..8].to_vec();
                answer.extend_from_slice(&self.script.init_cid.unwrap_or(FAKE_CID).to_be_bytes());
                answer.extend_from_slice(&[2, 1, 0, 0, 5]);
                answer.truncate(self.script.init_len.unwrap_or(17));
                self.queue(BROADCAST_CID, CMD_INIT, &answer);
            }
            CMD_CANCEL => self.cancels += 1,
            CMD_CBOR => {
                self.requests.push(payload.first().copied().unwrap_or(0));
                if self.script.remove_on_cbor {
                    self.removed = true;
                    return;
                }
                if self.script.foreign_channel_noise {
                    self.queue(0x7777_7777, CMD_CBOR, &[0, 0xa0]);
                }
                for _ in 0..self.script.keepalives {
                    self.queue(cid, CMD_KEEPALIVE, &[KEEPALIVE_UP_NEEDED]);
                }
                if self.script.silent {
                    for _ in 0..3 {
                        self.queue(cid, CMD_KEEPALIVE, &[KEEPALIVE_UP_NEEDED]);
                    }
                    return;
                }
                if let Some(raw) = self.script.raw.pop_front() {
                    self.outbox.extend(raw);
                    return;
                }
                let answer = self.key.handle(&payload);
                self.queue(cid, CMD_CBOR, &answer);
            }
            _ => {}
        }
    }
}

impl HidDevice for FakeHid {
    fn write_report(
        &mut self,
        report: &[u8; REPORT_LEN],
        deadline: Instant,
    ) -> Result<(), AuthenticatorError> {
        if self.removed {
            return Err(AuthenticatorError::DeviceRemoved);
        }
        if Instant::now() >= deadline {
            return Err(AuthenticatorError::Timeout);
        }
        let cid = u32::from_be_bytes(report[..4].try_into().unwrap());
        if report[4] & 0x80 != 0 {
            let len = usize::from(u16::from_be_bytes([report[5], report[6]]));
            let take = len.min(REPORT_LEN - 7);
            self.incoming = Some((cid, report[4] & 0x7f, len, report[7..7 + take].to_vec()));
        } else if let Some((_, _, len, data)) = self.incoming.as_mut() {
            let take = (*len - data.len()).min(REPORT_LEN - 5);
            data.extend_from_slice(&report[5..5 + take]);
        }
        if let Some((cid, cmd, len, data)) = self.incoming.take() {
            if data.len() >= len {
                self.on_message(cid, cmd, data);
            } else {
                self.incoming = Some((cid, cmd, len, data));
            }
        }
        Ok(())
    }

    fn read_report(
        &mut self,
        deadline: Instant,
    ) -> Result<Option<[u8; REPORT_LEN]>, AuthenticatorError> {
        if self.removed {
            return Err(AuthenticatorError::DeviceRemoved);
        }
        if let Some(report) = self.outbox.pop_front() {
            return Ok(Some(report));
        }
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        Ok(None)
    }
}

/// A `&mut FakeHid` is a device too, so a test keeps the fake after the transport is done.
impl HidDevice for &mut FakeHid {
    fn write_report(
        &mut self,
        report: &[u8; REPORT_LEN],
        deadline: Instant,
    ) -> Result<(), AuthenticatorError> {
        (**self).write_report(report, deadline)
    }

    fn read_report(
        &mut self,
        deadline: Instant,
    ) -> Result<Option<[u8; REPORT_LEN]>, AuthenticatorError> {
        (**self).read_report(deadline)
    }
}
