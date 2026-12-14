# Hybrid Setup and Operations Runbook

This runbook configures a local Worker (`llama-server` or `ollama`), a cloud or CLI Architect (`openai`, `anthropic`, `google`, or `agy`), and the zero-trust `bubblewrap` verification sandbox.

## 1. Prerequisites and Toolchain Bootstrap

1. Install OS-level sandboxing (`bubblewrap >= 0.11.1`):
   ```bash
   sudo apt update && sudo apt install -y bubblewrap
   ```
2. Trust and install pinned tools in the repository root via `mise`:
   ```bash
   mise trust
   mise install
   ```
3. Verify `bwrap` supports zero-trust allowlist namespaces (`--tmpfs /`, `--unshare-all`, `--clearenv`) so `rustc` macro expansion (`include_bytes!`, `env!`) cannot read `/etc` or `$HOME` secrets:
   ```bash
   bwrap --tmpfs / --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
     --symlink usr/bin /bin --unshare-all --clearenv -- /usr/bin/true
   ```

## 2. Local Small Model Setup (Worker Role)

| VRAM Tier | Recommended Model Class | Quantization | Parallel Slots |
| :--- | :--- | :--- | :--- |
| `8 GB` | `Qwen2.5-Coder-7B-Instruct` | `Q4_K_M` | `2` |
| `16 GB` | `Qwen2.5-Coder-14B-Instruct` | `Q4_K_M` | `4` |
| `24+ GB` | `Qwen2.5-Coder-32B-Instruct` | `Q4_K_M` or `Q8_0` | `4` |

### Option A: `llama-server` (Recommended for GBNF Grammar Enforcement)

Start `llama-server` matching `configs/providers/local-llama-server.toml`:

```bash
llama-server \
  --model /path/to/qwen2.5-coder-14b-instruct-q4_k_m.gguf \
  --host 127.0.0.1 \
  --port 8080 \
  --ctx-size 16384 \
  --parallel 4 \
  --temp 0.0
```

### Option B: `ollama`

Create a locked `Modelfile` and start the model matching `configs/providers/local-ollama.toml`:

```text
FROM qwen2.5-coder:14b
PARAMETER temperature 0.0
PARAMETER num_ctx 16384
PARAMETER seed 42
```

```bash
ollama create abslay-worker -f Modelfile
ollama serve
```

## 3. Big Model Setup (Architect Role)

- **Option A (`agy` CLI Harness):** Authenticate once with `agy login` and verify structured output:
  ```bash
  agy models
  agy --print --output-format json --json-schema schemas/escalation.schema.json \
    --sandbox --disable-slash-commands "Return a valid enrich_hint example for unit_id refill."
  ```
- **Option B (Direct Cloud API):** Export the environment variable required by your chosen file in `configs/providers/`:
  ```bash
  export OPENAI_API_KEY="<YOUR_KEY>"      # configs/providers/openai.toml
  export ANTHROPIC_API_KEY="<YOUR_KEY>"   # configs/providers/anthropic.toml
  export GEMINI_API_KEY="<YOUR_KEY>"      # configs/providers/google.toml
  ```

## 4. Post-Setup Verification

Run all five repository verification gates (`verify:schemas`, `verify:toml`, `verify:example`, `verify:sandbox`, and `verify:lock`) and check local worker readiness:

```bash
mise run verify
curl -sf http://127.0.0.1:8080/health | jq .
```

## 5. Failure Triage

| Symptom | Likely Cause | Resolution |
| :--- | :--- | :--- |
| `bwrap: Creating new namespace failed` | Kernel blocks unprivileged user namespaces | Enable `kernel.unprivileged_userns_clone=1` or configure AppArmor profile for `bwrap` |
| `bwrap: Can't mkdir parents` | Relative `--bind` path used under `--tmpfs /` | Pass absolute paths to `--bind` and `--ro-bind` inside `bwrap` |
| `cargo-nextest` kills test early | Worker generated an infinite loop | Increase `per_test_timeout_ms` only for heavy `proptest` suites, or let retry loop fix the loop |
| `verify:lock` reports projection mismatch | `src/lib.rs` signature or type changed after `freeze` | Revert unauthorized interface edit or re-approve via `Human Gate 1` |
| `taplo check` fails on provider TOML | Typo or unknown field in `configs/providers/` | Compare fields against `schemas/provider-config.schema.json` |
