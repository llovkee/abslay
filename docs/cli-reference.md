# CLI Reference

The `abslay` binary (`src/main.rs`) wraps `DefaultContractEngine`, `BubblewrapSlotVerifier`, and `ProviderPatchProvider`.

## Commands

| Command | Signature | Behavior |
| :--- | :--- | :--- |
| `init` | `abslay init [module-dir]` | Creates starter `abslay.toml`, `contract.json`, `src/lib.rs`, and `tests/contract_test.rs` without overwriting existing files (default `.`) |
| `freeze` | `abslay freeze [--force] <module-dir>` | Validates config, manifest, DAG, and anchors, then writes `abslay.lock`. Refuses to overwrite an existing `abslay.lock` without `--force` |
| `verify` | `abslay verify <module-dir>` | Checks `abslay.lock` digests, canonical AST projection, hygiene module AST guard rules, DAG acyclicity, and all `upstream_contracts` recursively |
| `plan` | `abslay plan <module-dir>` | Prints topological execution waves derived from `depends_on` |
| `implement` | `abslay implement <module-dir> [--provider-config <path>] [--bwrap-binary <bin>]` | Verifies the lockfile and runs topological DAG waves inside isolated `bwrap` slots |

Planned commands not yet implemented in `src/main.rs`: `interview`, `escalate-resolve`, and `audit`.

## Global Flags

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--log-format <fmt>` | String | `pretty` | Output format selector |
| `--dry-run` | Bool | `false` | For `implement`, verifies `abslay.lock` and prints wave count without calling an LLM provider or running `bwrap` |

## Command-Specific Flags

| Command | Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `freeze` | `--force` | Bool | `false` | Overwrite an existing `abslay.lock` |
| `implement` | `--provider-config <path>` | Path | `roles.worker.provider_config` from `abslay.toml` | Override the worker provider TOML profile |
| `implement` | `--bwrap-binary <bin>` | String | `bwrap` | Path or binary name for Bubblewrap |

## Exit Codes

| Code | Variant | Meaning | Recovery Action |
| :--- | :--- | :--- | :--- |
| `0` | `ExitCode::Ok` | Command succeeded | Continue to next workflow step |
| `10` | `ExitCode::ValidationFailed` | Schema, config, resource limit, anchor, DAG cycle, `LockfileAlreadyExists`, or `UnsupportedFeature` (`verification_tier = "formal"`) error | Fix config/contract or pass `--force` to `freeze` |
| `20` | `ExitCode::IntegrityMismatch` | Missing `abslay.lock`, BLAKE3 digest mismatch, unauthorized anchor body, tampered upstream lockfile, or hygiene module AST guard violation | Restore frozen files or re-approve and run `abslay freeze --force` |
| `30` | `ExitCode::EscalationRequired` | One or more units exhausted `max_local_retries` during `implement` | Inspect failed diagnostics, refine contract/hints, and re-run |
| `50` | `ExitCode::SandboxFailure` | `bwrap` execution error, provider transport/auth failure, or USD budget exceeded | Check `bwrap` permissions, local server health, or API key env vars |

## Project Configuration (`abslay.toml`)

`src/config.rs` validates `abslay.toml` against [abslay-config.schema.json](file:///home/k4z10/Projects/abslay/schemas/abslay-config.schema.json) and rejects unknown fields:

```toml
#:schema ../../schemas/abslay-config.schema.json

[project]
name = "rate-limiter"
target_language = "rust"
contract_file = "contract.json"
lock_file = "abslay.lock"

[roles.architect]
provider_config = "../../configs/providers/local-agy.toml"
max_usd_per_run = 2.00
escalation_extra_retries = 2

[roles.worker]
provider_config = "../../configs/providers/local-llama-server.toml"
max_local_retries = 3
parallel_units = 2

[sandbox]
driver = "bubblewrap"
bwrap_binary = "bwrap"
unshare_net = true
per_test_timeout_ms = 5000
compile_timeout_secs = 60
max_patch_bytes = 65536
verification_tier = "standard"
target_seed_dir = "target/abslay-base"
```

### Hard Resource Ceilings

`src/domain.rs` rejects any `abslay.toml` or `contract.json` value outside these bounds with exit code `10`:

- `sandbox.max_patch_bytes`: `1..=65536` (default `65536`)
- `sandbox.compile_timeout_secs`: `1..=300` (default `300`)
- `sandbox.per_test_timeout_ms`: `>= 100`
- `roles.worker.max_local_retries`: `1..=10`
- `roles.worker.parallel_units`: `>= 1`
- `units[].complexity_limits.max_lines`: `1..=35`
- `units[].complexity_limits.max_nesting_depth`: `0..=2`

## Example Session

```bash
cargo run -- init ./tmp-mod
cargo run -- freeze ./tmp-mod
cargo run -- verify ./tmp-mod
cargo run -- plan examples/rate-limiter
cargo run -- implement --dry-run ./tmp-mod
```

Expected output for `plan examples/rate-limiter`:

```text
wave 1: consume, refill
wave 2: acquire
```
