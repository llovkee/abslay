# Provider Configurations

`abslay` configures all cloud and local LLM backends through declarative TOML files in `configs/providers/*.toml`, validated against [provider-config.schema.json](file:///home/k4z10/Projects/abslay/schemas/provider-config.schema.json). No external proxy daemon is required.

## `StructuredCompletion` Trait Boundary

Inside the Orchestrator, all four wire protocols implement a single `StructuredCompletion` trait (`complete_structured`). Architect interview, test generation, Worker `TaskSlice` synthesis, and escalation call sites remain agnostic to whether transport uses HTTP JSON (`reqwest 0.13.5` / `async-openai 0.43.0`) or `agy` subprocess stdio, while USD budget and `tracing` audit middleware wrap every call uniformly.

## Supported Protocols

| Protocol ID | Providers | Transport | Structured Output Mode |
| :--- | :--- | :--- | :--- |
| `openai_chat_completions` | OpenAI, `llama-server`, `ollama` | `POST /v1/chat/completions` | `openai_json_schema` or `gbnf_json_schema` |
| `anthropic_messages` | Anthropic Claude | `POST /v1/messages` | `anthropic_tool_schema` |
| `google_gemini` | Google Gemini | `POST /v1beta/models/{id}:generateContent` | `gemini_response_schema` |
| `cli_harness` | Antigravity CLI (`agy`) | Subprocess stdio / JSON-RPC | `cli_json_schema` |

## Predefined Provider Profiles

| Config File | Role | Auth Strategy | Key Behavior |
| :--- | :--- | :--- | :--- |
| [openai.toml](file:///home/k4z10/Projects/abslay/configs/providers/openai.toml) | `architect` | `bearer_env` (`OPENAI_API_KEY`) | Strict JSON Schema + `reasoning.effort = "high"` |
| [anthropic.toml](file:///home/k4z10/Projects/abslay/configs/providers/anthropic.toml) | `architect` | `header_env` (`ANTHROPIC_API_KEY`) | Forced single-tool schema + `budget_tokens = 8192` |
| [google.toml](file:///home/k4z10/Projects/abslay/configs/providers/google.toml) | `architect` | `header_env` (`GEMINI_API_KEY`) | `responseJsonSchema` + `reasoning.effort = "high"` |
| [local-llama-server.toml](file:///home/k4z10/Projects/abslay/configs/providers/local-llama-server.toml) | `worker` | `none` | `temperature = 0.0`, GBNF grammar, 4 parallel slots |
| [local-ollama.toml](file:///home/k4z10/Projects/abslay/configs/providers/local-ollama.toml) | `worker` | `none` | `temperature = 0.0`, `seed = 42`, 2 parallel slots |
| [local-agy.toml](file:///home/k4z10/Projects/abslay/configs/providers/local-agy.toml) | `architect` | `cli_session` | `agy --print --output-format json --json-schema` |

## Schema Field Reference and `agy` Isolation

- **`[endpoint]`:** Sets `base_url`, optional `api_version` (`"2023-06-01"` for Anthropic), `timeout_ms`, `max_retries`, and `backoff_initial_ms`.
- **`[auth]`:** Selects `"bearer_env"`, `"header_env"`, `"cli_session"`, or `"none"`. Secrets load from `env_var` at runtime.
- **`[sampling]` & `[structured_output]`:** Local workers lock `temperature = 0.0` and `seed = 42`; `llama-server` compiles JSON Schemas into GBNF sampling grammars.
- **`[pricing]`:** Tracks cumulative USD cost per run and aborts with exit code `41` before exceeding `roles.architect.max_usd_per_run`.
- **`cli_harness` (`agy`):** Runs `agy --print --output-format json --json-schema <schema_path> --effort high --sandbox --disable-slash-commands "<prompt>"` for batch schemas and `agy acp --stdio --sandbox --process-per-session` for interactive interviews inside a read-only workspace view.
