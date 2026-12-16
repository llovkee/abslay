use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::adapter::RustLanguageAdapter;
use crate::config;
use crate::contracts::{
    AbslayConfig, Blake3Hex, ContractEngine, ContractManifest, Diagnostic, DiagnosticLevel,
    EngineError, EscalationReport, EscalationResolution, ExitCode, FreezeOptions,
    HASH_ALGORITHM_BLAKE3, ImplementationPatch, InterfaceProjection, LOCKFILE_SCHEMA_VERSION,
    LanguageAdapter, Lockfile, LockfileFiles, NORMALIZATION_V1, PatchProvider,
    SlotVerificationOutcome, SlotVerifier, UnitContract, UnitId, UnitWaveStatus, WaveRunReport,
};
use crate::dag;

#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultContractEngine;

impl ContractEngine for DefaultContractEngine {
    fn load_config(&self, config_path: &Path) -> Result<AbslayConfig, EngineError> {
        config::load_config(config_path)
    }

    fn load_manifest(&self, manifest_path: &Path) -> Result<ContractManifest, EngineError> {
        config::load_manifest(manifest_path)
    }

    fn freeze(&self, module_dir: &Path, options: FreezeOptions) -> Result<Lockfile, EngineError> {
        let cfg_path = module_dir.join("abslay.toml");
        let cfg = self.load_config(&cfg_path)?;
        let lock_path = module_dir.join(&cfg.lock_file);
        if lock_path.exists() && !options.force {
            return Err(EngineError::LockfileAlreadyExists(lock_path));
        }

        let manifest_path = module_dir.join(&cfg.contract_file);
        let manifest = self.load_manifest(&manifest_path)?;
        dag::plan_waves(&manifest)?;

        let iface_path = module_dir.join(&manifest.interface_file);
        let iface_src = read_string(&iface_path)?;
        let adapter = RustLanguageAdapter;
        adapter.validate_anchors(&iface_src, &manifest)?;
        let (_, projected_blake3) = adapter.project_interface(&iface_src, &manifest)?;

        let lockfile = Lockfile {
            schema_version: LOCKFILE_SCHEMA_VERSION.to_string(),
            hash_algorithm: HASH_ALGORITHM_BLAKE3.to_string(),
            module_id: manifest.module_id.clone(),
            files: LockfileFiles {
                abslay_toml_blake3: hash_file(&cfg_path)?,
                contract_json_blake3: hash_file(&manifest_path)?,
                test_file_blake3: hash_file(&module_dir.join(&manifest.test_file))?,
            },
            interface_projection: InterfaceProjection {
                source_file: manifest.interface_file.display().to_string(),
                normalization: NORMALIZATION_V1.to_string(),
                projected_blake3,
            },
        };

        let serialized = serde_json::to_string_pretty(&lockfile)
            .map_err(|e| EngineError::SchemaValidation(format!("lockfile serialize: {e}")))?;
        fs::write(&lock_path, serialized)
            .map_err(|e| EngineError::IoError(format!("{}: {e}", lock_path.display())))?;
        Ok(lockfile)
    }

    fn verify(&self, module_dir: &Path) -> Result<(), EngineError> {
        let mut active_stack = BTreeSet::new();
        let mut verified_cache = BTreeSet::new();
        verify_recursive(self, module_dir, &mut active_stack, &mut verified_cache)
    }

    fn plan_waves(&self, manifest: &ContractManifest) -> Result<Vec<Vec<UnitId>>, EngineError> {
        dag::plan_waves(manifest)
    }

    fn run_waves(
        &self,
        module_dir: &Path,
        provider: &mut dyn PatchProvider,
        verifier: &dyn SlotVerifier,
    ) -> Result<WaveRunReport, EngineError> {
        self.verify(module_dir)?;
        let cfg = self.load_config(&module_dir.join("abslay.toml"))?;
        let manifest = self.load_manifest(&module_dir.join(&cfg.contract_file))?;
        let lockfile = read_lockfile(&module_dir.join(&cfg.lock_file))?;
        let waves = self.plan_waves(&manifest)?;

        let mut statuses: BTreeMap<UnitId, UnitWaveStatus> = BTreeMap::new();
        let mut blocked_roots: BTreeMap<UnitId, UnitId> = BTreeMap::new();
        let mut has_escalation = false;

        for wave in waves {
            let iface_path = module_dir.join(&manifest.interface_file);
            let wave_base_src = read_string(&iface_path)?;
            let mut wave_patches: BTreeMap<UnitId, ImplementationPatch> = BTreeMap::new();

            for unit_id in wave {
                let unit = find_unit(&manifest, &unit_id)?;
                if let Some(root) = find_blocking_dep(unit, &blocked_roots) {
                    blocked_roots.insert(unit_id.clone(), root.clone());
                    statuses.insert(unit_id, UnitWaveStatus::Blocked { blocked_by: root });
                    continue;
                }

                let slot_ctx = SlotContext {
                    module_dir,
                    base_source: &wave_base_src,
                    manifest: &manifest,
                    lockfile: &lockfile,
                    cfg: &cfg,
                };
                match execute_unit_slot(&slot_ctx, unit, provider, verifier)? {
                    SlotRunResult::Passed(patch) => {
                        wave_patches.insert(unit_id, patch);
                    }
                    SlotRunResult::Escalated(report) => {
                        has_escalation = true;
                        blocked_roots.insert(unit_id.clone(), unit_id.clone());
                        statuses.insert(unit_id, UnitWaveStatus::Escalated(report));
                    }
                }
            }

            commit_wave_patches(&iface_path, &wave_base_src, &manifest, &wave_patches)?;
            for committed_id in wave_patches.into_keys() {
                statuses.insert(committed_id, UnitWaveStatus::Committed);
            }
        }

        let exit_code = if has_escalation {
            ExitCode::EscalationRequired
        } else {
            ExitCode::Ok
        };
        Ok(WaveRunReport {
            unit_statuses: statuses,
            exit_code,
        })
    }
}

enum SlotRunResult {
    Passed(ImplementationPatch),
    Escalated(EscalationReport),
}

struct SlotContext<'a> {
    module_dir: &'a Path,
    base_source: &'a str,
    manifest: &'a ContractManifest,
    lockfile: &'a Lockfile,
    cfg: &'a AbslayConfig,
}

fn execute_unit_slot(
    ctx: &SlotContext<'_>,
    unit: &UnitContract,
    provider: &mut dyn PatchProvider,
    verifier: &dyn SlotVerifier,
) -> Result<SlotRunResult, EngineError> {
    let adapter = RustLanguageAdapter;
    let max_attempts = ctx.cfg.limits.max_local_retries.get();
    let mut prior_diagnostics: Vec<Diagnostic> = Vec::new();

    for attempt in 1..=max_attempts {
        let slice = adapter.extract_slice(
            ctx.base_source,
            ctx.manifest,
            &unit.unit_id,
            attempt,
            max_attempts,
            &prior_diagnostics,
        )?;
        let raw_patch = provider.next_patch(&slice)?;

        let patch = match adapter.validate_patch_ast(&raw_patch, unit, &ctx.cfg.limits) {
            Ok(p) => p,
            Err(diags) => {
                prior_diagnostics = diags;
                continue;
            }
        };

        let spliced = adapter.splice_hygiene_patch(ctx.base_source, ctx.manifest, &patch)?;
        let (_, projected) = adapter.project_interface(&spliced, ctx.manifest)?;
        if projected != ctx.lockfile.interface_projection.projected_blake3 {
            prior_diagnostics = vec![Diagnostic {
                level: DiagnosticLevel::Error,
                code: "E_PROJECTION_DRIFT".to_string(),
                message: "spliced patch altered projected interface digest".to_string(),
                span_line: None,
            }];
            continue;
        }

        match verifier.verify_slot(ctx.module_dir, &spliced, unit, &ctx.cfg.limits)? {
            SlotVerificationOutcome::Passed => return Ok(SlotRunResult::Passed(patch)),
            SlotVerificationOutcome::CompileFailed(diags)
            | SlotVerificationOutcome::TestFailed(diags) => {
                prior_diagnostics = diags;
            }
            SlotVerificationOutcome::Timeout { stage, limit_ms } => {
                prior_diagnostics = vec![Diagnostic {
                    level: DiagnosticLevel::Error,
                    code: "E_TIMEOUT".to_string(),
                    message: format!("slot timed out during {stage:?} after {limit_ms}ms"),
                    span_line: None,
                }];
            }
        }
    }

    let report = EscalationReport {
        module_id: ctx.manifest.module_id.clone(),
        unit_id: unit.unit_id.clone(),
        failed_attempts: max_attempts,
        resolution: EscalationResolution::EnrichHint {
            algorithmic_hint: "Retries exhausted; inspect prior_diagnostics.".to_string(),
            avoid_patterns: vec!["failing_test_or_guard".to_string()],
        },
    };
    Ok(SlotRunResult::Escalated(report))
}

fn commit_wave_patches(
    iface_path: &Path,
    base_source: &str,
    manifest: &ContractManifest,
    patches: &BTreeMap<UnitId, ImplementationPatch>,
) -> Result<(), EngineError> {
    if patches.is_empty() {
        return Ok(());
    }
    let adapter = RustLanguageAdapter;
    let mut current = base_source.to_string();
    for patch in patches.values() {
        current = adapter.splice_hygiene_patch(&current, manifest, patch)?;
    }
    fs::write(iface_path, current)
        .map_err(|e| EngineError::IoError(format!("{}: {e}", iface_path.display())))
}

fn verify_recursive(
    engine: &DefaultContractEngine,
    module_dir: &Path,
    active_stack: &mut BTreeSet<PathBuf>,
    verified_cache: &mut BTreeSet<PathBuf>,
) -> Result<(), EngineError> {
    let canon = fs::canonicalize(module_dir)
        .map_err(|e| EngineError::IoError(format!("{}: {e}", module_dir.display())))?;
    if verified_cache.contains(&canon) {
        return Ok(());
    }
    if !active_stack.insert(canon.clone()) {
        return Err(EngineError::CyclicGraph(format!(
            "cyclic upstream_contracts reference at {}",
            canon.display()
        )));
    }

    let cfg_path = canon.join("abslay.toml");
    let cfg = engine.load_config(&cfg_path)?;
    let manifest_path = canon.join(&cfg.contract_file);
    let manifest = engine.load_manifest(&manifest_path)?;
    dag::plan_waves(&manifest)?;

    for upstream in &manifest.upstream_contracts {
        let up_dir = if upstream.is_absolute() {
            upstream.clone()
        } else {
            canon.join(upstream)
        };
        verify_recursive(engine, &up_dir, active_stack, verified_cache)?;
    }

    let lock_path = canon.join(&cfg.lock_file);
    let lock = read_lockfile(&lock_path)?;
    validate_lockfile_metadata(&lock, &manifest)?;
    verify_file_digest("abslay.toml", &cfg_path, &lock.files.abslay_toml_blake3)?;
    verify_file_digest(
        "contract.json",
        &manifest_path,
        &lock.files.contract_json_blake3,
    )?;
    verify_file_digest(
        &manifest.test_file.display().to_string(),
        &canon.join(&manifest.test_file),
        &lock.files.test_file_blake3,
    )?;

    let iface_src = read_string(&canon.join(&manifest.interface_file))?;
    let adapter = RustLanguageAdapter;
    let (_, actual_proj) = adapter.project_interface(&iface_src, &manifest)?;
    if actual_proj != lock.interface_projection.projected_blake3 {
        return Err(EngineError::DigestMismatch {
            file: manifest.interface_file.display().to_string(),
            expected: lock
                .interface_projection
                .projected_blake3
                .as_str()
                .to_string(),
            actual: actual_proj.as_str().to_string(),
        });
    }
    adapter.validate_hygiene_modules(&iface_src, &manifest)?;

    active_stack.remove(&canon);
    verified_cache.insert(canon);
    Ok(())
}

fn find_unit<'a>(
    manifest: &'a ContractManifest,
    unit_id: &UnitId,
) -> Result<&'a UnitContract, EngineError> {
    manifest
        .units
        .iter()
        .find(|u| &u.unit_id == unit_id)
        .ok_or_else(|| EngineError::AnchorIntegrity(format!("unknown unit '{}'", unit_id.as_str())))
}

fn find_blocking_dep(
    unit: &UnitContract,
    blocked_roots: &BTreeMap<UnitId, UnitId>,
) -> Option<UnitId> {
    for dep in &unit.depends_on {
        if let Some(root) = blocked_roots.get(dep) {
            return Some(root.clone());
        }
    }
    None
}

fn read_lockfile(lock_path: &Path) -> Result<Lockfile, EngineError> {
    if !lock_path.exists() {
        return Err(EngineError::LockfileMissing(lock_path.to_path_buf()));
    }
    let text = read_string(lock_path)?;
    let lock: Lockfile = serde_json::from_str(&text)
        .map_err(|e| EngineError::SchemaValidation(format!("abslay.lock: {e}")))?;
    Blake3Hex::parse(lock.files.abslay_toml_blake3.as_str())?;
    Blake3Hex::parse(lock.files.contract_json_blake3.as_str())?;
    Blake3Hex::parse(lock.files.test_file_blake3.as_str())?;
    Blake3Hex::parse(lock.interface_projection.projected_blake3.as_str())?;
    Ok(lock)
}

fn validate_lockfile_metadata(
    lock: &Lockfile,
    manifest: &ContractManifest,
) -> Result<(), EngineError> {
    if lock.schema_version != LOCKFILE_SCHEMA_VERSION
        || lock.hash_algorithm != HASH_ALGORITHM_BLAKE3
        || lock.module_id != manifest.module_id
        || lock.interface_projection.normalization != NORMALIZATION_V1
        || lock.interface_projection.source_file != manifest.interface_file.display().to_string()
    {
        return Err(EngineError::ProjectionIntegrity(
            "abslay.lock metadata does not match contract manifest".to_string(),
        ));
    }
    Ok(())
}

fn verify_file_digest(label: &str, path: &Path, expected: &Blake3Hex) -> Result<(), EngineError> {
    let actual = hash_file(path)?;
    if &actual != expected {
        return Err(EngineError::DigestMismatch {
            file: label.to_string(),
            expected: expected.as_str().to_string(),
            actual: actual.as_str().to_string(),
        });
    }
    Ok(())
}

fn hash_file(path: &Path) -> Result<Blake3Hex, EngineError> {
    let bytes =
        fs::read(path).map_err(|e| EngineError::IoError(format!("{}: {e}", path.display())))?;
    let hex = blake3::hash(&bytes).to_hex().to_string();
    Blake3Hex::parse(&hex)
}

fn read_string(path: &Path) -> Result<String, EngineError> {
    fs::read_to_string(path).map_err(|e| EngineError::IoError(format!("{}: {e}", path.display())))
}
