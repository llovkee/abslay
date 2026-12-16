use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use tempfile::TempDir;
use wait_timeout::ChildExt;

use crate::contracts::{
    Diagnostic, DiagnosticLevel, EngineError, ResourceLimits, SlotStage, SlotVerificationOutcome,
    SlotVerifier, UnitContract,
};

#[derive(Debug, Clone)]
pub struct BubblewrapSlotVerifier {
    pub bwrap_binary: String,
    pub interface_rel_path: PathBuf,
}

impl BubblewrapSlotVerifier {
    pub fn new(bwrap_binary: impl Into<String>, interface_rel_path: PathBuf) -> Self {
        Self {
            bwrap_binary: bwrap_binary.into(),
            interface_rel_path,
        }
    }
}

impl SlotVerifier for BubblewrapSlotVerifier {
    fn verify_slot(
        &self,
        module_dir: &Path,
        spliced_source: &str,
        unit: &UnitContract,
        limits: &ResourceLimits,
    ) -> Result<SlotVerificationOutcome, EngineError> {
        let slot_dir = TempDir::new()
            .map_err(|e| EngineError::SandboxFailure(format!("slot tempdir: {e}")))?;
        copy_module_tree(module_dir, slot_dir.path())?;

        let iface_dest = slot_dir.path().join(&self.interface_rel_path);
        if let Some(parent) = iface_dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| EngineError::SandboxFailure(format!("mkdir interface: {e}")))?;
        }
        fs::write(&iface_dest, spliced_source)
            .map_err(|e| EngineError::SandboxFailure(format!("write spliced source: {e}")))?;

        let target_dir = resolve_target_dir(module_dir, slot_dir.path())?;
        let compile_ms = limits.compile_timeout_secs.get().saturating_mul(1_000);
        let clippy_args = [
            "cargo",
            "clippy",
            "--offline",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ];
        match run_bwrap(
            &self.bwrap_binary,
            slot_dir.path(),
            &target_dir,
            &clippy_args,
            Duration::from_millis(compile_ms),
        )? {
            BwrapOutcome::Exited(0, _) => {}
            BwrapOutcome::TimedOut => {
                return Ok(SlotVerificationOutcome::Timeout {
                    stage: SlotStage::Compile,
                    limit_ms: compile_ms,
                });
            }
            BwrapOutcome::Exited(_, stderr) => {
                return Ok(SlotVerificationOutcome::CompileFailed(vec![Diagnostic {
                    level: DiagnosticLevel::Error,
                    code: "E_COMPILE".to_string(),
                    message: truncate_output(&stderr),
                    span_line: None,
                }]));
            }
        }

        let test_ms = limits.per_test_timeout_ms.get();
        let test_args = [
            "cargo",
            "nextest",
            "run",
            "--offline",
            "--test",
            "contract_test",
            "-E",
            unit.test_filter.as_str(),
        ];
        match run_bwrap(
            &self.bwrap_binary,
            slot_dir.path(),
            &target_dir,
            &test_args,
            Duration::from_millis(test_ms),
        )? {
            BwrapOutcome::Exited(0, _) => Ok(SlotVerificationOutcome::Passed),
            BwrapOutcome::TimedOut => Ok(SlotVerificationOutcome::Timeout {
                stage: SlotStage::Test,
                limit_ms: test_ms,
            }),
            BwrapOutcome::Exited(_, stderr) => {
                Ok(SlotVerificationOutcome::TestFailed(vec![Diagnostic {
                    level: DiagnosticLevel::Error,
                    code: "E_TEST".to_string(),
                    message: truncate_output(&stderr),
                    span_line: None,
                }]))
            }
        }
    }
}

enum BwrapOutcome {
    Exited(i32, String),
    TimedOut,
}

fn run_bwrap(
    bwrap_binary: &str,
    workspace_dir: &Path,
    target_dir: &Path,
    inner_cmd: &[&str],
    timeout: Duration,
) -> Result<BwrapOutcome, EngineError> {
    let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let mise_dir = PathBuf::from(&home).join(".local/share/mise");
    let path_env = env::var("PATH").unwrap_or_default();

    let mut cmd = Command::new(bwrap_binary);
    cmd.args([
        "--tmpfs",
        "/",
        "--ro-bind",
        "/usr",
        "/usr",
        "--symlink",
        "usr/lib",
        "/lib",
        "--symlink",
        "usr/lib64",
        "/lib64",
        "--symlink",
        "usr/bin",
        "/bin",
        "--dev",
        "/dev",
        "--proc",
        "/proc",
        "--tmpfs",
        "/tmp",
        "--tmpfs",
        &home,
    ]);
    if mise_dir.exists() {
        cmd.arg("--ro-bind").arg(&mise_dir).arg(&mise_dir);
    }
    cmd.arg("--ro-bind")
        .arg(workspace_dir)
        .arg("/workspace")
        .arg("--bind")
        .arg(target_dir)
        .arg("/workspace/target")
        .args(["--chdir", "/workspace", "--unshare-all", "--clearenv"])
        .args(["--setenv", "PATH", &path_env])
        .args(["--setenv", "HOME", "/tmp"]);

    for var in ["CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN"] {
        if let Ok(val) = env::var(var) {
            cmd.args(["--setenv", var, &val]);
        }
    }
    cmd.arg("--").args(inner_cmd);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| EngineError::SandboxFailure(format!("spawn {bwrap_binary}: {e}")))?;

    match child
        .wait_timeout(timeout)
        .map_err(|e| EngineError::SandboxFailure(format!("wait {bwrap_binary}: {e}")))?
    {
        Some(status) => {
            let mut combined = String::new();
            if let Some(mut out) = child.stdout.take() {
                let _ = out.read_to_string(&mut combined);
            }
            if let Some(mut err) = child.stderr.take() {
                let _ = err.read_to_string(&mut combined);
            }
            Ok(BwrapOutcome::Exited(status.code().unwrap_or(1), combined))
        }
        None => {
            let _ = child.kill();
            let _ = child.wait();
            Ok(BwrapOutcome::TimedOut)
        }
    }
}

fn resolve_target_dir(module_dir: &Path, slot_dir: &Path) -> Result<PathBuf, EngineError> {
    let seed = module_dir.join("target");
    if seed.exists() {
        return Ok(seed);
    }
    let fallback = slot_dir.join("target");
    fs::create_dir_all(&fallback)
        .map_err(|e| EngineError::SandboxFailure(format!("mkdir target: {e}")))?;
    Ok(fallback)
}

fn copy_module_tree(src: &Path, dst: &Path) -> Result<(), EngineError> {
    for entry in fs::read_dir(src)
        .map_err(|e| EngineError::SandboxFailure(format!("read_dir {}: {e}", src.display())))?
    {
        let entry = entry.map_err(|e| EngineError::SandboxFailure(format!("dir entry: {e}")))?;
        let name = entry.file_name();
        if name == "target" || name == ".git" {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&name);
        if src_path.is_dir() {
            fs::create_dir_all(&dst_path)
                .map_err(|e| EngineError::SandboxFailure(format!("mkdir: {e}")))?;
            copy_module_tree(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)
                .map_err(|e| EngineError::SandboxFailure(format!("copy file: {e}")))?;
        }
    }
    Ok(())
}

fn truncate_output(text: &str) -> String {
    const MAX_CHARS: usize = 4_000;
    let trimmed = text.trim();
    if trimmed.chars().count() <= MAX_CHARS {
        trimmed.to_string()
    } else {
        trimmed.chars().take(MAX_CHARS).collect()
    }
}
