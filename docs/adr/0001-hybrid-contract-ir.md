# ADR 0001: Hybrid Contract Intermediate Representation

- **Status:** Accepted
- **Date:** 2026-12-14
- **Context:** `abslay` must transmit unambiguous architectural intent from a human and a cloud Big Model to a local Small Model across idiomatic multi-crate Rust workspaces.

## Problem Statement

1. **Out-of-distribution syntax:** Small Models have zero pretraining exposure to a custom DSL and invent invalid syntax.
2. **Shannon compression paradox:** Compressing a prompt to minimal entropy removes redundancy. Small Models fail to reconstruct omitted invariants and fill gaps with hallucinations.
3. **Free-function ceiling:** Restricting contracts to flat free functions blocks `impl Type` methods, `impl Trait for Type`, lifetimes, generics, and hexagonal I/O boundaries.

## Decision

Represent every module `Contract` as a pair of standardized artifacts:
1. **`src/lib.rs` (`interface.rs`):** Native Rust (`edition = "2024"`) defining strong domain newtypes, `thiserror` error unions, hexagonal effect port traits (`purity_mode = "port_orchestrated"`), and `todo!("abslay:unit:<id>")` anchors on free functions, inherent methods, or trait implementations.
2. **`contract.json`:** A Draft 2020-12 JSON Schema manifest declaring preconditions, postconditions, invariants, `test_filter` selectors, `upstream_contracts` workspace edges, and complexity bounds.

Before calling a Small Model, the Orchestrator **decompresses** this Contract into a self-contained `TaskSlice` containing only AST-reachable Rust types and the enclosing `impl` header.

## Consequences

- **Positive:** Leverages Rust compiler type checking (`rustc 1.100.1`) and supports idiomatic methods, generics, and multi-crate hexagonal architectures.
- **Positive:** Isolates pure domain logic (`pure`) and port orchestration (`port_orchestrated`) from concrete I/O adapters outside `abslay`.
- **Negative:** Requires language-specific AST tooling (`syn` and `tree-sitter-rust`) when adding non-Rust target languages later.
- **Rejected Alternatives:**
  - Custom YAML or Lisp intermediate DSL (rejected due to out-of-distribution Small Model error rates).
  - Language-neutral Universal IDLs such as WIT, Protobuf, or custom YAML (rejected because they strip Rust ownership, lifetimes, `thiserror` sum types, and `rustc` checking while degrading Small Model accuracy).
