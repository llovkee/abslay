# Setup and Operations Runbook

Install the pinned Rust toolchain, verify Bubblewrap (`bwrap`), and start a local worker model (`llama-server` or `ollama`) before running `abslay implement`.

## 1. Install Prerequisites

1. Install Bubblewrap (`>= 0.11.1`) on Linux:
   ```bash
   sudo apt update && sudo apt install -y bubblewrap
   ```
2. Trust and install the pinned toolchain from [mise.toml](file:///home/k4z10/Projects/abslay/mise.toml) in the repository root:
   ```bash
   mise trust
   mise install
   ```
3. Confirm unprivileged user namespaces work under `--tmpfs /`, `--unshare-all`, and `--clearenv`:
   ```bash
   bwrap --tmpfs / --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
     --symlink usr/bin /bin --unshare-all --clearenv -- /usr/bin/true
   ```

## 2. Build and Verify the Orchestrator

Run the locked contract test suite, linter, lockfile integrity check, and repository verification gates from the repository root:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo nextest run
sha256sum -c .lock.sha256
mise run verify
```

All five commands must exit with code `0` and zero warnings.

## 3. Start a Local Worker Model

| VRAM | Model Class | Quantization | Parallel Slots |
| :--- | :--- | :--- | :--- |
| `8 GB` | `Qwen2.5-Coder-7B-Instruct` | `Q4_K_M` | `2` |
| `16 GB` | `Qwen2.5-Coder-14B-Instruct` | `Q4_K_M` | `4` |
| `24+ GB` | `Qwen2.5-Coder-32B-Instruct` | `Q4_K_M` or `Q8_0` | `4` |

### Option A: `llama-server` (GBNF grammar enforcement)

Matches [local-llama-server.toml](file:///home/k4z10/Projects/abslay/configs/providers/local-llama-server.toml):

```bash
llama-server \
  --model /path/to/qwen2.5-coder-14b-instruct-q4_k_m.gguf \
  --host 127.0.0.1 \
  --port 8080 \
  --ctx-size 16384 \
  --parallel 4 \
  --temp 0.0
```

Check readiness:

```bash
curl -sf http://127.0.0.1:8080/health | jq .
```

### Option B: `ollama`

Create a deterministic `Modelfile` matching [local-ollama.toml](file:///home/k4z10/Projects/abslay/configs/providers/local-ollama.toml):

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

## 4. Configure Cloud or `agy` Providers (Optional)

For the `agy` CLI harness, run `agy login` once and confirm with `agy models`.

For cloud APIs, export the key variable referenced by your profile in `configs/providers/`:
```bash
export OPENAI_API_KEY="<OPENAI_API_KEY>"
export ANTHROPIC_API_KEY="<ANTHROPIC_API_KEY>"
export GEMINI_API_KEY="<GEMINI_API_KEY>"
```

## 5. Run a Module Workflow

```bash
cargo run -- init ./my-module
cargo run -- freeze ./my-module
cargo run -- verify ./my-module
cargo run -- implement --dry-run ./my-module
cargo run -- implement ./my-module --provider-config configs/providers/local-llama-server.toml
```

## 6. Failure Triage

| Symptom | Likely Cause | Resolution |
| :--- | :--- | :--- |
| Exit code `10`: `lockfile already exists` | `freeze` ran on an already-frozen module | Pass `--force` only after reviewing interface and test changes |
| Exit code `10`: `unsupported feature` | `verification_tier = "formal"` set in config or contract | Switch `verification_tier` to `"standard"` |
| Exit code `20`: digest or projection mismatch | `src/lib.rs`, `contract.json`, `tests/`, or an upstream module changed after `freeze` | Revert the unauthorized edit or re-freeze with `--force` |
| Exit code `20`: hygiene guard violation | Spliced `mod __abslay_unit_<id>` contains `unsafe`, forbidden macros/paths, or `#[allow]`/`#[expect]` | Remove the offending code and re-run `implement` |
| Exit code `30`: escalation required | A unit exhausted `max_local_retries` on AST guard, compile, test, or timeout failures | Inspect printed diagnostics, refine contract invariants, and re-run |
| Exit code `50`: `bwrap: Creating new namespace failed` | Host kernel or AppArmor blocks unprivileged user namespaces | Enable `kernel.unprivileged_userns_clone=1` or add an AppArmor profile for `bwrap` |
| Exit code `50`: provider transport or auth error | Local worker server is stopped or API key env var is unset | Verify `http://127.0.0.1:8080/health` or export the required key |
