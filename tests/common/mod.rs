use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;

pub struct SyntheticModule {
    pub dir: TempDir,
}

impl SyntheticModule {
    pub fn write_file(&self, rel: &str, content: &str) -> Result<PathBuf, std::io::Error> {
        let full = self.dir.path().join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&full, content)?;
        Ok(full)
    }
}

pub fn create_basic_module() -> Result<SyntheticModule, std::io::Error> {
    let dir = TempDir::new()?;
    let module = SyntheticModule { dir };
    module.write_file("abslay.toml", DEFAULT_ABSLAY_TOML)?;
    module.write_file("contract.json", DEFAULT_CONTRACT_JSON)?;
    module.write_file("src/lib.rs", DEFAULT_LIB_RS)?;
    module.write_file("tests/contract_test.rs", DEFAULT_TEST_RS)?;
    Ok(module)
}

pub const DEFAULT_ABSLAY_TOML: &str = r#"[project]
name = "synthetic-mod"
target_language = "rust"
contract_file = "contract.json"
lock_file = "abslay.lock"

[roles.architect]
provider_config = "configs/providers/local-agy.toml"
max_usd_per_run = 1.0
escalation_extra_retries = 1

[roles.worker]
provider_config = "configs/providers/local-llama-server.toml"
max_local_retries = 2
parallel_units = 2

[sandbox]
driver = "bubblewrap"
unshare_net = true
per_test_timeout_ms = 5000
compile_timeout_secs = 60
max_patch_bytes = 65536
verification_tier = "standard"
"#;

pub const DEFAULT_CONTRACT_JSON: &str = r#"{
  "schema_version": "1.0",
  "module_id": "synthetic_mod",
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
      "preconditions": ["input is any u64"],
      "postconditions": ["returns value.saturating_add(1)"],
      "invariants": ["never panics or wraps"],
      "error_cases": [],
      "complexity_limits": {
        "max_lines": 10,
        "max_nesting_depth": 2,
        "purity_mode": "pure",
        "effect_trait_bounds": []
      },
      "allowed_imports": []
    }
  ]
}"#;

pub const DEFAULT_LIB_RS: &str = r#"pub type Counter = u64;

pub fn add_one(value: Counter) -> Counter {
    todo!("abslay:unit:add_one")
}
"#;

pub const DEFAULT_TEST_RS: &str = r#"mod unit_add_one {
    #[test]
    fn adds_one_safely() {
        assert_eq!(1u64.saturating_add(1), 2);
    }
}
"#;
