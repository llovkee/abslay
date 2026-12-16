use std::path::PathBuf;

use thiserror::Error;

use crate::contracts::types::Diagnostic;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum EngineError {
    #[error("schema or configuration validation failed: {0}")]
    SchemaValidation(String),

    #[error("unsupported feature: {0}")]
    UnsupportedFeature(String),

    #[error("resource limit out of bounds: {0}")]
    ResourceLimitOutOfBounds(String),

    #[error("anchor integrity violation: {0}")]
    AnchorIntegrity(String),

    #[error("cyclic dependency graph: {0}")]
    CyclicGraph(String),

    #[error("unit '{unit_id}' depends on unknown unit '{missing_dep}'")]
    UnknownDependency {
        unit_id: String,
        missing_dep: String,
    },

    #[error("lockfile already exists at {0}; pass --force to overwrite")]
    LockfileAlreadyExists(PathBuf),

    #[error("lockfile missing at {0}")]
    LockfileMissing(PathBuf),

    #[error("BLAKE3 digest mismatch for {file}: expected {expected}, actual {actual}")]
    DigestMismatch {
        file: String,
        expected: String,
        actual: String,
    },

    #[error("interface projection integrity violation: {0}")]
    ProjectionIntegrity(String),

    #[error("hygiene module AST guard violation ({} diagnostics)", .0.len())]
    HygieneGuardViolation(Vec<Diagnostic>),

    #[error("patch rejected by AST guard ({} diagnostics)", .0.len())]
    PatchRejected(Vec<Diagnostic>),

    #[error("escalation required for unit '{unit_id}' after {attempts} attempts")]
    EscalationRequired { unit_id: String, attempts: u8 },

    #[error("sandbox or verifier failure: {0}")]
    SandboxFailure(String),

    #[error("I/O error: {0}")]
    IoError(String),
}
