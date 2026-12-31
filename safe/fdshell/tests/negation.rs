//! `!` pipeline negation (POSIX #1.1, task #96): a leading `!` inverts the
//! whole statement's exit status — zero becomes one, anything else becomes
//! zero — composes with `&&`/`||`, and leaves `PIPESTATUS` raw.
//!
//! Every row was measured against bash 5.3.20 on this host (2026-12-31)
//! with stdin `/dev/null`. One shape is a documented divergence family,
//! not a negation one: `! exit n` exits with `n` unnegated, because the
//! wrapper never sees a return from `exit`.

#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// Run `script` with cwd `dir`; stdout, stderr and the exit code come back.
fn run_in(dir: &Path, script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .current_dir(dir)
        .args(["-c", script])
        .stdin(std::process::Stdio::null())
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

fn run(script: &str) -> (String, String, i32) {
    run_in(Path::new("."), script)
}

/// Assert stdout and the exit code of every row, with the script in the
/// failure message (stderr is named in the message, not asserted).
fn assert_rows(rows: &[(&str, &str, i32)]) {
    for (script, stdout, rc) in rows {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            (*stdout, *rc),
            "{script}: stderr={err:?}"
        );
    }
}

#[test]
fn bang_inverts_a_simple_status() {
    assert_rows(&[
        ("! true; echo $?", "1\n", 0),
        ("! false; echo $?", "0\n", 0),
        ("! ! true; echo $?", "0\n", 0),
        ("! ! ! false; echo $?", "0\n", 0),
        ("!; echo $?", "1\n", 0),
    ]);
}

#[test]
fn bang_composes_with_and_or_lists() {
    assert_rows(&[
        ("! false && echo ok", "ok\n", 0),
        // The list's status is the negated one: `&&` skips, rc 1.
        ("! true && echo ok", "", 1),
        ("! true || echo ok", "ok\n", 0),
        ("! false || echo ok", "", 0),
        ("! ls /nonexistent && echo ok", "ok\n", 0),
        ("! ls /nonexistent || echo ok", "", 0),
    ]);
}

#[test]
fn bang_negates_a_whole_pipeline_by_its_last_stage() {
    assert_rows(&[
        ("! false | true; echo $? ${PIPESTATUS[*]}", "1 1 0\n", 0),
        ("! true | false; echo $? ${PIPESTATUS[*]}", "0 0 1\n", 0),
        ("! true; echo $? ${PIPESTATUS[*]}", "1 0\n", 0),
        ("! false; echo $? ${PIPESTATUS[*]}", "0 1\n", 0),
    ]);
}

#[test]
fn bang_wraps_test_and_arith_commands() {
    assert_rows(&[
        ("! [[ a == a ]]; echo $?", "1\n", 0),
        ("! [[ a == b ]]; echo $?", "0\n", 0),
        ("! ((1)); echo $?", "1\n", 0),
        ("! ((0)); echo $?", "0\n", 0),
    ]);
}

#[test]
fn bang_wraps_keyword_blocks() {
    assert_rows(&[
        ("! { true; }; echo $?", "1\n", 0),
        ("! { false; }; echo $?", "0\n", 0),
        ("! (false); echo $?", "0\n", 0),
        ("! (true); echo $?", "1\n", 0),
        ("! (false; true); echo $?", "1\n", 0),
        ("! (true; false); echo $?", "0\n", 0),
        ("! if true; then false; fi; echo $?", "0\n", 0),
        ("! if true; then true; fi; echo $?", "1\n", 0),
        ("! while false; do :; done; echo $?", "1\n", 0),
        ("! for i in 1; do false; done; echo $?", "0\n", 0),
        ("! case x in x) false;; esac; echo $?", "0\n", 0),
    ]);
}

#[test]
fn bang_wraps_assignments_and_time() {
    assert_rows(&[("! x=1; echo $? $x", "1 1\n", 0)]);
    // `time` reports on stderr; assert stdout + rc only.
    let (out, _err, code) = run("! time false; echo $?");
    assert_eq!((out.as_str(), code), ("0\n", 0));
    let (out, _err, code) = run("time ! false; echo $?");
    assert_eq!((out.as_str(), code), ("0\n", 0));
}

#[test]
fn bang_wraps_unset_and_heredoc() {
    assert_rows(&[("! unset foo; echo $?", "1\n", 0)]);
    assert_rows(&[("! cat <<EOF\nhello\nEOF\necho $?", "hello\n1\n", 0)]);
}

#[test]
fn bang_after_a_pipe_is_a_parse_error() {
    // bash: syntax error (rc 2); fdshell answers its parse-error rc 1.
    let (out, err, code) = run("true | ! false");
    assert_eq!((out.as_str(), code), ("", 1));
    assert!(err.contains("'!'"), "stderr={err:?}");
}

#[test]
fn bang_propagates_an_inner_error_untouched() {
    // The inner `Err` (a stray `break`) is not inverted into a status: it
    // reports exactly as the unnegated form does and the script continues.
    let (out, err, code) = run("! break; echo after");
    assert_eq!((out.as_str(), code), ("after\n", 0));
    assert!(
        err.contains("'break' is not inside a loop"),
        "stderr={err:?}"
    );
}

#[test]
fn bang_does_not_negate_exit() {
    // `exit` terminates the shell with its own code, negated or not.
    let (out, _err, code) = run("! exit 3; echo after");
    assert_eq!((out.as_str(), code), ("", 3));
}

#[test]
fn bang_inverts_a_failed_builtin_like_bash() {
    // A failed `cd` reports its error and records status 1 (an `Ok`
    // result, not an `Err`), so the negation inverts it to 0 exactly as
    // bash does, and the script continues.
    let (out, err, code) = run("! cd /nonexistent; echo $?");
    assert_eq!((out.as_str(), code), ("0\n", 0));
    assert!(err.contains("cd failed"), "stderr={err:?}");
    let (out, _err, code) = run("cd /nonexistent; echo $?");
    assert_eq!((out.as_str(), code), ("1\n", 0));
}
