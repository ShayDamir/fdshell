#![allow(clippy::unwrap_used)]

mod common;

use std::io::Write as _;
use std::process::{Command, Stdio};
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// Runs the script with `input` piped into the child's stdin and the streams
/// captured separately: the menu and the `PS3` prompt land on stderr, the
/// body and the EOF newline on stdout, so the pin is on both.
fn run_in(dir: &std::path::Path, script: &str, input: &str) -> (String, String, i32) {
    let mut child = Command::new(BIN)
        .current_dir(dir)
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    (
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
        out.status.code().unwrap_or(-1),
    )
}

fn run(script: &str, input: &str) -> (String, String, i32) {
    let dir = scratch("select");
    run_in(&dir, script, input)
}

/// A valid choice runs the body with the variable bound and `REPLY` holding
/// the raw line; the menu prints once and the next iteration prints only
/// the prompt (bash's `KSH_COMPATIBLE_SELECT` rule).
#[test]
fn valid_choice_runs_the_body_and_the_menu_shows_once() {
    let (out, err, code) = run(
        r#"select x in a b; do echo "BODY x=$x REPLY=$REPLY"; done; echo "after x=$x REPLY=[$REPLY] rc=$?""#,
        "1\n",
    );
    assert_eq!(out, "BODY x=a REPLY=1\n\nafter x=a REPLY=[] rc=1\n");
    assert_eq!(err, "1) a\n2) b\n#? #? ");
    assert_eq!(code, 0);
}

/// Two iterations: the menu is printed on the first only, the prompt on both,
/// and EOF ends the loop at status 1.
#[test]
fn two_iterations_then_eof() {
    let (out, err, code) = run(
        r#"select x in a b; do echo "BODY x=$x"; done; echo "rc=$?""#,
        "1\n2\n",
    );
    assert_eq!(out, "BODY x=a\nBODY x=b\n\nrc=1\n");
    assert_eq!(err, "1) a\n2) b\n#? #? #? ");
    assert_eq!(code, 0);
}

/// An empty line clears `REPLY`, leaves the variable untouched, runs no
/// body, and redisplays the menu.
#[test]
fn empty_line_redisplays_the_menu() {
    let (out, err, code) = run(
        r#"x=orig; select x in a b; do echo "BODY x=$x"; done; echo "after x=$x REPLY=[$REPLY] rc=$?""#,
        "\n",
    );
    assert_eq!(out, "\nafter x=orig REPLY=[] rc=1\n");
    assert_eq!(err, "1) a\n2) b\n#? 1) a\n2) b\n#? ");
    assert_eq!(code, 0);
}

/// A body that clears `REPLY` makes the menu reappear on the next iteration.
#[test]
fn body_clearing_reply_redisplays_the_menu() {
    let (out, err, code) = run(
        r#"select x in a b; do echo "BODY x=$x"; REPLY=; done"#,
        "1\n2\n",
    );
    assert_eq!(out, "BODY x=a\nBODY x=b\n\n");
    assert_eq!(err, "1) a\n2) b\n#? 1) a\n2) b\n#? 1) a\n2) b\n#? ");
    assert_eq!(code, 1);
}

/// A whitespace-only line is a non-empty line: the body runs with the
/// variable cleared and `REPLY` holding the raw spaces.
#[test]
fn whitespace_only_line_runs_the_body_with_empty_variable() {
    let (out, _err, code) = run(
        r#"select x in a b; do echo "BODY x=[$x] REPLY=[$REPLY]"; done; echo "after rc=$?""#,
        "  \n",
    );
    assert_eq!(out, "BODY x=[] REPLY=[  ]\n\nafter rc=1\n");
    assert_eq!(code, 0);
}

/// Numbers follow bash's `valid_number`: padding, signs and leading zeros
/// are fine; `0`, negatives, floats and out-of-range numbers select the
/// empty string (the body still runs).
#[test]
fn choice_numbers_follow_valid_number() {
    for (input, want) in [
        (" 01 \n", "BODY x=[a] REPLY=[ 01 ]\n"),
        ("+2\n", "BODY x=[b] REPLY=[+2]\n"),
        ("0\n", "BODY x=[] REPLY=[0]\n"),
        ("-1\n", "BODY x=[] REPLY=[-1]\n"),
        ("2.0\n", "BODY x=[] REPLY=[2.0]\n"),
        ("3\n", "BODY x=[] REPLY=[3]\n"),
        (
            "99999999999999999999999\n",
            "BODY x=[] REPLY=[99999999999999999999999]\n",
        ),
        ("1 2\n", "BODY x=[] REPLY=[1 2]\n"),
    ] {
        let (out, _err, code) = run(
            r#"select x in a b; do echo "BODY x=[$x] REPLY=[$REPLY]"; done; echo "after rc=$?""#,
            input,
        );
        assert_eq!(out, format!("{want}\nafter rc=1\n"), "input={input:?}");
        assert_eq!(code, 0);
    }
}

/// A partial line at EOF binds `REPLY` from the bytes read, leaves the
/// variable untouched, prints the newline and ends the loop at status 1.
#[test]
fn partial_line_at_eof_binds_reply_only() {
    let (out, err, code) = run(
        r#"select x in a b; do echo BODY; done; echo "after x=[$x] REPLY=[$REPLY] rc=$?""#,
        "1",
    );
    assert_eq!(out, "\nafter x=[] REPLY=[1] rc=1\n");
    assert_eq!(err, "1) a\n2) b\n#? ");
    assert_eq!(code, 0);
}

/// Immediate EOF clears `REPLY` to the empty value (preset here, so the pin
/// distinguishes clearing from leaving it unset) and leaves `x` untouched.
#[test]
fn immediate_eof_clears_reply() {
    let (out, err, code) = run(
        r#"REPLY=preset; select x in a b; do echo BODY; done; echo "after x=[$x] REPLY=[$REPLY] rc=$?""#,
        "",
    );
    assert_eq!(out, "\nafter x=[] REPLY=[] rc=1\n");
    assert_eq!(err, "1) a\n2) b\n#? ");
    assert_eq!(code, 0);
}

/// An empty list runs nothing, prints nothing and reports status 0.
#[test]
fn empty_list_runs_nothing() {
    let (out, err, code) = run("select x in; do echo BODY; done; echo rc=$?", "");
    assert_eq!(out, "rc=0\n");
    assert_eq!(err, "");
    assert_eq!(code, 0);
}

/// A clause without `in` takes the positional parameters, verbatim.
#[test]
fn clause_without_in_reads_positional_parameters() {
    let (out, err, code) = run(
        r#"set -- a b; select x; do echo "BODY x=$x"; break; done"#,
        "2\n",
    );
    assert_eq!(out, "BODY x=b\n");
    assert_eq!(err, "1) a\n2) b\n#? ");
    assert_eq!(code, 0);
}

/// No positionals means an empty list: nothing runs, status 0.
#[test]
fn clause_without_in_and_no_positionals() {
    let (out, err, code) = run("set --; select x; do echo BODY; done; echo rc=$?", "");
    assert_eq!(out, "rc=0\n");
    assert_eq!(err, "");
    assert_eq!(code, 0);
}

/// The word list expands once, before the first prompt: the substitution's
/// increment lands in its subshell (as in bash), so the first word is `1`.
#[test]
fn word_list_expands_once() {
    let (out, _err, code) = run(
        r#"n=0; select x in $(echo $((n+=1)) a) b; do echo "BODY x=$x"; break; done; echo "n=$n""#,
        "1\n",
    );
    assert_eq!(out, "BODY x=1\nn=0\n");
    assert_eq!(code, 0);
}

/// `break` and `continue` behave as in `for`, through the nesting cap.
#[test]
fn break_and_continue() {
    let (out, _err, code) = run(
        r#"select x in a b c; do echo "BODY x=$x"; break; done; echo after"#,
        "3\n",
    );
    assert_eq!(out, "BODY x=c\nafter\n");
    assert_eq!(code, 0);

    let (out, _err, code) = run(
        r#"select x in a b; do echo "BODY x=$x"; continue; done"#,
        "1\n2\n",
    );
    assert_eq!(out, "BODY x=a\nBODY x=b\n\n");
    assert_eq!(code, 1);
}

/// A nested select, and a `break 2` through one: the level is owned.
#[test]
fn nested_select_and_break_two() {
    let (out, _err, code) = run(
        r#"select x in a b; do select y in p q; do echo "x=$x y=$y"; break; done; break; done"#,
        "1\n1\n",
    );
    assert_eq!(out, "x=a y=p\n");
    assert_eq!(code, 0);

    let (out, _err, code) = run(
        r#"for i in 1 2; do select x in a b; do echo "i=$i x=$x"; break 2; done; done; echo after"#,
        "1\n",
    );
    assert_eq!(out, "i=1 x=a\nafter\n");
    assert_eq!(code, 0);
}

/// A readonly variable refuses the bind, reports, and aborts the loop
/// with no body and no newline.
#[test]
fn readonly_variable_aborts_the_loop() {
    let (out, err, code) = run(
        r#"readonly x=orig; select x in a b; do echo BODY; done; echo "after x=$x REPLY=$REPLY rc=$?""#,
        "1\n",
    );
    assert_eq!(out, "after x=orig REPLY=1 rc=1\n");
    assert!(err.contains("x: readonly variable"), "stderr: {err}");
    assert_eq!(code, 0);
}

/// A readonly `REPLY` refuses first and rides the read-failure path: a
/// newline on stdout and the loop ends at status 1.
#[test]
fn readonly_reply_aborts_with_the_read_newline() {
    let (out, err, code) = run(
        r#"readonly REPLY=orig; select x in a b; do echo BODY; done; echo "after x=[$x] REPLY=$REPLY rc=$?""#,
        "1\n",
    );
    assert_eq!(out, "\nafter x=[] REPLY=orig rc=1\n");
    assert!(err.contains("REPLY: readonly variable"), "stderr: {err}");
    assert_eq!(code, 0);
}

/// `PS3` is read fresh each iteration and printed verbatim.
#[test]
fn ps3_is_read_fresh_each_iteration() {
    let (out, err, code) = run(
        r#"PS3=""; select x in a b; do echo "BODY x=$x"; PS3=">> "; done"#,
        "1\n2\n",
    );
    assert_eq!(out, "BODY x=a\nBODY x=b\n\n");
    assert_eq!(err, "1) a\n2) b\n>> >> ");
    assert_eq!(code, 1);
}

/// The menu layout follows bash's column rule at `COLUMNS=40`: 30 items
/// in 4 columns of 8 rows, byte-for-byte.
#[test]
fn menu_columns_at_columns_40() {
    let items = (1..=30)
        .map(|k| format!("i{k}"))
        .collect::<Vec<_>>()
        .join(" ");
    let (out, err, code) = run(
        &format!(r#"COLUMNS=40; select x in {items}; do echo "BODY x=$x"; break; done"#),
        "1\n",
    );
    assert_eq!(out, "BODY x=i1\n");
    assert_eq!(
        err,
        "1) i1\t  9) i9\t  17) i17  25) i25\n2) i2\t 10) i10  18) i18  26) i26\n3) i3\t 11) i11  19) i19  27) i27\n4) i4\t 12) i12  20) i20  28) i28\n5) i5\t 13) i13  21) i21  29) i29\n6) i6\t 14) i14  22) i22  30) i30\n7) i7\t 15) i15  23) i23\n8) i8\t 16) i16  24) i24\n#? "
    );
    assert_eq!(code, 0);
}

/// The redirections after `done` open before the word list expands and
/// catch the body and the EOF newline.
#[test]
fn done_redirections_catch_the_body() {
    let dir = scratch("select-redirect");
    let (out, err, code) = run_in(
        &dir,
        r#"select x in a b; do echo "x=$x"; done > out.txt"#,
        "1\n2\n",
    );
    assert_eq!(out, "");
    assert_eq!(err, "1) a\n2) b\n#? #? #? ");
    assert_eq!(code, 1);
    let written = std::fs::read_to_string(dir.join("out.txt")).unwrap();
    assert_eq!(written, "x=a\nx=b\n\n");
}

/// A failing `done` redirect opens before the word list expands: nothing
/// runs, the error is reported and the script continues at status 1.
#[test]
fn failing_done_redirect_runs_nothing() {
    let (out, err, code) = run(
        r#"select x in a; do echo BODY; done > /no/such/dir/out; echo "after rc=$?""#,
        "",
    );
    assert_eq!(out, "after rc=1\n");
    assert!(!err.is_empty(), "stderr: {err}");
    assert_eq!(code, 0);
}

/// A select as a pipeline stage reads its input from the pipe.
#[test]
fn pipeline_stage_reads_from_the_pipe() {
    let (out, err, code) = run(
        r#"printf '1\n' | select x in a b; do echo "x=$x"; break; done"#,
        "",
    );
    assert_eq!(out, "x=a\n");
    assert_eq!(err, "1) a\n2) b\n#? ");
    assert_eq!(code, 0);
}

/// A `select` as a background job reads from `/dev/null` (task #919): with
/// job control off the async child's stdin is `/dev/null`, so the loop sees
/// EOF immediately and prints only its EOF newline, as bash 5.3.20 does
/// (measured 2026-12-31). The house-wide rule is pinned in `tests/async.rs`.
#[test]
fn background_select_reads_dev_null_eof() {
    let (out, _err, code) = run(
        r#"select x in a b; do echo "x=$x"; break; done & wait; echo done"#,
        "1\n",
    );
    assert_eq!(out, "\ndone\n");
    assert_eq!(code, 0);
}

/// A read error (stdin is a directory: the open succeeds, the read answers
/// `EISDIR`) reports, prints the EOF-style newline on stdout, and ends the
/// loop at status 1 — the `Err(report)` arm of `body.rs`'s choice read.
#[test]
fn read_error_from_a_directory_stdin() {
    let dir = scratch("select-dir-stdin");
    let out = Command::new(BIN)
        .current_dir(&*dir)
        .args([
            "-c",
            r#"select x in a b; do echo BODY; done; echo "after rc=$?""#,
        ])
        .stdin(Stdio::from(std::fs::File::open(&*dir).unwrap()))
        .output()
        .unwrap();
    let (stdout, stderr, code) = (
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
        out.status.code().unwrap_or(-1),
    );
    assert_eq!(stdout, "\nafter rc=1\n");
    assert_eq!(code, 0);
    assert!(stderr.starts_with("1) a\n2) b\n#? "), "stderr: {stderr}");
    assert!(stderr.contains("read failed"), "stderr: {stderr}");
    assert!(stderr.contains("Is a directory"), "stderr: {stderr}");
}

/// A `read` after a `select` consumes the putback tail: the select's chunk
/// held both lines, so the leftover line must survive for the `read`
/// builtin, not be discarded with the select's read.
#[test]
fn following_read_consumes_the_putback_tail() {
    let (out, err, code) = run(
        r#"select x in a b; do echo "x=$x"; break; done; read after; echo "after=[$after] rc=$?""#,
        "1\nextra\n",
    );
    assert_eq!(out, "x=a\nafter=[extra] rc=0\n");
    assert_eq!(err, "1) a\n2) b\n#? ");
    assert_eq!(code, 0);
}

/// Input via `done < file` is read from the dup2'd fd 0, and the EOF
/// newline lands on stdout after the body.
#[test]
fn done_input_redirect_reads_the_file() {
    let dir = scratch("select-done-input");
    std::fs::write(dir.join("in.txt"), "2\n").unwrap();
    let (out, err, code) = run_in(
        &dir,
        r#"select x in a b; do echo "x=$x"; done < in.txt; echo "after rc=$?""#,
        "",
    );
    assert_eq!(out, "x=b\n\nafter rc=1\n");
    assert_eq!(err, "1) a\n2) b\n#? #? ");
    assert_eq!(code, 0);
}

/// The word list is expanded like `for`'s: a glob is sorted, and quoted
/// words stay single entries with their spaces intact.
#[test]
fn glob_and_quoted_word_lists() {
    let dir = scratch("select-glob");
    for name in ["aa", "ab", "ba"] {
        std::fs::write(dir.join(name), "").unwrap();
    }
    let (out, err, code) = run_in(
        &dir,
        r#"select x in a*; do echo "x=$x"; break; done"#,
        "1\n",
    );
    assert_eq!(out, "x=aa\n");
    assert_eq!(err, "1) aa\n2) ab\n#? ");
    assert_eq!(code, 0);

    let (out, _err, code) = run(
        r#"select x in "a b" 'c d' e; do echo "x=[$x]"; break; done"#,
        "2\n",
    );
    assert_eq!(out, "x=[c d]\n");
    assert_eq!(code, 0);
}

/// A `select` inside a function body runs and reads the caller's stdin.
#[test]
fn select_inside_a_function() {
    let (out, err, code) = run(
        r#"f() { select x in a b; do echo "x=$x"; break; done; }; f"#,
        "2\n",
    );
    assert_eq!(out, "x=b\n");
    assert_eq!(err, "1) a\n2) b\n#? ");
    assert_eq!(code, 0);
}

/// A heredoc in the body parses and runs: the body text past the closing
/// `done` is heredoc data, not block structure.
#[test]
fn heredoc_in_the_body() {
    let (out, err, code) = run(
        "select x in a b; do cat <<EOF; break; done\nhello\nEOF",
        "1\n",
    );
    assert_eq!(out, "hello\n");
    assert_eq!(err, "1) a\n2) b\n#? ");
    assert_eq!(code, 0);
}

/// A fatal word-list expansion fails before the first prompt: no menu, no
/// body, house status 1 (bash answers rc 127; the fatal-expansion rule is
/// shared with `for`, measured on `for` directly).
#[test]
fn expansion_failure_fails_before_the_first_prompt() {
    let (out, err, code) = run(
        r#"set -u; select x in $unsetvar; do echo BODY; done; echo after"#,
        "",
    );
    assert_eq!(out, "");
    assert!(err.contains("unbound variable"), "stderr: {err}");
    assert!(!err.contains("#? "), "stderr: {err}");
    assert_eq!(code, 1);
}

/// `COLUMNS` is re-read on every menu print: after a body that clears
/// `REPLY` (forcing a redisplay) and sets `COLUMNS=40`, the next menu uses
/// the 40-column layout.
#[test]
fn columns_assignment_in_the_body_changes_the_next_menu() {
    let items = (1..=30)
        .map(|k| format!("i{k}"))
        .collect::<Vec<_>>()
        .join(" ");
    let (out, err, code) = run(
        &format!(r#"COLUMNS=80; select x in {items}; do echo "x=$x"; REPLY=; COLUMNS=40; done"#),
        "1\n2\n",
    );
    assert_eq!(out, "x=i1\nx=i2\n\n");
    let menu_80 = "1) i1\t  5) i5\t   9) i9   13) i13  17) i17  21) i21  25) i25  29) i29\n\
2) i2\t  6) i6\t  10) i10  14) i14  18) i18  22) i22  26) i26  30) i30\n\
3) i3\t  7) i7\t  11) i11  15) i15  19) i19  23) i23  27) i27\n\
4) i4\t  8) i8\t  12) i12  16) i16  20) i20  24) i24  28) i28\n";
    let menu_40 = "1) i1\t  9) i9\t  17) i17  25) i25\n\
2) i2\t 10) i10  18) i18  26) i26\n\
3) i3\t 11) i11  19) i19  27) i27\n\
4) i4\t 12) i12  20) i20  28) i28\n\
5) i5\t 13) i13  21) i21  29) i29\n\
6) i6\t 14) i14  22) i22  30) i30\n\
7) i7\t 15) i15  23) i23\n\
8) i8\t 16) i16  24) i24\n";
    assert_eq!(err, format!("{menu_80}#? {menu_40}#? {menu_40}#? "));
    assert_eq!(code, 1);
}

/// Parse errors carry the house shape: the stray `done` for a missing
/// closer, the `expected 'do'` for a missing `do`, the identifier error
/// for a bad name.
#[test]
fn parse_errors() {
    let (out, err, code) = run("select x in a; do echo x;", "");
    assert_eq!(out, "");
    assert!(
        err.contains("'select' is missing its closing 'done'"),
        "{err}"
    );
    assert_eq!(code, 1);

    let (out, err, code) = run("select x in a; echo x; done", "");
    assert_eq!(out, "");
    assert!(err.contains("expected 'do'"), "{err}");
    assert_eq!(code, 1);

    let (out, err, code) = run("select 1x in a; do :; done", "");
    assert_eq!(out, "");
    assert!(err.contains("'1x' is not a valid identifier"), "{err}");
    assert_eq!(code, 1);
}
