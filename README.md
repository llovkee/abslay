# abslay

`abslay` (Abstraction Layer) is a verified domain-core compiler for Rust workspaces that abstracts OS, compiler, and provider boundaries in the Orchestrator while keeping Contract files and Worker `TaskSlice` payloads concrete.

**Scope and Economic Positioning:** `abslay` targets high-assurance domain cores and port-orchestrated application services: financial engines, rate limiters, parsers, authorization policies, state machines, and protocol cores. Routing iterative compile-test-repair loops to zero-marginal-cost local 14B-32B models reduces cloud API spend by roughly 10x on domain logic.

**Non-goals:** `abslay` does not target CRUD endpoints, UI views, exploratory prototypes, or thin concrete I/O adapters.

## Prerequisites

| Dependency | Version | Source | Purpose |
| :--- | :--- | :--- | :--- |
| `mise` | `>= 2026.x` | System binary | Pins tool versions and runs verification tasks |
| `rust` | `1.100.1` | `mise` | Compiles contracts and enforces panic-free lints |
| `uv` | `0.13.15` | `mise` | Runs `check-jsonschema==0.40.0` and `blake3==1.0.12` |
| `taplo` | `0.10.0` | `mise` | Formats and schema-validates TOML configs |
| `cargo-nextest` | `0.9.152` | `mise` | Runs filtered process-isolated tests with timeouts |
| `jq` | `1.8.2` | `mise` | Inspects JSON artifacts and lockfiles |
| `bubblewrap` | `0.11.1` | OS package | Enforces zero-trust allowlist kernel sandboxes |
| `llama-server` | `llama.cpp` | Host binary | Serves local Small Models with GBNF JSON grammars |
| `ollama` | `0.40.16` | Host binary | Alternative local Small Model runtime |
| `agy` | Antigravity CLI | Host binary | Local agent harness for Big Model sessions |

## Quickstart

Run these commands from the repository root to install pinned tools and run all five verification gates (`verify:schemas`, `verify:toml`, `verify:example`, `verify:sandbox`, and `verify:lock`):

```bash
mise trust
mise install
mise run verify
```

Expected result: all five gates exit with code `0` and zero warnings, including live `unit_consume` `proptest` execution inside an allowlist-only `bwrap` sandbox.

## Configuration Overview

Project behavior is controlled by `abslay.toml` ([abslay-config.schema.json](file:///home/k4z10/Projects/abslay/schemas/abslay-config.schema.json)) and provider profiles in `configs/providers/*.toml` ([provider-config.schema.json](file:///home/k4z10/Projects/abslay/schemas/provider-config.schema.json)).

| Environment Variable | Required By | Description |
| :--- | :--- | :--- |
| `OPENAI_API_KEY` | `configs/providers/openai.toml` | Bearer token for OpenAI API requests |
| `ANTHROPIC_API_KEY` | `configs/providers/anthropic.toml` | Header key (`x-api-key`) for Anthropic API |
| `GEMINI_API_KEY` | `configs/providers/google.toml` | Header key (`x-goog-api-key`) for Gemini API |

## Repository Layout

- [mise.toml](file:///home/k4z10/Projects/abslay/mise.toml) - Pinned verification toolchain and task definitions
- [docs/architecture.md](file:///home/k4z10/Projects/abslay/docs/architecture.md) - Co-approval workflow, AST lockfile projection, and parallel sandboxing
- [docs/contract-spec.md](file:///home/k4z10/Projects/abslay/docs/contract-spec.md) - Rust AST anchor rules, hygiene namespaces, and hexagonal effect ports
- [docs/provider-configs.md](file:///home/k4z10/Projects/abslay/docs/provider-configs.md) - Declarative provider protocol profiles and budget caps
- [docs/cli-reference.md](file:///home/k4z10/Projects/abslay/docs/cli-reference.md) - Orchestrator CLI commands, flags, and exit codes
- [docs/setup-runbook.md](file:///home/k4z10/Projects/abslay/docs/setup-runbook.md) - Zero-to-running local + cloud deployment and zero-trust `bwrap` guide
- [docs/adr/](file:///home/k4z10/Projects/abslay/docs/adr/0001-hybrid-contract-ir.md) - Architecture Decision Records (`0001` through `0004`)
- [schemas/](file:///home/k4z10/Projects/abslay/schemas/contract.schema.json) - Formal Draft-07 and Draft 2020-12 JSON Schemas (including `lockfile.schema.json`)
- [configs/providers/](file:///home/k4z10/Projects/abslay/configs/providers/openai.toml) - Predefined configs for OpenAI, Anthropic, Google, `llama-server`, `ollama`, and `agy`
- [examples/rate-limiter/](file:///home/k4z10/Projects/abslay/examples/rate-limiter/Cargo.toml) - Compilable Token Bucket Contract, hexagonal ports, and `proptest` suite
