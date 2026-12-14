# CLI Reference

This document specifies the `abslay` Orchestrator CLI interface and the `abslay.toml` project configuration schema.

## Commands

| Command | Signature | Description |
| :--- | :--- | :--- |
| `init` | `abslay init [--lang rust]` | Scaffolds `abslay.toml`, `contract.json`, and `src/lib.rs` |
| `interview` | `abslay interview <intent-file>` | Runs Architect interview and emits `src/lib.rs`, `contract.json`, and `tests/contract_test.rs` |
| `freeze` | `abslay freeze <module-dir>` | Writes BLAKE3 `abslay.lock` (after `Human Gate 1`) and warms `target/abslay-base/` |
| `implement` | `abslay implement <module-dir> [--unit <id>] [--jobs <n>]` | Runs `petgraph` DAG waves in isolated `bwrap` slots using per-unit `test_filter` |
| `verify` | `abslay verify <module-dir>` | Checks BLAKE3 `abslay.lock`, `clippy`, `nextest`, and optional `kani` |
| `escalate-resolve` | `abslay escalate-resolve <module-dir> --unit <id>` | Applies `enrich_hint` or opens `Human Gate 2` on `contract_defect` |
| `audit` | `abslay audit <module-dir>` | Summarizes JSONL telemetry, retry counts, and USD spend |

## Global Flags

| Flag | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `--config <path>` | Path | `./abslay.toml` | Path to project configuration file |
| `--log-format <fmt>` | Enum | `pretty` | Log output format (`pretty` or `jsonl`) |
| `--dry-run` | Bool | `false` | Validates configs and DAG without calling LLM providers |

## Exit Codes

| Code | Meaning | Recovery Action |
| :--- | :--- | :--- |
| `0` | All verification gates passed | Proceed to merge or next workspace crate |
| `10` | Schema or AST contract validation failed | Fix `contract.json` or `src/lib.rs` and rerun `verify` |
| `20` | BLAKE3 digest or AST-projected interface mismatch | Restore frozen files or re-approve via `freeze` |
| `30` | Worker retries exhausted; escalation required | Run `abslay escalate-resolve` |
| `40` | Provider transport or authentication error | Check `env_var`, local server health, or `agy` login |
| `41` | `roles.architect.max_usd_per_run` budget exceeded | Increase cap in `abslay.toml` or switch provider |
| `50` | Sandbox (`bwrap`) or `cargo-nextest` failure | Check [setup-runbook.md](file:///home/k4z10/Projects/abslay/docs/setup-runbook.md) triage table |

## Project Configuration (`abslay.toml`)

Validated against [abslay-config.schema.json](file:///home/k4z10/Projects/abslay/schemas/abslay-config.schema.json):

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
verification_tier = "standard"
target_seed_dir = "target/abslay-base"
```
