#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> std::process::Output {
    Command::new(BIN).args(["-c", script]).output().unwrap()
}

/// A scratch `PATH` dir of executable files, so `timeout`'s folded target word is
/// looked up as a real file (bash runs `timeout 1 a\*` for a file named `a*`).
fn scratch_bin(names: &[&str]) -> Scratch {
    let guard = testutil::scratch("esc-timeout");
    for name in names {
        let path = guard.join(name);
        std::fs::write(&path, "#!/bin/sh\necho ran\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    guard
}

fn run_with_path(bin_dir: &std::path::Path, script: &str) -> (String, String, i32) {
    let path = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap());
    let output = Command::new(BIN)
        .env("PATH", path)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// `timeout 1 sleep 5` must time out: the child is killed and the command
/// exits 124 (matching coreutils `timeout`).
#[test]
fn timeout_times_out() {
    let out = run("timeout 1 sleep 5; builtin echo exit=$?");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(
        stdout.contains("exit=124"),
        "expected exit=124, stdout={stdout} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// `timeout 5 true` must succeed: the child finishes in time and the command
/// exits 0.
#[test]
fn timeout_success() {
    let out = run("timeout 5 true; builtin echo exit=$?");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(
        stdout.contains("exit=0"),
        "expected exit=0, stdout={stdout} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// A child that ignores SIGTERM must still be killed: after the grace period
/// the shell force-SIGKILLs it and the command exits 124.
#[test]
fn timeout_force_kills_sigterm_ignoring_child() {
    // `sh` traps (ignores) SIGTERM, then execs `sleep`, which inherits the
    // ignored disposition. The deadline SIGTERM therefore has no effect and
    // only the grace-period SIGKILL can end the child.
    let out = run("timeout 1 sh -c \"trap \\\"\\\" TERM; exec sleep 30\"; builtin echo exit=$?");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(
        stdout.contains("exit=124"),
        "expected exit=124, stdout={stdout} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// `timeout 5 builtin false` must return the child's exit code (1), not 124.
#[test]
fn timeout_returns_child_exit_code() {
    let out = run("timeout 5 builtin false; builtin echo exit=$?");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(
        stdout.contains("exit=1"),
        "expected exit=1, stdout={stdout} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// `timeout` with no seconds is a clean error (exit 1). The print is the
/// dispatch boundary's `builtin failed` frame with the actionable message as its
/// source — the accepted shape of the `timeout` family (task #526, LESSONS
/// "`.change_context()` with same-message variants causes duplicate Display
/// output"); the rc alone cannot tell these paths apart, every one exits 1.
#[test]
fn timeout_missing_seconds_errors() {
    let out = run("timeout");
    assert_eq!(out.status.code(), Some(1));
    let err = str::from_utf8(&out.stderr).unwrap();
    assert!(err.contains("timeout"), "stderr={err}");
    assert!(err.contains("builtin failed"), "stderr={err}");
    assert!(err.contains("missing seconds argument"), "stderr={err}");
}

/// `timeout 5` with no command is a clean error (exit 1); the actionable message
/// survives under the dispatch boundary's `builtin failed` headline.
#[test]
fn timeout_missing_command_errors() {
    let out = run("timeout 5");
    assert_eq!(out.status.code(), Some(1));
    let err = str::from_utf8(&out.stderr).unwrap();
    assert!(err.contains("timeout"), "stderr={err}");
    assert!(err.contains("builtin failed"), "stderr={err}");
    assert!(err.contains("missing command argument"), "stderr={err}");
}

/// `timeout abc true` with a bad seconds value is a clean error (exit 1); the
/// actionable message survives under the dispatch boundary's `builtin failed`
/// headline.
#[test]
fn timeout_bad_seconds_errors() {
    let out = run("timeout abc true");
    assert_eq!(out.status.code(), Some(1));
    let err = str::from_utf8(&out.stderr).unwrap();
    assert!(err.contains("builtin failed"), "stderr={err}");
    assert!(err.contains("'abc' is not a seconds value"), "stderr={err}");
    assert!(err.contains("seconds"), "stderr={err}");
}

/// `builtin timeout 1 ls` answers with the message **twice** — once as the
/// source of the dispatch boundary's `builtin failed` frame, once as its own
/// caret-framed print. The count is the pin: the duplicate is the accepted
/// shape of a split error type bridged by one `.change_context()` at the
/// dispatch boundary (task #526, LESSONS "`.change_context()` with
/// same-message variants causes duplicate Display output"), so collapsing the
/// chain must fail here.
#[test]
fn builtin_prefix_on_timeout_prints_the_message_twice() {
    let out = run("builtin timeout 1 ls");
    assert_eq!(out.status.code(), Some(1));
    let err = str::from_utf8(&out.stderr).unwrap();
    assert_eq!(
        err.matches("prefix is not supported").count(),
        2,
        "stderr={err}"
    );
}

/// POSIX #4.1: `timeout`'s target word is word 0 of the command it launches, so
/// the word-0 expansion pass folds its escape pairs before the lookup (task
/// #268) — bash folds word 0 at tokenization, and `timeout 1 e\cho hi` runs
/// `echo` while `timeout 1 a\*` runs the file literally named `a*`. The seconds
/// argument and the trailing args (which go through substitution) are unaffected.
#[test]
fn timeout_folds_the_target_command_word() {
    let bin = scratch_bin(&["a*"]);
    let (out, err, code) = run_with_path(&bin, "timeout 1 e\\cho hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    let (out, err, code) = run_with_path(&bin, "timeout 1 a\\*");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "ran\n");
    // The target's own args are substituted, so their pairs fold as usual.
    let (out, err, code) = run_with_path(&bin, "timeout 1 e\\cho a\\* b");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a* b\n");
    // A quoted target word keeps its pair, so the literal name is looked up.
    let (_out, err, code) = run_with_path(&bin, "timeout 1 \"e\\cho\" hi");
    assert_eq!(code, 1, "the quoted pair is not folded, stderr={err:?}");
    assert!(err.contains("e\\cho"), "stderr={err:?}");
}

/// A bad `timeout` option is a runtime report, not a parse error (task #809):
/// the `builtin failed` frame converts — the command's status is 1, the next
/// statement runs, and the run ends rc 0, as bash 5.3.20 measures it (its own
/// rc is 2 for the usage error; the conversion rule owns fdshell's 1).
#[test]
fn timeout_bad_option_converts_and_continues() {
    let out = run("timeout -Z; echo rc=$?; echo after");
    assert_eq!(out.status.code(), Some(0));
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(stdout.contains("rc=1"), "stdout={stdout}");
    assert!(stdout.contains("after"), "stdout={stdout}");
    let err = str::from_utf8(&out.stderr).unwrap();
    assert!(err.contains("builtin failed"), "stderr={err}");
    assert!(err.contains("'-Z' is not a seconds value"), "stderr={err}");
}

/// `timeout` is not a special builtin, so its report converts under
/// `set -o posix` too (task #809): only the `SPECIAL` gate keeps the abort.
#[test]
fn timeout_bad_option_converts_under_posix() {
    let out = run("set -o posix; timeout -Z; echo after");
    assert_eq!(out.status.code(), Some(0));
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(stdout.contains("after"), "stdout={stdout}");
    let err = str::from_utf8(&out.stderr).unwrap();
    assert!(err.contains("'-Z' is not a seconds value"), "stderr={err}");
}

/// The conversion lands in the status channel, so `set -e` exits on it exactly
/// as it does on the sibling `hash -Z` (measured, task #809).
#[test]
fn timeout_bad_option_exits_under_errexit() {
    let out = run("set -e; timeout -Z; echo after");
    assert_eq!(out.status.code(), Some(1));
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(!stdout.contains("after"), "stdout={stdout}");
}
