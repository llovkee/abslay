# abslay

`abslay` is a contract-first Rust orchestrator that freezes module interfaces and property tests into a BLAKE3 lockfile, dispatches flattened unit slices to local or cloud LLMs, and verifies every patch inside a zero-trust Bubblewrap sandbox before committing it.

**Scope:** High-assurance domain cores and port-orchestrated services (financial engines, rate limiters, parsers, authorization policies, state machines, and protocol cores). Routing compile-test-repair loops to local 7B-32B models avoids paying cloud token costs on iterative domain logic.

**Non-goals:** CRUD endpoints, UI views, exploratory prototypes, and thin concrete I/O adapters.

## Prerequisites

| Dependency | Version | Source | Purpose |
| :--- | :--- | :--- | :--- |
| `mise` | `>= 2026.x` | System binary | Pins tool versions and runs repository verification tasks |
| `rust` | `1.100.1` | `mise` | Compiles `abslay` and target contracts with panic-free Clippy denials |
| `cargo-nextest` | `0.9.152` | `mise` | Runs filtered process-isolated tests with timeouts |
| `uv` | `0.13.15` | `mise` | Runs `check-jsonschema==0.40.0` and `blake3==1.0.12` |
| `taplo` | `0.10.0` | `mise` | Formats and validates TOML files |
| `jq` | `1.8.2` | `mise` | Inspects JSON artifacts and lockfiles |
| `bubblewrap` | `>= 0.11.1` | OS package | Runs zero-trust allowlist sandboxes (`--tmpfs / --unshare-all --clearenv`) |
| `llama-server` / `ollama` | Host binary | Local runtime | Serves local worker models (`Qwen2.5-Coder-7B/14B/32B`) |
| `agy` | Host binary | Antigravity CLI | Optional `cli_harness` provider |

## Quickstart

Run these commands from the repository root:

```bash
mise trust
mise install
cargo nextest run
mise run verify
```

Expected result: `cargo nextest run` passes all 21 contract-engine tests, and `mise run verify` passes all five repository gates (`verify:schemas`, `verify:toml`, `verify:example`, `verify:sandbox`, `verify:lock`) with exit code `0`.

Run the CLI directly on the reference example or a fresh module:

```bash
cargo run -- plan examples/rate-limiter
cargo run -- init ./tmp-mod && cargo run -- freeze ./tmp-mod && cargo run -- verify ./tmp-mod
```

## Configuration

Configure modules in `abslay.toml` ([abslay-config.schema.json](file:///home/k4z10/Projects/abslay/schemas/abslay-config.schema.json)) and provider profiles in `configs/providers/*.toml` ([provider-config.schema.json](file:///home/k4z10/Projects/abslay/schemas/provider-config.schema.json)).

| Environment Variable | Required By | Description |
| :--- | :--- | :--- |
| `OPENAI_API_KEY` | `configs/providers/openai.toml` | Bearer token for OpenAI Chat Completions |
| `ANTHROPIC_API_KEY` | `configs/providers/anthropic.toml` | `x-api-key` header for Anthropic Messages |
| `GEMINI_API_KEY` | `configs/providers/google.toml` | `x-goog-api-key` header for Google Gemini |

## Repository Layout

- [SPEC.md](file:///home/k4z10/Projects/abslay/SPEC.md) - Formal specification for the contract engine vertical slice
- [contracts/](file:///home/k4z10/Projects/abslay/contracts/mod.rs) - Locked domain types, error enums, and boundary traits
- [src/](file:///home/k4z10/Projects/abslay/src/lib.rs) - Orchestrator library (`DefaultContractEngine`, `RustLanguageAdapter`, `BubblewrapSlotVerifier`, `ProviderPatchProvider`) and CLI (`src/main.rs`)
- [tests/](file:///home/k4z10/Projects/abslay/tests/domain_and_config_tests.rs) - Locked property-based and integration tests
- [docs/architecture.md](file:///home/k4z10/Projects/abslay/docs/architecture.md) - Module layout, four-gate slot execution, and crate stack
- [docs/contract-spec.md](file:///home/k4z10/Projects/abslay/docs/contract-spec.md) - Anchor rules, canonical AST projection, and AST guard checks
- [docs/cli-reference.md](file:///home/k4z10/Projects/abslay/docs/cli-reference.md) - CLI subcommands, flags, resource ceilings, and exit codes
- [docs/provider-configs.md](file:///home/k4z10/Projects/abslay/docs/provider-configs.md) - Wire protocols, provider profiles, auth strategies, and USD caps
- [docs/setup-runbook.md](file:///home/k4z10/Projects/abslay/docs/setup-runbook.md) - Toolchain install, local worker setup, and failure triage
- [docs/adr/](file:///home/k4z10/Projects/abslay/docs/adr/0001-hybrid-contract-ir.md) - Architecture Decision Records (`0001` through `0004`)
- [schemas/](file:///home/k4z10/Projects/abslay/schemas/contract.schema.json) - JSON Schemas for configs, contracts, lockfiles, slices, and escalations
- [configs/providers/](file:///home/k4z10/Projects/abslay/configs/providers/local-llama-server.toml) - Predefined TOML provider profiles
- [examples/rate-limiter/](file:///home/k4z10/Projects/abslay/examples/rate-limiter/Cargo.toml) - Reference Token Bucket contract and `proptest` suite
