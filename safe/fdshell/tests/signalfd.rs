#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::str;
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// `signalfd %s USR1` creates an fd var that becomes readable when SIGUSR1 is
/// delivered to the shell. The script prints `ready` after creating the
/// signalfd, then waits for it to become readable.
#[test]
fn signalfd_catches_delivered_signal() {
    let script = "signalfd %s USR1; builtin echo ready; \
                  wait readable %s) builtin echo caught ;; done; unset %s";
    let mut child = Command::new(BIN)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let stdout = child.stdout.take().unwrap();
    let mut lines = BufReader::new(stdout).lines();

    // Wait for the signalfd to be created.
    let first = lines.next().unwrap().unwrap();
    assert_eq!(first, "ready", "first line must be the ready marker");

    // Deliver SIGUSR1 to the shell; the signalfd must catch it.
    let status = sys::signal::kill(sys::Pid::from_raw(pid as i32), sys::signalfd::SIGUSR1);
    assert!(status.is_ok(), "failed to send SIGUSR1: {status:?}");

    let second = lines.next().unwrap().unwrap();
    assert_eq!(
        second, "caught",
        "the signalfd must become readable on SIGUSR1"
    );

    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stderr={:?}",
        str::from_utf8(&output.stderr)
    );
}

/// Task #632 (measured 2026-12-15: rc 0 — the raw word answers
/// `'$v' is not a signal`): the signal name expands before the grammar reads it,
/// and the `%` arm stays off, so `%s` is still the fd variable the command binds.
#[test]
fn the_signal_name_expands_before_the_grammar_reads_it() {
    let output = Command::new(BIN)
        .args(["-c", "v=USR1; signalfd %s $v; echo rc=$?; unset %s"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let err = str::from_utf8(&output.stderr).unwrap();
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap(),
        "rc=0\n",
        "the signalfd is created: stderr={err}"
    );
}

/// Task #782: `signalfd` traces the expanded field list — the signal name
/// the handler consumed — not the `$v` as written.
#[test]
fn signalfd_traces_the_expanded_signal_name() {
    let output = Command::new(BIN)
        .args(["-c", "v=USR1; set -x; signalfd %s $v; echo rc=$?; unset %s"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap(),
        "rc=0\n",
        "stderr={:?}",
        str::from_utf8(&output.stderr).unwrap()
    );
    let err = str::from_utf8(&output.stderr).unwrap();
    assert!(err.contains("+ signalfd %s USR1"), "stderr={err}");
    assert!(!err.contains("signalfd %s $v"), "stderr={err}");
}

/// `signalfd` with no signals is a clean error (exit 1).
#[test]
fn signalfd_no_signals_errors() {
    let output = Command::new(BIN)
        .args(["-c", "signalfd %s"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let err = str::from_utf8(&output.stderr).unwrap();
    assert!(err.contains("signalfd"), "stderr={err}");
}

/// `signalfd` with an unknown signal is a clean error (exit 1).
#[test]
fn signalfd_bad_signal_errors() {
    let output = Command::new(BIN)
        .args(["-c", "signalfd %s FOO"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let err = str::from_utf8(&output.stderr).unwrap();
    assert!(err.contains("not a signal"), "stderr={err}");
}

/// A non-UTF-8 byte inside a user word is the user's own input, so at the
/// argument-parsing entry point it must name the bad argument (exit 1) and never
/// be reported as an internal state (LESSONS, "A NUL byte is reachable only at
/// the entry points that ingest outside bytes"). The byte is written into a
/// script file: a `-c` shell escape measures a different word path.
#[test]
fn signalfd_non_utf8_flag_value_names_the_argument() {
    let dir = scratch("signalfd-utf8");
    let path = dir.join("sig.sh");
    std::fs::write(&path, b"signalfd %s USR1 --flags 0x\xff\n").unwrap();

    let output = Command::new(BIN)
        .arg(path.to_str().unwrap())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();

    let err = str::from_utf8(&output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "stderr={err}");
    assert!(err.contains("not a valid flag"), "stderr={err}");
    assert!(err.contains("0x"), "stderr={err}");
    assert!(!err.contains("impossible"), "stderr={err}");
    assert!(!err.contains("should never occur"), "stderr={err}");
}
