use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode as ProcessExitCode;

use clap::{Parser, Subcommand};

use abslay::contracts::{ContractEngine, EngineError, ExitCode, FreezeOptions};
use abslay::{BubblewrapSlotVerifier, DefaultContractEngine, ProviderPatchProvider};

#[derive(Parser)]
#[command(name = "abslay", about = "Verified domain-core contract orchestrator")]
struct Cli {
    #[arg(long, global = true, default_value = "pretty")]
    log_format: String,

    #[arg(long, global = true, default_value_t = false)]
    dry_run: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Scaffold abslay.toml, contract.json, src/lib.rs, and tests/contract_test.rs
    Init {
        #[arg(default_value = ".")]
        module_dir: PathBuf,
    },
    /// Freeze contract files and canonical AST projection into abslay.lock
    Freeze {
        module_dir: PathBuf,
        #[arg(long, default_value_t = false)]
        force: bool,
    },
    /// Verify abslay.lock, upstream_contracts, AST projection, and hygiene modules
    Verify { module_dir: PathBuf },
    /// Execute topological DAG waves in isolated Bubblewrap slots
    Implement {
        module_dir: PathBuf,
        #[arg(long)]
        provider_config: Option<PathBuf>,
        #[arg(long, default_value = "bwrap")]
        bwrap_binary: String,
    },
    /// Print topological wave plan for a module
    Plan { module_dir: PathBuf },
}

fn main() -> ProcessExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ProcessExitCode::from(code.as_u8()),
        Err(err) => {
            eprintln!("error: {err}");
            ProcessExitCode::from(err.exit_code().as_u8())
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, EngineError> {
    let engine = DefaultContractEngine;
    match cli.command {
        Commands::Init { module_dir } => {
            scaffold_module(&module_dir)?;
            println!("Initialized abslay module at {}", module_dir.display());
            Ok(ExitCode::Ok)
        }
        Commands::Freeze { module_dir, force } => {
            let lock = engine.freeze(&module_dir, FreezeOptions { force })?;
            println!(
                "Frozen module '{}' (projected_blake3={})",
                lock.module_id.as_str(),
                lock.interface_projection.projected_blake3.as_str()
            );
            Ok(ExitCode::Ok)
        }
        Commands::Verify { module_dir } => {
            engine.verify(&module_dir)?;
            println!("Verified module at {}", module_dir.display());
            Ok(ExitCode::Ok)
        }
        Commands::Plan { module_dir } => {
            let cfg = engine.load_config(&module_dir.join("abslay.toml"))?;
            let manifest = engine.load_manifest(&module_dir.join(&cfg.contract_file))?;
            let waves = engine.plan_waves(&manifest)?;
            for (idx, wave) in waves.iter().enumerate() {
                let ids: Vec<&str> = wave.iter().map(|u| u.as_str()).collect();
                println!("wave {}: {}", idx.saturating_add(1), ids.join(", "));
            }
            Ok(ExitCode::Ok)
        }
        Commands::Implement {
            module_dir,
            provider_config,
            bwrap_binary,
        } => {
            let cfg = engine.load_config(&module_dir.join("abslay.toml"))?;
            let manifest = engine.load_manifest(&module_dir.join(&cfg.contract_file))?;
            if cli.dry_run {
                engine.verify(&module_dir)?;
                let waves = engine.plan_waves(&manifest)?;
                println!(
                    "Dry-run OK for '{}' ({} waves)",
                    manifest.module_id.as_str(),
                    waves.len()
                );
                return Ok(ExitCode::Ok);
            }
            let provider_path = resolve_worker_provider_path(&module_dir, provider_config)?;
            let mut provider = ProviderPatchProvider::from_file(&provider_path, 0.0)?;
            let verifier = BubblewrapSlotVerifier::new(bwrap_binary, manifest.interface_file);
            let report = engine.run_waves(&module_dir, &mut provider, &verifier)?;
            for (unit, status) in &report.unit_statuses {
                println!("{}: {status:?}", unit.as_str());
            }
            Ok(report.exit_code)
        }
    }
}

fn resolve_worker_provider_path(
    module_dir: &Path,
    override_path: Option<PathBuf>,
) -> Result<PathBuf, EngineError> {
    if let Some(p) = override_path {
        return Ok(p);
    }
    let raw_toml = fs::read_to_string(module_dir.join("abslay.toml"))
        .map_err(|e| EngineError::IoError(format!("read abslay.toml: {e}")))?;
    let val: toml::Value = toml::from_str(&raw_toml)
        .map_err(|e| EngineError::SchemaValidation(format!("parse abslay.toml: {e}")))?;
    let rel = val
        .get("roles")
        .and_then(|r| r.get("worker"))
        .and_then(|w| w.get("provider_config"))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| {
            EngineError::SchemaValidation("missing roles.worker.provider_config".into())
        })?;
    let candidate = PathBuf::from(rel);
    if candidate.is_absolute() {
        Ok(candidate)
    } else {
        Ok(module_dir.join(candidate))
    }
}

fn scaffold_module(module_dir: &Path) -> Result<(), EngineError> {
    fs::create_dir_all(module_dir.join("src"))
        .map_err(|e| EngineError::IoError(format!("mkdir src: {e}")))?;
    fs::create_dir_all(module_dir.join("tests"))
        .map_err(|e| EngineError::IoError(format!("mkdir tests: {e}")))?;

    write_if_missing(&module_dir.join("abslay.toml"), SCAFFOLD_TOML)?;
    write_if_missing(&module_dir.join("contract.json"), SCAFFOLD_CONTRACT)?;
    write_if_missing(&module_dir.join("src/lib.rs"), SCAFFOLD_LIB_RS)?;
    write_if_missing(&module_dir.join("tests/contract_test.rs"), SCAFFOLD_TEST_RS)?;
    Ok(())
}

fn write_if_missing(path: &Path, content: &str) -> Result<(), EngineError> {
    if path.exists() {
        return Ok(());
    }
    fs::write(path, content).map_err(|e| EngineError::IoError(format!("{}: {e}", path.display())))
}

const SCAFFOLD_TOML: &str = r#"[project]
name = "new-module"
target_language = "rust"
contract_file = "contract.json"
lock_file = "abslay.lock"

[roles.architect]
provider_config = "configs/providers/local-agy.toml"
max_usd_per_run = 2.0
escalation_extra_retries = 2

[roles.worker]
provider_config = "configs/providers/local-llama-server.toml"
max_local_retries = 3
parallel_units = 2

[sandbox]
driver = "bubblewrap"
unshare_net = true
per_test_timeout_ms = 5000
compile_timeout_secs = 60
max_patch_bytes = 65536
verification_tier = "standard"
"#;

const SCAFFOLD_CONTRACT: &str = r#"{
  "schema_version": "1.0",
  "module_id": "new_module",
  "crate_path": ".",
  "interface_file": "src/lib.rs",
  "test_file": "tests/contract_test.rs",
  "verification_tier": "standard",
  "units": [
    {
      "unit_id": "example_unit",
      "anchor": "abslay:unit:example_unit",
      "item_kind": "free_fn",
      "item_path": "example_unit",
      "test_filter": "test(/^unit_example_unit::/)",
      "summary": "Replace with domain unit specification.",
      "depends_on": [],
      "preconditions": [],
      "postconditions": ["returns value.saturating_add(1)"],
      "invariants": ["never panics"],
      "error_cases": [],
      "complexity_limits": {
        "max_lines": 15,
        "max_nesting_depth": 2,
        "purity_mode": "pure",
        "effect_trait_bounds": []
      },
      "allowed_imports": []
    }
  ]
}
"#;

const SCAFFOLD_LIB_RS: &str = r#"pub fn example_unit(value: u64) -> u64 {
    todo!("abslay:unit:example_unit")
}
"#;

const SCAFFOLD_TEST_RS: &str = r#"mod unit_example_unit {
    #[test]
    fn placeholder() {
        assert_eq!(1u64.saturating_add(1), 2);
    }
}
"#;
