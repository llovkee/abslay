mod common;

use std::fs;

use abslay::contracts::{
    ContractEngine, EngineError, ExitCode, FreezeOptions, HASH_ALGORITHM_BLAKE3,
    ImplementationPatch, LOCKFILE_SCHEMA_VERSION, LanguageAdapter, NORMALIZATION_V1, UnitId,
};
use abslay::{DefaultContractEngine, RustLanguageAdapter};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn freeze_writes_lockfile_and_refuses_overwrite_without_force() -> TestResult {
    let module = common::create_basic_module()?;
    let engine = DefaultContractEngine;

    let lock = engine.freeze(module.dir.path(), FreezeOptions { force: false })?;
    assert_eq!(lock.schema_version, LOCKFILE_SCHEMA_VERSION);
    assert_eq!(lock.hash_algorithm, HASH_ALGORITHM_BLAKE3);
    assert_eq!(lock.interface_projection.normalization, NORMALIZATION_V1);

    let lock_bytes_before = fs::read_to_string(module.dir.path().join("abslay.lock"))?;

    let err = match engine.freeze(module.dir.path(), FreezeOptions { force: false }) {
        Err(e) => e,
        Ok(_) => return Err("freeze without --force must fail when lockfile exists".into()),
    };
    assert!(matches!(err, EngineError::LockfileAlreadyExists(_)));
    assert_eq!(err.exit_code(), ExitCode::ValidationFailed);

    let lock_bytes_after = fs::read_to_string(module.dir.path().join("abslay.lock"))?;
    assert_eq!(lock_bytes_before, lock_bytes_after);

    let forced = engine.freeze(module.dir.path(), FreezeOptions { force: true })?;
    assert_eq!(forced, lock);
    engine.verify(module.dir.path())?;
    Ok(())
}

#[test]
fn projection_is_invariant_under_valid_splice_and_comments() -> TestResult {
    let module = common::create_basic_module()?;
    let engine = DefaultContractEngine;
    let adapter = RustLanguageAdapter;

    let lock = engine.freeze(module.dir.path(), FreezeOptions { force: false })?;
    let manifest = engine.load_manifest(&module.dir.path().join("contract.json"))?;

    let patch = ImplementationPatch {
        unit_id: UnitId::parse("add_one")?,
        imports: vec![],
        helper_functions: vec![],
        function_body_rust: "value.saturating_add(1)".to_string(),
    };
    let spliced = adapter.splice_hygiene_patch(common::DEFAULT_LIB_RS, &manifest, &patch)?;
    let with_comment = format!("// harmless interface comment\n{spliced}");
    module.write_file("src/lib.rs", &with_comment)?;

    let (_, projected_after) = adapter.project_interface(&with_comment, &manifest)?;
    assert_eq!(projected_after, lock.interface_projection.projected_blake3);
    engine.verify(module.dir.path())?;
    Ok(())
}

#[test]
fn verify_detects_interface_tamper_rogue_mod_and_bad_anchor_body() -> TestResult {
    let module = common::create_basic_module()?;
    let engine = DefaultContractEngine;
    engine.freeze(module.dir.path(), FreezeOptions { force: false })?;

    // 1. Signature tamper outside hygiene module
    let sig_tampered = common::DEFAULT_LIB_RS.replace("pub fn add_one", "pub fn add_two");
    module.write_file("src/lib.rs", &sig_tampered)?;
    let err1 = match engine.verify(module.dir.path()) {
        Err(e) => e,
        Ok(_) => return Err("signature tamper must fail verify".into()),
    };
    assert_eq!(err1.exit_code(), ExitCode::IntegrityMismatch);

    // 2. Undeclared rogue hygiene module
    let rogue_mod = format!(
        "{}\nmod __abslay_unit_rogue {{ pub fn leak() {{}} }}\n",
        common::DEFAULT_LIB_RS
    );
    module.write_file("src/lib.rs", &rogue_mod)?;
    let err2 = match engine.verify(module.dir.path()) {
        Err(e) => e,
        Ok(_) => return Err("undeclared hygiene module must fail verify".into()),
    };
    assert_eq!(err2.exit_code(), ExitCode::IntegrityMismatch);

    // 3. Non-private hygiene module or unsafe inside declared hygiene module
    let unsafe_hygiene = r#"pub type Counter = u64;

pub fn add_one(value: Counter) -> Counter {
    __abslay_unit_add_one::execute(value)
}

mod __abslay_unit_add_one {
    pub(super) fn execute(value: super::Counter) -> super::Counter {
        unsafe { value }
    }
}
"#;
    module.write_file("src/lib.rs", unsafe_hygiene)?;
    let err3 = match engine.verify(module.dir.path()) {
        Err(e) => e,
        Ok(_) => return Err("unsafe inside hygiene module must fail verify".into()),
    };
    assert_eq!(err3.exit_code(), ExitCode::IntegrityMismatch);

    // 4. Non-delegating arbitrary body inside anchored unit
    let non_delegating = r#"pub type Counter = u64;

pub fn add_one(value: Counter) -> Counter {
    value.saturating_add(99)
}
"#;
    module.write_file("src/lib.rs", non_delegating)?;
    let err4 = match engine.verify(module.dir.path()) {
        Err(e) => e,
        Ok(_) => return Err("non-delegating anchored body must fail verify".into()),
    };
    assert_eq!(err4.exit_code(), ExitCode::IntegrityMismatch);
    Ok(())
}

#[test]
fn rejects_duplicate_and_orphan_anchors_exit_10() -> TestResult {
    let module = common::create_basic_module()?;
    let engine = DefaultContractEngine;

    let duplicate = r#"pub type Counter = u64;
pub fn add_one(value: Counter) -> Counter { todo!("abslay:unit:add_one") }
pub fn add_one_dup(value: Counter) -> Counter { todo!("abslay:unit:add_one") }
"#;
    module.write_file("src/lib.rs", duplicate)?;
    let err1 = match engine.freeze(module.dir.path(), FreezeOptions { force: true }) {
        Err(e) => e,
        Ok(_) => return Err("duplicate anchor must fail freeze".into()),
    };
    assert_eq!(err1.exit_code(), ExitCode::ValidationFailed);

    let orphan = r#"pub type Counter = u64;
pub fn add_one(value: Counter) -> Counter { todo!("abslay:unit:add_one") }
pub fn extra(value: Counter) -> Counter { todo!("abslay:unit:orphan_unit") }
"#;
    module.write_file("src/lib.rs", orphan)?;
    let err2 = match engine.freeze(module.dir.path(), FreezeOptions { force: true }) {
        Err(e) => e,
        Ok(_) => return Err("orphan anchor must fail freeze".into()),
    };
    assert_eq!(err2.exit_code(), ExitCode::ValidationFailed);
    Ok(())
}

#[test]
fn verify_validates_upstream_contracts_recursively_and_detects_cycles() -> TestResult {
    let upstream = common::create_basic_module()?;
    let downstream = common::create_basic_module()?;
    let engine = DefaultContractEngine;

    engine.freeze(upstream.dir.path(), FreezeOptions { force: false })?;

    let upstream_path = upstream.dir.path().display().to_string();
    let ds_contract = common::DEFAULT_CONTRACT_JSON.replace(
        "\"verification_tier\": \"standard\",",
        &format!(
            "\"verification_tier\": \"standard\",\n  \"upstream_contracts\": [\"{upstream_path}\"],",
        ),
    );
    downstream.write_file("contract.json", &ds_contract)?;
    engine.freeze(downstream.dir.path(), FreezeOptions { force: false })?;
    engine.verify(downstream.dir.path())?;

    // Tamper upstream test file -> downstream verify fails with exit code 20
    upstream.write_file("tests/contract_test.rs", "// tampered\n")?;
    let err_tamper = match engine.verify(downstream.dir.path()) {
        Err(e) => e,
        Ok(_) => return Err("tampered upstream must fail downstream verify".into()),
    };
    assert_eq!(err_tamper.exit_code(), ExitCode::IntegrityMismatch);

    // Introduce upstream cycle -> fails with exit code 10
    let ds_path = downstream.dir.path().display().to_string();
    let up_cycle = common::DEFAULT_CONTRACT_JSON.replace(
        "\"verification_tier\": \"standard\",",
        &format!(
            "\"verification_tier\": \"standard\",\n  \"upstream_contracts\": [\"{ds_path}\"],",
        ),
    );
    upstream.write_file("contract.json", &up_cycle)?;
    let err_cycle = match engine.verify(downstream.dir.path()) {
        Err(e) => e,
        Ok(_) => return Err("cyclic upstream_contracts must fail with exit code 10".into()),
    };
    assert_eq!(err_cycle.exit_code(), ExitCode::ValidationFailed);
    Ok(())
}
