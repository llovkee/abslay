use crate::ast_guard;
use crate::ast_proj;
use crate::ast_slice;
use crate::contracts::{
    Blake3Hex, ContractManifest, Diagnostic, EngineError, ImplementationPatch, LanguageAdapter,
    ResourceLimits, TaskSlice, UnitContract, UnitId,
};

#[derive(Debug, Default, Clone, Copy)]
pub struct RustLanguageAdapter;

impl LanguageAdapter for RustLanguageAdapter {
    fn validate_anchors(
        &self,
        source: &str,
        manifest: &ContractManifest,
    ) -> Result<(), EngineError> {
        ast_proj::validate_anchors(source, manifest)
    }

    fn project_interface(
        &self,
        source: &str,
        manifest: &ContractManifest,
    ) -> Result<(String, Blake3Hex), EngineError> {
        ast_proj::project_interface(source, manifest)
    }

    fn extract_slice(
        &self,
        source: &str,
        manifest: &ContractManifest,
        unit_id: &UnitId,
        attempt: u8,
        max_attempts: u8,
        prior_diagnostics: &[Diagnostic],
    ) -> Result<TaskSlice, EngineError> {
        ast_slice::extract_slice(
            source,
            manifest,
            unit_id,
            attempt,
            max_attempts,
            prior_diagnostics,
        )
    }

    fn validate_patch_ast(
        &self,
        patch_json_bytes: &[u8],
        unit: &UnitContract,
        limits: &ResourceLimits,
    ) -> Result<ImplementationPatch, Vec<Diagnostic>> {
        ast_guard::validate_patch_ast(patch_json_bytes, unit, limits)
    }

    fn validate_hygiene_modules(
        &self,
        source: &str,
        manifest: &ContractManifest,
    ) -> Result<(), EngineError> {
        ast_guard::validate_hygiene_modules(source, manifest)
    }

    fn splice_hygiene_patch(
        &self,
        source: &str,
        manifest: &ContractManifest,
        patch: &ImplementationPatch,
    ) -> Result<String, EngineError> {
        ast_proj::splice_hygiene_patch(source, manifest, patch)
    }
}
