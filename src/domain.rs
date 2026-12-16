use crate::contracts::{
    ANCHOR_PREFIX, AnchorId, Blake3Hex, CompileTimeoutSecs, EngineError, ExitCode,
    HYGIENE_MOD_PREFIX, HygieneModuleName, ImplementationPatch, MAX_COMPILE_TIMEOUT_SECS_CEILING,
    MAX_LINES_CEILING, MAX_LOCAL_RETRIES_CEILING, MAX_NESTING_DEPTH_CEILING,
    MAX_PATCH_BYTES_CEILING, MIN_PER_TEST_TIMEOUT_MS, MaxLines, MaxLocalRetries, MaxNestingDepth,
    ModuleId, ParallelUnits, PatchSizeLimit, PerTestTimeoutMs, UnitId, VerificationTier,
    VerifiedPatch,
};

fn is_valid_snake_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl UnitId {
    pub fn parse(raw: &str) -> Result<Self, EngineError> {
        if !is_valid_snake_id(raw) {
            return Err(EngineError::SchemaValidation(format!(
                "invalid unit_id '{raw}': must match ^[a-z0-9_]+$"
            )));
        }
        Ok(Self(raw.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl ModuleId {
    pub fn parse(raw: &str) -> Result<Self, EngineError> {
        if !is_valid_snake_id(raw) {
            return Err(EngineError::SchemaValidation(format!(
                "invalid module_id '{raw}': must match ^[a-z0-9_]+$"
            )));
        }
        Ok(Self(raw.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Blake3Hex {
    pub fn parse(raw: &str) -> Result<Self, EngineError> {
        let valid_hex = raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if raw.len() != 64 || !valid_hex {
            return Err(EngineError::SchemaValidation(format!(
                "invalid blake3 hex digest '{raw}': expected 64 lowercase hex chars"
            )));
        }
        Ok(Self(raw.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AnchorId {
    pub fn for_unit(unit_id: &UnitId) -> Self {
        Self(format!("{ANCHOR_PREFIX}{}", unit_id.as_str()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl HygieneModuleName {
    pub fn for_unit(unit_id: &UnitId) -> Self {
        Self(format!("{HYGIENE_MOD_PREFIX}{}", unit_id.as_str()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PatchSizeLimit {
    pub fn new(bytes: usize) -> Result<Self, EngineError> {
        if !(1..=MAX_PATCH_BYTES_CEILING).contains(&bytes) {
            return Err(EngineError::ResourceLimitOutOfBounds(format!(
                "max_patch_bytes {bytes} outside 1..={MAX_PATCH_BYTES_CEILING}"
            )));
        }
        Ok(Self(bytes))
    }

    pub fn get(self) -> usize {
        self.0
    }
}

impl CompileTimeoutSecs {
    pub fn new(secs: u64) -> Result<Self, EngineError> {
        if !(1..=MAX_COMPILE_TIMEOUT_SECS_CEILING).contains(&secs) {
            return Err(EngineError::ResourceLimitOutOfBounds(format!(
                "compile_timeout_secs {secs} outside 1..={MAX_COMPILE_TIMEOUT_SECS_CEILING}"
            )));
        }
        Ok(Self(secs))
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

impl PerTestTimeoutMs {
    pub fn new(ms: u64) -> Result<Self, EngineError> {
        if ms < MIN_PER_TEST_TIMEOUT_MS {
            return Err(EngineError::ResourceLimitOutOfBounds(format!(
                "per_test_timeout_ms {ms} below minimum {MIN_PER_TEST_TIMEOUT_MS}"
            )));
        }
        Ok(Self(ms))
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

impl MaxLocalRetries {
    pub fn new(retries: u8) -> Result<Self, EngineError> {
        if !(1..=MAX_LOCAL_RETRIES_CEILING).contains(&retries) {
            return Err(EngineError::ResourceLimitOutOfBounds(format!(
                "max_local_retries {retries} outside 1..={MAX_LOCAL_RETRIES_CEILING}"
            )));
        }
        Ok(Self(retries))
    }

    pub fn get(self) -> u8 {
        self.0
    }
}

impl ParallelUnits {
    pub fn new(units: usize) -> Result<Self, EngineError> {
        if units == 0 {
            return Err(EngineError::ResourceLimitOutOfBounds(
                "parallel_units must be >= 1".to_string(),
            ));
        }
        Ok(Self(units))
    }

    pub fn get(self) -> usize {
        self.0
    }
}

impl MaxLines {
    pub fn new(lines: u8) -> Result<Self, EngineError> {
        if !(1..=MAX_LINES_CEILING).contains(&lines) {
            return Err(EngineError::ResourceLimitOutOfBounds(format!(
                "max_lines {lines} outside 1..={MAX_LINES_CEILING}"
            )));
        }
        Ok(Self(lines))
    }

    pub fn get(self) -> u8 {
        self.0
    }
}

impl MaxNestingDepth {
    pub fn new(depth: u8) -> Result<Self, EngineError> {
        if depth > MAX_NESTING_DEPTH_CEILING {
            return Err(EngineError::ResourceLimitOutOfBounds(format!(
                "max_nesting_depth {depth} exceeds ceiling {MAX_NESTING_DEPTH_CEILING}"
            )));
        }
        Ok(Self(depth))
    }

    pub fn get(self) -> u8 {
        self.0
    }
}

impl VerificationTier {
    pub fn parse(raw: &str) -> Result<Self, EngineError> {
        match raw {
            "standard" => Ok(Self::Standard),
            "formal" => Err(EngineError::UnsupportedFeature(
                "verification_tier = \"formal\" is not supported in this slice".to_string(),
            )),
            other => Err(EngineError::SchemaValidation(format!(
                "unknown verification_tier '{other}'"
            ))),
        }
    }
}

impl VerifiedPatch {
    pub fn patch(&self) -> &ImplementationPatch {
        &self.patch
    }

    pub fn projected_blake3(&self) -> &Blake3Hex {
        &self.projected_blake3
    }
}

impl ExitCode {
    pub fn as_u8(self) -> u8 {
        self as u8
    }
}

impl EngineError {
    pub fn exit_code(&self) -> ExitCode {
        match self {
            Self::SchemaValidation(_)
            | Self::UnsupportedFeature(_)
            | Self::ResourceLimitOutOfBounds(_)
            | Self::AnchorIntegrity(_)
            | Self::CyclicGraph(_)
            | Self::UnknownDependency { .. }
            | Self::LockfileAlreadyExists(_)
            | Self::PatchRejected(_)
            | Self::IoError(_) => ExitCode::ValidationFailed,
            Self::LockfileMissing(_)
            | Self::DigestMismatch { .. }
            | Self::ProjectionIntegrity(_)
            | Self::HygieneGuardViolation(_) => ExitCode::IntegrityMismatch,
            Self::EscalationRequired { .. } => ExitCode::EscalationRequired,
            Self::SandboxFailure(_) => ExitCode::SandboxFailure,
        }
    }
}
