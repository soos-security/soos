//! Minimal ONNX protobuf writer: the `ModelProto`, `GraphProto`, `NodeProto`,
//! `AttributeProto`, `TensorProto` and `ValueInfoProto` fields the converter emits. Field
//! numbers follow the public `onnx/onnx.proto`.

/// ONNX IR version of the emitted model (opset 13 needs IR 7).
pub(crate) const IR_VERSION: u64 = 7;
/// Default-domain operator set of the emitted model.
pub(crate) const OPSET: u64 = 13;

const ELEM_FLOAT: u64 = 1;
const ELEM_INT64: u64 = 7;
const ATTR_INT: u64 = 2;
const ATTR_INTS: u64 = 7;

fn varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn key(field: u64, wire: u64, out: &mut Vec<u8>) {
    varint((field << 3) | wire, out);
}

fn field_varint(field: u64, value: u64, out: &mut Vec<u8>) {
    key(field, 0, out);
    varint(value, out);
}

fn field_bytes(field: u64, bytes: &[u8], out: &mut Vec<u8>) {
    key(field, 2, out);
    varint(bytes.len() as u64, out);
    out.extend_from_slice(bytes);
}

/// Two's-complement encoding of a signed `int64` protobuf field.
fn signed(value: i64) -> u64 {
    u64::from_le_bytes(value.to_le_bytes())
}

/// An attribute holding one integer.
pub(crate) fn attr_int(name: &str, value: i64) -> Vec<u8> {
    let mut out = Vec::new();
    field_bytes(1, name.as_bytes(), &mut out);
    field_varint(3, signed(value), &mut out);
    field_varint(20, ATTR_INT, &mut out);
    out
}

/// An attribute holding a list of integers.
pub(crate) fn attr_ints(name: &str, values: &[i64]) -> Vec<u8> {
    let mut out = Vec::new();
    field_bytes(1, name.as_bytes(), &mut out);
    for &v in values {
        field_varint(8, signed(v), &mut out);
    }
    field_varint(20, ATTR_INTS, &mut out);
    out
}

/// A `NodeProto` of the default domain.
pub(crate) fn node(op_type: &str, inputs: &[&str], outputs: &[&str], attrs: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for name in inputs {
        field_bytes(1, name.as_bytes(), &mut out);
    }
    for name in outputs {
        field_bytes(2, name.as_bytes(), &mut out);
    }
    field_bytes(4, op_type.as_bytes(), &mut out);
    for attr in attrs {
        field_bytes(5, attr, &mut out);
    }
    out
}

fn tensor(name: &str, dims: &[usize], elem: u64, raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for &d in dims {
        field_varint(1, d as u64, &mut out);
    }
    field_varint(2, elem, &mut out);
    field_bytes(8, name.as_bytes(), &mut out);
    field_bytes(9, raw, &mut out);
    out
}

/// A float initializer with raw little-endian data.
pub(crate) fn float_tensor(name: &str, dims: &[usize], values: &[f32]) -> Vec<u8> {
    let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    tensor(name, dims, ELEM_FLOAT, &raw)
}

/// A one-dimensional `int64` initializer.
pub(crate) fn int64_tensor(name: &str, values: &[i64]) -> Vec<u8> {
    let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    tensor(name, &[values.len()], ELEM_INT64, &raw)
}

/// A float graph input or output with a static shape.
pub(crate) fn value_info(name: &str, dims: &[usize]) -> Vec<u8> {
    let mut shape = Vec::new();
    for &d in dims {
        let mut dim = Vec::new();
        field_varint(1, d as u64, &mut dim);
        field_bytes(1, &dim, &mut shape);
    }
    let mut tensor_type = Vec::new();
    field_varint(1, ELEM_FLOAT, &mut tensor_type);
    field_bytes(2, &shape, &mut tensor_type);
    let mut type_proto = Vec::new();
    field_bytes(1, &tensor_type, &mut type_proto);
    let mut out = Vec::new();
    field_bytes(1, name.as_bytes(), &mut out);
    field_bytes(2, &type_proto, &mut out);
    out
}

/// Serialises the `ModelProto`.
pub(crate) fn model(
    nodes: &[Vec<u8>],
    initializers: &[Vec<u8>],
    inputs: &[Vec<u8>],
    outputs: &[Vec<u8>],
) -> Vec<u8> {
    let mut graph = Vec::new();
    for n in nodes {
        field_bytes(1, n, &mut graph);
    }
    field_bytes(2, b"soos_tflite_onnx", &mut graph);
    for t in initializers {
        field_bytes(5, t, &mut graph);
    }
    for i in inputs {
        field_bytes(11, i, &mut graph);
    }
    for o in outputs {
        field_bytes(12, o, &mut graph);
    }
    let mut opset = Vec::new();
    field_bytes(1, b"", &mut opset);
    field_varint(2, OPSET, &mut opset);
    let mut out = Vec::new();
    field_varint(1, IR_VERSION, &mut out);
    field_bytes(2, b"soos-tflite-onnx", &mut out);
    field_bytes(7, &graph, &mut out);
    field_bytes(8, &opset, &mut out);
    out
}
