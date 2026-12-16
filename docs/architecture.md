# System Architecture

`abslay` splits contract design from code generation behind a deterministic Rust orchestrator. A human engineer and a large model author the interface, contract manifest, and tests. Once frozen into `abslay.lock`, the orchestrator feeds flattened slices to a local or cloud worker model and verifies every patch inside a Bubblewrap sandbox before committing it.

## Abstraction Boundaries

| Layer | Approach | Reason |
| :--- | :--- | :--- |
| Orchestrator traits (`contracts/traits.rs`) | Abstract (`LanguageAdapter`, `SlotVerifier`, `PatchProvider`, `ContractEngine`) | Keeps DAG scheduling and lockfile checks independent of AST tooling, OS sandboxes, and HTTP transports |
| Module contract (`src/lib.rs`) | Abstract (domain newtypes + capability port traits) | Separates pure domain transitions from caller-injected I/O |
| Contract files (`src/lib.rs`, `contract.json`) | Concrete native Rust + JSON Schema | Uses `rustc` type checking directly instead of a custom IDL |
| Execution pipeline (`src/engine.rs`) | Fixed compiled state machine | Prevents workers from skipping lockfile checks, AST guards, or retry limits |
| Worker input (`TaskSlice`) | Concrete flattened Rust snippets | Inlines type aliases and port trait methods so small local models avoid multi-hop lookups |

## Execution Flow

```mermaid
flowchart TD
    Human["Human Engineer"]
    CLI["abslay CLI (src/main.rs)"]
    Engine["DefaultContractEngine (src/engine.rs)"]
    Adapter["RustLanguageAdapter (src/adapter.rs)"]
    Lock["abslay.lock (BLAKE3)"]
    Provider["ProviderPatchProvider (src/provider.rs)"]
    Sandbox["BubblewrapSlotVerifier (src/sandbox.rs)"]

    Human -->|"1. freeze [--force]"| CLI
    CLI --> Engine
    Engine -->|"2. Validate anchors + project AST"| Adapter
    Adapter -->|"3. Write raw + projected BLAKE3"| Lock
    Human -->|"4. implement"| CLI
    Engine -->|"5. Plan topological waves (petgraph)"| Engine
    Engine -->|"6. extract_slice"| Adapter
    Engine -->|"7. Send TaskSlice JSON"| Provider
    Provider -->|"8. Return ImplementationPatch JSON"| Engine
    Engine -->|"9. validate_patch_ast + splice"| Adapter
    Engine -->|"10. clippy + nextest in bwrap"| Sandbox
    Sandbox -->|"11a. Pass: commit wave atomically"| Engine
    Sandbox -->|"11b. Fail/Timeout: retry with Diagnostic"| Provider
    Engine -->|"11c. Retries exhausted: escalate + block dependents"| Human
```

## Module Layout

- `contracts/` (`constants.rs`, `types.rs`, `errors.rs`, `traits.rs`): Domain newtypes (`UnitId`, `ModuleId`, `Blake3Hex`, bounded `ResourceLimits`), `VerificationTier::Standard`, `ExitCode`, `EngineError`, and the four boundary traits. `contracts/` contains no business logic.
- `src/domain.rs`: Validation constructors for every domain newtype and the `EngineError::exit_code` mapping.
- `src/config.rs`: Strict `deny_unknown_fields` loaders for `abslay.toml` and `contract.json`. Rejects `verification_tier = "formal"` with `EngineError::UnsupportedFeature` (exit code `10`).
- `src/dag.rs`: `petgraph`-backed topological wave planner (`plan_waves`). Rejects duplicate unit IDs, unknown dependencies, and cycles with exit code `10`.
- `src/ast_proj.rs`: Bidirectional anchor validation (`validate_anchors`), canonical interface projection (`project_interface`), and hygiene module splicing (`splice_hygiene_patch`) for free functions, inherent methods, and trait impl methods.
- `src/ast_guard.rs`: `syn` AST guard (`validate_patch_ast`, `validate_hygiene_modules`). Checks payload size, syntax, forbidden macros and paths, `unsafe`, lint suppressions, exact `allowed_imports`, `prettyplease` line count, and control-flow nesting depth.
- `src/ast_slice.rs`: Extracts `TaskSlice` payloads (`extract_slice`), inlines type aliases, and copies port trait definitions.
- `src/sandbox.rs`: `BubblewrapSlotVerifier` (`SlotVerifier` driver) runs `bwrap` with allowlist mounts and wall-clock timeouts.
- `src/provider.rs`: `ProviderPatchProvider` (`PatchProvider` driver) talks to OpenAI-compatible HTTP (`llama-server`, `ollama`, OpenAI), Anthropic Messages, Google Gemini, and `agy` CLI subprocesses.
- `src/engine.rs`: `DefaultContractEngine` runs `freeze`, recursive `verify`, `plan_waves`, and `run_waves`.

## Four-Gate Slot Verification and Wave Commits

Inside `run_waves`, each unit runs in an isolated slot without touching the shared `src/lib.rs` until the wave completes. A slot passes only when all four sequential gates succeed:

1. `validate_patch_ast` accepts the raw JSON payload (size, schema, AST rules, exact imports, formatted line count, nesting depth).
2. `splice_hygiene_patch` followed by `project_interface` produces a projected BLAKE3 digest identical to `abslay.lock`.
3. `cargo clippy --offline --all-targets -- -D warnings` exits `0` inside `bwrap` within `compile_timeout_secs` (ceiling `300` seconds).
4. `cargo nextest run --offline --test contract_test -E <test_filter>` exits `0` inside `bwrap` within `per_test_timeout_ms`.

Any failure or timeout consumes one retry attempt and appends structured `Diagnostic` entries to `prior_diagnostics` for the next `TaskSlice`. When a wave finishes, passing units commit in deterministic `UnitId` order. Units that exhaust `max_local_retries` emit an `EscalationReport`, leave `src/lib.rs` unchanged for that unit, and block dependent units in later waves while independent branches keep running.

## Crate Dependencies

| Crate | Version | Role |
| :--- | :--- | :--- |
| `syn` + `quote` + `prettyplease` + `proc-macro2` | `3.0.10` / `1.0.47` / `0.3.0` / `1.0.107` | Rust AST parsing, projection, guards, and splicing |
| `blake3` | `1.8.9` | Raw file digests and canonical projected interface digest |
| `petgraph` | `0.8.3` | Dependency cycle detection and topological wave planning |
| `serde` + `serde_json` + `toml` | `1.0.230` / `1.0.157` / `1.2.3` | Strict config, manifest, lockfile, and patch serialization |
| `thiserror` | `2.0.21` | Typed `EngineError` definitions |
| `clap` | `4.6.10` | CLI argument parsing in `src/main.rs` |
| `reqwest` (blocking + json) | `0.13.5` | HTTP transport for cloud and local LLM servers |
| `tempfile` + `wait-timeout` | `3.27.0` / `0.2.1` | Isolated slot copies and subprocess wall-clock timeouts |
