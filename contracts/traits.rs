use std::path::Path;

use crate::contracts::errors::EngineError;
use crate::contracts::types::{
    AbslayConfig, Blake3Hex, ContractManifest, Diagnostic, FreezeOptions, ImplementationPatch,
    Lockfile, ResourceLimits, SlotVerificationOutcome, TaskSlice, UnitContract, UnitId,
    WaveRunReport,
};

pub trait LanguageAdapter {
    fn validate_anchors(
        &self,
        source: &str,
        manifest: &ContractManifest,
    ) -> Result<(), EngineError>;

    fn project_interface(
        &self,
        source: &str,
        manifest: &ContractManifest,
    ) -> Result<(String, Blake3Hex), EngineError>;

    fn extract_slice(
        &self,
        source: &str,
        manifest: &ContractManifest,
        unit_id: &UnitId,
        attempt: u8,
        max_attempts: u8,
        prior_diagnostics: &[Diagnostic],
    ) -> Result<TaskSlice, EngineError>;

    fn validate_patch_ast(
        &self,
        patch_json_bytes: &[u8],
        unit: &UnitContract,
        limits: &ResourceLimits,
    ) -> Result<ImplementationPatch, Vec<Diagnostic>>;

    fn validate_hygiene_modules(
        &self,
        source: &str,
        manifest: &ContractManifest,
    ) -> Result<(), EngineError>;

    fn splice_hygiene_patch(
        &self,
        source: &str,
        manifest: &ContractManifest,
        patch: &ImplementationPatch,
    ) -> Result<String, EngineError>;
}

pub trait SlotVerifier {
    fn verify_slot(
        &self,
        module_dir: &Path,
        spliced_source: &str,
        unit: &UnitContract,
        limits: &ResourceLimits,
    ) -> Result<SlotVerificationOutcome, EngineError>;
}

pub trait PatchProvider {
    fn next_patch(&mut self, slice: &TaskSlice) -> Result<Vec<u8>, EngineError>;
}

pub trait ContractEngine {
    fn load_config(&self, config_path: &Path) -> Result<AbslayConfig, EngineError>;

    fn load_manifest(&self, manifest_path: &Path) -> Result<ContractManifest, EngineError>;

    fn freeze(&self, module_dir: &Path, options: FreezeOptions) -> Result<Lockfile, EngineError>;

    fn verify(&self, module_dir: &Path) -> Result<(), EngineError>;

    fn plan_waves(&self, manifest: &ContractManifest) -> Result<Vec<Vec<UnitId>>, EngineError>;

    fn run_waves(
        &self,
        module_dir: &Path,
        provider: &mut dyn PatchProvider,
        verifier: &dyn SlotVerifier,
    ) -> Result<WaveRunReport, EngineError>;
}
