mod common;

use abslay::contracts::{
    CompileTimeoutSecs, ContractEngine, LanguageAdapter, MaxLocalRetries, ParallelUnits,
    PatchSizeLimit, PerTestTimeoutMs, ResourceLimits, UnitId,
};
use abslay::{DefaultContractEngine, RustLanguageAdapter};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn default_limits() -> Result<ResourceLimits, Box<dyn std::error::Error>> {
    Ok(ResourceLimits {
        max_patch_bytes: PatchSizeLimit::new(65_536)?,
        compile_timeout_secs: CompileTimeoutSecs::new(60)?,
        per_test_timeout_ms: PerTestTimeoutMs::new(5_000)?,
        max_local_retries: MaxLocalRetries::new(3)?,
        parallel_units: ParallelUnits::new(2)?,
    })
}

fn patch_json(
    imports: &[&str],
    helpers: &[&str],
    body: &str,
) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(&serde_json::json!({
        "unit_id": "add_one",
        "imports": imports,
        "helper_functions": helpers,
        "function_body_rust": body,
    }))
}

#[test]
fn ast_guard_rejects_unsafe_macros_lint_suppressions_and_paths() -> TestResult {
    let module = common::create_basic_module()?;
    let engine = DefaultContractEngine;
    let adapter = RustLanguageAdapter;
    let manifest = engine.load_manifest(&module.dir.path().join("contract.json"))?;
    let unit = manifest.units.first().ok_or("missing synthetic unit")?;
    let limits = default_limits()?;

    let bad_bodies = [
        "unsafe { value }",
        "panic!(\"boom\")",
        "todo!()",
        "let _ = include_bytes!(\"/etc/passwd\"); value",
        "let _ = ::std::fs::read(\"/etc/passwd\"); value",
        "let _ = std::thread::spawn(|| {}); value",
        "#[allow(clippy::all)] { value }",
        "#[expect(unused_variables)] { value }",
        "#[cfg_attr(all(), allow(clippy::unwrap_used))] { value }",
        "static mut COUNTER: u64 = 0; value",
    ];

    for body in bad_bodies {
        let bytes = patch_json(&[], &[], body)?;
        let res = adapter.validate_patch_ast(&bytes, unit, &limits);
        assert!(
            res.is_err(),
            "expected AST guard rejection for body: {body}"
        );
    }

    let macro_helper = patch_json(
        &[],
        &["macro_rules! sneaky { () => { unsafe { 1 } }; }"],
        "value",
    )?;
    assert!(
        adapter
            .validate_patch_ast(&macro_helper, unit, &limits)
            .is_err()
    );

    let extern_crate_helper = patch_json(&[], &["extern crate std;"], "value")?;
    assert!(
        adapter
            .validate_patch_ast(&extern_crate_helper, unit, &limits)
            .is_err()
    );

    let wildcard_import = patch_json(&["std::collections::*"], &[], "value")?;
    assert!(
        adapter
            .validate_patch_ast(&wildcard_import, unit, &limits)
            .is_err()
    );

    let unlisted_import = patch_json(&["std::cmp::min"], &[], "value")?;
    assert!(
        adapter
            .validate_patch_ast(&unlisted_import, unit, &limits)
            .is_err()
    );

    Ok(())
}

#[test]
fn ast_guard_enforces_prettyplease_lines_nesting_and_payload_size() -> TestResult {
    let module = common::create_basic_module()?;
    let engine = DefaultContractEngine;
    let adapter = RustLanguageAdapter;
    let manifest = engine.load_manifest(&module.dir.path().join("contract.json"))?;
    let unit = manifest.units.first().ok_or("missing synthetic unit")?;
    let limits = default_limits()?;

    // Minified single-line function with > 10 statements after prettyplease formatting
    let minified = "let a1 = value.saturating_add(1); let a2 = a1.saturating_add(1); \
        let a3 = a2.saturating_add(1); let a4 = a3.saturating_add(1); \
        let a5 = a4.saturating_add(1); let a6 = a5.saturating_add(1); \
        let a7 = a6.saturating_add(1); let a8 = a7.saturating_add(1); \
        let a9 = a8.saturating_add(1); let a10 = a9.saturating_add(1); \
        let a11 = a10.saturating_add(1); a11";
    let minified_bytes = patch_json(&[], &[], minified)?;
    assert!(
        adapter
            .validate_patch_ast(&minified_bytes, unit, &limits)
            .is_err()
    );

    // Nesting depth > 2 via match -> loop -> closure
    let deep_nesting =
        "match value { 0 => { loop { let f = || { 1u64 }; break f(); } } _ => value }";
    let deep_bytes = patch_json(&[], &[], deep_nesting)?;
    assert!(
        adapter
            .validate_patch_ast(&deep_bytes, unit, &limits)
            .is_err()
    );

    // Payload exceeding 64 KiB
    let huge_body = " ".repeat(70_000);
    let huge_bytes = patch_json(&[], &[], &huge_body)?;
    assert!(
        adapter
            .validate_patch_ast(&huge_bytes, unit, &limits)
            .is_err()
    );

    // Malformed JSON
    assert!(
        adapter
            .validate_patch_ast(b"{not-json", unit, &limits)
            .is_err()
    );

    Ok(())
}

#[test]
fn extract_slice_flattens_aliases_and_port_traits_for_pure_and_orchestrated() -> TestResult {
    let module = common::create_basic_module()?;
    let port_lib = r#"pub type Counter = u64;

pub trait ClockPort {
    type Tick;
    fn now(&self) -> Self::Tick;
}

pub fn add_one(value: Counter) -> Counter {
    todo!("abslay:unit:add_one")
}

pub fn tick_count<C: ClockPort<Tick = u64>>(clock: &C) -> Counter {
    todo!("abslay:unit:tick_count")
}
"#;
    let port_contract = r#"{
  "schema_version": "1.0",
  "module_id": "synthetic_port",
  "crate_path": ".",
  "interface_file": "src/lib.rs",
  "test_file": "tests/contract_test.rs",
  "verification_tier": "standard",
  "units": [
    {
      "unit_id": "add_one",
      "anchor": "abslay:unit:add_one",
      "item_kind": "free_fn",
      "item_path": "add_one",
      "test_filter": "test(/^unit_add_one::/)",
      "summary": "Adds one using saturating arithmetic.",
      "depends_on": [],
      "preconditions": [],
      "postconditions": ["returns value.saturating_add(1)"],
      "invariants": ["pure deterministic transition"],
      "error_cases": [],
      "complexity_limits": {
        "max_lines": 10,
        "max_nesting_depth": 2,
        "purity_mode": "pure",
        "effect_trait_bounds": []
      },
      "allowed_imports": []
    },
    {
      "unit_id": "tick_count",
      "anchor": "abslay:unit:tick_count",
      "item_kind": "free_fn",
      "item_path": "tick_count",
      "test_filter": "test(/^unit_tick_count::/)",
      "summary": "Reads current tick from ClockPort.",
      "depends_on": ["add_one"],
      "preconditions": [],
      "postconditions": ["delegates to clock.now()"],
      "invariants": ["no direct OS clock calls"],
      "error_cases": [],
      "complexity_limits": {
        "max_lines": 10,
        "max_nesting_depth": 2,
        "purity_mode": "port_orchestrated",
        "effect_trait_bounds": ["ClockPort"]
      },
      "allowed_imports": []
    }
  ]
}"#;
    module.write_file("src/lib.rs", port_lib)?;
    let contract_path = module.write_file("contract.json", port_contract)?;

    let engine = DefaultContractEngine;
    let adapter = RustLanguageAdapter;
    let manifest = engine.load_manifest(&contract_path)?;

    let pure_slice =
        adapter.extract_slice(port_lib, &manifest, &UnitId::parse("add_one")?, 1, 3, &[])?;
    assert!(pure_slice.expanded_port_traits_rust.is_empty());
    assert!(!pure_slice.arithmetic_invariants.is_empty());
    assert!(pure_slice.reachable_types_rust.contains("u64"));

    let port_slice = adapter.extract_slice(
        port_lib,
        &manifest,
        &UnitId::parse("tick_count")?,
        1,
        3,
        &[],
    )?;
    assert!(port_slice.expanded_port_traits_rust.contains("ClockPort"));
    assert!(port_slice.expanded_port_traits_rust.contains("fn now"));
    assert!(!port_slice.arithmetic_invariants.is_empty());
    Ok(())
}
