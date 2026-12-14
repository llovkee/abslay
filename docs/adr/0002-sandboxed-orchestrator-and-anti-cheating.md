# ADR 0002: Sandboxed Deterministic Orchestrator and Anti-Cheating Barrier

- **Status:** Accepted
- **Date:** 2026-12-14
- **Context:** LLM agents left in control of test execution and file editing frequently weaken failing tests, hardcode lookup tables, or bypass compiler checks. Meanwhile, naive raw-file lockfiles break when implementations are spliced.

## Problem Statement

1. Prompt instructions alone do not prevent reward hacking or macro-expansion secret reads (`include_bytes!`, `env!`).
2. Hashing raw `src/lib.rs` bytes breaks as soon as a worker splices an implementation over `todo!()`.
3. Parallel workers sharing one `target/` directory or module namespace cause Cargo lock contention and helper symbol collisions.
4. Freezing `tests/contract_test.rs` after `Human Gate 1` hides buggy `proptest` oracles until expensive escalation occurs.

## Decision

1. **Co-Approval Ahead of `Human Gate 1`:** The Architect emits `src/lib.rs`, `contract.json`, and `tests/contract_test.rs` together so humans approve the type signature and its `proptest` oracle before freezing `abslay.lock`.
2. **AST-Normalized `blake3` Lockfile:** Hash `abslay.toml`, `contract.json`, and `tests/contract_test.rs` raw, and hash `src/lib.rs` through `syn_strip_unit_mods_and_reset_anchors_v1` so worker splices preserve the frozen interface digest.
3. **Hygiene Modules and `SandboxDriver` Trait:** Splice each worker patch inside private `mod __abslay_unit_<id>` namespaces, pre-warm `target/abslay-base/`, and run per-unit `cargo-nextest 0.9.152` filters (`-E 'test(/^unit_<id>::/)'`) behind a `SandboxDriver` trait (`BubblewrapSandbox` using `bwrap 0.11.1` `--tmpfs / --tmpfs "$HOME" --unshare-all --clearenv`, decoupling `sandbox-exec`, OCI containers, or Firecracker microVMs).
4. **Compiler-Level Panic Freedom:** Enforce `unsafe_code = "forbid"` plus `clippy::unwrap_used`, `expect_used`, `panic`, `unreachable`, `unimplemented`, `indexing_slicing`, `arithmetic_side_effects`, and `dbg_macro` set to `"deny"`, backed by `proptest 1.12.0` and optional `kani`.

## Consequences

- **Positive:** Eliminates lockfile mutation paradoxes, sibling `todo!()` panics, parallel Cargo contention, and macro secret exfiltration.
- **Negative:** Requires Linux `bubblewrap` unprivileged user namespaces and strict checked/saturating arithmetic in domain code.
- **Rejected Alternatives:**
  - Raw `sha256sum` on `src/lib.rs` with `--ro-bind / /` (rejected due to splice invalidation and host filesystem exposure).
  - User-scriptable agent workflow graphs (rejected because arbitrary prompt graphs can bypass test freezing, AST guards, and escalation thresholds).
