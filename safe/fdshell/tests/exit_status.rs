#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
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
        let (out, _err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", want_code), "{script}");
    }
}

/// The in-range control: `exit 255` still exits 255.
#[test]
fn exit_in_range_is_unchanged() {
    let (out, _err, code) = run("exit 255; echo never");
    assert_eq!((out.as_str(), code), ("", 255));
}

/// Task #926 (bash 5.3.20 measured): `exit` with extra words answers
/// `exit: too many arguments` at rc 1 and does not exit. fdshell's
/// special-builtin conversion (task #631) carries the run on with `$?`=1,
/// the same shape as the single-word `exit abc` error — the message and rc
/// match bash; only the continuation is fdshell's.
#[test]
fn exit_with_extra_words_is_too_many_arguments() {
    for script in ["exit 3 extra", "exit 3 4"] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(
            err.contains("exit: too many arguments"),
            "{script}: stderr={err:?}"
        );
    }
    let (out, err, code) = run(r#"exit 3 extra; echo "rc=$?""#);
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err:?}");
    assert!(err.contains("exit: too many arguments"), "stderr={err:?}");
}

/// The numeric form is judged before the arity (bash 5.3.20 measured:
/// `exit abc extra` answers the numeric complaint), so a bad first word
/// keeps the `invalid exit code` report even behind an extra word.
#[test]
fn exit_numeric_error_precedes_the_arity_error() {
    let (out, err, code) = run(r#"exit abc extra; echo "rc=$?""#);
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err:?}");
    assert!(err.contains("invalid exit code"), "stderr={err:?}");
    assert!(!err.contains("too many arguments"), "stderr={err:?}");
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
        let (out, _err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}");
    }
}
