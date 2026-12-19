//! Member lookup in a MediaPipe `.task` bundle: a ZIP archive whose members are stored
//! uncompressed. Only the central directory and the local header of the requested member are
//! read; compressed, encrypted, duplicated or out-of-range members are refused.

use crate::error::ConvertError;
use crate::{MAX_BUNDLE_BYTES, MAX_BUNDLE_MEMBERS};

const EOCD_SIGNATURE: u32 = 0x0605_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const EOCD_LEN: usize = 22;
const CENTRAL_LEN: usize = 46;
const LOCAL_LEN: usize = 30;
const MAX_COMMENT: usize = 0xFFFF;
const METHOD_STORED: u16 = 0;
const FLAG_ENCRYPTED: u16 = 0x0001;

fn bad(detail: &'static str) -> ConvertError {
    ConvertError::Bundle(detail)
}

fn u16_at(buf: &[u8], pos: usize) -> Result<u16, ConvertError> {
    let end = pos.checked_add(2).ok_or(bad("offset overflow"))?;
    let bytes = buf
        .get(pos..end)
        .and_then(|b| b.try_into().ok())
        .ok_or(bad("truncated archive"))?;
    Ok(u16::from_le_bytes(bytes))
}

fn u32_at(buf: &[u8], pos: usize) -> Result<u32, ConvertError> {
    let end = pos.checked_add(4).ok_or(bad("offset overflow"))?;
    let bytes = buf
        .get(pos..end)
        .and_then(|b| b.try_into().ok())
        .ok_or(bad("truncated archive"))?;
    Ok(u32::from_le_bytes(bytes))
}

fn at(base: usize, delta: usize) -> Result<usize, ConvertError> {
    base.checked_add(delta).ok_or(bad("offset overflow"))
}

/// Finds the end-of-central-directory record, scanning back over at most one archive comment.
fn find_eocd(bundle: &[u8]) -> Result<usize, ConvertError> {
    let last = bundle
        .len()
        .checked_sub(EOCD_LEN)
        .ok_or(bad("shorter than an end record"))?;
    let first = last.saturating_sub(MAX_COMMENT);
    let mut pos = last;
    loop {
        if u32_at(bundle, pos)? == EOCD_SIGNATURE {
            return Ok(pos);
        }
        if pos == first {
            return Err(bad("no end-of-central-directory record"));
        }
        pos = pos.saturating_sub(1);
    }
}

/// Returns the bytes of the stored member `name` of a `.task` bundle.
///
/// # Errors
/// [`ConvertError::Bounds`] for a bundle larger than [`MAX_BUNDLE_BYTES`] or with more than
/// [`MAX_BUNDLE_MEMBERS`] entries; [`ConvertError::Bundle`] for a malformed archive, a missing or
/// duplicated member, a compressed or encrypted member, or a member outside the archive.
pub fn bundle_member<'a>(bundle: &'a [u8], name: &str) -> Result<&'a [u8], ConvertError> {
    if bundle.len() > MAX_BUNDLE_BYTES {
        return Err(ConvertError::Bounds("bundle larger than MAX_BUNDLE_BYTES"));
    }
    let eocd = find_eocd(bundle)?;
    if u16_at(bundle, at(eocd, 4)?)? != 0 || u16_at(bundle, at(eocd, 6)?)? != 0 {
        return Err(bad("multi-disk archives are not supported"));
    }
    let entries = usize::from(u16_at(bundle, at(eocd, 10)?)?);
    if entries > MAX_BUNDLE_MEMBERS {
        return Err(ConvertError::Bounds("more members than MAX_BUNDLE_MEMBERS"));
    }
    let mut pos = u32_at(bundle, at(eocd, 16)?)? as usize;
    let mut found: Option<&'a [u8]> = None;
    for _ in 0..entries {
        if u32_at(bundle, pos)? != CENTRAL_SIGNATURE {
            return Err(bad("bad central directory entry"));
        }
        let flags = u16_at(bundle, at(pos, 8)?)?;
        let method = u16_at(bundle, at(pos, 10)?)?;
        let compressed = u32_at(bundle, at(pos, 20)?)? as usize;
        let size = u32_at(bundle, at(pos, 24)?)? as usize;
        let name_len = usize::from(u16_at(bundle, at(pos, 28)?)?);
        let extra_len = usize::from(u16_at(bundle, at(pos, 30)?)?);
        let comment_len = usize::from(u16_at(bundle, at(pos, 32)?)?);
        let local = u32_at(bundle, at(pos, 42)?)? as usize;
        let name_start = at(pos, CENTRAL_LEN)?;
        let name_end = at(name_start, name_len)?;
        let entry_name = bundle
            .get(name_start..name_end)
            .ok_or(bad("truncated member name"))?;
        if entry_name == name.as_bytes() {
            if found.is_some() {
                return Err(bad("member appears twice"));
            }
            if flags & FLAG_ENCRYPTED != 0 {
                return Err(bad("encrypted member"));
            }
            if method != METHOD_STORED || compressed != size {
                return Err(bad("member is not stored uncompressed"));
            }
            if u32_at(bundle, local)? != LOCAL_SIGNATURE {
                return Err(bad("bad local header"));
            }
            let local_name = usize::from(u16_at(bundle, at(local, 26)?)?);
            let local_extra = usize::from(u16_at(bundle, at(local, 28)?)?);
            let data = at(at(at(local, LOCAL_LEN)?, local_name)?, local_extra)?;
            let data_end = at(data, size)?;
            if data_end > eocd {
                return Err(bad("member data overlaps the central directory"));
            }
            found = Some(
                bundle
                    .get(data..data_end)
                    .ok_or(bad("member outside the archive"))?,
            );
        }
        pos = at(at(name_end, extra_len)?, comment_len)?;
    }
    found.ok_or(bad("member not found"))
}
