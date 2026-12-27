//! Biometric template schema, validation, and CBOR representation.

use crate::error::BiometricStoreError;
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::{Zeroize, Zeroizing};

/// Biometric template encapsulating user ID, model metadata, and zeroized embedding.
#[derive(Clone, PartialEq)]
pub struct BiometricTemplate {
    /// Linux User ID (UID) owning this template.
    pub uid: u32,
    /// Identifier of the model that generated the embedding (e.g. "sface_2021dec").
    pub model_id: String,
    /// Semantic version of the biometric model.
    pub model_version: String,
    /// Unix timestamp (seconds) when enrollment was completed.
    pub enrollment_timestamp: u64,
    /// Dimension of the vector (e.g. 128, 512).
    pub embedding_dim: usize,
    /// The biometric feature vector, automatically zeroized when dropped from memory.
    pub embedding: Zeroizing<Vec<f32>>,
    /// Account name the template was enrolled for (GitHub #499, BSTO-01), stored inside the
    /// AEAD-authenticated payload. `None` for a template written before the account binding
    /// (or by a library caller that does not bind it): see [`classify_account_binding`].
    pub account: Option<String>,
    /// Enrolled from colour pictures by a soos that refuses any other (ADR 2026-12-26 "Colour
    /// Cameras Only Until Infrared Is Proven"), stored inside the AEAD-authenticated payload.
    /// `false`: not recorded, so possibly an infrared enrolment. Information for the owner only,
    /// never an input of an authentication decision.
    pub colour_camera: bool,
}

impl BiometricTemplate {
    /// Creates a validated `BiometricTemplate`.
    ///
    /// # Errors
    /// Returns `BiometricStoreError::InvalidMetadata` if:
    /// - `model_id` or `model_version` is empty or only whitespace.
    /// - `embedding` is empty.
    /// - Any float in `embedding` is NaN or Infinite.
    pub fn new(
        uid: u32,
        model_id: String,
        model_version: String,
        enrollment_timestamp: u64,
        embedding: Zeroizing<Vec<f32>>,
    ) -> Result<Self, BiometricStoreError> {
        if model_id.trim().is_empty() {
            return Err(BiometricStoreError::InvalidMetadata(
                "model_id cannot be empty or whitespace".to_string(),
            ));
        }
        if model_version.trim().is_empty() {
            return Err(BiometricStoreError::InvalidMetadata(
                "model_version cannot be empty or whitespace".to_string(),
            ));
        }
        if embedding.is_empty() {
            return Err(BiometricStoreError::InvalidMetadata(
                "embedding vector cannot be empty".to_string(),
            ));
        }
        if embedding.iter().any(|val| !val.is_finite()) {
            return Err(BiometricStoreError::InvalidMetadata(
                "embedding contains non-finite float (NaN or Inf)".to_string(),
            ));
        }

        let embedding_dim = embedding.len();

        Ok(Self {
            uid,
            model_id,
            model_version,
            enrollment_timestamp,
            embedding_dim,
            embedding,
            account: None,
            colour_camera: false,
        })
    }

    /// Records whether the template was enrolled from colour pictures ([`Self::colour_camera`]).
    #[must_use]
    pub fn with_colour_camera(mut self, colour_camera: bool) -> Self {
        self.colour_camera = colour_camera;
        self
    }

    /// Binds the template to the account name it is enrolled for (GitHub #499, BSTO-01).
    ///
    /// # Errors
    /// Returns `BiometricStoreError::InvalidMetadata` when `name` fails
    /// [`validate_account_name`].
    pub fn with_account(mut self, name: impl Into<String>) -> Result<Self, BiometricStoreError> {
        let name = name.into();
        validate_account_name(&name)?;
        self.account = Some(name);
        Ok(self)
    }

    /// Serializes the template into canonical CBOR binary format.
    ///
    /// The CBOR bytes contain the embedding in plaintext, so they are returned in a
    /// [`Zeroizing`] buffer. The buffer is reserved up front so that serialization does not
    /// reallocate (a reallocation would leave an unscrubbed copy in freed memory), and the
    /// temporary copy of the embedding held by the wire struct is zeroized before returning.
    pub fn to_cbor(&self) -> Result<Zeroizing<Vec<u8>>, BiometricStoreError> {
        let mut wire = TemplateWire {
            uid: self.uid,
            model_id: self.model_id.clone(),
            model_version: self.model_version.clone(),
            enrollment_timestamp: self.enrollment_timestamp,
            embedding_dim: self.embedding_dim,
            embedding: (*self.embedding).clone(),
            account: self.account.clone(),
            colour_camera: self.colour_camera,
        };

        let mut bytes = Zeroizing::new(Vec::new());
        let reserve = self
            .embedding
            .len()
            .checked_mul(CBOR_MAX_BYTES_PER_F32)
            .and_then(|n| n.checked_add(CBOR_METADATA_OVERHEAD))
            .and_then(|n| n.checked_add(self.model_id.len()))
            .and_then(|n| n.checked_add(self.model_version.len()))
            .and_then(|n| n.checked_add(self.account.as_ref().map_or(0, String::len)));
        let reserved = match reserve {
            Some(n) => bytes.try_reserve_exact(n).map_err(|e| {
                BiometricStoreError::Serialization(format!("CBOR buffer allocation failed: {e}"))
            }),
            None => Err(BiometricStoreError::Serialization(
                "CBOR buffer size overflow".to_string(),
            )),
        };
        let written = reserved.and_then(|()| {
            ciborium::into_writer(&wire, &mut *bytes)
                .map_err(|e| BiometricStoreError::Serialization(e.to_string()))
        });
        wire.embedding.zeroize();
        written?;
        Ok(bytes)
    }

    /// Deserializes and validates a template from CBOR binary bytes.
    pub fn from_cbor(bytes: &[u8]) -> Result<Self, BiometricStoreError> {
        let wire: TemplateWire = ciborium::from_reader(bytes)
            .map_err(|e| BiometricStoreError::Serialization(e.to_string()))?;

        if wire.embedding.len() != wire.embedding_dim {
            return Err(BiometricStoreError::InvalidMetadata(format!(
                "Declared dimension {} does not match payload length {}",
                wire.embedding_dim,
                wire.embedding.len()
            )));
        }

        let template = Self::new(
            wire.uid,
            wire.model_id,
            wire.model_version,
            wire.enrollment_timestamp,
            Zeroizing::new(wire.embedding),
        )?
        .with_colour_camera(wire.colour_camera);
        match wire.account {
            Some(name) => template.with_account(name),
            None => Ok(template),
        }
    }
}

impl fmt::Debug for BiometricTemplate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BiometricTemplate")
            .field("uid", &self.uid)
            .field("model_id", &self.model_id)
            .field("model_version", &self.model_version)
            .field("enrollment_timestamp", &self.enrollment_timestamp)
            .field("embedding_dim", &self.embedding_dim)
            .field("account", &self.account)
            .field("colour_camera", &self.colour_camera)
            .field(
                "embedding",
                &format_args!("<redacted, dim: {}>", self.embedding_dim),
            )
            .finish()
    }
}

/// Upper bound of the CBOR encoding of one `f32` array element (a major-type-7 float is at
/// most 1 header byte + 8 payload bytes).
const CBOR_MAX_BYTES_PER_F32: usize = 9;

/// Upper bound of the CBOR encoding of the fixed fields, map keys and length headers.
const CBOR_METADATA_OVERHEAD: usize = 256;

/// Internal wire format for CBOR serialization.
///
/// `account` is serialized only when present, so a template without an account name keeps
/// exactly the bytes written before GitHub #499, and such a template reads back unbound.
/// `colour_camera` is serialized only when true, for the same reason.
#[derive(Serialize, Deserialize)]
struct TemplateWire {
    uid: u32,
    model_id: String,
    model_version: String,
    enrollment_timestamp: u64,
    embedding_dim: usize,
    embedding: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    colour_camera: bool,
}

/// Reads [`BiometricTemplate::colour_camera`] from the CBOR form; the embedding is skipped.
pub(crate) fn colour_camera_from_cbor(bytes: &[u8]) -> Result<bool, BiometricStoreError> {
    #[derive(Deserialize)]
    struct ColourWire {
        #[serde(default)]
        colour_camera: bool,
    }
    ciborium::from_reader::<ColourWire, _>(bytes)
        .map(|wire| wire.colour_camera)
        .map_err(|e| BiometricStoreError::Serialization(e.to_string()))
}

/// Upper bound of a recorded account name, in bytes (GitHub #499).
pub const MAX_ACCOUNT_NAME_LEN: usize = 256;

/// Validates an account name recorded in a template (GitHub #499, BSTO-01).
///
/// The name must be non-empty, at most [`MAX_ACCOUNT_NAME_LEN`] bytes, and free of ASCII
/// control characters, `:` (the passwd field separator) and `/`.
///
/// # Errors
/// `BiometricStoreError::InvalidMetadata` when a rule is violated (the name is not echoed).
pub fn validate_account_name(name: &str) -> Result<(), BiometricStoreError> {
    if name.is_empty() {
        return Err(BiometricStoreError::InvalidMetadata(
            "account name cannot be empty".to_string(),
        ));
    }
    if name.len() > MAX_ACCOUNT_NAME_LEN {
        return Err(BiometricStoreError::InvalidMetadata(format!(
            "account name exceeds {MAX_ACCOUNT_NAME_LEN} bytes"
        )));
    }
    if name
        .chars()
        .any(|c| c.is_ascii_control() || c == ':' || c == '/')
    {
        return Err(BiometricStoreError::InvalidMetadata(
            "account name contains a control character, ':' or '/'".to_string(),
        ));
    }
    Ok(())
}

/// Relation between the account a template was enrolled for and the account that owns its
/// UID now (GitHub #499, BSTO-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountBinding {
    /// The recorded account still owns the UID.
    Bound,
    /// The template records no account (written before the binding): legacy behaviour.
    Unbound,
    /// The UID now belongs to another account (deleted account, UID reused).
    Mismatch,
    /// The UID has no account (or the account database could not answer).
    NoAccount,
}

impl AccountBinding {
    /// Whether a template with this binding may be matched (`Bound` or `Unbound`).
    #[must_use]
    pub fn is_usable(self) -> bool {
        matches!(self, Self::Bound | Self::Unbound)
    }
}

/// Classifies a template's recorded account against the current owner of its UID.
///
/// `recorded == None` is [`AccountBinding::Unbound`] whatever `current` is. Otherwise no
/// current owner is [`AccountBinding::NoAccount`], an identical name (exact byte equality, no
/// case folding or trimming) [`AccountBinding::Bound`], anything else
/// [`AccountBinding::Mismatch`].
#[must_use]
pub fn classify_account_binding(recorded: Option<&str>, current: Option<&str>) -> AccountBinding {
    match (recorded, current) {
        (None, _) => AccountBinding::Unbound,
        (Some(_), None) => AccountBinding::NoAccount,
        (Some(recorded), Some(current)) if recorded == current => AccountBinding::Bound,
        (Some(_), Some(_)) => AccountBinding::Mismatch,
    }
}

/// The account recorded in a stored template, read without keeping the embedding
/// (GitHub #499): see [`crate::BiometricStore::get_template_account`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateAccount {
    /// Linux User ID (UID) owning the template file.
    pub uid: u32,
    /// Recorded account name (`None`: template written before the account binding).
    pub account: Option<String>,
}

impl TemplateAccount {
    /// Reads the UID and the account name from the CBOR form produced by
    /// [`BiometricTemplate::to_cbor`]. The embedding array is skipped without being stored;
    /// a recorded name must pass [`validate_account_name`].
    pub fn from_cbor(bytes: &[u8]) -> Result<Self, BiometricStoreError> {
        let wire: AccountWire = ciborium::from_reader(bytes)
            .map_err(|e| BiometricStoreError::Serialization(e.to_string()))?;
        if let Some(name) = wire.account.as_deref() {
            validate_account_name(name)?;
        }
        Ok(Self {
            uid: wire.uid,
            account: wire.account,
        })
    }
}

/// Account view of [`TemplateWire`]: the embedding and the model fields are skipped.
#[derive(Deserialize)]
struct AccountWire {
    uid: u32,
    #[serde(default)]
    account: Option<String>,
}

/// Template metadata read without materialising the embedding vector (GitHub #235, STO-19).
///
/// Produced by [`crate::BiometricStore::get_metadata`] for listing purposes (`soos-enroll
/// list`, the GUI profile refresh). It carries no biometric data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateMetadata {
    /// Linux User ID (UID) owning the template.
    pub uid: u32,
    /// Identifier of the model that generated the embedding.
    pub model_id: String,
    /// Semantic version of the biometric model.
    pub model_version: String,
    /// Unix timestamp (seconds) when enrollment was completed.
    pub enrollment_timestamp: u64,
    /// Dimension of the stored embedding.
    pub embedding_dim: usize,
}

impl TemplateMetadata {
    /// Deserializes and validates template metadata from the CBOR form produced by
    /// [`BiometricTemplate::to_cbor`].
    ///
    /// The embedding array is walked element by element (each value must be a finite `f32`)
    /// and only counted, never stored. The same validation rules as
    /// [`BiometricTemplate::from_cbor`] apply: non-blank model identifiers, a non-empty
    /// embedding, and a declared dimension equal to the array length.
    pub fn from_cbor(bytes: &[u8]) -> Result<Self, BiometricStoreError> {
        let wire: MetadataWire = ciborium::from_reader(bytes)
            .map_err(|e| BiometricStoreError::Serialization(e.to_string()))?;

        let shape = wire.embedding;
        if shape.len != wire.embedding_dim {
            return Err(BiometricStoreError::InvalidMetadata(format!(
                "Declared dimension {} does not match payload length {}",
                wire.embedding_dim, shape.len
            )));
        }
        if wire.model_id.trim().is_empty() {
            return Err(BiometricStoreError::InvalidMetadata(
                "model_id cannot be empty or whitespace".to_string(),
            ));
        }
        if wire.model_version.trim().is_empty() {
            return Err(BiometricStoreError::InvalidMetadata(
                "model_version cannot be empty or whitespace".to_string(),
            ));
        }
        if shape.len == 0 {
            return Err(BiometricStoreError::InvalidMetadata(
                "embedding vector cannot be empty".to_string(),
            ));
        }
        if !shape.all_finite {
            return Err(BiometricStoreError::InvalidMetadata(
                "embedding contains non-finite float (NaN or Inf)".to_string(),
            ));
        }

        Ok(Self {
            uid: wire.uid,
            model_id: wire.model_id,
            model_version: wire.model_version,
            enrollment_timestamp: wire.enrollment_timestamp,
            embedding_dim: wire.embedding_dim,
        })
    }
}

/// Metadata view of [`TemplateWire`]: identical fields, embedding reduced to its shape.
#[derive(Deserialize)]
struct MetadataWire {
    uid: u32,
    model_id: String,
    model_version: String,
    enrollment_timestamp: u64,
    embedding_dim: usize,
    embedding: EmbeddingShape,
}

/// Length and finiteness of a serialized embedding array, computed without storing it.
struct EmbeddingShape {
    len: usize,
    all_finite: bool,
}

impl<'de> Deserialize<'de> for EmbeddingShape {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ShapeVisitor;

        impl<'de> serde::de::Visitor<'de> for ShapeVisitor {
            type Value = EmbeddingShape;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an array of f32 values")
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut shape = EmbeddingShape {
                    len: 0,
                    all_finite: true,
                };
                while let Some(value) = seq.next_element::<f32>()? {
                    shape.len = shape.len.saturating_add(1);
                    shape.all_finite &= value.is_finite();
                }
                Ok(shape)
            }
        }

        deserializer.deserialize_seq(ShapeVisitor)
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Unit tests utilize direct assertions"
)]
mod metadata_tests {
    use super::{BiometricTemplate, TemplateMetadata, TemplateWire};
    use crate::error::BiometricStoreError;
    use zeroize::Zeroizing;

    fn wire_cbor(embedding_dim: usize, embedding: Vec<f32>, model_id: &str) -> Vec<u8> {
        let wire = TemplateWire {
            uid: 7,
            model_id: model_id.to_string(),
            model_version: "2.0.0".to_string(),
            enrollment_timestamp: 9,
            embedding_dim,
            embedding,
            account: None,
            colour_camera: false,
        };
        let mut out = Vec::new();
        ciborium::into_writer(&wire, &mut out).unwrap();
        out
    }

    #[test]
    fn test_metadata_matches_full_template_fields() {
        let t = BiometricTemplate::new(
            7,
            "arcface_w600k_mbf".to_string(),
            "2.0.0".to_string(),
            9,
            Zeroizing::new(vec![0.1f32; 512]),
        )
        .unwrap();
        let meta = TemplateMetadata::from_cbor(&t.to_cbor().unwrap()).unwrap();
        assert_eq!(meta.uid, t.uid);
        assert_eq!(meta.model_id, t.model_id);
        assert_eq!(meta.model_version, t.model_version);
        assert_eq!(meta.enrollment_timestamp, t.enrollment_timestamp);
        assert_eq!(meta.embedding_dim, t.embedding_dim);
    }

    #[test]
    fn test_metadata_refuses_dimension_mismatch() {
        let cbor = wire_cbor(512, vec![0.1f32; 4], "m");
        assert!(matches!(
            TemplateMetadata::from_cbor(&cbor),
            Err(BiometricStoreError::InvalidMetadata(_))
        ));
        assert!(matches!(
            BiometricTemplate::from_cbor(&cbor),
            Err(BiometricStoreError::InvalidMetadata(_))
        ));
    }

    #[test]
    fn test_metadata_refuses_empty_non_finite_and_blank_model() {
        for cbor in [
            wire_cbor(0, vec![], "m"),
            wire_cbor(2, vec![0.1, f32::NAN], "m"),
            wire_cbor(2, vec![0.1, 0.2], "  "),
        ] {
            assert!(matches!(
                TemplateMetadata::from_cbor(&cbor),
                Err(BiometricStoreError::InvalidMetadata(_))
            ));
            assert!(matches!(
                BiometricTemplate::from_cbor(&cbor),
                Err(BiometricStoreError::InvalidMetadata(_))
            ));
        }
    }
}
