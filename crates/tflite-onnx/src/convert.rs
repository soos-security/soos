//! TFLite to ONNX operator mapping.
//!
//! Every tensor keeps its TFLite (channels-last) shape and meaning. The layout-sensitive
//! operators (`CONV_2D`, `DEPTHWISE_CONV_2D`, `MAX_POOL_2D`) are emitted as
//! `Transpose(NHWC -> NCHW)`, the ONNX operator, then `Transpose(NCHW -> NHWC)`, so every other
//! operator maps one to one. `DEQUANTIZE` of a float16 constant is folded into a float32
//! initializer. Anything outside the closed set below is refused.

#![allow(
    clippy::arithmetic_side_effects,
    reason = "Index and size arithmetic on dimensions that the parser bounded: every dimension is \
              positive and every tensor has at most MAX_TENSOR_ELEMENTS elements"
)]

use crate::error::ConvertError;
use crate::flatbuffer::Table;
use crate::model::{Graph, Operator, Tensor, TYPE_FLOAT16, TYPE_FLOAT32, TYPE_INT32};
use crate::onnx;
use crate::{MAX_CONSTANT_ELEMENTS, MAX_EMITTED_ELEMENTS};

const ADD: i32 = 0;
const CONCATENATION: i32 = 2;
const CONV_2D: i32 = 3;
const DEPTHWISE_CONV_2D: i32 = 4;
const DEQUANTIZE: i32 = 6;
const LOGISTIC: i32 = 14;
const MAX_POOL_2D: i32 = 17;
const MUL: i32 = 18;
const RESHAPE: i32 = 22;
const PAD: i32 = 34;
const TRANSPOSE: i32 = 39;
const MEAN: i32 = 40;
const SUB: i32 = 41;
const DIV: i32 = 42;
const STRIDED_SLICE: i32 = 45;
const PRELU: i32 = 54;
const NEG: i32 = 59;
const SUM: i32 = 74;
const SQRT: i32 = 75;
const RSQRT: i32 = 76;
const SQUARED_DIFFERENCE: i32 = 99;

const PADDING_SAME: u8 = 0;
const PADDING_VALID: u8 = 1;

const ACT_NONE: i8 = 0;
const ACT_RELU: i8 = 1;
const ACT_RELU_N1_TO_1: i8 = 2;
const ACT_RELU6: i8 = 3;
const ACT_TANH: i8 = 4;

const NHWC_TO_NCHW: [i64; 4] = [0, 3, 1, 2];
const NCHW_TO_NHWC: [i64; 4] = [0, 2, 3, 1];

fn unsupported(detail: String) -> ConvertError {
    ConvertError::Unsupported(detail)
}

fn graph_err(detail: String) -> ConvertError {
    ConvertError::Graph(detail)
}

fn i64_of(v: usize) -> Result<i64, ConvertError> {
    i64::try_from(v).map_err(|_| ConvertError::Bounds("dimension does not fit in i64"))
}

/// IEEE 754 binary16 to binary32.
fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits >> 15) << 31;
    let exp = u32::from((bits >> 10) & 0x1F);
    let frac = u32::from(bits & 0x3FF);
    let out = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            // Subnormal half: renormalise into a normal float.
            let mut e: u32 = 127 - 15 + 1;
            let mut m = frac;
            while m & 0x400 == 0 {
                m <<= 1;
                e = e.saturating_sub(1);
            }
            sign | (e << 23) | ((m & 0x3FF) << 13)
        }
    } else if exp == 0x1F {
        sign | 0x7F80_0000 | (frac << 13)
    } else {
        sign | ((exp + 127 - 15) << 23) | (frac << 13)
    };
    f32::from_bits(out)
}

/// One float constant known at conversion time.
struct Constant {
    shape: Vec<usize>,
    values: Vec<f32>,
}

struct Converter<'g, 'a> {
    graph: &'g Graph<'a>,
    constants: Vec<Option<Constant>>,
    emitted: Vec<bool>,
    constant_elements: usize,
    nodes: Vec<Vec<u8>>,
    initializers: Vec<Vec<u8>>,
    /// Elements of every initializer emitted so far, bounded by [`MAX_EMITTED_ELEMENTS`].
    emitted_elements: usize,
    /// ONNX layout copy of a convolution weight, keyed by (weight tensor, depthwise): emitted
    /// once and shared by every operator that reuses the weight.
    conv_weights: Vec<((usize, bool), String)>,
    counter: usize,
}

impl<'g, 'a> Converter<'g, 'a> {
    fn new(graph: &'g Graph<'a>) -> Result<Self, ConvertError> {
        let mut conv = Self {
            graph,
            constants: (0..graph.tensors.len()).map(|_| None).collect(),
            emitted: vec![false; graph.tensors.len()],
            constant_elements: 0,
            nodes: Vec::new(),
            initializers: Vec::new(),
            emitted_elements: 0,
            conv_weights: Vec::new(),
            counter: 0,
        };
        for (index, tensor) in graph.tensors.iter().enumerate() {
            if tensor.is_constant() && tensor.kind == TYPE_FLOAT32 {
                let values = tensor
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_le_bytes(*c))
                    .collect();
                conv.store(index, tensor.shape.clone(), values)?;
            }
        }
        Ok(conv)
    }

    fn store(
        &mut self,
        index: usize,
        shape: Vec<usize>,
        values: Vec<f32>,
    ) -> Result<(), ConvertError> {
        self.constant_elements = self
            .constant_elements
            .checked_add(values.len())
            .filter(|&n| n <= MAX_CONSTANT_ELEMENTS)
            .ok_or(ConvertError::Bounds(
                "more constants than MAX_CONSTANT_ELEMENTS",
            ))?;
        let slot = self
            .constants
            .get_mut(index)
            .ok_or_else(|| graph_err("constant index out of range".into()))?;
        *slot = Some(Constant { shape, values });
        Ok(())
    }

    fn tensor(&self, index: usize) -> Result<&'g Tensor<'a>, ConvertError> {
        self.graph
            .tensors
            .get(index)
            .ok_or_else(|| graph_err("tensor index out of range".into()))
    }

    fn constant(&self, index: usize) -> Option<&Constant> {
        self.constants.get(index).and_then(Option::as_ref)
    }

    /// Adds one initializer of `elements` elements, refusing a graph whose initializers would
    /// exceed [`MAX_EMITTED_ELEMENTS`] in total.
    fn push_initializer(&mut self, tensor: Vec<u8>, elements: usize) -> Result<(), ConvertError> {
        self.emitted_elements = self
            .emitted_elements
            .checked_add(elements)
            .filter(|&n| n <= MAX_EMITTED_ELEMENTS)
            .ok_or(ConvertError::Bounds(
                "more emitted initializer elements than MAX_EMITTED_ELEMENTS",
            ))?;
        self.initializers.push(tensor);
        Ok(())
    }

    fn fresh(&mut self, stem: &str) -> String {
        self.counter = self.counter.saturating_add(1);
        format!("{stem}_{}", self.counter)
    }

    /// ONNX name of a TFLite tensor: graph inputs and outputs get stable public names.
    fn name(&self, index: usize) -> String {
        if let Some(k) = self.graph.inputs.iter().position(|&i| i == index) {
            return format!("input_{k}");
        }
        if let Some(k) = self.graph.outputs.iter().position(|&i| i == index) {
            return format!("output_{k}");
        }
        format!("t{index}")
    }

    /// Name of a data input; a float constant is emitted as an initializer on first use.
    fn data(&mut self, index: usize) -> Result<String, ConvertError> {
        let name = self.name(index);
        if let Some(constant) = self.constant(index) {
            if !self.emitted.get(index).copied().unwrap_or(true) {
                let tensor = onnx::float_tensor(&name, &constant.shape, &constant.values);
                let elements = constant.values.len();
                self.push_initializer(tensor, elements)?;
                if let Some(flag) = self.emitted.get_mut(index) {
                    *flag = true;
                }
            }
            return Ok(name);
        }
        let tensor = self.tensor(index)?;
        if tensor.is_constant() || tensor.kind != TYPE_FLOAT32 {
            return Err(unsupported(format!(
                "a data input of type {} that is not a float constant",
                tensor.kind
            )));
        }
        Ok(name)
    }

    fn int_constant(&self, index: usize) -> Result<Vec<i64>, ConvertError> {
        let tensor = self.tensor(index)?;
        if tensor.kind != TYPE_INT32 || !tensor.is_constant() {
            return Err(unsupported(
                "a parameter that is not an int32 constant".into(),
            ));
        }
        Ok(tensor
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| i64::from(i32::from_le_bytes(*c)))
            .collect())
    }

    fn emit(&mut self, op: &str, inputs: &[&str], outputs: &[&str], attrs: &[Vec<u8>]) {
        self.nodes.push(onnx::node(op, inputs, outputs, attrs));
    }

    fn int64_init(&mut self, stem: &str, values: &[i64]) -> Result<String, ConvertError> {
        let name = self.fresh(stem);
        self.push_initializer(onnx::int64_tensor(&name, values), values.len())?;
        Ok(name)
    }

    /// Emits `op(inputs)` followed by the fused activation, writing `output`.
    fn with_activation(
        &mut self,
        op: &str,
        inputs: &[&str],
        attrs: &[Vec<u8>],
        act: i8,
        output: &str,
    ) -> Result<(), ConvertError> {
        if act == ACT_NONE {
            self.emit(op, inputs, &[output], attrs);
            return Ok(());
        }
        let pre = self.fresh("pre_act");
        self.emit(op, inputs, &[&pre], attrs);
        self.activation(&pre, act, output)
    }

    fn activation(&mut self, input: &str, act: i8, output: &str) -> Result<(), ConvertError> {
        match act {
            ACT_NONE => self.emit("Identity", &[input], &[output], &[]),
            ACT_RELU => self.emit("Relu", &[input], &[output], &[]),
            ACT_TANH => self.emit("Tanh", &[input], &[output], &[]),
            ACT_RELU6 | ACT_RELU_N1_TO_1 => {
                let (lo, hi) = if act == ACT_RELU6 {
                    (0.0, 6.0)
                } else {
                    (-1.0, 1.0)
                };
                let lo_name = self.fresh("clip_min");
                let hi_name = self.fresh("clip_max");
                self.push_initializer(onnx::float_tensor(&lo_name, &[], &[lo]), 1)?;
                self.push_initializer(onnx::float_tensor(&hi_name, &[], &[hi]), 1)?;
                self.emit("Clip", &[input, &lo_name, &hi_name], &[output], &[]);
            }
            other => return Err(unsupported(format!("fused activation {other}"))),
        }
        Ok(())
    }

    fn convert(&mut self, op: &Operator<'_>) -> Result<(), ConvertError> {
        let input = |k: usize| -> Result<usize, ConvertError> {
            op.inputs
                .get(k)
                .and_then(|&i| usize::try_from(i).ok())
                .ok_or_else(|| graph_err(format!("operator {} misses input {k}", op.code)))
        };
        let output = op
            .outputs
            .first()
            .and_then(|&i| usize::try_from(i).ok())
            .ok_or_else(|| graph_err(format!("operator {} has no output", op.code)))?;
        if op.outputs.len() != 1 {
            return Err(unsupported(format!(
                "operator {} with several outputs",
                op.code
            )));
        }
        let out_name = self.name(output);
        let opts = Options::new(op)?;
        match op.code {
            DEQUANTIZE => {
                let src = self.tensor(input(0)?)?;
                if src.kind != TYPE_FLOAT16 || !src.is_constant() {
                    return Err(unsupported("DEQUANTIZE of a non-float16 constant".into()));
                }
                let values = src
                    .data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| f16_to_f32(u16::from_le_bytes(*c)))
                    .collect();
                let shape = src.shape.clone();
                if self.tensor(output)?.shape != shape {
                    return Err(graph_err("DEQUANTIZE changes the shape".into()));
                }
                self.store(output, shape, values)
            }
            ADD | SUB | MUL | DIV => {
                let a = self.data(input(0)?)?;
                let b = self.data(input(1)?)?;
                let name = match op.code {
                    ADD => "Add",
                    SUB => "Sub",
                    MUL => "Mul",
                    _ => "Div",
                };
                let act = opts.i8(0, ACT_NONE)?;
                self.with_activation(name, &[&a, &b], &[], act, &out_name)
            }
            SQUARED_DIFFERENCE => {
                let a = self.data(input(0)?)?;
                let b = self.data(input(1)?)?;
                let diff = self.fresh("diff");
                self.emit("Sub", &[&a, &b], &[&diff], &[]);
                self.emit("Mul", &[&diff, &diff], &[&out_name], &[]);
                Ok(())
            }
            LOGISTIC | NEG | SQRT => {
                let x = self.data(input(0)?)?;
                let name = match op.code {
                    LOGISTIC => "Sigmoid",
                    NEG => "Neg",
                    _ => "Sqrt",
                };
                self.emit(name, &[&x], &[&out_name], &[]);
                Ok(())
            }
            RSQRT => {
                let x = self.data(input(0)?)?;
                let root = self.fresh("sqrt");
                self.emit("Sqrt", &[&x], &[&root], &[]);
                self.emit("Reciprocal", &[&root], &[&out_name], &[]);
                Ok(())
            }
            PRELU => {
                let x = self.data(input(0)?)?;
                let alpha = self.data(input(1)?)?;
                self.emit("PRelu", &[&x, &alpha], &[&out_name], &[]);
                Ok(())
            }
            RESHAPE => {
                let x = self.data(input(0)?)?;
                let target = self.tensor(output)?.shape.clone();
                if target.iter().product::<usize>() != self.tensor(input(0)?)?.elements() {
                    return Err(graph_err("RESHAPE changes the element count".into()));
                }
                let dims = target
                    .iter()
                    .map(|&d| i64_of(d))
                    .collect::<Result<Vec<_>, _>>()?;
                let shape = self.int64_init("shape", &dims)?;
                self.emit("Reshape", &[&x, &shape], &[&out_name], &[]);
                Ok(())
            }
            TRANSPOSE => {
                let x = self.data(input(0)?)?;
                let perm = self.int_constant(input(1)?)?;
                self.emit(
                    "Transpose",
                    &[&x],
                    &[&out_name],
                    &[onnx::attr_ints("perm", &perm)],
                );
                Ok(())
            }
            PAD => {
                let x = self.data(input(0)?)?;
                let pairs = self.int_constant(input(1)?)?;
                let rank = self.tensor(input(0)?)?.shape.len();
                if pairs.len() != rank.saturating_mul(2) || pairs.iter().any(|&p| p < 0) {
                    return Err(unsupported(
                        "PAD paddings that are not [rank, 2] non-negative".into(),
                    ));
                }
                let begins = pairs.iter().step_by(2).copied();
                let ends = pairs.iter().skip(1).step_by(2).copied();
                let pads: Vec<i64> = begins.chain(ends).collect();
                let pads_name = self.int64_init("pads", &pads)?;
                self.emit("Pad", &[&x, &pads_name], &[&out_name], &[]);
                Ok(())
            }
            MEAN | SUM => {
                let x = self.data(input(0)?)?;
                let rank = self.tensor(input(0)?)?.shape.len();
                let axes = normalize_axes(&self.int_constant(input(1)?)?, rank)?;
                let keep = i64::from(opts.bool(0, false)?);
                if op.code == MEAN {
                    let attrs = [
                        onnx::attr_ints("axes", &axes),
                        onnx::attr_int("keepdims", keep),
                    ];
                    self.emit("ReduceMean", &[&x], &[&out_name], &attrs);
                } else {
                    let axes_name = self.int64_init("axes", &axes)?;
                    let attrs = [onnx::attr_int("keepdims", keep)];
                    self.emit("ReduceSum", &[&x, &axes_name], &[&out_name], &attrs);
                }
                Ok(())
            }
            CONCATENATION => {
                let rank = self.tensor(output)?.shape.len();
                let axis = normalize_axes(&[i64::from(opts.i32(0, 0)?)], rank)?;
                let act = opts.i8(1, ACT_NONE)?;
                let mut names = Vec::with_capacity(op.inputs.len());
                for k in 0..op.inputs.len() {
                    names.push(self.data(input(k)?)?);
                }
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                let attrs = [onnx::attr_int("axis", axis.first().copied().unwrap_or(0))];
                self.with_activation("Concat", &refs, &attrs, act, &out_name)
            }
            STRIDED_SLICE => self.strided_slice(op, &opts, &out_name, output),
            CONV_2D | DEPTHWISE_CONV_2D => self.conv(op, &opts, &out_name, output),
            MAX_POOL_2D => self.max_pool(op, &opts, &out_name, output),
            other => Err(unsupported(format!("builtin operator {other}"))),
        }
    }

    fn strided_slice(
        &mut self,
        op: &Operator<'_>,
        opts: &Options<'_>,
        out_name: &str,
        output: usize,
    ) -> Result<(), ConvertError> {
        let idx = |k: usize| -> Result<usize, ConvertError> {
            op.inputs
                .get(k)
                .and_then(|&i| usize::try_from(i).ok())
                .ok_or_else(|| graph_err("STRIDED_SLICE misses an input".into()))
        };
        let x = self.data(idx(0)?)?;
        let dims = self.tensor(idx(0)?)?.shape.clone();
        let begin = self.int_constant(idx(1)?)?;
        let end = self.int_constant(idx(2)?)?;
        let strides = self.int_constant(idx(3)?)?;
        let begin_mask = opts.i32(0, 0)?;
        let end_mask = opts.i32(1, 0)?;
        let shrink = opts.i32(4, 0)?;
        if opts.i32(2, 0)? != 0 || opts.i32(3, 0)? != 0 || opts.bool(5, false)? {
            return Err(unsupported(
                "STRIDED_SLICE ellipsis, new-axis or offset".into(),
            ));
        }
        let rank = dims.len();
        if begin.len() != rank || end.len() != rank || strides.len() != rank {
            return Err(graph_err(
                "STRIDED_SLICE parameters disagree with the rank".into(),
            ));
        }
        let (mut starts, mut ends, mut axes, mut steps, mut squeeze) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (axis, &d) in dims.iter().enumerate() {
            let dim = i64_of(d)?;
            let bit = 1i32
                .checked_shl(u32::try_from(axis).unwrap_or(u32::MAX))
                .unwrap_or(0);
            let step = strides.get(axis).copied().unwrap_or(0);
            if step <= 0 {
                return Err(unsupported(
                    "STRIDED_SLICE with a non-positive stride".into(),
                ));
            }
            let norm = |v: i64| (if v < 0 { v.saturating_add(dim) } else { v }).clamp(0, dim);
            let b = if begin_mask & bit != 0 {
                0
            } else {
                norm(begin.get(axis).copied().unwrap_or(0))
            };
            let e = if shrink & bit != 0 {
                squeeze.push(i64_of(axis)?);
                b.saturating_add(1)
            } else if end_mask & bit != 0 {
                dim
            } else {
                norm(end.get(axis).copied().unwrap_or(dim))
            };
            starts.push(b);
            ends.push(e);
            axes.push(i64_of(axis)?);
            steps.push(step);
        }
        let s = self.int64_init("starts", &starts)?;
        let e = self.int64_init("ends", &ends)?;
        let a = self.int64_init("axes", &axes)?;
        let st = self.int64_init("steps", &steps)?;
        if squeeze.is_empty() {
            self.emit("Slice", &[&x, &s, &e, &a, &st], &[out_name], &[]);
        } else {
            let sliced = self.fresh("sliced");
            self.emit("Slice", &[&x, &s, &e, &a, &st], &[&sliced], &[]);
            let sq = self.int64_init("squeeze_axes", &squeeze)?;
            self.emit("Squeeze", &[&sliced, &sq], &[out_name], &[]);
        }
        let _ = output;
        Ok(())
    }

    fn conv(
        &mut self,
        op: &Operator<'_>,
        opts: &Options<'_>,
        out_name: &str,
        output: usize,
    ) -> Result<(), ConvertError> {
        let depthwise = op.code == DEPTHWISE_CONV_2D;
        let get = |k: usize| op.inputs.get(k).copied().unwrap_or(-1);
        let x_index =
            usize::try_from(get(0)).map_err(|_| graph_err("conv misses its input".into()))?;
        let w_index =
            usize::try_from(get(1)).map_err(|_| graph_err("conv misses its weights".into()))?;
        let in_shape = self.tensor(x_index)?.shape.clone();
        let out_shape = self.tensor(output)?.shape.clone();
        let w = self
            .constant(w_index)
            .ok_or_else(|| unsupported("convolution weights that are not constant".into()))?;
        let [n, h, wd, c] = four(&in_shape)?;
        let [o_dim, kh, kw, i_dim] = four(&w.shape)?;
        // Options: Conv2D padding 0, stride_w 1, stride_h 2, act 3, dil_w 4, dil_h 5;
        // Depthwise padding 0, stride_w 1, stride_h 2, multiplier 3, act 4, dil_w 5, dil_h 6.
        let padding = opts.u8(0, PADDING_SAME)?;
        let sw = positive(opts.i32(1, 1)?)?;
        let sh = positive(opts.i32(2, 1)?)?;
        let (act, dw, dh) = if depthwise {
            (
                opts.i8(4, ACT_NONE)?,
                positive(opts.i32(5, 1)?)?,
                positive(opts.i32(6, 1)?)?,
            )
        } else {
            (
                opts.i8(3, ACT_NONE)?,
                positive(opts.i32(4, 1)?)?,
                positive(opts.i32(5, 1)?)?,
            )
        };
        // A weight shared by several operators is transposed and emitted once.
        let cached = self
            .conv_weights
            .iter()
            .find(|(key, _)| *key == (w_index, depthwise))
            .map(|(_, name)| name.clone());
        let (out_channels, group) = if depthwise {
            // TFLite [1, kh, kw, C*m] -> ONNX [C*m, 1, kh, kw], group = C.
            if o_dim != 1 || i_dim % c != 0 {
                return Err(graph_err(
                    "depthwise weights disagree with the input channels".into(),
                ));
            }
            let multiplier = opts.i32(3, 0)?;
            if multiplier != 0 && usize::try_from(multiplier).ok() != Some(i_dim / c) {
                return Err(graph_err(
                    "depthwise multiplier disagrees with the weights".into(),
                ));
            }
            (i_dim, c)
        } else {
            // TFLite [O, kh, kw, I] -> ONNX [O, I, kh, kw].
            if i_dim != c {
                return Err(graph_err(
                    "convolution weights disagree with the input channels".into(),
                ));
            }
            (o_dim, 1)
        };
        let (oh, pt, pb) = spatial(h, kh, sh, dh, padding)?;
        let (ow, pl, pr) = spatial(wd, kw, sw, dw, padding)?;
        if out_shape != [n, oh, ow, out_channels] {
            return Err(graph_err(
                "convolution output shape disagrees with its options".into(),
            ));
        }
        let w_name = match cached {
            Some(name) => name,
            None => {
                let onnx_w = if depthwise {
                    depthwise_weights_to_onnx(&w.values, kh, kw, i_dim)
                } else {
                    conv_weights_to_onnx(&w.values, o_dim, kh, kw, i_dim)
                };
                let name = self.fresh("weights_oihw");
                let w_dims = if depthwise {
                    [out_channels, 1, kh, kw]
                } else {
                    [o_dim, i_dim, kh, kw]
                };
                let tensor = onnx::float_tensor(&name, &w_dims, &onnx_w);
                self.push_initializer(tensor, onnx_w.len())?;
                self.conv_weights.push(((w_index, depthwise), name.clone()));
                name
            }
        };
        let x = self.data(x_index)?;
        let x_nchw = self.fresh("nchw");
        self.emit(
            "Transpose",
            &[&x],
            &[&x_nchw],
            &[onnx::attr_ints("perm", &NHWC_TO_NCHW)],
        );
        let mut inputs = vec![x_nchw, w_name];
        if let Ok(b_index) = usize::try_from(get(2)) {
            let bias = self
                .constant(b_index)
                .ok_or_else(|| unsupported("a convolution bias that is not constant".into()))?;
            if bias.values.len() != out_channels {
                return Err(graph_err("convolution bias length disagrees".into()));
            }
            inputs.push(self.data(b_index)?);
        }
        let attrs = [
            onnx::attr_ints("kernel_shape", &[i64_of(kh)?, i64_of(kw)?]),
            onnx::attr_ints("strides", &[i64_of(sh)?, i64_of(sw)?]),
            onnx::attr_ints("dilations", &[i64_of(dh)?, i64_of(dw)?]),
            onnx::attr_ints(
                "pads",
                &[i64_of(pt)?, i64_of(pl)?, i64_of(pb)?, i64_of(pr)?],
            ),
            onnx::attr_int("group", i64_of(group)?),
        ];
        let y_nchw = self.fresh("conv");
        let refs: Vec<&str> = inputs.iter().map(String::as_str).collect();
        self.with_activation("Conv", &refs, &attrs, act, &y_nchw)?;
        self.emit(
            "Transpose",
            &[&y_nchw],
            &[out_name],
            &[onnx::attr_ints("perm", &NCHW_TO_NHWC)],
        );
        Ok(())
    }

    fn max_pool(
        &mut self,
        op: &Operator<'_>,
        opts: &Options<'_>,
        out_name: &str,
        output: usize,
    ) -> Result<(), ConvertError> {
        let x_index = op
            .inputs
            .first()
            .and_then(|&i| usize::try_from(i).ok())
            .ok_or_else(|| graph_err("MAX_POOL_2D misses its input".into()))?;
        let in_shape = self.tensor(x_index)?.shape.clone();
        let [n, h, w, c] = four(&in_shape)?;
        // Pool2DOptions: padding 0, stride_w 1, stride_h 2, filter_w 3, filter_h 4, act 5.
        let padding = opts.u8(0, PADDING_SAME)?;
        let sw = positive(opts.i32(1, 1)?)?;
        let sh = positive(opts.i32(2, 1)?)?;
        let kw = positive(opts.i32(3, 1)?)?;
        let kh = positive(opts.i32(4, 1)?)?;
        let act = opts.i8(5, ACT_NONE)?;
        let (oh, pt, pb) = spatial(h, kh, sh, 1, padding)?;
        let (ow, pl, pr) = spatial(w, kw, sw, 1, padding)?;
        if self.tensor(output)?.shape != [n, oh, ow, c] {
            return Err(graph_err(
                "pool output shape disagrees with its options".into(),
            ));
        }
        let x = self.data(x_index)?;
        let x_nchw = self.fresh("nchw");
        self.emit(
            "Transpose",
            &[&x],
            &[&x_nchw],
            &[onnx::attr_ints("perm", &NHWC_TO_NCHW)],
        );
        let attrs = [
            onnx::attr_ints("kernel_shape", &[i64_of(kh)?, i64_of(kw)?]),
            onnx::attr_ints("strides", &[i64_of(sh)?, i64_of(sw)?]),
            onnx::attr_ints(
                "pads",
                &[i64_of(pt)?, i64_of(pl)?, i64_of(pb)?, i64_of(pr)?],
            ),
        ];
        let y = self.fresh("pool");
        self.with_activation("MaxPool", &[&x_nchw], &attrs, act, &y)?;
        self.emit(
            "Transpose",
            &[&y],
            &[out_name],
            &[onnx::attr_ints("perm", &NCHW_TO_NHWC)],
        );
        Ok(())
    }
}

/// Option table of one operator, with the expected union type checked once.
struct Options<'a> {
    table: Option<Table<'a>>,
}

impl<'a> Options<'a> {
    fn new(op: &Operator<'a>) -> Result<Self, ConvertError> {
        let expected: Option<u8> = match op.code {
            CONV_2D => Some(1),
            DEPTHWISE_CONV_2D => Some(2),
            MAX_POOL_2D => Some(5),
            CONCATENATION => Some(10),
            ADD => Some(11),
            MUL => Some(21),
            MEAN | SUM => Some(27),
            SUB => Some(28),
            DIV => Some(29),
            STRIDED_SLICE => Some(32),
            _ => None,
        };
        if let (Some(kind), Some(_)) = (expected, op.options) {
            if op.options_type != kind {
                return Err(graph_err(format!(
                    "operator {} carries option table {}",
                    op.code, op.options_type
                )));
            }
        }
        Ok(Self {
            table: if expected.is_some() { op.options } else { None },
        })
    }

    fn i32(&self, id: u16, default: i32) -> Result<i32, ConvertError> {
        self.table.map_or(Ok(default), |t| t.i32_or(id, default))
    }

    fn i8(&self, id: u16, default: i8) -> Result<i8, ConvertError> {
        self.table.map_or(Ok(default), |t| t.i8_or(id, default))
    }

    fn u8(&self, id: u16, default: u8) -> Result<u8, ConvertError> {
        self.table.map_or(Ok(default), |t| t.u8_or(id, default))
    }

    fn bool(&self, id: u16, default: bool) -> Result<bool, ConvertError> {
        self.table.map_or(Ok(default), |t| t.bool_or(id, default))
    }
}

/// TFLite depthwise weights `[1, kh, kw, C*m]` to ONNX `[C*m, 1, kh, kw]`.
fn depthwise_weights_to_onnx(values: &[f32], kh: usize, kw: usize, channels: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; values.len()];
    for y in 0..kh {
        for xk in 0..kw {
            for oc in 0..channels {
                let src = (y * kw + xk) * channels + oc;
                let dst = (oc * kh + y) * kw + xk;
                if let (Some(v), Some(slot)) = (values.get(src), out.get_mut(dst)) {
                    *slot = *v;
                }
            }
        }
    }
    out
}

/// TFLite convolution weights `[O, kh, kw, I]` to ONNX `[O, I, kh, kw]`.
fn conv_weights_to_onnx(
    values: &[f32],
    o_dim: usize,
    kh: usize,
    kw: usize,
    i_dim: usize,
) -> Vec<f32> {
    let mut out = vec![0.0f32; values.len()];
    for oc in 0..o_dim {
        for y in 0..kh {
            for xk in 0..kw {
                for ic in 0..i_dim {
                    let src = ((oc * kh + y) * kw + xk) * i_dim + ic;
                    let dst = ((oc * i_dim + ic) * kh + y) * kw + xk;
                    if let (Some(v), Some(slot)) = (values.get(src), out.get_mut(dst)) {
                        *slot = *v;
                    }
                }
            }
        }
    }
    out
}

fn four(shape: &[usize]) -> Result<[usize; 4], ConvertError> {
    <[usize; 4]>::try_from(shape)
        .map_err(|_| unsupported("a convolution or pool that is not 4-D".into()))
}

fn positive(v: i32) -> Result<usize, ConvertError> {
    usize::try_from(v)
        .ok()
        .filter(|&v| v > 0 && v <= 64)
        .ok_or_else(|| unsupported(format!("stride, kernel or dilation {v}")))
}

/// Output size and (before, after) padding of one spatial axis, TensorFlow rules.
fn spatial(
    input: usize,
    kernel: usize,
    stride: usize,
    dilation: usize,
    padding: u8,
) -> Result<(usize, usize, usize), ConvertError> {
    let effective = kernel
        .checked_sub(1)
        .and_then(|k| k.checked_mul(dilation))
        .and_then(|k| k.checked_add(1))
        .ok_or(ConvertError::Bounds("kernel overflow"))?;
    match padding {
        PADDING_SAME => {
            let out = input.div_ceil(stride);
            let needed = out
                .saturating_sub(1)
                .saturating_mul(stride)
                .saturating_add(effective);
            let total = needed.saturating_sub(input);
            let before = total / 2;
            Ok((out, before, total.saturating_sub(before)))
        }
        PADDING_VALID => {
            let span = input
                .checked_sub(effective)
                .ok_or_else(|| graph_err("VALID window larger than the input".into()))?;
            Ok((span / stride + 1, 0, 0))
        }
        other => Err(unsupported(format!("padding mode {other}"))),
    }
}

fn normalize_axes(axes: &[i64], rank: usize) -> Result<Vec<i64>, ConvertError> {
    let rank = i64_of(rank)?;
    axes.iter()
        .map(|&a| {
            let n = if a < 0 { a.saturating_add(rank) } else { a };
            if (0..rank).contains(&n) {
                Ok(n)
            } else {
                Err(graph_err(format!("axis {a} out of range")))
            }
        })
        .collect()
}

/// Converts a parsed graph into ONNX `ModelProto` bytes.
pub(crate) fn to_onnx(graph: &Graph<'_>) -> Result<Vec<u8>, ConvertError> {
    let mut conv = Converter::new(graph)?;
    for op in &graph.operators {
        conv.convert(op)?;
    }
    let mut inputs = Vec::new();
    for (k, &index) in graph.inputs.iter().enumerate() {
        let t = conv.tensor(index)?;
        if t.kind != TYPE_FLOAT32 || t.is_constant() {
            return Err(unsupported(
                "a graph input that is not a float activation".into(),
            ));
        }
        inputs.push(onnx::value_info(&format!("input_{k}"), &t.shape));
    }
    let mut outputs = Vec::new();
    for (k, &index) in graph.outputs.iter().enumerate() {
        let t = conv.tensor(index)?;
        if t.kind != TYPE_FLOAT32 || graph.inputs.contains(&index) || conv.constant(index).is_some()
        {
            return Err(unsupported(
                "a graph output that is not a computed float tensor".into(),
            ));
        }
        outputs.push(onnx::value_info(&format!("output_{k}"), &t.shape));
    }
    Ok(onnx::model(
        &conv.nodes,
        &conv.initializers,
        &inputs,
        &outputs,
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "Unit test assertions")]

    use super::*;

    /// EYM13: the total of emitted initializer elements is bounded whatever the graph (the
    /// limit is not reachable from a bounded TFLite input once weights are shared, so it is
    /// checked on the converter directly).
    #[test]
    fn test_eym13_emitted_initializers_are_budgeted() {
        let graph = Graph {
            tensors: Vec::new(),
            operators: Vec::new(),
            inputs: Vec::new(),
            outputs: Vec::new(),
        };
        let mut conv = Converter::new(&graph).unwrap();
        conv.push_initializer(Vec::new(), MAX_EMITTED_ELEMENTS - 1)
            .unwrap();
        conv.push_initializer(Vec::new(), 1).unwrap();
        assert!(matches!(
            conv.push_initializer(Vec::new(), 1),
            Err(ConvertError::Bounds(_))
        ));
        assert!(matches!(
            conv.push_initializer(Vec::new(), usize::MAX),
            Err(ConvertError::Bounds(_))
        ));
        assert_eq!(
            conv.initializers.len(),
            2,
            "a refused initializer is not kept"
        );
    }
}
