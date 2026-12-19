//! Hand-encoded TFLite flatbuffers and stored ZIP bundles for the converter tests (GitHub #680).
//!
//! A small forward flatbuffer writer: every table is written as its vtable followed by the
//! table, and the objects a table references are written after it, so every unsigned offset
//! points forward as the format requires. Field numbers follow the public TFLite
//! `schema.fbs`. None of these graphs is a trained model; they only fix operator semantics.

#![allow(
    dead_code,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Shared test fixture: each test binary uses a subset of the builders"
)]

/// One flatbuffer value.
#[derive(Clone, Debug)]
pub enum Fb {
    U8(u8),
    I8(i8),
    I32(i32),
    U32(u32),
    Bool(bool),
    Table(Vec<(u16, Fb)>),
    Bytes(Vec<u8>),
    I32s(Vec<i32>),
    Tables(Vec<Fb>),
}

impl Fb {
    fn inline_size(&self) -> usize {
        match self {
            Fb::U8(_) | Fb::I8(_) | Fb::Bool(_) => 1,
            _ => 4,
        }
    }
}

fn patch(out: &mut [u8], at: usize, target: usize) {
    let off = (target - at) as u32;
    out[at..at + 4].copy_from_slice(&off.to_le_bytes());
}

fn write_table(out: &mut Vec<u8>, fields: &[(u16, Fb)]) -> usize {
    let max_id = fields
        .iter()
        .map(|(id, _)| *id)
        .max()
        .map_or(0, |m| m as usize + 1);
    // Table layout: soffset, then fields in order.
    let mut offsets = vec![0u16; max_id];
    let mut cursor = 4usize;
    for (id, value) in fields {
        offsets[*id as usize] = cursor as u16;
        cursor += value.inline_size();
    }
    let vtable_len = 4 + 2 * max_id;
    let vtable_pos = out.len();
    out.extend_from_slice(&(vtable_len as u16).to_le_bytes());
    out.extend_from_slice(&(cursor as u16).to_le_bytes());
    for o in &offsets {
        out.extend_from_slice(&o.to_le_bytes());
    }
    let table_pos = out.len();
    out.extend_from_slice(&((table_pos - vtable_pos) as i32).to_le_bytes());
    let mut refs = Vec::new();
    for (_, value) in fields {
        let at = out.len();
        match value {
            Fb::U8(v) => out.push(*v),
            Fb::I8(v) => out.push(*v as u8),
            Fb::Bool(v) => out.push(u8::from(*v)),
            Fb::I32(v) => out.extend_from_slice(&v.to_le_bytes()),
            Fb::U32(v) => out.extend_from_slice(&v.to_le_bytes()),
            other => {
                out.extend_from_slice(&[0; 4]);
                refs.push((at, other.clone()));
            }
        }
    }
    for (at, value) in refs {
        let target = write_object(out, &value);
        patch(out, at, target);
    }
    table_pos
}

fn write_object(out: &mut Vec<u8>, value: &Fb) -> usize {
    match value {
        Fb::Table(fields) => write_table(out, fields),
        Fb::Bytes(bytes) => {
            let pos = out.len();
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(bytes);
            pos
        }
        Fb::I32s(values) => {
            let pos = out.len();
            out.extend_from_slice(&(values.len() as u32).to_le_bytes());
            for v in values {
                out.extend_from_slice(&v.to_le_bytes());
            }
            pos
        }
        Fb::Tables(tables) => {
            let pos = out.len();
            out.extend_from_slice(&(tables.len() as u32).to_le_bytes());
            let slots: Vec<usize> = tables
                .iter()
                .map(|_| {
                    let at = out.len();
                    out.extend_from_slice(&[0; 4]);
                    at
                })
                .collect();
            for (slot, table) in slots.into_iter().zip(tables) {
                let target = write_object(out, table);
                patch(out, slot, target);
            }
            pos
        }
        scalar => panic!("{scalar:?} is not an object"),
    }
}

/// Serialises a root table.
pub fn finish(root: &[(u16, Fb)]) -> Vec<u8> {
    let mut out = vec![0u8; 4];
    let pos = write_table(&mut out, root);
    patch(&mut out, 0, pos);
    out
}

/// TFLite tensor types.
pub const FLOAT32: i8 = 0;
pub const FLOAT16: i8 = 1;
pub const INT32: i8 = 2;

/// One tensor of a test graph.
#[derive(Clone, Debug)]
pub struct TfTensor {
    pub shape: Vec<i32>,
    pub kind: i8,
    pub data: Vec<u8>,
}

/// A float32 activation.
pub fn activation(shape: &[i32]) -> TfTensor {
    TfTensor {
        shape: shape.to_vec(),
        kind: FLOAT32,
        data: Vec::new(),
    }
}

/// A float32 constant.
pub fn f32_const(shape: &[i32], values: &[f32]) -> TfTensor {
    TfTensor {
        shape: shape.to_vec(),
        kind: FLOAT32,
        data: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
    }
}

/// IEEE binary32 to binary16 by truncation (exact for the small values the tests use).
pub fn f16_bits(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    if value == 0.0 {
        return sign;
    }
    let e = exp - 127 + 15;
    assert!((1..31).contains(&e), "value outside the normal half range");
    sign | ((e as u16) << 10) | (((bits >> 13) & 0x3FF) as u16)
}

/// A float16 constant (fed to `DEQUANTIZE`).
pub fn f16_const(shape: &[i32], values: &[f32]) -> TfTensor {
    TfTensor {
        shape: shape.to_vec(),
        kind: FLOAT16,
        data: values
            .iter()
            .flat_map(|v| f16_bits(*v).to_le_bytes())
            .collect(),
    }
}

/// An int32 constant.
pub fn i32_const(shape: &[i32], values: &[i32]) -> TfTensor {
    TfTensor {
        shape: shape.to_vec(),
        kind: INT32,
        data: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
    }
}

/// One operator: builtin code, tensor indices and its option table (union type, fields).
#[derive(Clone, Debug)]
pub struct TfOp {
    pub code: i32,
    pub inputs: Vec<i32>,
    pub outputs: Vec<i32>,
    pub options: Option<(u8, Vec<(u16, Fb)>)>,
}

/// An operator without options.
pub fn op(code: i32, inputs: &[i32], outputs: &[i32]) -> TfOp {
    TfOp {
        code,
        inputs: inputs.to_vec(),
        outputs: outputs.to_vec(),
        options: None,
    }
}

/// An operator with an option table.
pub fn op_with(
    code: i32,
    inputs: &[i32],
    outputs: &[i32],
    kind: u8,
    fields: Vec<(u16, Fb)>,
) -> TfOp {
    TfOp {
        code,
        inputs: inputs.to_vec(),
        outputs: outputs.to_vec(),
        options: Some((kind, fields)),
    }
}

/// Builtin codes and option union types used by the tests.
pub mod code {
    pub const ADD: i32 = 0;
    pub const CONCATENATION: i32 = 2;
    pub const CONV_2D: i32 = 3;
    pub const DEPTHWISE_CONV_2D: i32 = 4;
    pub const DEQUANTIZE: i32 = 6;
    pub const LOGISTIC: i32 = 14;
    pub const MAX_POOL_2D: i32 = 17;
    pub const MUL: i32 = 18;
    pub const RESHAPE: i32 = 22;
    pub const CUSTOM: i32 = 32;
    pub const PAD: i32 = 34;
    pub const TRANSPOSE: i32 = 39;
    pub const MEAN: i32 = 40;
    pub const SUB: i32 = 41;
    pub const DIV: i32 = 42;
    pub const STRIDED_SLICE: i32 = 45;
    pub const PRELU: i32 = 54;
    pub const NEG: i32 = 59;
    pub const SUM: i32 = 74;
    pub const SQRT: i32 = 75;
    pub const RSQRT: i32 = 76;
    pub const SQUARED_DIFFERENCE: i32 = 99;
    pub const TANH: i32 = 28;

    pub const OPT_CONV: u8 = 1;
    pub const OPT_DEPTHWISE: u8 = 2;
    pub const OPT_POOL: u8 = 5;
    pub const OPT_CONCAT: u8 = 10;
    pub const OPT_ADD: u8 = 11;
    pub const OPT_MUL: u8 = 21;
    pub const OPT_REDUCER: u8 = 27;
    pub const OPT_SUB: u8 = 28;
    pub const OPT_DIV: u8 = 29;
    pub const OPT_STRIDED_SLICE: u8 = 32;
}

/// Serialises a single-subgraph TFLite model. Buffer 0 is the empty sentinel; every constant
/// tensor gets its own buffer.
pub fn model(tensors: &[TfTensor], ops: &[TfOp], inputs: &[i32], outputs: &[i32]) -> Vec<u8> {
    let mut codes: Vec<i32> = Vec::new();
    for o in ops {
        if !codes.contains(&o.code) {
            codes.push(o.code);
        }
    }
    let mut buffers = vec![Fb::Table(vec![])];
    let mut tensor_tables = Vec::new();
    for t in tensors {
        let buffer = if t.data.is_empty() {
            0
        } else {
            buffers.push(Fb::Table(vec![(0, Fb::Bytes(t.data.clone()))]));
            buffers.len() as u32 - 1
        };
        tensor_tables.push(Fb::Table(vec![
            (0, Fb::I32s(t.shape.clone())),
            (1, Fb::I8(t.kind)),
            (2, Fb::U32(buffer)),
        ]));
    }
    let op_tables = ops
        .iter()
        .map(|o| {
            let index = codes.iter().position(|c| *c == o.code).unwrap_or(0) as u32;
            let mut fields = vec![
                (0, Fb::U32(index)),
                (1, Fb::I32s(o.inputs.clone())),
                (2, Fb::I32s(o.outputs.clone())),
            ];
            if let Some((kind, opts)) = &o.options {
                fields.push((3, Fb::U8(*kind)));
                fields.push((4, Fb::Table(opts.clone())));
            }
            Fb::Table(fields)
        })
        .collect();
    let code_tables = codes
        .iter()
        .map(|c| Fb::Table(vec![(0, Fb::I8((*c).min(127) as i8)), (3, Fb::I32(*c))]))
        .collect();
    let subgraph = Fb::Table(vec![
        (0, Fb::Tables(tensor_tables)),
        (1, Fb::I32s(inputs.to_vec())),
        (2, Fb::I32s(outputs.to_vec())),
        (3, Fb::Tables(op_tables)),
    ]);
    finish(&[
        (0, Fb::U32(3)),
        (1, Fb::Tables(code_tables)),
        (2, Fb::Tables(vec![subgraph])),
        (4, Fb::Tables(buffers)),
    ])
}

/// A ZIP archive whose members are stored uncompressed (CRC fields left at zero).
pub fn stored_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    stored_zip_with_method(members, 0)
}

/// Same, with the compression method of every member forced (8 = deflate) for refusal tests.
pub fn stored_zip_with_method(members: &[(&str, &[u8])], method: u16) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in members {
        let local = out.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&[0; 8]); // time, date, crc
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&[0; 8]);
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 12]); // extra, comment, disk, internal, external attrs
        central.extend_from_slice(&local.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
