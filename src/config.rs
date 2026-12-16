use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::contracts::{
    AbslayConfig, AnchorId, CONTRACT_SCHEMA_VERSION, CompileTimeoutSecs, ComplexityLimits,
    ContractManifest, EngineError, ErrorCase, ItemKind, MAX_COMPILE_TIMEOUT_SECS_CEILING,
    MAX_PATCH_BYTES_CEILING, MaxLines, MaxLocalRetries, MaxNestingDepth, ModuleId, ParallelUnits,
    PatchSizeLimit, PerTestTimeoutMs, PurityMode, ResourceLimits, UnitContract, UnitId,
    VerificationTier,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAbslayConfig {
    project: RawProject,
    roles: RawRoles,
    sandbox: RawSandbox,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProject {
    name: String,
    target_language: String,
    contract_file: PathBuf,
    lock_file: PathBuf,
    #[serde(default)]
    workspace_root: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRoles {
    architect: RawArchitect,
    worker: RawWorker,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawArchitect {
    provider_config: String,
    max_usd_per_run: f64,
    escalation_extra_retries: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWorker {
    provider_config: String,
    max_local_retries: u8,
    parallel_units: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSandbox {
    driver: String,
    #[serde(default)]
    bwrap_binary: Option<String>,
    #[serde(default)]
    oci_runtime: Option<String>,
    unshare_net: bool,
    per_test_timeout_ms: u64,
    #[serde(default = "default_compile_timeout")]
    compile_timeout_secs: u64,
    #[serde(default = "default_max_patch_bytes")]
    max_patch_bytes: usize,
    verification_tier: String,
    #[serde(default)]
    target_seed_dir: Option<String>,
    #[serde(default)]
    allowlist_ro_mounts: Option<Vec<String>>,
}

fn default_compile_timeout() -> u64 {
    MAX_COMPILE_TIMEOUT_SECS_CEILING
}

fn default_max_patch_bytes() -> usize {
    MAX_PATCH_BYTES_CEILING
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContractManifest {
    schema_version: String,
    module_id: String,
    crate_path: PathBuf,
    interface_file: PathBuf,
    test_file: PathBuf,
    verification_tier: String,
    #[serde(default)]
    upstream_contracts: Vec<PathBuf>,
    #[serde(default)]
    integration_test_filter: Option<String>,
    units: Vec<RawUnitContract>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUnitContract {
    unit_id: String,
    anchor: String,
    item_kind: ItemKind,
    item_path: String,
    test_filter: String,
    summary: String,
    depends_on: Vec<String>,
    preconditions: Vec<String>,
    postconditions: Vec<String>,
    invariants: Vec<String>,
    error_cases: Vec<ErrorCase>,
    complexity_limits: RawComplexityLimits,
    allowed_imports: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawComplexityLimits {
    max_lines: u8,
    max_nesting_depth: u8,
    purity_mode: PurityMode,
    effect_trait_bounds: Vec<String>,
}

pub fn load_config(config_path: &Path) -> Result<AbslayConfig, EngineError> {
    let raw_text = fs::read_to_string(config_path)
        .map_err(|e| EngineError::IoError(format!("{}: {e}", config_path.display())))?;
    let raw: RawAbslayConfig = toml::from_str(&raw_text)
        .map_err(|e| EngineError::SchemaValidation(format!("abslay.toml: {e}")))?;

    validate_raw_config(&raw)?;
    let tier = VerificationTier::parse(&raw.sandbox.verification_tier)?;
    let limits = ResourceLimits {
        max_patch_bytes: PatchSizeLimit::new(raw.sandbox.max_patch_bytes)?,
        compile_timeout_secs: CompileTimeoutSecs::new(raw.sandbox.compile_timeout_secs)?,
        per_test_timeout_ms: PerTestTimeoutMs::new(raw.sandbox.per_test_timeout_ms)?,
        max_local_retries: MaxLocalRetries::new(raw.roles.worker.max_local_retries)?,
        parallel_units: ParallelUnits::new(raw.roles.worker.parallel_units)?,
    };

    Ok(AbslayConfig {
        project_name: raw.project.name,
        contract_file: raw.project.contract_file,
        lock_file: raw.project.lock_file,
        verification_tier: tier,
        limits,
    })
}

fn validate_raw_config(raw: &RawAbslayConfig) -> Result<(), EngineError> {
    if raw.project.target_language != "rust" {
        return Err(EngineError::UnsupportedFeature(format!(
            "unsupported target_language '{}'",
            raw.project.target_language
        )));
    }
    if !raw.roles.architect.max_usd_per_run.is_finite()
        || raw.roles.architect.max_usd_per_run < 0.0
        || raw.roles.architect.escalation_extra_retries > 5
        || raw.roles.architect.provider_config.is_empty()
        || raw.roles.worker.provider_config.is_empty()
    {
        return Err(EngineError::SchemaValidation(
            "invalid architect/worker role settings".to_string(),
        ));
    }
    let valid_driver = matches!(
        raw.sandbox.driver.as_str(),
        "bubblewrap" | "macos_sandbox_exec" | "oci_container" | "firecracker"
    );
    if !valid_driver {
        return Err(EngineError::SchemaValidation(format!(
            "unknown sandbox driver '{}'",
            raw.sandbox.driver
        )));
    }
    let _ = (
        &raw.sandbox.bwrap_binary,
        &raw.sandbox.oci_runtime,
        raw.sandbox.unshare_net,
        &raw.sandbox.target_seed_dir,
        &raw.sandbox.allowlist_ro_mounts,
        &raw.project.workspace_root,
    );
    Ok(())
}

pub fn load_manifest(manifest_path: &Path) -> Result<ContractManifest, EngineError> {
    let raw_text = fs::read_to_string(manifest_path)
        .map_err(|e| EngineError::IoError(format!("{}: {e}", manifest_path.display())))?;
    let raw: RawContractManifest = serde_json::from_str(&raw_text)
        .map_err(|e| EngineError::SchemaValidation(format!("contract.json: {e}")))?;

    if raw.schema_version != CONTRACT_SCHEMA_VERSION {
        return Err(EngineError::SchemaValidation(format!(
            "unsupported contract schema_version '{}'",
            raw.schema_version
        )));
    }
    if raw.units.is_empty() {
        return Err(EngineError::SchemaValidation(
            "contract.json must declare at least one unit".to_string(),
        ));
    }

    let module_id = ModuleId::parse(&raw.module_id)?;
    let tier = VerificationTier::parse(&raw.verification_tier)?;
    let mut units = Vec::with_capacity(raw.units.len());
    for raw_unit in raw.units {
        units.push(parse_unit(raw_unit)?);
    }

    Ok(ContractManifest {
        module_id,
        crate_path: raw.crate_path,
        interface_file: raw.interface_file,
        test_file: raw.test_file,
        verification_tier: tier,
        upstream_contracts: raw.upstream_contracts,
        integration_test_filter: raw.integration_test_filter,
        units,
    })
}

fn parse_unit(raw: RawUnitContract) -> Result<UnitContract, EngineError> {
    let unit_id = UnitId::parse(&raw.unit_id)?;
    let expected_anchor = AnchorId::for_unit(&unit_id);
    if raw.anchor != expected_anchor.as_str() {
        return Err(EngineError::AnchorIntegrity(format!(
            "unit '{}' anchor '{}' does not match '{}'",
            unit_id.as_str(),
            raw.anchor,
            expected_anchor.as_str()
        )));
    }
    if raw.postconditions.is_empty() || raw.invariants.is_empty() {
        return Err(EngineError::SchemaValidation(format!(
            "unit '{}' must specify non-empty postconditions and invariants",
            unit_id.as_str()
        )));
    }
    let mut deps = Vec::with_capacity(raw.depends_on.len());
    for dep in raw.depends_on {
        deps.push(UnitId::parse(&dep)?);
    }
    let complexity_limits = ComplexityLimits {
        max_lines: MaxLines::new(raw.complexity_limits.max_lines)?,
        max_nesting_depth: MaxNestingDepth::new(raw.complexity_limits.max_nesting_depth)?,
        purity_mode: raw.complexity_limits.purity_mode,
        effect_trait_bounds: raw.complexity_limits.effect_trait_bounds,
    };
    Ok(UnitContract {
        unit_id,
        anchor: expected_anchor,
        item_kind: raw.item_kind,
        item_path: raw.item_path,
        test_filter: raw.test_filter,
        summary: raw.summary,
        depends_on: deps,
        preconditions: raw.preconditions,
        postconditions: raw.postconditions,
        invariants: raw.invariants,
        error_cases: raw.error_cases,
        complexity_limits,
        allowed_imports: raw.allowed_imports,
    })
}
