mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use abslay::DefaultContractEngine;
use abslay::contracts::{
    ContractEngine, Diagnostic, DiagnosticLevel, EngineError, ExitCode, FreezeOptions,
    PatchProvider, ResourceLimits, SlotStage, SlotVerificationOutcome, SlotVerifier, TaskSlice,
    UnitContract, UnitId, UnitWaveStatus,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const TWO_WAVE_LIB_RS: &str = r#"pub fn unit_a(x: u64) -> u64 {
    todo!("abslay:unit:unit_a")
}

pub fn unit_b(x: u64) -> u64 {
    todo!("abslay:unit:unit_b")
}

pub fn unit_c(x: u64) -> u64 {
    todo!("abslay:unit:unit_c")
}

pub fn unit_d(x: u64) -> u64 {
    todo!("abslay:unit:unit_d")
}
"#;

const TWO_WAVE_CONTRACT_JSON: &str = r#"{
  "schema_version": "1.0",
  "module_id": "dag_mod",
  "crate_path": ".",
  "interface_file": "src/lib.rs",
  "test_file": "tests/contract_test.rs",
  "verification_tier": "standard",
  "units": [
    {
      "unit_id": "unit_a",
      "anchor": "abslay:unit:unit_a",
      "item_kind": "free_fn",
      "item_path": "unit_a",
      "test_filter": "test(/^unit_a::/)",
      "summary": "Independent passing wave 1 unit.",
      "depends_on": [],
      "preconditions": [],
      "postconditions": ["returns x.saturating_add(1)"],
      "invariants": ["never panics"],
      "error_cases": [],
      "complexity_limits": { "max_lines": 10, "max_nesting_depth": 2, "purity_mode": "pure", "effect_trait_bounds": [] },
      "allowed_imports": []
    },
    {
      "unit_id": "unit_b",
      "anchor": "abslay:unit:unit_b",
      "item_kind": "free_fn",
      "item_path": "unit_b",
      "test_filter": "test(/^unit_b::/)",
      "summary": "Independent failing wave 1 unit.",
      "depends_on": [],
      "preconditions": [],
      "postconditions": ["returns x.saturating_add(2)"],
      "invariants": ["never panics"],
      "error_cases": [],
      "complexity_limits": { "max_lines": 10, "max_nesting_depth": 2, "purity_mode": "pure", "effect_trait_bounds": [] },
      "allowed_imports": []
    },
    {
      "unit_id": "unit_c",
      "anchor": "abslay:unit:unit_c",
      "item_kind": "free_fn",
      "item_path": "unit_c",
      "test_filter": "test(/^unit_c::/)",
      "summary": "Wave 2 unit depending on passing unit_a.",
      "depends_on": ["unit_a"],
      "preconditions": [],
      "postconditions": ["delegates to unit_a"],
      "invariants": ["never panics"],
      "error_cases": [],
      "complexity_limits": { "max_lines": 10, "max_nesting_depth": 2, "purity_mode": "pure", "effect_trait_bounds": [] },
      "allowed_imports": []
    },
    {
      "unit_id": "unit_d",
      "anchor": "abslay:unit:unit_d",
      "item_kind": "free_fn",
      "item_path": "unit_d",
      "test_filter": "test(/^unit_d::/)",
      "summary": "Wave 2 unit depending on failing unit_b.",
      "depends_on": ["unit_b"],
      "preconditions": [],
      "postconditions": ["delegates to unit_b"],
      "invariants": ["never panics"],
      "error_cases": [],
      "complexity_limits": { "max_lines": 10, "max_nesting_depth": 2, "purity_mode": "pure", "effect_trait_bounds": [] },
      "allowed_imports": []
    }
  ]
}"#;

struct ScriptedProvider {
    seen_attempts: BTreeMap<String, Vec<(u8, usize)>>,
    patches: BTreeMap<String, String>,
}

impl PatchProvider for ScriptedProvider {
    fn next_patch(&mut self, slice: &TaskSlice) -> Result<Vec<u8>, EngineError> {
        let key = slice.unit_id.as_str().to_string();
        self.seen_attempts
            .entry(key.clone())
            .or_default()
            .push((slice.attempt, slice.prior_diagnostics.len()));
        let body = self
            .patches
            .get(&key)
            .cloned()
            .unwrap_or_else(|| "x".to_string());
        serde_json::to_vec(&serde_json::json!({
            "unit_id": key,
            "imports": [],
            "helper_functions": [],
            "function_body_rust": body,
        }))
        .map_err(|e| EngineError::SchemaValidation(e.to_string()))
    }
}

struct ScriptedVerifier {
    fail_unit: String,
    invoked: Mutex<Vec<String>>,
}

impl SlotVerifier for ScriptedVerifier {
    fn verify_slot(
        &self,
        _module_dir: &Path,
        _spliced_source: &str,
        unit: &UnitContract,
        _limits: &ResourceLimits,
    ) -> Result<SlotVerificationOutcome, EngineError> {
        if let Ok(mut guard) = self.invoked.lock() {
            guard.push(unit.unit_id.as_str().to_string());
        }
        if unit.unit_id.as_str() == self.fail_unit {
            return Ok(SlotVerificationOutcome::TestFailed(vec![Diagnostic {
                level: DiagnosticLevel::Error,
                code: "E_TEST".to_string(),
                message: "unit_b test failed".to_string(),
                span_line: None,
            }]));
        }
        Ok(SlotVerificationOutcome::Passed)
    }
}

#[test]
fn dag_wave_commits_passing_branch_escalates_failing_and_blocks_dependent() -> TestResult {
    let module = common::create_basic_module()?;
    module.write_file("src/lib.rs", TWO_WAVE_LIB_RS)?;
    module.write_file("contract.json", TWO_WAVE_CONTRACT_JSON)?;

    let engine = DefaultContractEngine;
    engine.freeze(module.dir.path(), FreezeOptions { force: false })?;

    let manifest = engine.load_manifest(&module.dir.path().join("contract.json"))?;
    let waves = engine.plan_waves(&manifest)?;
    assert_eq!(waves.len(), 2);

    let mut patches = BTreeMap::new();
    patches.insert("unit_a".to_string(), "x.saturating_add(1)".to_string());
    patches.insert("unit_b".to_string(), "x.saturating_add(2)".to_string());
    patches.insert("unit_c".to_string(), "super::unit_a(x)".to_string());
    patches.insert("unit_d".to_string(), "super::unit_b(x)".to_string());

    let mut provider = ScriptedProvider {
        seen_attempts: BTreeMap::new(),
        patches,
    };
    let verifier = ScriptedVerifier {
        fail_unit: "unit_b".to_string(),
        invoked: Mutex::new(Vec::new()),
    };

    let report = engine.run_waves(module.dir.path(), &mut provider, &verifier)?;
    assert_eq!(report.exit_code, ExitCode::EscalationRequired);

    assert_eq!(
        report.unit_statuses.get(&UnitId::parse("unit_a")?),
        Some(&UnitWaveStatus::Committed)
    );
    assert!(matches!(
        report.unit_statuses.get(&UnitId::parse("unit_b")?),
        Some(UnitWaveStatus::Escalated(_))
    ));
    assert_eq!(
        report.unit_statuses.get(&UnitId::parse("unit_c")?),
        Some(&UnitWaveStatus::Committed)
    );
    assert_eq!(
        report.unit_statuses.get(&UnitId::parse("unit_d")?),
        Some(&UnitWaveStatus::Blocked {
            blocked_by: UnitId::parse("unit_b")?,
        })
    );

    // unit_d must never be executed
    assert!(!provider.seen_attempts.contains_key("unit_d"));
    // unit_b must have received prior diagnostics on retry 2
    let b_attempts = provider
        .seen_attempts
        .get("unit_b")
        .ok_or("unit_b must have been attempted")?;
    assert_eq!(b_attempts.len(), 2);
    assert_eq!(b_attempts.first().copied(), Some((1, 0)));
    assert_eq!(b_attempts.get(1).copied(), Some((2, 1)));

    // Committed source must contain unit_a and unit_c hygiene modules, NOT unit_b or unit_d
    let final_src = fs::read_to_string(module.dir.path().join("src/lib.rs"))?;
    assert!(final_src.contains("mod __abslay_unit_unit_a"));
    assert!(final_src.contains("mod __abslay_unit_unit_c"));
    assert!(!final_src.contains("mod __abslay_unit_unit_b"));
    assert!(!final_src.contains("mod __abslay_unit_unit_d"));
    engine.verify(module.dir.path())?;
    Ok(())
}

#[test]
fn plan_waves_rejects_cycles_and_unknown_dependencies_exit_10() -> TestResult {
    let module = common::create_basic_module()?;
    let engine = DefaultContractEngine;

    let cyclic = TWO_WAVE_CONTRACT_JSON.replace(
        "\"unit_id\": \"unit_a\",\n      \"anchor\": \"abslay:unit:unit_a\",\n      \"item_kind\": \"free_fn\",\n      \"item_path\": \"unit_a\",\n      \"test_filter\": \"test(/^unit_a::/)\",\n      \"summary\": \"Independent passing wave 1 unit.\",\n      \"depends_on\": [],",
        "\"unit_id\": \"unit_a\",\n      \"anchor\": \"abslay:unit:unit_a\",\n      \"item_kind\": \"free_fn\",\n      \"item_path\": \"unit_a\",\n      \"test_filter\": \"test(/^unit_a::/)\",\n      \"summary\": \"Independent passing wave 1 unit.\",\n      \"depends_on\": [\"unit_c\"],",
    );
    let path1 = module.write_file("cyclic.json", &cyclic)?;
    let manifest1 = engine.load_manifest(&path1)?;
    let err1 = match engine.plan_waves(&manifest1) {
        Err(e) => e,
        Ok(_) => return Err("cyclic depends_on must fail".into()),
    };
    assert_eq!(err1.exit_code(), ExitCode::ValidationFailed);

    let unknown = common::DEFAULT_CONTRACT_JSON
        .replace("\"depends_on\": []", "\"depends_on\": [\"nonexistent\"]");
    let path2 = module.write_file("unknown.json", &unknown)?;
    let manifest2 = engine.load_manifest(&path2)?;
    let err2 = match engine.plan_waves(&manifest2) {
        Err(e) => e,
        Ok(_) => return Err("unknown dependency must fail".into()),
    };
    assert_eq!(err2.exit_code(), ExitCode::ValidationFailed);
    Ok(())
}

struct TimeoutThenPassVerifier {
    calls: Mutex<u8>,
}

impl SlotVerifier for TimeoutThenPassVerifier {
    fn verify_slot(
        &self,
        _module_dir: &Path,
        _spliced_source: &str,
        _unit: &UnitContract,
        _limits: &ResourceLimits,
    ) -> Result<SlotVerificationOutcome, EngineError> {
        let mut guard = self
            .calls
            .lock()
            .map_err(|_| EngineError::SandboxFailure("mutex poisoned".into()))?;
        *guard = guard.saturating_add(1);
        if *guard == 1 {
            return Ok(SlotVerificationOutcome::Timeout {
                stage: SlotStage::Compile,
                limit_ms: 60_000,
            });
        }
        Ok(SlotVerificationOutcome::Passed)
    }
}

#[test]
fn timeout_consumes_retry_and_subsequent_pass_commits_exit_0() -> TestResult {
    let module = common::create_basic_module()?;
    let engine = DefaultContractEngine;
    engine.freeze(module.dir.path(), FreezeOptions { force: false })?;

    let mut patches = BTreeMap::new();
    patches.insert("add_one".to_string(), "value.saturating_add(1)".to_string());
    let mut provider = ScriptedProvider {
        seen_attempts: BTreeMap::new(),
        patches,
    };
    let verifier = TimeoutThenPassVerifier {
        calls: Mutex::new(0),
    };

    let report = engine.run_waves(module.dir.path(), &mut provider, &verifier)?;
    assert_eq!(report.exit_code, ExitCode::Ok);
    assert_eq!(
        report.unit_statuses.get(&UnitId::parse("add_one")?),
        Some(&UnitWaveStatus::Committed)
    );
    Ok(())
}
