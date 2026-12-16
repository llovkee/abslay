# Contract Specification

An `abslay` module contract pairs a native Rust interface file (`src/lib.rs`) with a JSON manifest (`contract.json`, validated against [contract.schema.json](file:///home/k4z10/Projects/abslay/schemas/contract.schema.json)) and a unit-scoped test suite (`tests/contract_test.rs`).

## Native Rust Interface and AST Anchors

Target crates compile on `rustc 1.100.1` (`edition = "2024"`) with `unsafe_code = "forbid"` and panic-free Clippy denials (`unwrap_used`, `expect_used`, `panic`, `unreachable`, `unimplemented`, `indexing_slicing`, `arithmetic_side_effects`, `dbg_macro`).

Every unit declared in `contract.json` must map one-to-one to a Rust item in `src/lib.rs` matching its `item_kind` (`free_fn`, `inherent_method`, or `trait_impl_method`). Its body must be one of two exact forms:

- Unimplemented anchor: `{ todo!("abslay:unit:<unit_id>") }`
- Spliced delegation: `{ __abslay_unit_<unit_id>::execute(<args>) }`

Duplicate anchors, missing anchors, orphan anchors not listed in `contract.json`, and `item_kind` mismatches fail `freeze` with exit code `10`. Any other statement or expression inside an anchored body fails `verify` with exit code `20`.

## Purity Modes and Capability Ports

- `pure`: Deterministic transition with no I/O or effect traits. `expanded_port_traits_rust` in `TaskSlice` is always empty (`""`).
- `port_orchestrated`: Service logic constrained by caller-injected capability traits listed in `complexity_limits.effect_trait_bounds`. `extract_slice` copies matching trait definitions from `src/lib.rs` into `expanded_port_traits_rust`.

`verification_tier` currently supports `"standard"` only. Setting `"formal"` in `abslay.toml` or `contract.json` returns `EngineError::UnsupportedFeature` (exit code `10`).

## Canonical Interface Projection and `abslay.lock`

`abslay.lock` (schema: [lockfile.schema.json](file:///home/k4z10/Projects/abslay/schemas/lockfile.schema.json)) stores 64-character lowercase BLAKE3 digests for raw `abslay.toml`, `contract.json`, and `test_file`, plus the projected digest of `interface_file` under `syn_strip_unit_mods_and_reset_anchors_v1`.

`project_interface` computes that digest in four steps:

1. Parse `interface_file` with `syn`.
2. Strip every `mod __abslay_unit_<unit_id>` item only when the module is private (`Visibility::Inherited`) and `<unit_id>` exists in `contract.json`. Undeclared or non-private `__abslay_unit_*` modules fail with exit code `20`.
3. Reset every anchored unit body to `{ todo!("abslay:unit:<unit_id>") }` after verifying it is either that anchor or a single `__abslay_unit_<unit_id>::execute(...)` call.
4. Format the resulting AST with `prettyplease::unparse` and hash the output with BLAKE3.

Comments and whitespace outside code tokens do not change the digest. Editing any type, signature, trait bound, or attribute outside declared private hygiene modules changes the digest and fails `verify` with exit code `20`.

`verify` also checks every path listed in `upstream_contracts` recursively. A tampered upstream file fails with exit code `20`; a cycle in `upstream_contracts` or `depends_on` fails with exit code `10`.

## Hygiene Splicing and AST Guard

When splicing an `ImplementationPatch`, `RustLanguageAdapter::splice_hygiene_patch` inserts `imports`, `helper_functions`, and `pub(super) fn execute(...)` inside `mod __abslay_unit_<unit_id>` and replaces the anchored body with `__abslay_unit_<unit_id>::execute(...)`.

`validate_patch_ast` runs before splicing, and `validate_hygiene_modules` re-runs the same AST checks on every spliced `mod __abslay_unit_<unit_id>` (including module attributes) during `verify`. Both reject:

| Rule | Rejected Constructs |
| :--- | :--- |
| Payload size | Serialized `ImplementationPatch` exceeding `sandbox.max_patch_bytes` (ceiling `65536` bytes) or invalid JSON |
| Safety | `unsafe` blocks, `unsafe fn` signatures (free, inherent, or trait), `unsafe trait`, `unsafe impl`, `extern` foreign blocks, `static mut` |
| Macros and items | `todo!`, `unimplemented!`, `unreachable!`, `panic!`, `dbg!`, `include!`, `include_str!`, `include_bytes!`, `env!`, `option_env!` (in expression, statement, or item position), `macro_rules!`, `extern crate`, nested or out-of-line `mod` |
| Lint suppression | `#[allow(...)]`, `#![allow(...)]`, `#[expect(...)]`, `#![expect(...)]`, and `#[cfg_attr(...)]` / `#![cfg_attr(...)]` targeting `allow` or `expect` |
| Forbidden paths | Any `use`, expression path, or type path (after stripping leading `::`) rooted at `std::fs`, `std::net`, `std::process`, `std::env`, `std::os`, `std::ffi`, `std::thread`, or `core::ffi` |
| Exact import allowlist | Any wildcard import (`*`) or any `use` / external multi-segment path outside local/crate/prelude items that does not match an entry in `unit.allowed_imports` verbatim |
| Complexity ceilings | Any function whose `prettyplease`-formatted non-empty body line count exceeds `max_lines` (ceiling `35`) or whose nesting depth across `if`, `match`, `for`, `while`, `loop`, closures, and block expressions exceeds `max_nesting_depth` (ceiling `2`) |

## Worker `TaskSlice` Flattening

`extract_slice` builds a schema-valid [task-slice.schema.json](file:///home/k4z10/Projects/abslay/schemas/task-slice.schema.json) payload for a single unit. It collects structs and enums into `reachable_types_rust`, inlines `type Alias = Target;` aliases into `function_signature_rust`, sets `enclosing_impl_header_rust` for `inherent_method` and `trait_impl_method` items, populates `expanded_port_traits_rust` for `port_orchestrated` units, and includes explicit checked/saturating arithmetic rules in `arithmetic_invariants`.

## Unit-Scoped Tests

Group tests in `tests/contract_test.rs` into per-unit modules matching `units[].test_filter` (for example `mod unit_consume` matched by `test(/^unit_consume::/)`). This lets `cargo nextest` verify wave-1 units without hitting `todo!()` panics in downstream units.
