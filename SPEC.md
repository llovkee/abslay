# abslay Contract Engine Specification

## Goal

Deliver the first vertical slice of the `abslay` Orchestrator in Rust (edition 2024): a deterministic contract engine covering `freeze`, `verify`, `RustLanguageAdapter` AST operations, cryptographic lockfile validation (`abslay.lock`), `upstream_contracts` lockfile verification, and a language-agnostic DAG wave scheduler with atomic wave commit and escalation semantics.

This slice excludes concrete HTTP and CLI LLM provider drivers (`StructuredCompletion` network/subprocess transport) and formal verification (`verification_tier = "formal"` / Kani). Synthetic fixtures in `tests/` serve as the verification corpus, keeping `examples/` decoupled.

---

## Invariants

1. **Schema and Configuration Validity**
   - Every `abslay.toml`, `contract.json`, `abslay.lock`, `TaskSlice`, `ImplementationPatch`, and `EscalationReport` must conform strictly to its corresponding JSON Schema in `schemas/` with zero unknown fields.
   - `verification_tier` must equal `standard`; specifying `formal` returns an explicit `UnsupportedFeature` error (exit code `10`).

2. **Bidirectional Anchor Integrity**
   - Every unit declared in `contract.json` must map one-to-one to a single AST anchor in `interface_file` (`src/lib.rs`) whose anchor string equals `abslay:unit:<unit_id>` and whose enclosing Rust item matches `item_kind` (`free_fn`, `inherent_method`, or `trait_impl_method`).
   - Duplicate anchors, missing anchors, or orphan anchors not listed in `contract.json` are rejected with exit code `10`.

3. **Canonical Interface Projection (`syn_strip_unit_mods_and_reset_anchors_v1`)**
   - Projecting `interface_file` parses the Rust AST via `syn`, removes private hygiene modules named `__abslay_unit_<unit_id>`, resets anchored unit bodies to their canonical anchor form, and renders the AST deterministically via `prettyplease`.
   - Projection strips `mod __abslay_unit_<unit_id>` only when the module is private and `<unit_id>` is declared in `contract.json`; any undeclared or non-private `mod __abslay_unit_*` fails verification with exit code `20`.
   - Projection resets an anchored unit body only when the body is strictly either the canonical `todo!("abslay:unit:<unit_id>")` anchor or a single expression delegating to `__abslay_unit_<unit_id>::execute(...)`; any other statement or expression in an anchored body fails verification with exit code `20`.
   - Comments and insignificant whitespace outside code tokens do not alter the projected BLAKE3 digest.
   - Any modification to public/private signatures, type definitions, trait bounds, or attributes outside declared private `__abslay_unit_<unit_id>` modules changes the projected BLAKE3 digest.

4. **Tamper-Evident Lockfile and Upstream Verification**
   - `abslay.lock` records raw BLAKE3 hex digests (64 lowercase hex characters) for `abslay.toml`, `contract.json`, and `test_file`, plus the projected BLAKE3 digest of `interface_file`.
   - `freeze` refuses to overwrite an existing `abslay.lock` unless an explicit `--force` flag is supplied.
   - `verify` validates the target module's `abslay.lock`, runs `validate_patch_ast` on every spliced `mod __abslay_unit_<unit_id>` present in `interface_file`, and validates the `abslay.lock` of every transitively referenced module in `upstream_contracts`.
   - Any missing lockfile, digest mismatch, unauthorized anchor body, hygiene module AST guard violation, or tampered upstream lockfile fails `verify` with exit code `20`; cyclic or invalid contract graphs fail with exit code `10`.

5. **Worker `TaskSlice` Flattening and Hygiene Splicing**
   - Extracting a `TaskSlice` for a unit inlines reachable type aliases and macro-derived definitions into `reachable_types_rust`, populates `expanded_port_traits_rust` with flattened trait method signatures and resolved associated types for `port_orchestrated` units (and empty string for `pure` units), and includes explicit `arithmetic_invariants`.
   - Splicing a validated `ImplementationPatch` inserts `imports`, `helper_functions`, and an `execute` function exclusively inside `mod __abslay_unit_<unit_id>` and replaces the anchored unit body with a single delegation call to `__abslay_unit_<unit_id>::execute(...)`.
   - Splicing any valid patch must leave the projected BLAKE3 digest of `interface_file` strictly identical to `abslay.lock`.

6. **AST Guard and Exact Import Allowlist**
   - Before splicing (and during `verify` on every existing `mod __abslay_unit_<unit_id>`), `validate_patch_ast` parses the unit code and rejects:
     - `unsafe` blocks, functions, traits, or impls;
     - forbidden macros (`todo!`, `unimplemented!`, `unreachable!`, `panic!`, `dbg!`, `include!`, `include_str!`, `include_bytes!`, `env!`, `option_env!`), `macro_rules!` definitions, `extern crate` items, and out-of-line module declarations;
     - lint-suppression attributes: `#[allow(...)]`, `#![allow(...)]`, `#[expect(...)]`, `#![expect(...)]`, and any `#[cfg_attr(...)]` or `#![cfg_attr(...)]` targeting `allow` or `expect`;
     - `static mut` items and any path (in `use` items, expressions, or types, after normalizing leading `::` segments) rooted at `std::fs`, `std::net`, `std::process`, `std::env`, `std::os`, `std::ffi`, `std::thread`, or `core::ffi`;
     - any `use` import or external multi-segment path outside local/crate/core-prelude items that does not exactly match an entry in the unit's `allowed_imports` (no wildcard or prefix expansion);
     - any function whose canonical `prettyplease`-formatted non-empty line count exceeds `complexity_limits.max_lines` (hard ceiling 35) or whose nesting depth across `if`, `match`, `for`, `while`, `loop`, closures, and nested block expressions exceeds `complexity_limits.max_nesting_depth` (hard ceiling 2).
   - Malformed patch payloads and AST guard violations consume one retry attempt and produce structured `Diagnostic` feedback for the next attempt; exhausting `max_local_retries` triggers escalation (exit code `30`).

7. **DAG Wave Scheduling and Atomic Wave Commit**
   - Units are scheduled in topological waves derived from `depends_on`. A unit is eligible for a wave only after every unit in its `depends_on` list has been committed in a prior wave.
   - Within a wave, independent units execute in isolated slots without mutating shared source files until wave completion.
   - A unit slot passes only after all four sequential gates succeed inside its isolated copy of the module: (1) `validate_patch_ast` succeeds, (2) splicing preserves the projected BLAKE3 digest in `abslay.lock`, (3) the spliced crate compiles with zero errors and zero warnings within the configured per-slot compilation timeout, and (4) the unit's `test_filter` tests in `test_file` execute and pass within `per_test_timeout_ms`.
   - Any AST guard violation, compilation error, test failure, or timeout fails the attempt, consumes one retry, produces structured `Diagnostic` feedback, and prevents the patch from being committed.
   - At wave completion, passing units are committed atomically in deterministic `unit_id` order; units that exhaust retries are marked escalated, emit an escalation artifact, and transitively block all downstream dependent units while allowing independent branches to proceed.

8. **Configurable Resource Limits with Hard Upper Bounds**
   - `abslay.toml` configures per-run limits, bounded by hard engine ceilings:
     - `ImplementationPatch` serialized payload size: configurable up to 65,536 bytes (64 KiB) maximum;
     - per-slot compilation timeout: configurable up to 300 seconds maximum;
     - `per_test_timeout_ms`: strictly positive integer bounded by configured upper limit;
     - `max_local_retries`: integer between 1 and 10;
     - `parallel_units`: strictly positive integer.
   - Configurations exceeding any hard upper bound or setting zero/negative values are rejected at load time (exit code `10`). No hard RAM limit is enforced on the sandbox in this slice.

---

## Forbidden States

1. **Unverified or Overwritten Lockfile:** Overwriting an existing `abslay.lock` during `freeze` without `--force`, or executing `implement` / `verify` when `abslay.lock` is missing or mismatched.
2. **Broken Interface Projection Invariance:** A spliced `ImplementationPatch` altering the projected BLAKE3 digest of `interface_file`, or an interface signature change outside `__abslay_unit_<id>` leaving the projected digest unchanged.
3. **Ambiguous or Cyclic Graphs:** Cyclic `depends_on` edges among units, references to non-existent `unit_id` dependencies, cyclic `upstream_contracts` references, duplicate unit anchors, or orphan anchors.
4. **Silent Failure or Guard Bypass:** Swallowing AST guard violations, allowing wildcard/prefix import matches, permitting `#[allow(...)]`, `#[expect(...)]`, `#[cfg_attr(..., allow/expect)]`, `macro_rules!`, `extern crate`, or leading-`::` forbidden paths inside a patch, measuring raw unformatted lines instead of canonical `prettyplease` lines, or silently ignoring `verification_tier = "formal"`.
5. **Uncommitted Partial Contamination:** Allowing a failed or unverified unit patch to remain spliced in `interface_file`, or scheduling a unit whose upstream dependency failed or was escalated.
6. **Out-of-Bounds Resource Configuration:** Accepting patch payloads above 64 KiB, compile timeouts above 300 seconds, `max_lines > 35`, `max_nesting_depth > 2`, or zero concurrency/timeout values.
7. **Uncompiled or Untested Commit:** Marking a unit slot as passing or committing its patch without executing both compilation and the unit's `test_filter` tests from `test_file` under the configured timeouts, or accepting an undeclared/tampered `mod __abslay_unit_*` or non-delegating anchored body during `verify`.

---

## Acceptance Criteria

1. **Lockfile Freeze and Force Protection:** Running `freeze` on a valid synthetic Rust module writes a schema-valid `abslay.lock` with accurate BLAKE3 digests (exit code `0`). Re-running `freeze` without `--force` fails without modifying `abslay.lock`; re-running with `--force` succeeds and updates `abslay.lock`.
2. **Projection Invariance Under Splice and Tamper Detection:** Splicing a valid `ImplementationPatch` into `mod __abslay_unit_<id>` passes `verify` with an unchanged projected BLAKE3 digest. Altering any signature, type, or trait bound outside `__abslay_unit_<id>`, tampering with a spliced `mod __abslay_unit_<id>` to introduce `unsafe` or a forbidden path, adding an undeclared or non-private `mod __abslay_unit_rogue`, or replacing an anchored unit body with non-delegating code causes `verify` to fail with exit code `20`.
3. **Upstream Contract Verification:** When a module lists `upstream_contracts`, `verify` validates every upstream `abslay.lock` recursively and fails with exit code `20` if any upstream file was tampered with, or exit code `10` if an upstream cycle exists.
4. **Unsupported Tier Rejection:** Loading a contract with `verification_tier = "formal"` fails explicitly with `UnsupportedFeature` (exit code `10`).
5. **AST Guard Enforcement and Retry Accounting:** Submitting patches containing `unsafe`, forbidden macros, `macro_rules!`, `extern crate`, leading-`::` inline forbidden paths (`::std::fs::read`), `#[allow(...)]`, `#[expect(...)]`, `#[cfg_attr(all(), allow(...))]`, minified single-line functions exceeding `max_lines` after `prettyplease` formatting, nesting depth > 2 via `match`/`loop`/closures, disallowed or wildcard imports, or payloads over 64 KiB is rejected before splicing, returns structured `Diagnostic` entries, increments the attempt counter, and transitions to escalation (exit code `30`) once retries are exhausted.
6. **Exact `TaskSlice` Flattening:** Extracting a `TaskSlice` for both `pure` and `port_orchestrated` synthetic units produces schema-valid output with inlined aliases, populated `expanded_port_traits_rust` only for `port_orchestrated` units, and non-empty `arithmetic_invariants`.
7. **DAG Wave Commit, Slot Verification, and Partial Failure Isolation:** Given a multi-wave synthetic DAG where wave 1 has two independent units (A passes all 4 slot gates, B fails compilation or tests across all retries despite passing `validate_patch_ast`) and wave 2 has unit C (depends on A) and unit D (depends on B), the scheduler commits A, escalates B without committing it, executes and commits C, blocks D without executing it, and exits with code `30`.
8. **Deterministic Error Exit Codes:** All validation, lockfile, escalation, and verifier failures return their exact documented exit codes (`0`, `10`, `20`, `30`, `50`) with zero panics and zero suppressed compiler warnings.
