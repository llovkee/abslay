use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UnitId(pub(crate) String);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModuleId(pub(crate) String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Blake3Hex(pub(crate) String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AnchorId(pub(crate) String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HygieneModuleName(pub(crate) String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PatchSizeLimit(pub(crate) usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CompileTimeoutSecs(pub(crate) u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PerTestTimeoutMs(pub(crate) u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MaxLocalRetries(pub(crate) u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ParallelUnits(pub(crate) usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MaxLines(pub(crate) u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MaxNestingDepth(pub(crate) u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ExitCode {
    Ok = 0,
    ValidationFailed = 10,
    IntegrityMismatch = 20,
    EscalationRequired = 30,
    SandboxFailure = 50,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificationTier {
    Standard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    FreeFn,
    InherentMethod,
    TraitImplMethod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PurityMode {
    Pure,
    PortOrchestrated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticLevel {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    pub level: DiagnosticLevel,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComplexityLimits {
    pub max_lines: MaxLines,
    pub max_nesting_depth: MaxNestingDepth,
    pub purity_mode: PurityMode,
    pub effect_trait_bounds: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorCase {
    pub variant: String,
    pub condition: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitContract {
    pub unit_id: UnitId,
    pub anchor: AnchorId,
    pub item_kind: ItemKind,
    pub item_path: String,
    pub test_filter: String,
    pub summary: String,
    pub depends_on: Vec<UnitId>,
    pub preconditions: Vec<String>,
    pub postconditions: Vec<String>,
    pub invariants: Vec<String>,
    pub error_cases: Vec<ErrorCase>,
    pub complexity_limits: ComplexityLimits,
    pub allowed_imports: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractManifest {
    pub module_id: ModuleId,
    pub crate_path: PathBuf,
    pub interface_file: PathBuf,
    pub test_file: PathBuf,
    pub verification_tier: VerificationTier,
    pub upstream_contracts: Vec<PathBuf>,
    pub integration_test_filter: Option<String>,
    pub units: Vec<UnitContract>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceLimits {
    pub max_patch_bytes: PatchSizeLimit,
    pub compile_timeout_secs: CompileTimeoutSecs,
    pub per_test_timeout_ms: PerTestTimeoutMs,
    pub max_local_retries: MaxLocalRetries,
    pub parallel_units: ParallelUnits,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbslayConfig {
    pub project_name: String,
    pub contract_file: PathBuf,
    pub lock_file: PathBuf,
    pub verification_tier: VerificationTier,
    pub limits: ResourceLimits,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockfileFiles {
    pub abslay_toml_blake3: Blake3Hex,
    pub contract_json_blake3: Blake3Hex,
    pub test_file_blake3: Blake3Hex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterfaceProjection {
    pub source_file: String,
    pub normalization: String,
    pub projected_blake3: Blake3Hex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lockfile {
    pub schema_version: String,
    pub hash_algorithm: String,
    pub module_id: ModuleId,
    pub files: LockfileFiles,
    pub interface_projection: InterfaceProjection,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskSlice {
    pub unit_id: UnitId,
    pub anchor: AnchorId,
    pub item_kind: ItemKind,
    pub enclosing_impl_header_rust: String,
    pub purity_mode: PurityMode,
    pub hygiene_module_name: HygieneModuleName,
    pub attempt: u8,
    pub max_attempts: u8,
    pub reachable_types_rust: String,
    pub expanded_port_traits_rust: String,
    pub function_signature_rust: String,
    pub preconditions: Vec<String>,
    pub postconditions: Vec<String>,
    pub invariants: Vec<String>,
    pub arithmetic_invariants: Vec<String>,
    pub allowed_imports: Vec<String>,
    pub max_lines: u8,
    pub max_nesting_depth: u8,
    pub prior_diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImplementationPatch {
    pub unit_id: UnitId,
    pub imports: Vec<String>,
    pub helper_functions: Vec<String>,
    pub function_body_rust: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedPatch {
    pub(crate) patch: ImplementationPatch,
    pub(crate) projected_blake3: Blake3Hex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EscalationResolution {
    EnrichHint {
        algorithmic_hint: String,
        avoid_patterns: Vec<String>,
    },
    ContractDefect {
        defect_location: String,
        explanation: String,
        proposed_change: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EscalationReport {
    pub module_id: ModuleId,
    pub unit_id: UnitId,
    pub failed_attempts: u8,
    pub resolution: EscalationResolution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotStage {
    Compile,
    Test,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotVerificationOutcome {
    Passed,
    CompileFailed(Vec<Diagnostic>),
    TestFailed(Vec<Diagnostic>),
    Timeout { stage: SlotStage, limit_ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitWaveStatus {
    Committed,
    Escalated(EscalationReport),
    Blocked { blocked_by: UnitId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaveRunReport {
    pub unit_statuses: BTreeMap<UnitId, UnitWaveStatus>,
    pub exit_code: ExitCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreezeOptions {
    pub force: bool,
}
