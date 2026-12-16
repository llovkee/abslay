# Provider Configurations

`ProviderPatchProvider` (`src/provider.rs`) loads declarative TOML profiles from `configs/providers/*.toml`, validated against [provider-config.schema.json](file:///home/k4z10/Projects/abslay/schemas/provider-config.schema.json). It connects to each backend directly, with no proxy daemon.

## `PatchProvider` Boundary

`DefaultContractEngine::run_waves` calls `PatchProvider::next_patch(&mut self, slice: &TaskSlice) -> Result<Vec<u8>, EngineError>`. `ProviderPatchProvider` serializes the `TaskSlice`, sends it over HTTP (`reqwest::blocking::Client`) or a subprocess (`std::process::Command`), tracks cumulative USD spend from `[pricing]`, and returns raw `ImplementationPatch` JSON bytes to the AST guard.

## Supported Wire Protocols

| Protocol ID | Providers | Transport | Structured Output Enforcement |
| :--- | :--- | :--- | :--- |
| `openai_chat_completions` | OpenAI, `llama-server`, `ollama` | `POST <base_url>/chat/completions` | `response_format` (`json_schema`, `strict: true`) |
| `anthropic_messages` | Anthropic Claude | `POST <base_url>/messages` | Forced single-tool call (`tool_choice: emit_patch`) |
| `google_gemini` | Google Gemini | `POST <base_url>/models/<id>:generateContent` | `generationConfig.responseJsonSchema` |
| `cli_harness` | Antigravity CLI (`agy`) | Subprocess (`[cli].binary` + `batch_args`) | CLI `--json-schema` / JSON stdout |

## Predefined Profiles

| File | Role | Protocol | Auth Strategy | Notes |
| :--- | :--- | :--- | :--- | :--- |
| [local-llama-server.toml](file:///home/k4z10/Projects/abslay/configs/providers/local-llama-server.toml) | `worker` | `openai_chat_completions` | `none` | `127.0.0.1:8080/v1`, `temperature = 0.0`, `seed = 42`, GBNF schema |
| [local-ollama.toml](file:///home/k4z10/Projects/abslay/configs/providers/local-ollama.toml) | `worker` | `openai_chat_completions` | `none` | `127.0.0.1:11434/v1`, `temperature = 0.0`, `seed = 42` |
| [local-agy.toml](file:///home/k4z10/Projects/abslay/configs/providers/local-agy.toml) | `architect` | `cli_harness` | `cli_session` | Runs `agy --print --output-format json --effort high --sandbox --disable-slash-commands` |
| [openai.toml](file:///home/k4z10/Projects/abslay/configs/providers/openai.toml) | `architect` | `openai_chat_completions` | `bearer_env` (`OPENAI_API_KEY`) | Strict JSON Schema, `reasoning.effort = "high"` |
| [anthropic.toml](file:///home/k4z10/Projects/abslay/configs/providers/anthropic.toml) | `architect` | `anthropic_messages` | `header_env` (`ANTHROPIC_API_KEY`) | `anthropic-version: 2023-06-01`, forced tool schema |
| [google.toml](file:///home/k4z10/Projects/abslay/configs/providers/google.toml) | `architect` | `google_gemini` | `header_env` (`GEMINI_API_KEY`) | `x-goog-api-key`, `responseJsonSchema` |

## Authentication and Budget Enforcement

- `none` and `cli_session`: `ProviderPatchProvider` reads no environment secrets.
- `bearer_env`: Reads `[auth].env_var` and sends `Authorization: Bearer <secret>`.
- `header_env`: Reads `[auth].env_var` and sends it in `[auth].header_name` (or `x-api-key` for Anthropic / `x-goog-api-key` for Gemini). Missing environment variables fail immediately with `EngineError::SandboxFailure` (exit code `50`).
- `[pricing]`: After each HTTP response containing token usage counts, `ProviderPatchProvider` adds `(input_tokens / 1e6) * input_usd_per_1m_tokens + (output_tokens / 1e6) * output_usd_per_1m_tokens` to `spent_usd`. Exceeding `max_usd` aborts the run before the next request.

## Selecting a Worker Provider

`abslay implement <module-dir>` resolves `roles.worker.provider_config` relative to `<module-dir>` by default. Pass `--provider-config <path>` to override it without modifying `abslay.toml` (which would invalidate `abslay.lock`):

```bash
cargo run -- implement ./my-module --provider-config configs/providers/local-ollama.toml
```
