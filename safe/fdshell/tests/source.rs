#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;
use testutil::{Scratch, scratch};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// A script file **inside** a guarded scratch dir: the dir's `Drop` owns the
/// file on every path, panic included, so the file cannot outlive the test
/// (LESSONS: "pid + counter is collision-free only if").
struct TempScript {
    path: std::path::PathBuf,
    _dir: Scratch,
}

impl TempScript {
    fn new(name: &str, content: &str) -> Self {
        let dir = scratch(&format!("it-source-{name}"));
        let path = dir.join(format!("{name}.sh"));
        std::fs::write(&path, content).unwrap();
        Self { path, _dir: dir }
    }
}

impl std::fmt::Display for TempScript {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.path.display())
    }
}

#[test]
fn source_runs_file_in_current_shell() {
    let script = TempScript::new("vars", "A=hello\necho got-$A\n");
    let output = Command::new(BIN)
        .args(["-c", &format!("source {script}; echo after-$A")])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    let stdout = str::from_utf8(&output.stdout).unwrap();
    assert_eq!(
        stdout.lines().collect::<Vec<_>>().join("|"),
        "got-hello|after-hello",
        "stdout={stdout:?} stderr={:?}",
        str::from_utf8(&output.stderr).unwrap()
    );
}

#[test]
fn dot_command_sources_file() {
    let script = TempScript::new("dot", "B=world\n");
    let output = Command::new(BIN)
        .args(["-c", &format!(". {script}; echo $B")])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    let stdout = str::from_utf8(&output.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        "world",
        "stderr={:?}",
        str::from_utf8(&output.stderr).unwrap()
    );
}

#[test]
fn source_missing_file_fails() {
    let output = Command::new(BIN)
        .args(["-c", "source /nonexistent-source-it-xxxxxxxx"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "missing file must fail the script"
    );
    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert!(stderr.contains("failed to open file"), "stderr={stderr}");
}

#[test]
fn source_no_argument_fails() {
    let output = Command::new(BIN)
        .args(["-c", "source"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert!(!output.status.success(), "source without a file must fail");
    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert!(stderr.contains("missing file argument"), "stderr={stderr}");
}

/// Sourcing an unbounded file (`/dev/zero`) must hit the size cap with a
/// clean, actionable error instead of allocating until OOM.
#[test]
fn source_unbounded_file_is_capped() {
    let output = Command::new(BIN)
        .args(["-c", "source /dev/zero"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();

    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert!(
        stderr.contains("source: file exceeds the size limit"),
        "expected the source size-limit error, exit={:?} stderr={stderr}",
        output.status.code(),
    );
    assert!(!output.status.success());
}
