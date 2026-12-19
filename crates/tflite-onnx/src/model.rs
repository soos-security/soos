//! TFLite schema subset: the first (and only) subgraph of a model, its tensors, constant
//! buffers and operators, read through the bounded flatbuffer reader. Field numbers follow the
//! public `tensorflow/lite/schema/schema.fbs`.

use crate::error::ConvertError;
use crate::flatbuffer::Table;
use crate::{MAX_OPERATORS, MAX_OP_IO, MAX_RANK, MAX_TENSORS, MAX_TENSOR_ELEMENTS};

/// `TensorType` values of the supported subset.
pub(crate) const TYPE_FLOAT32: i8 = 0;
pub(crate) const TYPE_FLOAT16: i8 = 1;
pub(crate) const TYPE_INT32: i8 = 2;

/// Code of a custom (non-builtin) operator.
const BUILTIN_CUSTOM: i32 = 32;

/// One tensor: static shape, element type and constant bytes (empty for an activation).
pub(crate) struct Tensor<'a> {
    pub(crate) shape: Vec<usize>,
    pub(crate) kind: i8,
    pub(crate) data: &'a [u8],
}

impl Tensor<'_> {
    pub(crate) fn elements(&self) -> usize {
        self.shape.iter().product()
    }

    pub(crate) fn is_constant(&self) -> bool {
        !self.data.is_empty()
    }
}

/// One operator: builtin code, tensor indices (`-1` for an omitted optional input) and options.
pub(crate) struct Operator<'a> {
    pub(crate) code: i32,
    pub(crate) inputs: Vec<i32>,
    pub(crate) outputs: Vec<i32>,
    pub(crate) options_type: u8,
    pub(crate) options: Option<Table<'a>>,
}

/// The subgraph of a single-subgraph TFLite model.
pub(crate) struct Graph<'a> {
    pub(crate) tensors: Vec<Tensor<'a>>,
    pub(crate) operators: Vec<Operator<'a>>,
    pub(crate) inputs: Vec<usize>,
    pub(crate) outputs: Vec<usize>,
}

fn graph_err(detail: &str) -> ConvertError {
    ConvertError::Graph(detail.to_string())
}

fn index_list(raw: Vec<i32>, tensors: usize, what: &str) -> Result<Vec<usize>, ConvertError> {
    raw.into_iter()
        .map(|i| {
            usize::try_from(i)
                .ok()
                .filter(|&i| i < tensors)
                .ok_or_else(|| graph_err(&format!("{what} tensor index out of range")))
        })
        .collect()
}

/// Parses a TFLite flatbuffer.
pub(crate) fn parse(bytes: &[u8]) -> Result<Graph<'_>, ConvertError> {
    let model = Table::root(bytes)?;
    let codes_vec = model.vector(1, 4)?;
    if codes_vec.len() > MAX_OPERATORS {
        return Err(ConvertError::Bounds("too many operator codes"));
    }
    let mut codes = Vec::with_capacity(codes_vec.len());
    for i in 0..codes_vec.len() {
        let code = codes_vec.table(i)?;
        let deprecated = i32::from(code.i8_or(0, 0)?);
        let builtin = code.i32_or(3, 0)?;
        codes.push(deprecated.max(builtin));
    }

    let buffers_vec = model.vector(4, 4)?;
    if buffers_vec.len() > MAX_TENSORS {
        return Err(ConvertError::Bounds("too many buffers"));
    }
    let mut buffers = Vec::with_capacity(buffers_vec.len());
    for i in 0..buffers_vec.len() {
        let buffer = buffers_vec.table(i)?;
        if buffer.u64_or(1, 0)? > 1 || buffer.u64_or(2, 0)? > 1 {
            return Err(ConvertError::Unsupported(
                "buffer stored outside the flatbuffer".to_string(),
            ));
        }
        buffers.push(buffer.vector(0, 1)?.bytes()?);
    }

    let subgraphs = model.vector(2, 4)?;
    if subgraphs.len() != 1 {
        return Err(ConvertError::Unsupported(
            "a model with other than one subgraph".to_string(),
        ));
    }
    let sub = subgraphs.table(0)?;

    let tensors_vec = sub.vector(0, 4)?;
    if tensors_vec.len() > MAX_TENSORS {
        return Err(ConvertError::Bounds("too many tensors"));
    }
    let mut tensors = Vec::with_capacity(tensors_vec.len());
    for i in 0..tensors_vec.len() {
        let t = tensors_vec.table(i)?;
        let raw_shape = t.vector(0, 4)?.i32s(MAX_RANK)?;
        let shape = raw_shape
            .into_iter()
            .map(|d| usize::try_from(d).ok().filter(|&d| d > 0))
            .collect::<Option<Vec<usize>>>()
            .ok_or_else(|| ConvertError::Unsupported("a dynamic or empty dimension".into()))?;
        let elements = shape
            .iter()
            .try_fold(1usize, |acc, &d| acc.checked_mul(d))
            .filter(|&n| n <= MAX_TENSOR_ELEMENTS)
            .ok_or(ConvertError::Bounds(
                "tensor larger than MAX_TENSOR_ELEMENTS",
            ))?;
        let kind = t.i8_or(1, TYPE_FLOAT32)?;
        if t.has(6)? {
            return Err(ConvertError::Unsupported("a sparse tensor".to_string()));
        }
        let buffer = t.u32_or(2, 0)? as usize;
        let data = *buffers
            .get(buffer)
            .ok_or_else(|| graph_err("tensor buffer index out of range"))?;
        if !data.is_empty() {
            let width = match kind {
                TYPE_FLOAT32 | TYPE_INT32 => 4,
                TYPE_FLOAT16 => 2,
                _ => {
                    return Err(ConvertError::Unsupported(format!(
                        "constant tensor type {kind}"
                    )))
                }
            };
            if elements.checked_mul(width) != Some(data.len()) {
                return Err(graph_err("constant buffer length disagrees with its shape"));
            }
        }
        tensors.push(Tensor { shape, kind, data });
    }

    let ops_vec = sub.vector(3, 4)?;
    if ops_vec.len() > MAX_OPERATORS {
        return Err(ConvertError::Bounds("too many operators"));
    }
    let mut operators = Vec::with_capacity(ops_vec.len());
    for i in 0..ops_vec.len() {
        let op = ops_vec.table(i)?;
        let code = *codes
            .get(op.u32_or(0, 0)? as usize)
            .ok_or_else(|| graph_err("operator code index out of range"))?;
        if code == BUILTIN_CUSTOM {
            return Err(ConvertError::Unsupported("a custom operator".to_string()));
        }
        let inputs = op.vector(1, 4)?.i32s(MAX_OP_IO)?;
        let outputs = op.vector(2, 4)?.i32s(MAX_OP_IO)?;
        for &t in inputs.iter().chain(outputs.iter()) {
            if t < -1 || usize::try_from(t).is_ok_and(|t| t >= tensors.len()) {
                return Err(graph_err("operator tensor index out of range"));
            }
        }
        operators.push(Operator {
            code,
            inputs,
            outputs,
            options_type: op.u8_or(3, 0)?,
            options: op.table(4)?,
        });
    }

    let inputs = index_list(
        sub.vector(1, 4)?.i32s(MAX_OP_IO)?,
        tensors.len(),
        "graph input",
    )?;
    let outputs = index_list(
        sub.vector(2, 4)?.i32s(MAX_OP_IO)?,
        tensors.len(),
        "graph output",
    )?;
    Ok(Graph {
        tensors,
        operators,
        inputs,
        outputs,
    })
}
