mod common;

use abslay::DefaultContractEngine;
use abslay::contracts::{
    Blake3Hex, CompileTimeoutSecs, ContractEngine, EngineError, ExitCode,
    MAX_COMPILE_TIMEOUT_SECS_CEILING, MAX_LINES_CEILING, MAX_LOCAL_RETRIES_CEILING,
    MAX_NESTING_DEPTH_CEILING, MAX_PATCH_BYTES_CEILING, MIN_PER_TEST_TIMEOUT_MS, MaxLines,
    MaxLocalRetries, MaxNestingDepth, ParallelUnits, PatchSizeLimit, PerTestTimeoutMs, UnitId,
    VerificationTier,
};
use proptest::prelude::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

proptest! {
    #[test]
    fn unit_id_accepts_valid_snake_case(raw in "[a-z0-9_]{1,32}") {
        let parsed = UnitId::parse(&raw);
        prop_assert!(parsed.is_ok());
        if let Ok(id) = parsed {
            prop_assert_eq!(id.as_str(), raw.as_str());
        }
    }

    #[test]
    fn unit_id_rejects_invalid_chars(raw in ".*[A-Z\\- /!].*") {
        let parsed = UnitId::parse(&raw);
        prop_assert!(parsed.is_err());
    }

    #[test]
    fn blake3_hex_accepts_64_lowercase_hex(raw in "[0-9a-f]{64}") {
        let parsed = Blake3Hex::parse(&raw);
        prop_assert!(parsed.is_ok());
    }

    #[test]
    fn patch_size_limit_enforces_bounds(bytes in 0usize..131_072) {
        let res = PatchSizeLimit::new(bytes);
        if (1..=MAX_PATCH_BYTES_CEILING).contains(&bytes) {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn compile_timeout_enforces_bounds(secs in 0u64..600) {
        let res = CompileTimeoutSecs::new(secs);
        if (1..=MAX_COMPILE_TIMEOUT_SECS_CEILING).contains(&secs) {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn complexity_and_retry_bounds(
        lines in 0u8..64,
        depth in 0u8..8,
        retries in 0u8..20,
    ) {
        prop_assert_eq!(MaxLines::new(lines).is_ok(), (1..=MAX_LINES_CEILING).contains(&lines));
        prop_assert_eq!(MaxNestingDepth::new(depth).is_ok(), depth <= MAX_NESTING_DEPTH_CEILING);
        prop_assert_eq!(MaxLocalRetries::new(retries).is_ok(), (1..=MAX_LOCAL_RETRIES_CEILING).contains(&retries));
    }
}

#[test]
fn rejects_zero_concurrency_and_low_test_timeout() {
    assert!(ParallelUnits::new(0).is_err());
    assert!(ParallelUnits::new(1).is_ok());
    assert!(PerTestTimeoutMs::new(0).is_err());
    assert!(PerTestTimeoutMs::new(MIN_PER_TEST_TIMEOUT_MS.saturating_sub(1)).is_err());
    assert!(PerTestTimeoutMs::new(MIN_PER_TEST_TIMEOUT_MS).is_ok());
}

#[test]
fn formal_verification_tier_returns_unsupported_feature_exit_10() -> TestResult {
    assert!(matches!(
        VerificationTier::parse("standard"),
        Ok(VerificationTier::Standard)
    ));
    let err = match VerificationTier::parse("formal") {
        Err(e) => e,
        Ok(_) => return Err("expected formal tier to be rejected".into()),
    };
    assert!(matches!(err, EngineError::UnsupportedFeature(_)));
    assert_eq!(err.exit_code(), ExitCode::ValidationFailed);
    assert_eq!(err.exit_code().as_u8(), 10);

    let module = common::create_basic_module()?;
    let formal_contract = common::DEFAULT_CONTRACT_JSON.replace(
        "\"verification_tier\": \"standard\"",
        "\"verification_tier\": \"formal\"",
    );
    let path = module.write_file("contract.json", &formal_contract)?;
    let engine = DefaultContractEngine;
    let load_err = match engine.load_manifest(&path) {
        Err(e) => e,
        Ok(_) => return Err("expected formal contract manifest to fail".into()),
    };
    assert!(matches!(load_err, EngineError::UnsupportedFeature(_)));
    assert_eq!(load_err.exit_code(), ExitCode::ValidationFailed);
    Ok(())
}

#[test]
fn config_rejects_out_of_bounds_limits_and_unknown_fields() -> TestResult {
    let module = common::create_basic_module()?;
    let engine = DefaultContractEngine;

    let over_patch =
        common::DEFAULT_ABSLAY_TOML.replace("max_patch_bytes = 65536", "max_patch_bytes = 65537");
    let path1 = module.write_file("over_patch.toml", &over_patch)?;
    let err1 = match engine.load_config(&path1) {
        Err(e) => e,
        Ok(_) => return Err("expected max_patch_bytes > 65536 to fail".into()),
    };
    assert_eq!(err1.exit_code(), ExitCode::ValidationFailed);

    let over_timeout = common::DEFAULT_ABSLAY_TOML
        .replace("compile_timeout_secs = 60", "compile_timeout_secs = 301");
    let path2 = module.write_file("over_timeout.toml", &over_timeout)?;
    let err2 = match engine.load_config(&path2) {
        Err(e) => e,
        Ok(_) => return Err("expected compile_timeout_secs > 300 to fail".into()),
    };
    assert_eq!(err2.exit_code(), ExitCode::ValidationFailed);

    let unknown_field = format!("{}\nextra_unknown = true\n", common::DEFAULT_ABSLAY_TOML);
    let path3 = module.write_file("unknown.toml", &unknown_field)?;
    let err3 = match engine.load_config(&path3) {
        Err(e) => e,
        Ok(_) => return Err("expected unknown TOML field to fail".into()),
    };
    assert_eq!(err3.exit_code(), ExitCode::ValidationFailed);
    Ok(())
}

#[test]
fn engine_errors_map_to_documented_exit_codes() {
    assert_eq!(
        EngineError::SchemaValidation("bad".into()).exit_code(),
        ExitCode::ValidationFailed
    );
    assert_eq!(
        EngineError::DigestMismatch {
            file: "src/lib.rs".into(),
            expected: "a".into(),
            actual: "b".into(),
        }
        .exit_code(),
        ExitCode::IntegrityMismatch
    );
    assert_eq!(
        EngineError::EscalationRequired {
            unit_id: "u".into(),
            attempts: 3,
        }
        .exit_code(),
        ExitCode::EscalationRequired
    );
    assert_eq!(
        EngineError::SandboxFailure("bwrap".into()).exit_code(),
        ExitCode::SandboxFailure
    );
}
