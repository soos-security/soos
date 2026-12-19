//! Minimal bounds-checked flatbuffer reader: tables through their vtables, scalar fields,
//! offsets to tables, strings and vectors. Every read is checked against the buffer; a bad
//! offset is an error, never a panic.

use crate::error::ConvertError;

fn bad(detail: &'static str) -> ConvertError {
    ConvertError::Flatbuffer(detail)
}

fn add(a: usize, b: usize) -> Result<usize, ConvertError> {
    a.checked_add(b).ok_or(bad("offset overflow"))
}

fn bytes<const N: usize>(buf: &[u8], pos: usize) -> Result<[u8; N], ConvertError> {
    let end = add(pos, N)?;
    let slice = buf
        .get(pos..end)
        .ok_or(bad("read past the end of the buffer"))?;
    let mut out = [0u8; N];
    out.copy_from_slice(slice);
    Ok(out)
}

pub(crate) fn u16_at(buf: &[u8], pos: usize) -> Result<u16, ConvertError> {
    Ok(u16::from_le_bytes(bytes::<2>(buf, pos)?))
}

pub(crate) fn u32_at(buf: &[u8], pos: usize) -> Result<u32, ConvertError> {
    Ok(u32::from_le_bytes(bytes::<4>(buf, pos)?))
}

fn i32_at(buf: &[u8], pos: usize) -> Result<i32, ConvertError> {
    Ok(i32::from_le_bytes(bytes::<4>(buf, pos)?))
}

fn u64_at(buf: &[u8], pos: usize) -> Result<u64, ConvertError> {
    Ok(u64::from_le_bytes(bytes::<8>(buf, pos)?))
}

/// Follows the unsigned offset stored at `pos`.
fn follow(buf: &[u8], pos: usize) -> Result<usize, ConvertError> {
    add(pos, u32_at(buf, pos)? as usize)
}

/// One flatbuffer table.
#[derive(Clone, Copy)]
pub(crate) struct Table<'a> {
    buf: &'a [u8],
    pos: usize,
    vtable: usize,
    vtable_len: usize,
}

impl<'a> Table<'a> {
    /// The root table of a buffer.
    pub(crate) fn root(buf: &'a [u8]) -> Result<Self, ConvertError> {
        Self::at(buf, follow(buf, 0)?)
    }

    fn at(buf: &'a [u8], pos: usize) -> Result<Self, ConvertError> {
        let soffset = i64::from(i32_at(buf, pos)?);
        let vtable = i64::try_from(pos)
            .ok()
            .and_then(|p| p.checked_sub(soffset))
            .and_then(|v| usize::try_from(v).ok())
            .ok_or(bad("vtable offset out of range"))?;
        let vtable_len = usize::from(u16_at(buf, vtable)?);
        if vtable_len < 4 || vtable_len % 2 != 0 {
            return Err(bad("bad vtable length"));
        }
        if add(vtable, vtable_len)? > buf.len() {
            return Err(bad("vtable past the end of the buffer"));
        }
        Ok(Self {
            buf,
            pos,
            vtable,
            vtable_len,
        })
    }

    /// Absolute position of field `id`, or `None` when the field is absent.
    fn field(&self, id: u16) -> Result<Option<usize>, ConvertError> {
        let slot = add(4, usize::from(id) * 2)?;
        if slot.checked_add(2).is_none_or(|end| end > self.vtable_len) {
            return Ok(None);
        }
        let offset = u16_at(self.buf, add(self.vtable, slot)?)?;
        if offset == 0 {
            return Ok(None);
        }
        Ok(Some(add(self.pos, usize::from(offset))?))
    }

    pub(crate) fn u8_or(&self, id: u16, default: u8) -> Result<u8, ConvertError> {
        match self.field(id)? {
            Some(p) => Ok(bytes::<1>(self.buf, p)?[0]),
            None => Ok(default),
        }
    }

    pub(crate) fn i8_or(&self, id: u16, default: i8) -> Result<i8, ConvertError> {
        Ok(i8::from_le_bytes([
            self.u8_or(id, default.to_le_bytes()[0])?
        ]))
    }

    pub(crate) fn i32_or(&self, id: u16, default: i32) -> Result<i32, ConvertError> {
        match self.field(id)? {
            Some(p) => i32_at(self.buf, p),
            None => Ok(default),
        }
    }

    pub(crate) fn u32_or(&self, id: u16, default: u32) -> Result<u32, ConvertError> {
        match self.field(id)? {
            Some(p) => u32_at(self.buf, p),
            None => Ok(default),
        }
    }

    pub(crate) fn u64_or(&self, id: u16, default: u64) -> Result<u64, ConvertError> {
        match self.field(id)? {
            Some(p) => u64_at(self.buf, p),
            None => Ok(default),
        }
    }

    pub(crate) fn bool_or(&self, id: u16, default: bool) -> Result<bool, ConvertError> {
        Ok(self.u8_or(id, u8::from(default))? != 0)
    }

    pub(crate) fn has(&self, id: u16) -> Result<bool, ConvertError> {
        Ok(self.field(id)?.is_some())
    }

    pub(crate) fn table(&self, id: u16) -> Result<Option<Table<'a>>, ConvertError> {
        match self.field(id)? {
            Some(p) => Ok(Some(Table::at(self.buf, follow(self.buf, p)?)?)),
            None => Ok(None),
        }
    }

    /// Vector field `id` whose elements are `elem` bytes wide; an absent field is empty.
    pub(crate) fn vector(&self, id: u16, elem: usize) -> Result<Vector<'a>, ConvertError> {
        let Some(p) = self.field(id)? else {
            return Ok(Vector {
                buf: self.buf,
                data: 0,
                len: 0,
                elem,
            });
        };
        let start = follow(self.buf, p)?;
        let len = u32_at(self.buf, start)? as usize;
        let data = add(start, 4)?;
        let size = len.checked_mul(elem).ok_or(bad("vector size overflow"))?;
        if add(data, size)? > self.buf.len() {
            return Err(bad("vector past the end of the buffer"));
        }
        Ok(Vector {
            buf: self.buf,
            data,
            len,
            elem,
        })
    }
}

/// One flatbuffer vector, already checked to lie inside the buffer.
#[derive(Clone, Copy)]
pub(crate) struct Vector<'a> {
    buf: &'a [u8],
    data: usize,
    len: usize,
    elem: usize,
}

impl<'a> Vector<'a> {
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    fn pos(&self, index: usize) -> Result<usize, ConvertError> {
        if index >= self.len {
            return Err(bad("vector index out of range"));
        }
        add(
            self.data,
            index.checked_mul(self.elem).ok_or(bad("overflow"))?,
        )
    }

    pub(crate) fn bytes(&self) -> Result<&'a [u8], ConvertError> {
        let end = add(self.data, self.len)?;
        self.buf
            .get(self.data..end)
            .ok_or(bad("vector past the end"))
    }

    pub(crate) fn i32s(&self, max: usize) -> Result<Vec<i32>, ConvertError> {
        if self.len > max {
            return Err(ConvertError::Bounds("integer vector longer than its bound"));
        }
        (0..self.len)
            .map(|i| i32_at(self.buf, self.pos(i)?))
            .collect()
    }

    pub(crate) fn table(&self, index: usize) -> Result<Table<'a>, ConvertError> {
        Table::at(self.buf, follow(self.buf, self.pos(index)?)?)
    }
}
