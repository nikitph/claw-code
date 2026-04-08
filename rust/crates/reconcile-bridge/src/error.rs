//! Error types for the reconcile-bridge crate.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors raised by the reconcile-bridge crate.
///
/// These cover spec loading failures (file not found, malformed YAML, schema
/// violations). Conformance violations themselves are *not* errors — they
/// flow back as a [`crate::ConformanceResult::Violation`] variant so that
/// callers can distinguish "the spec was unloadable" (an error) from "the
/// spec loaded fine and the proposed code violates it" (a structured
/// finding).
#[derive(Debug, Error)]
pub enum Error {
    /// The workspace did not contain a reconcile spec at the expected path.
    #[error("no reconcile spec found at {0}")]
    SpecNotFound(PathBuf),

    /// The spec file existed but could not be read from disk.
    #[error("failed to read spec file at {path}: {source}")]
    SpecReadFailed {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The spec file existed and was readable but failed YAML parsing.
    #[error("failed to parse spec file at {path}: {source}")]
    SpecParseFailed {
        path: PathBuf,
        #[source]
        source: serde_yaml::Error,
    },

    /// The spec parsed but violates the bridge's structural rules.
    #[error("spec at {path} is structurally invalid: {reason}")]
    SpecInvalid { path: PathBuf, reason: String },
}
