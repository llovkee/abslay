# ADR 0004: Abstraction Boundaries and Concrete Worker Flattening

- **Status:** Accepted
- **Date:** 2026-12-14
- **Context:** `abslay` requires clear rules on where abstraction improves modularity versus where indirection degrades Small Model accuracy or weakens security invariants.

## Problem Statement

1. Coupling the Orchestrator core directly to `syn`, Linux `bwrap`, or HTTP wire formats blocks future target languages and non-Linux CI runners.
2. Conversely, introducing a language-neutral Universal IDL, user-scriptable agent workflows, or unflattened trait hierarchies into Worker prompts increases Small Model inference errors and weakens enforcement invariants.

## Decision

| Layer | Strategy | Reason |
| :--- | :--- | :--- |
| Orchestrator internals | Abstract (`LanguageAdapter`, `SandboxDriver`, `StructuredCompletion`) | Isolates OS, compiler, and vendor churn from the core state machine |
| Module Contract (`src/lib.rs`) | Abstract (domain newtypes + capability port traits) | Decouples pure business logic from stateful I/O shells |
| Contract representation format | Specific (native target-language source + `contract.json`) | Preserves full host type-system power and LLM pretraining alignment |
| Orchestrator workflow | Specific (compiled fixed state machine) | Guarantees test freeze, AST guards, and escalation invariants |
| Worker input (`TaskSlice`) | Specific (flattened AST types + expanded port signatures) | Minimizes multi-hop inference errors for local 7B-32B Small Models |

## Consequences

- **Positive:** Unlocks TypeScript, Go, or Python `LanguageAdapter` plugins and macOS/OCI `SandboxDriver` backends without touching core orchestration.
- **Positive:** Keeps Small Model payloads concrete with inlined aliases, expanded trait methods, and explicit `arithmetic_invariants`.
- **Negative:** Adding a new target language requires implementing a dedicated native `LanguageAdapter` crate module rather than reusing one Universal IDL parser.
- **Rejected Alternatives:** Universal IDLs (WIT, Protobuf, custom YAML) and user-scriptable prompt graphs.
