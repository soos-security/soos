//! Typed errors of the converter. A message names the structure that failed, never model bytes.

use std::fmt;

/// Why a bundle or a TFLite graph was refused. Every failure is fail-closed: no partial ONNX
/// graph is ever returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    /// The `.task` bundle is not a well-formed stored (uncompressed, unencrypted) ZIP archive,
    /// or the requested member is missing or appears twice.
    Bundle(&'static str),
    /// The TFLite flatbuffer is truncated or malformed (offset out of range, bad vtable).
    Flatbuffer(&'static str),
    /// The graph uses an operator, tensor type or option outside the closed supported set.
    Unsupported(String),
    /// A bound of the converter was exceeded (input size, tensor count, rank, elements).
    Bounds(&'static str),
    /// The graph is inconsistent (a tensor index out of range, a shape that disagrees with the
    /// operator, a non-constant weight).
    Graph(String),
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bundle(detail) => write!(f, "invalid model bundle: {detail}"),
            Self::Flatbuffer(detail) => write!(f, "malformed TFLite flatbuffer: {detail}"),
            Self::Unsupported(detail) => write!(f, "unsupported TFLite construct: {detail}"),
            Self::Bounds(detail) => write!(f, "converter bound exceeded: {detail}"),
            Self::Graph(detail) => write!(f, "inconsistent TFLite graph: {detail}"),
        }
    }
}

impl std::error::Error for ConvertError {}
