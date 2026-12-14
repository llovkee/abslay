# System Architecture

`abslay` abstracts OS, compiler, and provider churn behind Rust trait boundaries in the Orchestrator while keeping Contract files and Worker `TaskSlice` payloads concrete.

## Abstraction vs. Specificity Matrix

| Layer | Strategy | Reason |
| :--- | :--- | :--- |
| Orchestrator internals | Abstract (`LanguageAdapter`, `SandboxDriver`, `StructuredCompletion`) | Isolates OS, compiler, and vendor churn from the core state machine |
| Module Contract (`src/lib.rs`) | Abstract (domain newtypes + capability port traits) | Decouples pure business logic from stateful I/O shells |
| Contract representation format | Specific (native target-language source + `contract.json`) | Preserves full host type-system power and LLM pretraining alignment |
| Orchestrator workflow | Specific (compiled fixed state machine) | Guarantees test freeze, AST guards, and escalation invariants |
| Worker input (`TaskSlice`) | Specific (flattened AST types + expanded port signatures) | Minimizes multi-hop inference errors for local 7B-32B Small Models |

## Control Flow and Fixed State Machine

The state machine (`DraftIntent -> Clarifying -> ContractProposed -> Frozen -> Implementing -> Verifying -> IntegrationVerify -> Verified`) is compiled and non-scriptable. Preventing user-defined prompt graphs guarantees that tests freeze before Worker execution, AST guards run before splicing, and escalation triggers strictly on retry exhaustion.

```mermaid
flowchart TD
    Human["Human Engineer (Intent and Gates)"]
    Orch["abslay Orchestrator (Fixed State Machine + petgraph)"]
    Big["Big Model (StructuredCompletion: Cloud or agy)"]
    Small["Small Model (StructuredCompletion: llama-server or ollama)"]
    Lock["Test Barrier (abslay.lock blake3 + SandboxDriver)"]
    Verify["SandboxDriver (clippy + nextest -E filter)"]

    Human -->|"1. Domain prompt"| Orch
    Orch <-->|"2. Clarification interview"| Big
    Big -->|"3. Emit src/lib.rs + contract.json + tests/contract_test.rs"| Orch
    Orch -->|"4. Compile oracle check"| Verify
    Orch -->|"5. Human Gate 1 (Co-approve Contract and Test Oracle)"| Human
    Human -->|"6. Freeze AST projection + tests into abslay.lock"| Lock
    Orch -->|"7. Flatten TaskSlice via LanguageAdapter"| Small
    Small -->|"8. Return ImplementationPatch JSON"| Orch
    Orch -->|"9. Splice into mod __abslay_unit_<id> in slot sandbox"| Verify
    Verify -->|"10a. Retry 1..3: cargo_metadata diagnostic span"| Small
    Verify -->|"10b. 3 failures: Escalate"| Big
    Big -->|"11. EscalationReport"| Orch
```

## Orchestrator Boundary Traits

1. **`LanguageAdapter`:** Isolates `syn 3.0.10`, `quote 1.0.47`, `prettyplease 0.3.0`, `tree-sitter-rust 0.24.2`, and `cargo_metadata 0.23.1` inside `RustLanguageAdapter` (`project_interface`, `extract_slice`, `validate_patch_ast`, `splice_hygiene_patch`, `build_verify_command`, `parse_diagnostics`). Core `petgraph 0.8.3` wave scheduling, budget tracking, and escalation remain language-agnostic.
2. **`SandboxDriver`:** Decouples Linux `BubblewrapSandbox` (`bwrap 0.11.1` with `--tmpfs / --tmpfs "$HOME" --unshare-all --clearenv`) from `MacOsSandboxExec`, `OciContainerSandbox`, and `FirecrackerMicroVm` backends.
3. **`StructuredCompletion`:** Unifies `openai_chat_completions`, `anthropic_messages`, `google_gemini`, and `cli_harness` (`agy` stdio/ACP) behind one typed completion contract wrapped uniformly by USD spend and `tracing` audit middleware.

## Orchestrator Rust Crate Stack

| Crate | Stable Version | Boundary / Responsibility |
| :--- | :--- | :--- |
| `syn` + `quote` + `prettyplease` | `3.0.10` / `1.0.47` / `0.3.0` | `RustLanguageAdapter` AST projection, guards, and splicing |
| `tree-sitter` + `tree-sitter-rust` | `0.27.3` / `0.24.2` | Structural complexity checks (`max_lines <= 35`, `nesting <= 2`) |
| `cargo_metadata` | `0.23.1` | Typed compiler diagnostic extraction (`--message-format=json`) |
| `petgraph` | `0.8.3` | Language-agnostic `depends_on` DAG and wave scheduling |
| `serde` + `serde_json` | `1.0.230` / `1.0.157` | Config and protocol payload serialization |
| `schemars` + `jsonschema` | `1.2.3` / `0.66.1` | Draft 2020-12 schema generation and validation |
| `reqwest` + `async-openai` + `tokio` | `0.13.5` / `0.43.0` / `1.54.2` | `StructuredCompletion` HTTP transport and parallel worker slots |
| `blake3` | `1.8.9` | Tamper-evident lockfile (`syn_strip_unit_mods_and_reset_anchors_v1`) |
| `clap` + `tracing` + `tracing-subscriber` | `4.6.10` / `0.1.44` / `0.3.23` | CLI interface and JSONL audit telemetry |

## Parallel Slot Sandboxing and 3-Ring Workspaces

During `freeze`, `SandboxDriver` pre-warms `target/abslay-base/`. Parallel slots clone that seed into isolated `CARGO_TARGET_DIR` paths, splice into private `mod __abslay_unit_<id>` namespaces, run `-E 'test(/^unit_<id>::/)'`, and commit verified waves single-threadedly. Across multi-crate workspaces (`upstream_contracts`), `abslay` models Ring 1 (`pure` domain cores) and Ring 2 (`port_orchestrated` services over `BucketStore`, `MonotonicClock`, `PolicySource`), while Ring 3 concrete I/O adapters remain outside `abslay`.
