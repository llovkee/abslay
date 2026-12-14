# Contract Specification

`abslay` pairs native target-language interface code (`src/lib.rs`) with a Draft 2020-12 manifest (`contract.json`), co-approved alongside `tests/contract_test.rs` at `Human Gate 1`.

## Native Source Over Universal IDL

`abslay` never abstracts `src/lib.rs` into a language-neutral IDL (such as WIT, Protobuf, or custom YAML). A universal IDL strips Rust ownership, lifetimes, `thiserror` sum types, and `rustc` type-checking while forcing models to emit out-of-distribution syntax. Each `LanguageAdapter` consumes native source files directly.

## Capability Port Traits and AST Anchors (`src/lib.rs`)

Every target crate must compile under `rustc 1.100.1` (`edition = "2024"`) and `cargo clippy --all-targets -- -D warnings` with zero `#[allow(...)]` attributes.

- **AST Anchor Items (`item_kind`):** Contracts support `free_fn`, `inherent_method` (`impl Type`), and `trait_impl_method` (`impl Trait for Type`), including lifetimes and generics. `RustLanguageAdapter` locates units solely by `todo!("abslay:unit:<unit_id>")`.
- **Capability Port Traits (`purity_mode`):**
  - `pure`: Deterministic state transitions with zero I/O or trait side effects.
  - `port_orchestrated`: Service methods bounded by explicit capability traits (`BucketStore`, `MonotonicClock`, `PolicySource`), delegating all I/O to caller-injected ports.
- **Hygiene Module Splice:** Worker `imports`, `helper_functions`, and `execute(...)` splice inside `mod __abslay_unit_<unit_id>`, and the anchored stub becomes `__abslay_unit_<unit_id>::execute(...)`.

## Worker `TaskSlice` Flattening Rules

Local 7B-32B Small Models lose accuracy when resolving multi-hop trait hierarchies, type aliases, or declarative macros. `RustLanguageAdapter::extract_slice` must flatten every [task-slice.schema.json](file:///home/k4z10/Projects/abslay/schemas/task-slice.schema.json) payload:
1. Inline type aliases and expand macro-derived items inside `reachable_types_rust`.
2. Inline resolved associated types and reachable trait method signatures into `expanded_port_traits_rust` for `port_orchestrated` units (empty string `""` for `pure` units).
3. State explicit checked/saturating arithmetic rules inside `arithmetic_invariants`.

### Compiler and AST Panic-Freedom Guards

`Cargo.toml` forbids `unsafe_code` and denies `unwrap_used`, `expect_used`, `panic`, `unreachable`, `unimplemented`, `indexing_slicing`, `arithmetic_side_effects`, and `dbg_macro`. The `syn` AST guard also rejects `todo!()`, `include!`, `include_str!`, `include_bytes!`, `env!`, `option_env!`, `std::fs`, `std::net`, `std::process`, `std::env`, and `static mut` inside `ImplementationPatch`.

## Scoped Test Suite (`tests/contract_test.rs`)

Organize tests into unit-scoped modules matching `units[].test_filter` (for example `mod unit_consume`, `mod unit_acquire`) plus `mod integration` so DAG waves verify completed units hermetically without triggering downstream `todo!()` panics.
