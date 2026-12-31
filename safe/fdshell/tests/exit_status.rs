#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// `exit` takes its argument modulo 256, as bash does: `exit 256` exits 0,
/// `exit 999` exits 231, `exit -1` exits 255. Before the fix, any argument
/// outside `0..=255` was rejected and the shell carried on to the next
/// statement.
#[test]
fn exit_argument_wraps_modulo_256() {
    for (script, want_code) in [
        ("exit 256; echo never", 0),
        ("exit 257; echo never", 1),
        ("exit 512; echo never", 0),
        ("exit 999; echo never", 231),
        ("exit -1; echo never", 255),
        ("exit -256; echo never", 0),
        ("exit -257; echo never", 255),
    ] {
        let (out, code) = run(script);
        assert_eq!((out.as_str(), code), ("", want_code), "{script}");
    }
}

/// The in-range control: `exit 255` still exits 255.
#[test]
fn exit_in_range_is_unchanged() {
    let (out, code) = run("exit 255; echo never");
    assert_eq!((out.as_str(), code), ("", 255));
}

/// `return` wraps the same way: the status becomes `$?` after the call, so
/// `return 999` answers `rc=231` where fdshell printed `rc=999` before.
#[test]
fn return_argument_wraps_modulo_256() {
    for (script, want) in [
        ("f(){ return 256; }; f; echo rc=$?", "rc=0\n"),
        ("f(){ return 257; }; f; echo rc=$?", "rc=1\n"),
        ("f(){ return 999; }; f; echo rc=$?", "rc=231\n"),
        ("f(){ return -1; }; f; echo rc=$?", "rc=255\n"),
        ("f(){ return -257; }; f; echo rc=$?", "rc=255\n"),
    ] {
        let (out, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}");
    }
}
