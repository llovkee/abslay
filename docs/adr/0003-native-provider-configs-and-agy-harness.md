# ADR 0003: Declarative Provider Configs and Native Protocol Adapters

- **Status:** Accepted
- **Date:** 2026-12-14
- **Context:** `abslay` must support cloud Big Models (OpenAI, Anthropic, Google), local Small Models (`llama-server`, `ollama`), and the local `agy` CLI harness without operational sprawl.

## Problem Statement

Routing requests through an external Python proxy server adds a daemon lifecycle, extra network hops, and Python runtime dependencies to a single-binary Rust Orchestrator. Meanwhile, pre-release multi-provider Rust crates introduce unstable APIs.

## Decision

1. **Declarative TOML Provider Profiles:** Store all provider endpoints, authentication strategies, sampling parameters, structured output modes, and token pricing in `configs/providers/*.toml`, validated against `schemas/provider-config.schema.json` using `taplo 0.10.0`.
2. **Native `StructuredCompletion` Drivers:** Implement four focused drivers behind a single `StructuredCompletion` trait using stable `reqwest 0.13.5` and `async-openai 0.43.0` on `tokio 1.54.2`: `openai_chat_completions`, `anthropic_messages`, `google_gemini`, and `cli_harness` (`agy`).
3. **Built-in Spend Tracking:** Compute cumulative USD cost locally from `[pricing]` fields and enforce `roles.architect.max_usd_per_run` before every cloud request.

## Consequences

- **Positive:** Zero external proxy processes; single-binary deployment with schema-validated provider configs.
- **Positive:** Reuses existing `agy login` sessions via `agy --print --json-schema` and `agy acp --stdio`.
- **Negative:** Requires maintaining small protocol request/response mappers for Anthropic and Google alongside OpenAI.
- **Rejected Alternatives:**
  - `LiteLLM` proxy (rejected to avoid running a separate Python gateway daemon).
  - `genai` (`0.8.0-alpha.2`) and `rig-core` (`0.48.0-rc.2`) (rejected because their latest available versions are unstable pre-releases).
