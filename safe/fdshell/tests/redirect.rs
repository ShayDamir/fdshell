#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::str;
use testutil::{Scratch, scratch};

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

/// A pid + counter scratch dir `fdshell-redirect-<tag>-<pid>-<counter>`;
/// returns the path of a `.txt` file in it plus the guard — bind both.
fn temp_path(tag: &str) -> (String, Scratch) {
    let guard = scratch(&format!("redirect-{tag}"));
    (
        guard
            .join(format!("{tag}.txt"))
            .to_str()
            .unwrap()
            .to_string(),
        guard,
    )
}

/// Writes the two paths (one shared scratch dir) and returns them with the
/// guard — bind all three: `let (p1, p2, _sp) = two_paths("tag");`.
fn two_paths(tag: &str) -> (String, String, Scratch) {
    let (p1, scratch) = temp_path(&format!("{tag}_1"));
    let p2 = scratch
        .join(format!("{tag}_2.txt"))
        .to_str()
        .unwrap()
        .to_string();
    (p1, p2, scratch)
}

#[test]
fn space_separated_write_redirect() {
    let (path, _spath) = temp_path("write");
    let (out, err, code) = run(&format!("echo hi > {path}; cat {path}"));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    // `echo`'s output goes to the file; only `cat` writes to stdout.
    assert_eq!(out, "hi\n");
}

#[test]
fn space_separated_read_redirect() {
    let (path, _spath) = temp_path("read");
    std::fs::write(&path, b"data\n").unwrap();
    let (out, err, code) = run(&format!("cat < {path}"));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "data\n");
}

#[test]
fn space_separated_named_fd_redirect() {
    let (path, _spath) = temp_path("stderr");
    // `2> {path}` (the form under test) rehomes fd 2 onto the file; `echo e
    // >&2` then writes through it.
    let (out, err, code) = run(&format!("exec 2> {path}; echo e >&2"));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, "e\n");
    assert!(out.is_empty());
}

#[test]
fn space_separated_append_redirect() {
    let (path, _spath) = temp_path("append");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!("echo a >> {path}; echo b >> {path}; cat {path}"));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a\nb\n");
}

#[test]
fn space_separated_redirect_quoted_path() {
    let dir = scratch("redirect-quoted");
    let path = dir.join("f.txt");
    let quoted = path.to_str().unwrap();
    let (out, err, code) = run(&format!("echo hi > \"{quoted}\"; cat \"{quoted}\""));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
}

#[test]
fn space_separated_redirect_after_exec() {
    let (path, _spath) = temp_path("exec");
    let (out, err, code) = run(&format!("exec > {path}; echo hi"));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, "hi\n");
    assert!(out.is_empty());
}

#[test]
fn space_separated_redirect_in_pipeline() {
    let (path, _spath) = temp_path("pipeline");
    let (out, err, code) = run(&format!("echo a > {path} | cat"));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, "a\n");
    assert!(out.is_empty());
}

#[test]
fn space_separated_redirect_with_heredoc() {
    let (path, _spath) = temp_path("heredoc");
    let (_out, err, code) = run(&format!("cat <<EOF > {path}\nbody\nEOF"));
    let body = std::fs::read_to_string(&path).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, "body\n");
}

#[test]
fn space_separated_redirect_without_operand_is_error() {
    let (_out, err, code) = run("true >");
    assert_eq!(code, 1);
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
}

#[test]
fn space_separated_redirect_before_semicolon_is_error() {
    let (_out, err, code) = run("echo hi > ;");
    assert_eq!(code, 1);
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
}

// POSIX #2.5: several redirections to one fd are all applied, in the order
// written, and the last one wins. Every test below measures bash 5.3.9.

#[test]
fn duplicate_write_redirect_last_wins_and_first_is_created() {
    let (p1, p2, _sp) = two_paths("dup_write");
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    let (out, err, code) = run(&format!("echo hi >{p1} >{p2}; cat {p2}"));
    // The first target is opened+truncated by its own redirect, so it exists
    // and is empty: a last-wins design that drops the earlier entry would
    // leave `p1` absent, which bash does not do.
    let first = std::fs::read_to_string(&p1).unwrap();
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    assert!(
        first.is_empty(),
        "first target is created empty, got {first:?}"
    );
}

#[test]
fn duplicate_write_redirect_last_wins_space_separated() {
    // The same rule through the space-separated operator form.
    let (p1, p2, _sp) = two_paths("dup_write_sp");
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    let (out, err, code) = run(&format!("echo hi > {p1} > {p2}; cat {p2}"));
    let first = std::fs::read_to_string(&p1).unwrap();
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    assert!(
        first.is_empty(),
        "first target is created empty, got {first:?}"
    );
}

#[test]
fn duplicate_read_redirect_last_wins() {
    let (p1, p2, _sp) = two_paths("dup_read");
    std::fs::write(&p1, b"A\n").unwrap();
    std::fs::write(&p2, b"B\n").unwrap();
    let (out, err, code) = run(&format!("cat <{p1} <{p2}"));
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "B\n");
}

#[test]
fn duplicate_read_first_target_missing_is_error() {
    // Every redirect is opened, so a missing earlier target aborts the command
    // (bash: rc 1, `missing: No such file or directory`, empty stdout).
    let (p1, p2, _sp) = two_paths("dup_read_missing");
    std::fs::write(&p2, b"B\n").unwrap();
    let (out, err, code) = run(&format!("cat <{p1} <{p2}"));
    let _ = std::fs::remove_file(&p2);
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(err.contains("redirect file open failed"), "stderr={err:?}");
}

#[test]
fn duplicate_read_last_target_missing_is_error() {
    // The failure rule is order-independent: a later missing target also aborts.
    let (p1, p2, _sp) = two_paths("dup_read_missing2");
    std::fs::write(&p1, b"A\n").unwrap();
    let (out, _err, code) = run(&format!("cat <{p1} <{p2}"));
    let _ = std::fs::remove_file(&p1);
    assert_eq!(code, 1);
    assert!(out.is_empty(), "stdout={out:?}");
}

#[test]
fn duplicate_append_targets_last_wins() {
    let (p1, p2, _sp) = two_paths("dup_append");
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    let (out, err, code) = run(&format!("echo a >>{p1} >>{p2}; cat {p2}"));
    let first = std::fs::read_to_string(&p1).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a\n");
    assert!(
        first.is_empty(),
        "first target is created empty, got {first:?}"
    );
}

#[test]
fn close_then_reopen_stdin() {
    // `0>&-` then `<file`: the reopen wins, so `cat` prints the file.
    let (path, _spath) = temp_path("close_reopen");
    std::fs::write(&path, b"A\n").unwrap();
    let (out, _err, code) = run(&format!("cat 0>&- <{path}"));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0);
    assert!(out.contains("A"), "stdout={out:?}");
}

#[test]
fn reopen_then_close_stdin() {
    // `cat <file 0>&-`: bash closes the reopened stdin, so `cat` reads nothing
    // and exits 1 (its `Bad file descriptor` lines are `cat`'s own noise).
    let (path, _spath) = temp_path("reopen_close");
    std::fs::write(&path, b"A\n").unwrap();
    let (out, _err, code) = run(&format!("cat <{path} 0>&-"));
    let _ = std::fs::remove_file(&path);
    assert!(out.is_empty(), "stdout={out:?}");
    assert_eq!(code, 1);
}

#[test]
fn exec_duplicate_write_last_wins() {
    // The `exec` path applies redirects in the shell process, in list order:
    // the shell's stdout lands on `p2`, so `p1` is created empty and `p2`
    // holds the later output.
    let (p1, p2, _sp) = two_paths("exec_dup");
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    let (_out, err, code) = run(&format!("exec >{p1} >{p2}; echo hi"));
    let first = std::fs::read_to_string(&p1).unwrap();
    let second = std::fs::read_to_string(&p2).unwrap();
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        first.is_empty(),
        "first target is created empty, got {first:?}"
    );
    assert_eq!(second, "hi\n");
}

#[test]
fn duplicate_write_in_pipeline_stage() {
    // The stage's own stdout redirect overrides the pipe write end, which is
    // applied first: `q` gets the text and the pipe carries nothing.
    let (p1, p2, _sp) = two_paths("pipe_dup");
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    let (out, err, code) = run(&format!("echo a >{p1} >{p2} | cat"));
    let first = std::fs::read_to_string(&p1).unwrap();
    let second = std::fs::read_to_string(&p2).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(
        first.is_empty(),
        "first target is created empty, got {first:?}"
    );
    assert_eq!(second, "a\n");
}

#[test]
fn noclobber_duplicate_write_first_target_blocks() {
    // A failing earlier redirection fails the command before the later one
    // opens: `y` is absent. Reversing the order creates `y` empty and the
    // command still fails on `x`, but the shell runs the next command now
    // (task #179, bash parity): the `cat` prints the empty file and the
    // script ends at rc 0.
    let (x, y, _sp) = two_paths("noclobber");
    std::fs::write(&x, b"old").unwrap();
    let _ = std::fs::remove_file(&y);
    let (_out, err, code) = run(&format!("set -o noclobber; echo hi >{x} >{y}"));
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("noclobber"), "stderr={err:?}");
    assert!(
        !std::path::Path::new(&y).exists(),
        "{y} must not be created"
    );

    let (out2, _err2, code2) = run(&format!("set -o noclobber; echo hi >{y} >{x}; cat {y}"));
    assert_eq!(
        code2, 0,
        "the failing open fails the command, not the script"
    );
    assert_eq!(out2, "");
    let created = std::fs::read_to_string(&y).unwrap();
    assert!(
        created.is_empty(),
        "first target is created empty, got {created:?}"
    );
}

#[test]
fn brace_expanded_target_is_ambiguous() {
    // bash refuses a redirect **operand** that expands to more than one word
    // (POSIX XCU 2.7 `worddef`), and fdshell's brace expansion runs before the
    // parse, so the rule fires before anything is opened: rc 1, and *neither*
    // target is created (measured 2026-10-26, bash 5.3.9).
    let (p1, p2, _sp) = two_paths("brace_dup");
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
    let (out, err, code) = run(&format!("echo hi >{{{p1},{p2}}}"));
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("ambiguous redirect"), "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(
        !std::path::Path::new(&p1).exists(),
        "{p1} must not be created"
    );
    assert!(
        !std::path::Path::new(&p2).exists(),
        "{p2} must not be created"
    );
}

#[test]
fn heredoc_then_file_stdin_redirect_wins() {
    // `cat <<EOF <file` applies the file after the body, so the file wins.
    let (path, _spath) = temp_path("heredoc_file");
    std::fs::write(&path, b"F1\n").unwrap();
    let (out, err, code) = run(&format!("cat <<EOF <{path}\nbody\nEOF"));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "F1\n");
}

#[test]
fn file_stdin_redirect_then_heredoc_wins() {
    // The reverse order: the heredoc is last, so the body wins.
    let (path, _spath) = temp_path("file_heredoc");
    std::fs::write(&path, b"F1\n").unwrap();
    let (out, err, code) = run(&format!("cat <{path} <<EOF\nbody\nEOF"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "body\n");
}

// POSIX #2.2 `>|` (clobber). bash 5.3.9 measures the attached and the
// space-separated form identically: `echo hi >|f` and `echo hi >| f` both write
// `hi\n` and exit 0, with noclobber set.
#[test]
fn clobber_attached_and_bare_forms_write_the_same_file() {
    let (a, _sa) = temp_path("clobber_attached");
    let (b, _sb) = temp_path("clobber_bare");
    let (out, err, code) = run(&format!(
        "set -o noclobber; echo hi >|{a}; echo b >| {b}; cat {a} {b}"
    ));
    let _ = std::fs::remove_file(&b);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\nb\n", "stdout={out:?}");
}

// The losers' side effects (LESSONS: test the losers, not only the winner):
// `echo NEW >|x >|y` opens and truncates `x`, and `y` (the last to fd 1) gets
// the output. bash 5.3.9: rc 0, `x` empty, `y` = `NEW`.
#[test]
fn clobber_duplicate_last_wins_and_the_loser_is_truncated() {
    let (x, y, _sp) = two_paths("clobber_last_wins");
    std::fs::write(&x, b"old\n").unwrap();
    std::fs::write(&y, b"old2\n").unwrap();
    let (_out, err, code) = run(&format!("set -o noclobber; echo NEW >|{x} >|{y}"));
    let first = std::fs::read_to_string(&x).unwrap();
    let second = std::fs::read_to_string(&y).unwrap();
    let _ = std::fs::remove_file(&x);
    let _ = std::fs::remove_file(&y);
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(first.is_empty(), "loser target is truncated, got {first:?}");
    assert_eq!(second, "NEW\n");
}

// A `>` that noclobber blocks is the failing first redirection, so the command
// aborts before the `>|` opens: both files stay untouched. bash 5.3.9: rc 1,
// `x` = `old`, `y` = `old2`.
#[test]
fn clobber_after_a_blocked_target_does_not_run() {
    let (x, y, _sp) = two_paths("clobber_blocked_first");
    std::fs::write(&x, b"old\n").unwrap();
    std::fs::write(&y, b"old2\n").unwrap();
    let (out, err, code) = run(&format!("set -o noclobber; echo NEW >{x} >|{y}"));
    let first = std::fs::read_to_string(&x).unwrap();
    let second = std::fs::read_to_string(&y).unwrap();
    let _ = std::fs::remove_file(&x);
    let _ = std::fs::remove_file(&y);
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("noclobber"), "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert_eq!(first, "old\n");
    assert_eq!(second, "old2\n");
}

// `>|x >>y` on one command: both targets take effect, so the clobber target is
// truncated and the append target keeps its content plus the new line.
// bash 5.3.9: rc 0, `x` empty, `y` = `old2\nNEW`.
#[test]
fn clobber_and_append_targets_both_take_effect() {
    let (x, y, _sp) = two_paths("clobber_append");
    std::fs::write(&x, b"old\n").unwrap();
    std::fs::write(&y, b"old2\n").unwrap();
    let (_out, err, code) = run(&format!("set -o noclobber; echo NEW >|{x} >>{y}"));
    let first = std::fs::read_to_string(&x).unwrap();
    let second = std::fs::read_to_string(&y).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        first.is_empty(),
        "clobber target is truncated, got {first:?}"
    );
    assert_eq!(second, "old2\nNEW\n");
}

// A clobber redirect inside a pipeline stage: the stage's stdout goes to the
// file, so the pipe carries nothing. bash 5.3.9: `echo hi >|f | wc -l` prints 0.
#[test]
fn clobber_in_a_pipeline_stage_writes_the_file() {
    let (path, _spath) = temp_path("clobber_pipeline");
    std::fs::write(&path, b"old\n").unwrap();
    let (out, err, code) = run(&format!("set -o noclobber; echo hi >|{path} | wc -l"));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "0\n", "stdout={out:?}");
    assert_eq!(body, "hi\n");
}

// Every form without a usable operand is a parse error (fdshell rc 1 with
// `invalid redirect syntax`; bash rc 2 with a syntax error). `>|` shares the
// bare operator's operand rules, so `> | f`, `>||f`, `>>|f`, `<|f` and `&>|f`
// are all rejected, and `>|` at end of input has no operand. Each script
// carries its own target, and the target is never created.
#[test]
fn clobber_forms_without_an_operand_are_parse_errors() {
    let (path, _spath) = temp_path("clobber_reject");
    let _ = std::fs::remove_file(&path);
    for script in [
        "echo hi >|",
        &format!("echo hi >| ; {path}"),
        &format!("echo hi >| | {path}"),
        &format!("echo hi >| >| {path}"),
        &format!("echo hi > | {path}"),
        &format!("echo hi >||{path}"),
        &format!("echo hi >>|{path}"),
        &format!("echo hi <|{path}"),
        &format!("true &>|{path}"),
    ] {
        let (out, err, code) = run(script);
        assert_ne!(code, 0, "script={script:?} stdout={out:?}");
        assert!(
            err.contains("invalid redirect"),
            "script={script:?} stderr={err:?}"
        );
        assert!(
            !std::path::Path::new(&path).exists(),
            "script={script:?} must not create the target"
        );
    }
}

// Every two-character operator glued or spaced to an unquoted `(cat)` is a
// parse error (fdshell rc 1 `invalid redirect syntax`; bash rc 2 syntax error,
// 5.3.20 measured 2026-12-16 — the rc-1-vs-2 family), and the file `(cat)` is
// never created. The io-number prefixes never reach the operand gate, so
// `2>>(cat)` and friends join the family. The bare `<(`/`>(` pair and the
// quoted `(` stay rc 0 (`tests/procsub.rs`), and `<< (cat)` is the bare
// here-doc delimiter the shared operand guard rejects (task #687).
#[test]
fn paren_targets_of_the_two_char_operators_are_parse_errors() {
    let (dir_path, _sp) = temp_path("paren_reject");
    let dir = std::path::Path::new(&dir_path)
        .parent()
        .unwrap()
        .to_path_buf();
    let target = dir.join("(cat)");
    let _ = std::fs::remove_file(&target);
    let cd = format!("cd {};", dir.display());
    for op in [
        ">>(cat)",
        ">> (cat)",
        "<>(cat)",
        ">|(cat)",
        ">| (cat)",
        ">&(cat)",
        "<&(cat)",
        ">& (cat)",
        "<& (cat)",
        "&>(cat)",
        "&> (cat)",
        "&>>(cat)",
        "&>> (cat)",
        "> (cat)",
        "< (cat)",
        "2>>(cat)",
        "2>&(cat)",
        "2<>(cat)",
    ] {
        let script = format!("{cd} echo hi {op}");
        let (out, err, code) = run(&script);
        assert_ne!(code, 0, "script={script:?} stdout={out:?}");
        assert!(
            err.contains("invalid redirect"),
            "script={script:?} stderr={err:?}"
        );
        assert!(
            !target.exists(),
            "script={script:?} must not create the target"
        );
    }
    // The bare here-doc delimiter: the shared operand guard rejects `(cat)`
    // for `<<` exactly as for the path families.
    let script = format!("{cd} cat << (cat)");
    let (out, err, code) = run(&script);
    assert_ne!(code, 0, "script={script:?} stdout={out:?}");
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
    assert!(!target.exists(), "must not create the target");
    // The operand-less spellings of the same rule: `>&(`, `>|(` and the bare
    // delimiter `<< (` are rc 2 in bash and rc 1 `invalid redirect` here, where
    // the operator used to take `(` as its operand word (task #687).
    for script in [
        format!("{cd} echo hi >&("),
        format!("{cd} echo hi >|("),
        format!("{cd} cat << ("),
    ] {
        let (out, err, code) = run(&script);
        assert_ne!(code, 0, "script={script:?} stdout={out:?}");
        assert!(
            err.contains("invalid redirect"),
            "script={script:?} stderr={err:?}"
        );
        assert!(
            !target.exists(),
            "script={script:?} must not create the target"
        );
    }
}

// `cat >| <<EOF`: the bare `>|` has no operand, so the command is a parse
// error. The byte-level `<<` scan and the token-level count agree on the line
// (one operator), so the heredoc body is read as a body region and the failure
// is the redirect, never the `missing terminating delimiter` message.
// bash 5.3.9: rc 2, syntax error at `<<`.
#[test]
fn clobber_before_a_heredoc_is_a_redirect_error_not_a_delimiter_error() {
    let (out, err, code) = run("cat >| <<EOF\nbody\nEOF");
    assert_ne!(code, 0, "stdout={out:?}");
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
    assert!(
        !err.contains("missing terminating delimiter"),
        "stderr={err:?}"
    );
}

// A quoted word is not `>`-terminated, so `cat "a>"| <<EOF` keeps the `|` as
// the pipeline pipe and the shape stays in the pipeline family: the counts
// agree at 1 (task #345 — the pipe ends the first stage's word and begins the
// `<<EOF` word), the body is the second stage's stdin and claims its region,
// and the pipeline exits rc 0 with only the `cat` report on stderr.
// bash 5.3.9: rc 0, `cat: 'a>': No such file`.
#[test]
fn quoted_operator_word_keeps_the_pipe_and_consumes_the_body() {
    let (out, err, code) = run("cat \"a>\"| <<EOF\nbody\nEOF");
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(
        !err.contains("\"body\" not found"),
        "the body line must not be a command, stderr={err:?}"
    );
    assert!(
        !err.contains("missing terminating delimiter"),
        "stderr={err:?}"
    );
}

// The agreement at 0 keeps the next heredoc's body where it belongs: a
// divergence shifts the body regions, so `body1` would be eaten by the `<<A`
// span and the script would fail with `missing terminating delimiter line 'A'`
// (measured on the pre-fix tree). bash 5.3.9: rc 0, stdout `hi`; master rc 0.
#[test]
fn quoted_operator_word_does_not_shift_the_next_heredoc_body() {
    let (out, err, code) = run("cat \"a>\"| <<A\nbody1\nA\necho hi <<B\nbody2\nB");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n", "stdout={out:?}");
}

// `cmd &>|f` is rejected (bash: syntax error rc 2) and creates no file; the
// `&>|&pid` pidvar form stays a valid background form (`wait $pid` finds it).
#[test]
fn background_clobber_is_rejected_and_the_pidvar_form_stays() {
    let (path, _spath) = temp_path("bg_clobber");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!("true &>|{path}"));
    assert_ne!(code, 0, "stdout={out:?} stderr={err:?}");
    assert!(
        !std::path::Path::new(&path).exists(),
        "{path} must not be created"
    );

    let (out2, err2, code2) = run("true a b &>|&mypid; wait $mypid; builtin echo rc=$?");
    assert_eq!(code2, 0, "stderr={err2:?}");
    assert_eq!(out2, "rc=0\n", "stdout={out2:?}");
}

// Accepted deviation: fdshell never breaks a word at an operator byte (as for
// `a>b`), so `a>|b` is one argument, no file is created. bash 5.3.9 breaks the
// word at `>` and clobbers `b` with `x a`.
#[test]
fn clobber_inside_a_word_stays_one_argument() {
    let (path, _spath) = temp_path("clobber_in_word");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!("echo x a>|{path}"));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, format!("x a>|{path}\n"), "stdout={out:?}");
    assert!(
        !std::path::Path::new(&path).exists(),
        "fdshell must not create the file bash clobbers"
    );
}

// `>|` reaches every operator position: the fd prefix (`2>|` lands on stderr),
// the `/dev/fd/N` dup form, and the fd-var form. Measured against bash 5.3.9,
// which gives the same stdout for each.
#[test]
fn clobber_reaches_the_fd_prefix_fd_path_and_fd_var_forms() {
    let (err_path, _serrpath) = temp_path("clobber_fd2");
    std::fs::write(&err_path, b"old\n").unwrap();
    let (out, err, code) = run(&format!(
        "set -o noclobber; exec 2>|{err_path}; echo e >&2; echo out; cat {err_path}"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "out\ne\n", "stdout={out:?}");

    // The dup form: `>| /dev/fd/4` copies the already-open fd 4 onto stdout.
    let (out_path, _soutpath) = temp_path("clobber_fd_path");
    let _ = std::fs::remove_file(&out_path);
    let (out2, err2, code2) = run(&format!(
        "set -o noclobber; exec 4> {out_path}; echo hi >| /dev/fd/4; cat {out_path}"
    ));
    let body2 = std::fs::read_to_string(&out_path).unwrap();
    assert_eq!(code2, 0, "stderr={err2:?}");
    assert_eq!(out2, "hi\n", "stdout={out2:?}");
    assert_eq!(body2, "hi\n");

    // The fd-var form: the var's fd receives the output.
    let (var_path, _svarpath) = temp_path("clobber_fd_var");
    std::fs::write(&var_path, b"").unwrap();
    let (out3, err3, code3) = run(&format!(
        "set -o noclobber; builtin openat2 --flags O_RDWR {var_path} %>%f; echo hi >|%f; cat {var_path}"
    ));
    assert_eq!(code3, 0, "stderr={err3:?}");
    assert_eq!(out3, "hi\n", "stdout={out3:?}");
}

// A quoted clobber target is one path, mask-protected, exactly as `> "path"`.
#[test]
fn clobber_quoted_path_is_one_target() {
    let dir = scratch("redirect-clobber_quoted");
    let path = dir.join("f.txt");
    let quoted = path.to_str().unwrap();
    std::fs::write(&path, b"old\n").unwrap();
    let (out, err, code) = run(&format!(
        "set -o noclobber; echo hi >| \"{quoted}\"; cat \"{quoted}\""
    ));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n", "stdout={out:?}");
}

// POSIX/bash: the bare `&>` / `&>>` forms take the next word as their operand
// and write fd 1 *and* fd 2 to it (`&> f` is `> f 2> f`). Measured against
// bash 5.3.9; task #145.
#[test]
fn space_separated_combined_redirect() {
    let (path, _spath) = temp_path("combined_write");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!("echo hi &> {path}; cat {path}"));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n", "stdout={out:?}");
    assert_eq!(body, "hi\n");
}

#[test]
fn space_separated_combined_redirect_captures_stderr() {
    let (path, _spath) = temp_path("combined_stderr");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!("echo o; echo e 2>&1 &> {path}; cat {path}"));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    // Only `echo o` and the final `cat` reach the terminal.
    assert_eq!(out, "o\ne\n", "stdout={out:?}");
    assert_eq!(body, "e\n");
}

#[test]
fn space_separated_combined_append() {
    let (path, _spath) = temp_path("combined_append");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!("echo a &>> {path}; echo b &>> {path}; cat {path}"));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a\nb\n", "stdout={out:?}");
}

#[test]
fn space_separated_combined_redirect_quoted_operand() {
    let dir = scratch("redirect-combined_quoted");
    let path = dir.join("f.txt");
    let quoted = path.to_str().unwrap();
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!("echo hi &> \"{quoted}\"; cat \"{quoted}\""));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n", "stdout={out:?}");
}

#[test]
fn space_separated_combined_redirect_without_operand_is_error() {
    let (_out, err, code) = run("true &>");
    assert_eq!(code, 1);
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
    let (_out, err, code) = run("true &>>");
    assert_eq!(code, 1);
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
}

#[test]
fn space_separated_combined_redirect_before_pipe_is_error() {
    let (path, _spath) = temp_path("combined_before_pipe");
    let _ = std::fs::remove_file(&path);
    let (_out, err, code) = run(&format!("echo hi &> | {path}"));
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
    assert!(
        !std::path::Path::new(&path).exists(),
        "the rejected `|` operand must not create a file"
    );
}

#[test]
fn space_separated_combined_redirect_var_operand_is_error() {
    // `&>%x` (attached) is fdshell's fd-variable redirect; the spaced operand
    // is the plain-word rule's rejection, exactly as `> %x`.
    let (_out, err, code) = run("echo hi &> %x");
    assert_eq!(code, 1);
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
}

#[test]
fn space_separated_combined_redirect_fd_path() {
    let (path, _spath) = temp_path("combined_fd_path");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "exec 4> {path}; echo hi &> /dev/fd/4; exec 4>&-; cat {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n", "stdout={out:?}");
    assert_eq!(body, "hi\n");
}

// --- the `&>` family opens its operand once (task #251) ---------------------
//
// `cmd &> f` is bash's `> f 2>&1`: one `open()`, `dup2`'d onto fd 1 and fd 2,
// so the two streams share one offset and append to each other. Every value
// below is `bash -c` (5.3.9) measured 2026-10-19 in a scratch dir; the old
// two-open behavior wrote `e\n\n` in the first two tests (fd 2's open landed at
// offset 0 and overwrote fd 1's bytes).

#[test]
fn combined_redirect_shares_one_file_description() {
    let (path, _spath) = temp_path("combined_shared");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "f(){{ echo hi; echo e >&2; }}; f &> {path}; cat {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, "hi\ne\n", "fd 2's write appends after fd 1's");
    assert_eq!(out, "hi\ne\n", "stdout={out:?}");
}

#[test]
fn exec_combined_redirect_shares_one_file_description() {
    // The in-shell (`exec`) scope. The shell's own fds are redirected, so fd 1
    // and fd 2 are saved to fd 3 and restored at the end — the probe's tail
    // `exec 1>&2` would make the `cat` write into the file it reads.
    let (path, _spath) = temp_path("exec_combined_shared");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "exec 3>&1; exec &> {path}; echo hi; echo e >&2; exec 1>&3; exec 2>&3; exec 3>&-; cat {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, "hi\ne\n", "the scope shares one description too");
    assert_eq!(out, "hi\ne\n", "stdout={out:?}");
}

#[test]
fn combined_append_writes_in_order() {
    let (path, _spath) = temp_path("combined_append_order");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "f(){{ echo hi; echo e >&2; }}; f &>> {path}; f &>> {path}; cat {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, "hi\ne\nhi\ne\n");
    assert_eq!(out, "hi\ne\nhi\ne\n", "stdout={out:?}");
}

#[test]
fn combined_redirect_fd_path_operand_shares_one_description() {
    // `&> /dev/fd/4` stays a path source (LESSONS), and the sharing rule
    // applies to it: the single open of the magic path lands on the fd the
    // shell's `exec 4>` holds, and fd 1 and fd 2 append to each other.
    let (path, _spath) = temp_path("combined_shared_fd_path");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "exec 4> {path}; f(){{ echo hi; echo e >&2; }}; f &> /dev/fd/4; exec 4>&-; cat {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, "hi\ne\n");
    assert_eq!(out, "hi\ne\n", "stdout={out:?}");
}

#[test]
fn separate_write_and_stderr_redirects_keep_two_opens() {
    // Two operators, two opens: `> f 2> f` is **not** the `&>` family, and fd 2
    // truncates at offset 0, overwriting fd 1's write. The trailing newline of
    // `hi\n` survives at byte 2 — the exact bytes are pinned so a "share every
    // same-path pair" change cannot pass.
    let (path, _spath) = temp_path("two_opens");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "f(){{ echo hi; echo e >&2; }}; f > {path} 2> {path}; cat {path}"
    ));
    let body = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, b"e\n\n", "the second open wins at offset 0");
    assert_eq!(out, "e\n\n", "stdout={out:?}");
}

#[test]
fn combined_redirect_noclobber_blocks_existing_file() {
    let (path, _spath) = temp_path("combined_noclobber");
    std::fs::write(&path, b"old\n").unwrap();
    let (_out, err, code) = run(&format!(
        "set -o noclobber; f(){{ echo hi; echo e >&2; }}; f &> {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(
        err.contains("cannot overwrite existing file"),
        "stderr={err:?}"
    );
    assert_eq!(body, "old\n", "the blocked open leaves the file untouched");
}

#[test]
fn combined_redirect_noclobber_creates_fresh_file() {
    // The two-open form failed here: fd 1's exclusive create made the path
    // exist, and fd 2's second exclusive open then hit `EEXIST` (bash opens
    // once, so `noclobber` is a no-op on a fresh file).
    let (path, _spath) = temp_path("combined_noclobber_fresh");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "set -o noclobber; f(){{ echo hi; echo e >&2; }}; f &> {path}; cat {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(body, "hi\ne\n");
    assert_eq!(out, "hi\ne\n", "stdout={out:?}");
}

// --- the `&>` def's fd-2 half applies at the def's own slot (tasks #251, #337) --
//
// `insert_redirect` appends, so the def list is in the order the redirections
// were written (POSIX #2.5). The `&>` def carries its second target in
// `extra_to`, and that half is applied immediately after its fd-1 half — at the
// def's slot — which is what bash does for one `&>` operator. The old
// fd-sorted table applied the fd-2 half in **fd 1's slot**, i.e. before every
// def that targets fd 2, so a `2>&-` / `2>&1` written *after* `&>` won fd 2.
// Those were the three shapes recorded by task #251's round-2 verdict; task
// #337's source-order list closes them, and every value below is `bash -c`
// (5.3.9) measured 2026-10-28 in a scratch dir (stdout and stderr piped).
// The def keeps **one** open: `separate_write_and_stderr_redirects_keep_two_opens`
// pins that a second `>`-operator on the same path stays two descriptions.

#[test]
fn combined_redirect_after_close_stderr_reopens_stderr() {
    // `f 2>&- &> z`: the `&>` def comes later, so its fd-2 half wins fd 2 and
    // the child's `>&2` write lands in `z` (bash rc 0, `z` = `e\n`).
    let (path, _spath) = temp_path("combined_after_close_stderr");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "f(){{ echo e >&2; }}; f 2>&- &> {path}; echo rc=$?"
    ));
    let body = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "rc=0\n", "stdout={out:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(body, b"e\n", "the later `&>` reopens fd 2 onto the operand");
}

#[test]
fn combined_append_after_close_stderr_reopens_stderr() {
    // The same shape through `&>>`: both halves land on the shared append
    // description, so the two writes follow each other (bash `hi\ne\n`).
    let (path, _spath) = temp_path("combined_append_after_close_stderr");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "f(){{ echo hi; echo e >&2; }}; f 2>&- &>> {path}; echo rc=$?"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "rc=0\n", "stdout={out:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(
        body, "hi\ne\n",
        "fd 2 is the shared description, not closed"
    );
}

#[test]
fn combined_redirect_after_dup_stderr_to_stdout_reopens_both() {
    // `f 2>&1 &> z`: the `&>` def is applied last, so fd 1 and fd 2 both reach
    // the shared description and nothing escapes to the terminal (bash
    // `hi\ne\n`, terminal silent). Under the fd-sorted table the earlier
    // `2>&1` won fd 2 and the `>&2` write escaped on the pre-redirect fd 1.
    let (path, _spath) = temp_path("combined_after_dup_stderr");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!("f(){{ echo hi; echo e >&2; }}; f 2>&1 &> {path}"));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        out.is_empty(),
        "the `>&2` write lands in the file, stdout={out:?}"
    );
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(body, "hi\ne\n", "the shared description keeps both writes");
}

/// The written order is observable at the filesystem, not only in the winner's
/// bytes: the opens run in source order and stop at the first failure, so
/// `echo x 2>missing/dir/e >f` creates no `f` while `echo x >f 2>missing/dir/e`
/// creates the empty `f` (bash 5.3.9 measures exactly these two rows, rc 1 in
/// both). The unit twin is
/// `redirect/open/tests.rs::opens_run_in_source_order_and_stop_at_the_first_failure`.
#[test]
fn an_earlier_failed_open_creates_no_later_target() {
    let dir = seeded("open_order");
    let dir = dir.to_str().unwrap();
    for (script, want) in [
        ("echo x 2>nodir/e >f", Vec::<String>::new()),
        ("echo x >f 2>nodir/e", vec!["f".to_string()]),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert_eq!(created(&files), want, "{script}: created {files:?}");
    }
}

// --- the fd state a dup source resolves against (task #337) -----------------
//
// POSIX #2.5 applies a command's redirections one by one in the order written,
// and each one sees the descriptors the earlier ones left. `resolve_redirects`
// resolves every def before any consumer exports one, so the resolver carries
// that fd state itself (`redirect/resolve/table.rs`): a `Dup(from)` clones the
// descriptor the preceding entry for `from` installed, a `Close` entry is
// `FdNotOpen`, no entry dups the process fd, and a pipeline stage seeds the
// table with the pipe ends it already holds. Every value below is `bash -c`
// (5.3.9) measured 2026-10-28 with stdout and stderr piped to files.

#[test]
fn stderr_dup_after_a_write_redirect_lands_on_the_file() {
    // `f > z 2>&1`: the `2>&1` copies the fd 1 that `> z` installed, so both
    // streams share `z` and its offset (bash `hi\ne\n`, terminal silent).
    // fdshell before #337 dups the **pre-redirect** fd 1: `e` escapes to the
    // terminal and `z` keeps only `hi\n`.
    let (path, _spath) = temp_path("dup_after_write");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "f(){{ echo hi; echo e >&2; }}; f > {path} 2>&1; cat {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\ne\n", "cat reads the shared file, stdout={out:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(
        body, "hi\ne\n",
        "one description: the writes follow each other"
    );
}

/// Two defs on fd 1, then a dup from it: `f > a > b 2>&1`. The table's walk is
/// **reverse**, so the `2>&1` sees the fd 1 that the **last** write def
/// installed and fd 2 shares `b`'s description (bash 5.3.9: rc 0, `a` created
/// and empty, `b` = `hi\ne\n`). A forward walk answers with the first entry —
/// `a` — and the two writes split across the files (`a` = `e\n`, `b` = `hi\n`);
/// that mutation of `redirect/resolve/table.rs::latest` is the one this test
/// kills. The unit twin is
/// `redirect/resolve/tests.rs::dup_shares_the_last_def_s_description_when_two_defs_target_one_fd`.
#[test]
fn stderr_dup_after_duplicate_write_redirects_lands_on_the_last_file() {
    let (a, b, _sp) = two_paths("dup_after_two_writes");
    for p in [&a, &b] {
        let _ = std::fs::remove_file(p);
    }
    let (out, err, code) = run(&format!(
        "f(){{ echo hi; echo e >&2; }}; f > {a} > {b} 2>&1; echo rc=$?"
    ));
    let a_body = std::fs::read_to_string(&a).unwrap();
    let b_body = std::fs::read_to_string(&b).unwrap();
    for p in [&a, &b] {
        let _ = std::fs::remove_file(p);
    }
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "rc=0\n", "stdout={out:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(
        b_body, "hi\ne\n",
        "fd 2 lands on the winning def's file, sharing its offset"
    );
    assert_eq!(
        a_body, "",
        "the superseded def's file is created and takes nothing"
    );
}

#[test]
fn stderr_dup_before_a_write_redirect_keeps_the_shell_fd() {
    // The reverse order, written first: `f 2>&1 > z` applies `2>&1` while fd 1
    // is still the shell's stdout, so `e` reaches the terminal and `z` keeps
    // only `hi\n` (bash). This is the row a fd-sorted def list cannot answer
    // once the fd state is resolved: sorted, it is the same table as
    // `f > z 2>&1` above.
    let (path, _spath) = temp_path("dup_before_write");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "f(){{ echo hi; echo e >&2; }}; f 2>&1 > {path}; cat {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "e\nhi\n",
        "the `>&2` write is on the terminal, stdout={out:?}"
    );
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(body, "hi\n");
}

#[test]
fn dup_from_a_fd_the_command_closed_fails() {
    // `echo x 1>&- 2>&1`: the `Close` entry for fd 1 wins, so the `Dup` has
    // nothing to copy and the command fails rc 1 (bash: `1: Bad file
    // descriptor`, rc 1, and bash continues with `echo rc=$?`). fdshell now
    // reports the failure and fails only the command, at bash's parity
    // (task #179): the trailing `echo rc=$?` prints `rc=1` and the script ends
    // at rc 0.
    let (out, err, code) = run("echo x 1>&- 2>&1; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err:?}");
    assert!(
        err.contains("fd 1 is not open") && err.contains("has nothing to duplicate"),
        "stderr={err:?}"
    );
}

#[test]
fn stderr_dup_after_a_write_redirect_in_a_pipeline_stage() {
    // The seed: bash puts the stage's pipe ends in place before it applies the
    // stage's own redirections, so `2>&1` copies the **pipe** and `cat` relays
    // the message into `g` (stdout and stderr stay silent). Without the seed
    // fd 2 is the shell's stdout and the message escapes there.
    let dir = seeded("pipeline_seed");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code) = run(&format!("cd {dir}; cat missing 2>&1 | cat > g"));
    let body = std::fs::read_to_string(std::path::Path::new(dir).join("g")).unwrap();
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert!(
        body.starts_with("cat: missing: No such file"),
        "the stage's stderr reached the pipe, g={body:?}"
    );
    // `> f` in the same stage is the **newer** entry, so fd 2 lands on `f` and
    // the pipe carries nothing (bash: `f` = `e\n`, `g` empty).
    clean(dir);
    let (out, err, code) = run(&format!("cd {dir}; sh -c 'echo e 1>&2' > f 2>&1 | cat > g"));
    let f = std::fs::read_to_string(std::path::Path::new(dir).join("f")).unwrap();
    let g = std::fs::read_to_string(std::path::Path::new(dir).join("g")).unwrap();
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(f, "e\n");
    assert_eq!(g, "", "the pipe carried nothing");
}

#[test]
fn exec_and_group_scopes_apply_in_written_order() {
    let dir = seeded("scope_order");
    let dir = dir.to_str().unwrap();
    // The no-command `exec`: the redirections are permanent, so the whole
    // statement runs inside them — and `cat z` inherits fd 1 = `z`, which bash
    // reports as `input file is output file` **in the file**. Byte-for-byte
    // identical in both shells (rc 1).
    clean(dir);
    let (out, err, code) = run(&format!(
        "cd {dir}; exec > z 2>&1; echo e >&2; echo back; cat z"
    ));
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("z")).unwrap(),
        "e\nback\ncat: z: input file is output file\n"
    );
    // The group scope: both streams land on the shared description, and the
    // scope restores the shell's fds, so `cat` prints them.
    clean(dir);
    let (out, err, code) = run(&format!(
        "cd {dir}; {{ echo hi; echo e >&2; }} > z 2>&1; cat z"
    ));
    assert_eq!((out.as_str(), code), ("hi\ne\n", 0), "stderr={err:?}");
    // `exec` with the fds saved on fd 3: the writes land in `z`, and the
    // restores put the terminal back so `cat z` prints `e`.
    clean(dir);
    let (out, err, code) = run(&format!(
        "cd {dir}; exec 3>&1; exec > z 2>&1; echo e >&2; exec 1>&3; exec 2>&3; exec 3>&-; cat z"
    ));
    assert_eq!((out.as_str(), code), ("e\n", 0), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("z")).unwrap(),
        "e\n"
    );
}

#[test]
fn dup_chain_after_a_write_redirect_shares_the_file_description() {
    // `f > f 2>&1 3>&1`: both dups copy the fd 1 **as of their turn**, so fd 2
    // and fd 3 share the def's open file description and its offset, and the
    // three writes land in execution order (measured 2026-11-17, bash 5.3.9
    // and fdshell in agreement: the file is `one\ntwo\nthree\n`, the terminal
    // sees only `cat`, rc 0). `3>&1` is deterministic without
    // `run_fd3_closed` here because fd 3 is created by the command's own def.
    // The unit twin is
    // `redirect/resolve/tests.rs::dup_chain_shares_one_def_s_description_through_both_clones`.
    let (path, _spath) = temp_path("dup_chain");
    let _ = std::fs::remove_file(&path);
    let (out, err, code) = run(&format!(
        "f(){{ echo one; echo two >&2; echo three >&3; }}; f > {path} 2>&1 3>&1; cat {path}"
    ));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "one\ntwo\nthree\n",
        "only `cat` wrote to the terminal, stdout={out:?}"
    );
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(
        body, "one\ntwo\nthree\n",
        "one description: the writes follow each other"
    );
}

/// Task #183's fork-path pins. The `cat` row is the killer of the resolver's
/// fd-state lookup: `cat`'s own report is the child's stderr, and the `2>&1`
/// writes it into the file the earlier def opened, so both terminals stay silent
/// and rc is 1 — the message is `cat`'s, not fdshell's error chain, so it is
/// compared byte for byte; with the lookup deleted, the report escapes to the
/// terminal and this row fails. The `echo` row is the simplest spelling and a
/// complement — fd 1 is already the file at the `2>&1`'s turn, so it guards the
/// shape, while `stderr_dup_after_a_write_redirect_lands_on_the_file` above is
/// the row the lookup was built for. Values are `bash -c` (5.3.20) measured
/// 2026-12-08 with stdout and stderr piped to files, identical on this tree's
/// build.
#[test]
fn forked_command_writes_its_error_into_the_file_of_a_write_redirect() {
    let (path, _spath) = temp_path("error_into_write_redirect");
    for (script, want_body, want_rc) in [
        (
            "cat /nonexistent-xyz > ",
            "cat: /nonexistent-xyz: No such file or directory\n",
            1,
        ),
        ("echo hi > ", "hi\n", 0),
    ] {
        let _ = std::fs::remove_file(&path);
        let (out, err, code) = run(&format!("{script}{path} 2>&1"));
        let body = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(code, want_rc, "{script}: stderr={err:?}");
        assert!(out.is_empty(), "{script}: stdout={out:?}");
        assert!(err.is_empty(), "{script}: stderr={err:?}");
        assert_eq!(body, want_body, "{script}: the dup source is the file");
    }
}

// --- the `/dev/fd/N` magic path (task #337) ---------------------------------
//
// bash opens a `/dev/fd/<n>` (`/proc/self/fd/<n>`) target with the operator's
// flags **as the redirection runs**: the open follows the magic symlink to the
// file that fd points at *at that moment* — the fd state the earlier
// redirections of the same command left — and yields a **fresh** open file
// description with its own offset. fdshell pre-#337 turned the word into a
// `dup` at parse time, which shares the target's description and its offset, so
// every byte below was different. Values are `bash -c` (5.3.9) measured
// 2026-10-28 in this harness (stdout and stderr piped). The task #459 rows at
// the end of this section were measured 2026-11-07 in the `run_fd3_closed`
// shape (fd 3 closed before the script; the rows read the same with fd 3
// pre-opened as a FIFO).

#[test]
fn dev_fd_target_is_a_fresh_open_of_the_file_that_fd_points_at() {
    let (path, _spath) = temp_path("devfd_fresh");
    let _ = std::fs::remove_file(&path);
    // `f > z 2> /dev/fd/1`: fd 1 is `z` when the magic open runs, so fd 2 gets a
    // second description of `z`, truncated and at offset 0. `hi\n` lands at 0,
    // then `e\n` overwrites its first two bytes — bash's `e\n\n`, where the
    // shared-offset dup wrote `hi\ne\n`. The `>>` and `/proc/self/fd/` variants
    // measure the same bytes.
    for (op, word) in [
        (">", "/dev/fd/1"),
        (">>", "/dev/fd/1"),
        (">", "/proc/self/fd/1"),
    ] {
        let _ = std::fs::remove_file(&path);
        let (out, err, code) = run(&format!(
            "f(){{ echo hi; echo e >&2; }}; f {op} {path} 2> {word}"
        ));
        let body = std::fs::read(&path).unwrap();
        assert_eq!((out.as_str(), code), ("", 0), "{op} {word}: stderr={err:?}");
        assert!(err.is_empty(), "{op} {word}: stderr={err:?}");
        assert_eq!(
            body, b"e\n\n",
            "{op} {word}: two descriptions racing at offset 0"
        );
    }
    let _ = std::fs::remove_file(&path);
}

/// The magic reading runs on the **final expanded name**, so a target that only
/// reaches the magic form through an expansion is opened at resolve time
/// against the fd state the preceding defs leave, exactly like the literal rows
/// above (task #479). The variable row is the task's report (bash 5.3.9 measured
/// 2026-10-28); the arithmetic row is its same-shape twin, the quoted row was
/// already parity (the parser strips quotes), and the escape-fold and glob rows
/// were measured against bash 5.3.9 and this tree's build on 2026-11-10 in this
/// harness (stdout and stderr piped): bash folds the escape pair at
/// tokenization and globs the expansion at apply time, so all five words arrive
/// at bash's redirection step as `/dev/fd/1` — every row rc 0, stdout empty, `z`
/// = `e\n\n`, stderr empty in both shells.
#[test]
fn dev_fd_target_expands_to_the_magic_form() {
    let (path, _spath) = temp_path("devfd_expanded");
    for (setup, word) in [
        ("p=/dev/fd/1;", "$p"),
        ("", "/dev/fd/$((1))"),
        ("", "\"/dev/fd/1\""),
        ("", "/dev/fd/\\1"),
        ("p='/dev/fd/[1]';", "$p"),
    ] {
        let _ = std::fs::write(&path, "stale");
        let script = format!("f(){{ echo hi; echo e >&2; }}; {setup} f > {path} 2> {word}");
        let (out, err, code) = run(&script);
        let body = std::fs::read(&path).unwrap();
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert!(err.is_empty(), "{script}: stderr={err:?}");
        assert_eq!(body, b"e\n\n", "{script}: the magic open ran at apply time");
    }
    let _ = std::fs::remove_file(&path);
}

/// The boundary task #846 **closes**: the resolver's stripped-flag open lands
/// on the regular file the first def created (`> z` applies first, so by the
/// second def the magic name lands on `z` — bash rc 1 for the command,
/// `cannot overwrite existing file`, `z` left created empty; LESSONS: "POSIX
/// redirect order is observable" (task #337)). The resolver's `fstat`
/// classification now refuses where the old stat gate lost the refusal to the
/// harness's pipe-backed fd 1, and fdshell lands on bash's row: rc 1, `z`
/// empty. Measured 2026-11-10 against bash 5.3.9; the error wording is
/// fdshell's.
#[test]
fn set_c_on_an_expanded_magic_target_refuses_the_regular_file() {
    let (path, _spath) = temp_path("devfd_noclobber");
    let script = format!(
        "set -o noclobber; f(){{ echo hi; echo e >&2; }}; p=/dev/fd/1; f > {path} 2> $p; echo rc=$?"
    );
    let (out, err, code) = run(&script);
    assert_eq!(
        (out.as_str(), code),
        ("rc=1\n", 0),
        "{script}: stderr={err:?}"
    );
    assert!(err.contains("noclobber"), "{script}: stderr={err:?}");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"",
        "the magic open's refusal leaves the first def's fresh file empty"
    );
    let _ = std::fs::remove_file(&path);
}

/// The task's headline row, now parity: `set -C` on a magic target whose
/// descriptor is a **pipe** — the `fstat` classification refuses only regular
/// files, so bash opens the pipe with the direction's flags and `echo` writes
/// through (bash 5.3.9, measured 2026-11-10 in this harness: rc 0, stdout
/// `e\n`, stderr empty). The kernel answers `EEXIST` to `O_EXCL` for pipes
/// too, so the gate is the opened fd's classification, not kernel leniency
/// (LESSONS: "The noclobber check rides the opened fd, not the path").
#[test]
fn set_c_on_a_pipe_backed_magic_target_writes_through() {
    let (out, err, code) = run("set -o noclobber; echo e > /dev/fd/1");
    assert_eq!((out.as_str(), code), ("e\n", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
}

/// A **character device** target: the `fstat` classification passes it to the
/// second attempt — measured row, rc 0 in both shells (the script prints
/// `rc=0`); `echo` writes into the void.
#[test]
fn set_c_on_a_character_device_target_opens_it() {
    let (out, err, code) = run("set -o noclobber; echo e > /dev/null; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
}

/// A **directory** target: no refusal — the kernel answers its own errno
/// (bash 5.3.9 measured 2026-11-10: rc 1, `Is a directory`; fdshell rc 1, its
/// chain carries `Is a directory` under a frame that names the directory,
/// task #462).
#[test]
fn set_c_on_a_directory_target_reports_the_errno() {
    let (_path, sp) = temp_path("noclobber_dir");
    let dir = sp.to_str().unwrap();
    let (_out, err, code) = run(&format!("set -o noclobber; echo e > {dir}"));
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("Is a directory"), "stderr={err:?}");
    assert!(err.contains(dir), "the frame names the directory: {err:?}");
}

/// A symlink to a **regular** file is judged **through** the link: the second
/// attempt follows it and the opened fd's `fstat` refuses. Both shells refuse
/// at rc 1 — bash names the symlink with `cannot overwrite existing file`,
/// fdshell's chain carries `noclobber is set` — and the file keeps its bytes.
/// Measured 2026-11-10, bash 5.3.9.
#[test]
fn set_c_on_a_symlink_to_a_regular_file_refuses() {
    let (path, sp) = temp_path("noclobber_symlink");
    std::fs::write(&path, b"keep\n").unwrap();
    let link = sp.join("link");
    let link = link.to_str().unwrap();
    std::os::unix::fs::symlink(&path, link).unwrap();
    let (_out, err, code) = run(&format!("set -o noclobber; echo e > {link}"));
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("noclobber is set"), "stderr={err:?}");
    assert!(err.contains(link), "the refusal names the symlink: {err:?}");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "keep\n",
        "the refusal happens before the open"
    );
    let _ = std::fs::remove_file(&path);
}

/// A **dangling symlink** under `set -C`, pinned deliberately against bash
/// (bash refuses via its exclusive arm): the second attempt follows the link
/// and answers the kernel's `ENOENT`, under a frame naming the target, and
/// creates nothing (task #846).
#[test]
fn set_c_on_a_dangling_symlink_reports_no_such_file() {
    let (path, sp) = temp_path("noclobber_dangling");
    let link = sp.join("link");
    let link = link.to_str().unwrap().to_string();
    let ghost = sp.join("ghost");
    std::os::unix::fs::symlink("ghost", &link).unwrap();
    let (_out, err, code) = run(&format!("set -o noclobber; echo e > {link}"));
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("No such file or directory"), "stderr={err:?}");
    assert!(err.contains(&link), "the frame names the link: {err:?}");
    assert!(
        !ghost.exists(),
        "nothing is created through the dangling link"
    );
    let _ = path;
}

/// The strict dangling-symlink pin: `RESOLVE_NO_SYMLINKS` answers `ELOOP`
/// and the strict violation, still creating nothing (task #846).
#[test]
fn strict_set_c_on_a_dangling_symlink_reports_the_symlink() {
    let dir = scratch("noclobber_strict_dangling");
    let dir = dir.to_str().unwrap().to_string();
    std::os::unix::fs::symlink("ghost", format!("{dir}/link")).unwrap();
    let (_out, err, code) = run(&format!(
        "cd {dir}; shopt -s strict; set -o noclobber; echo e > link"
    ));
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("symlink"), "stderr={err:?}");
    assert!(
        !std::path::Path::new(&format!("{dir}/ghost")).exists(),
        "nothing is created through the dangling link"
    );
}

#[test]
fn dev_fd_read_target_starts_at_byte_zero() {
    // The read direction is the same open, not a dup: bash starts at byte 0 of
    // the file and keeps the named fd's own offset. The dup form continued the
    // read where the earlier fd had stopped (`cdef`, `y`).
    let dir = seeded("devfd_read_offset");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run(&format!(
        "cd {dir}; printf abcdef > f.txt; exec < f.txt; head -c 2; cat < /dev/fd/0; echo"
    ));
    assert_eq!((out.as_str(), code), ("ababcdef\n", 0), "stderr={err:?}");
    assert_eq!(
        std::fs::read(std::path::Path::new(dir).join("f.txt")).unwrap(),
        b"abcdef"
    );
    let (out, err, code) = run(&format!(
        "cd {dir}; printf xy > p.txt; exec 3< p.txt; head -c 1 <&3; cat < /dev/fd/3"
    ));
    assert_eq!((out.as_str(), code), ("xxy", 0), "stderr={err:?}");
}

/// Run with fd `fd` **closed from the start**: `sh` closes it before
/// `exec`-ing fdshell, so the fd table the child sees is deterministic
/// whatever the harness inherited.
///
/// LESSONS: "A pin that asserts "the parent's fd N is closed" must close it in the child's start state (task #276)"
fn run_fd_closed(fd: u32, script: &str) -> (String, String, i32) {
    let output = Command::new("sh")
        .args([
            "-c",
            &format!("exec {fd}>&-; exec \"$0\" -c \"$1\""),
            BIN,
            script,
        ])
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

#[test]
fn dev_fd_target_is_canonical_digits_only() {
    // The kernel's entry for fd 1 is named `1`, so `/dev/fd/01`, `/dev/fd/1x`
    // and a closed fd's number are ordinary paths and the open fails (bash rc 1,
    // `No such file or directory`). The earlier `> z` ran, so `z` exists empty —
    // the failure is this def's open, not the list's.
    //
    // (`word`, fd closed before the script): only the `/dev/fd/7` row is a
    // process-state pin — it asserts fd 7 is *closed*, which the harness does
    // not guarantee (an inherited jobserver fd 7 makes the magic open succeed,
    // rc 0, body `hi\n`), so it runs through `run_fd_closed` (LESSONS: "A pin that asserts "the parent's fd N is closed" must close it in the child's start state (task #276)").
    // The other rows fail as ordinary paths whatever the fd table holds and
    // stay on the plain spawn.
    let (path, _spath) = temp_path("devfd_digits");
    for (word, closed_fd) in [
        ("/dev/fd/01", None),
        ("/dev/fd/1x", None),
        ("/dev/fd/7", Some(7)),
        ("/proc/self/fd/01", None),
    ] {
        let _ = std::fs::write(&path, "stale");
        let script = format!("f(){{ echo hi; echo e >&2; }}; f > {path} 2> {word}");
        let (out, err, code) = match closed_fd {
            Some(fd) => run_fd_closed(fd, &script),
            None => run(&script),
        };
        let body = std::fs::read(&path).unwrap();
        assert_eq!((out.as_str(), code), ("", 1), "{word}: stderr={err:?}");
        assert!(
            err.contains("redirection failed") || err.contains("open"),
            "{word}: stderr={err:?}"
        );
        assert_eq!(
            body, b"",
            "{word}: the earlier redirection created the empty file"
        );
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn dev_fd_target_after_a_closed_fd_fails() {
    // `echo x 1>&- 2> /dev/fd/1`: the `Close` entry leaves no fd, and the kernel
    // has no entry for a closed descriptor, so the open fails (bash: `No such
    // file or directory`, rc 1, and bash runs the next command). fdshell now
    // reports the failure and fails only the command, at bash's parity
    // (task #179): the trailing `echo rc=$?` prints `rc=1` and the script ends
    // at rc 0.
    let (out, err, code) = run("echo x 1>&- 2> /dev/fd/1; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err:?}");
    assert!(err.contains("redirect"), "stderr={err:?}");
}

#[test]
fn dev_fd_target_in_a_pipeline_stage_lands_on_the_pipe() {
    // The seed and the magic path together: the stage's fd 1 is the pipe, so
    // `2> /dev/fd/1` opens the pipe and `cat` relays the message into `g`.
    let dir = seeded("devfd_pipeline");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code) = run(&format!("cd {dir}; cat missing 2> /dev/fd/1 | cat > g"));
    let body = std::fs::read(std::path::Path::new(dir).join("g")).unwrap();
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert!(
        body.starts_with(b"cat: missing: No such file"),
        "the magic open followed the stage's pipe, g={body:?}"
    );
}

// Task #459's decision on a write redirect onto the descriptor a
// here-document/here-string opened: fdshell keeps opening the magic path with
// the operator's flags (the rule above, task #337, bash's rule) and the memfd
// backing (task #325), so the write **lands** — rc 0, no report, in both shells
// — and what diverges is the **body**, decided by the kernel per backing: on a
// regular inode (fdshell's memfd) the open hits the same inode, `O_TRUNC` lands
// and the write is at offset 0; on a pipe (bash's body on this host) the open
// yields a fresh writable description of the same stream, `O_TRUNC` is ignored
// and the write appends. The `>&N` rows — writes through the descriptor — are
// #325's pins (`tests/heredoc.rs::heredoc_source_refuses_writes_and_keeps_the_body`
// and its here-string twin); this is their write-through twin. Every row is
// bash 5.3.9 and this tree's build, measured 2026-11-07 with fd 3 closed before
// the script; bash's value is in the row's comment, and every row's stderr is
// empty in both shells.
#[test]
fn dev_fd_target_on_a_here_body_fd_writes_through_its_backing() {
    for (script, want) in [
        // bash: `rc=0`, `x`, `hi` — the pipe appends; fdshell's memfd is
        // truncated and `hi` is all that is left.
        (
            "exec 3<<<x; echo hi > /dev/fd/3; echo rc=$?; cat <&3",
            "rc=0\nhi\n",
        ),
        // bash: the same row through a real here-document.
        (
            "exec 3<<T\nx\nT\necho hi > /dev/fd/3; echo rc=$?; cat <&3",
            "rc=0\nhi\n",
        ),
        // bash: `rc=0`, `x`, `hi` — the `/proc/self/fd/` spelling of row 1.
        (
            "exec 3<<<x; echo hi > /proc/self/fd/3; echo rc=$?; cat <&3",
            "rc=0\nhi\n",
        ),
        // `>>` does not truncate: **byte-for-byte parity** — the proof that the
        // open rule is intact and only the truncating open differs.
        (
            "exec 3<<<x; echo hi >> /dev/fd/3; echo rc=$?; cat <&3",
            "rc=0\nx\nhi\n",
        ),
        // Offsets: on a regular inode each description keeps its own — after the
        // first read fd 3 sits at EOF, so the second read returns the tail byte
        // of the new content (`x\n\n`); bash has one pipe buffer with a shared
        // offset (`x\nhi\n`).
        ("exec 3<<<x; cat <&3; echo hi > /dev/fd/3; cat <&3", "x\n\n"),
        // The fresh-open-starts-at-byte-0 rule (pinned file-backed by
        // `dev_fd_read_target_starts_at_byte_zero`) is invisible on a pipe, whose
        // offset is per-stream (bash `ab\ncdef\n`); on the memfd it shows through.
        (
            "exec 3<<<abcdef; head -c 2 <&3; echo; cat < /dev/fd/3",
            "ab\nabcdef\n",
        ),
    ] {
        let (out, err, code) = run_fd3_closed(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
        assert!(err.is_empty(), "{script}: stderr={err:?}");
    }
}

/// The parity control (task #459, measured 2026-11-07 against bash 5.3.9 in
/// the `run_fd3_closed` shape, stdin `/dev/null`, stderr empty in both shells):
/// when the magic target's descriptor is backed by a **regular file**, the
/// backings agree and both shells print `hi\n` — the open truncates and the
/// write is at offset 0. The read-mode-fd twin of
/// `tests/fdpath.rs::fd_path_redirect_writes_to_fd`; without this row the pins
/// above cannot tell "only the backing differs" from "the whole family is
/// broken".
#[test]
fn dev_fd_target_on_a_regular_file_backing_reaches_parity() {
    let (path, _spath) = temp_path("devfd_backing_parity");
    let (out, err, code) = run_fd3_closed(&format!(
        "printf abc > {path}; exec 3< {path}; echo hi > /dev/fd/3; cat {path}"
    ));
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    let _ = std::fs::remove_file(&path);
}

// --- a magic target naming an fd the command itself opens (task #482) --------
//
// The magic def's `open()` runs at the resolver's point in the walk, so its
// success is judged against the fd state the **preceding defs** left, as bash's
// is: the pre-open pass flags the magic word (its expansion pipeline and the
// noclobber gate on the expanded word stay the pass's) and opens nothing on the
// plain arm. Every row is bash 5.3.9 and this tree's build, measured 2026-11-11
// in the `run_fd3_closed` shape (fd 3 closed before the script; stdout and
// stderr piped; fresh scratch dir per row), and every row is byte-for-byte
// parity, stderr empty in both shells.

#[test]
fn dev_fd_target_names_an_fd_an_earlier_def_opens() {
    // `echo e 3>&1 2> /dev/fd/3`: bash applies `3>&1` first, so the magic open
    // finds fd 3 and fd 2 lands on a fresh description of the pipe — the `e`
    // reaches stdout, rc 0.
    let dir = scratch("redirect-magic_fd_by_earlier_dup");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run_fd3_closed(&format!("cd {dir}; echo e 3>&1 2> /dev/fd/3"));
    assert_eq!((out.as_str(), code), ("e\n", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    // `echo e 3> z 2> /dev/fd/3`: fd 2 = `z` — a fresh description of it — so
    // the echo's bytes go to stdout and `z` stays empty.
    let dir = scratch("redirect-magic_fd_by_earlier_open");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run_fd3_closed(&format!("cd {dir}; echo e 3> z 2> /dev/fd/3"));
    assert_eq!((out.as_str(), code), ("e\n", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(
        std::fs::read(std::path::Path::new(dir).join("z")).unwrap(),
        b"",
        "fd 2 is a fresh description of `z`; nothing is written to it"
    );
    // `f(){ echo hi; echo e >&2; }; f 3>&1 > z 2> /dev/fd/3`: fd 3 is the pipe,
    // fd 1 is `z`, fd 2 is a fresh description of the pipe — bash's split, and
    // fdshell's, byte for byte.
    let dir = scratch("redirect-magic_fd_by_earlier_fn");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run_fd3_closed(&format!(
        "cd {dir}; f(){{ echo hi; echo e >&2; }}; f 3>&1 > z 2> /dev/fd/3"
    ));
    assert_eq!((out.as_str(), code), ("e\n", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(
        std::fs::read(std::path::Path::new(dir).join("z")).unwrap(),
        b"hi\n",
        "fd 1 is `z` when the body runs"
    );
}

#[test]
fn dev_fd_target_names_an_fd_a_here_string_def_opened() {
    // `echo hi 3<<<x 2> /dev/fd/3; echo rc=$?`: the here-string def leaves the
    // fd-3 table entry, so the magic open succeeds in both shells — bash prints
    // `hi` then `rc=0`, and the write through fd 2 is invisible (nothing is
    // written to stderr); the row is parity, stderr empty in both shells.
    let dir = scratch("redirect-magic_fd_by_here_def");
    let dir = dir.to_str().unwrap();
    let (out, err, code) =
        run_fd3_closed(&format!("cd {dir}; echo hi 3<<<x 2> /dev/fd/3; echo rc=$?"));
    assert_eq!((out.as_str(), code), ("hi\nrc=0\n", 0), "stderr={err:?}");
    assert!(err.is_empty(), "stderr={err:?}");
}

/// The ordering exception (task #482, LESSONS: "POSIX redirect order is
/// observable at the filesystem"): the source-order rule holds **within** each
/// pass, not across their boundary — a magic def's open runs at the resolver's
/// point in the walk, so a **failing** magic def no longer stops the pre-open
/// pass from opening the defs **after** it. Bash's columns (5.3.9,
/// `run_fd3_closed`, measured 2026-11-11): `echo e > z 2> /dev/fd/3 > w` prints
/// `rc=1` (its per-command failure; the script continues), leaves `z` empty and
/// **no** `w` — the failing def stops it before `w` is opened;
/// `echo e 1>&- 2> /dev/fd/1 > w` prints `rc=1` and creates **nothing**;
/// `set -C; echo e 3> z 2> /dev/fd/3` refuses with `cannot overwrite existing
/// file` (its stat at apply time lands on `z`, a regular file) and leaves `z`
/// empty. fdshell's side, pinned: the pass opens the later defs first, and its
/// failing def fails the command (status 1) while the shell continues (task
/// #179, at bash's rc) — and the `set -C` row now agrees with bash too: the
/// resolver's stripped-flag open lands on `z` (the preceding def's fd, through
/// the table) and its `fstat` refuses, so the command fails with `rc=1` and
/// `z` stays empty. The magic-target row that used to lose the refusal is
/// `set_c_on_an_expanded_magic_target_loses_the_refusal_to_the_pipe`.
#[test]
fn a_failing_magic_open_no_longer_stops_a_later_target() {
    let dir = scratch("redirect-magic_fail_order");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run_fd3_closed(&format!(
        "cd {dir}; echo e > z 2> /dev/fd/3 > w; echo rc=$?"
    ));
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err:?}");
    assert!(err.contains("redirect"), "stderr={err:?}");
    assert_eq!(
        std::fs::read(std::path::Path::new(dir).join("z")).unwrap(),
        b"",
        "the earlier def's open landed before the failing one"
    );
    assert_eq!(
        std::fs::read(std::path::Path::new(dir).join("w")).unwrap(),
        b"",
        "the pass opened `w` before the resolver ran the magic def's failed open"
    );
    let dir = scratch("redirect-magic_fail_close");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run_fd3_closed(&format!(
        "cd {dir}; echo e 1>&- 2> /dev/fd/1 > w; echo rc=$?"
    ));
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err:?}");
    assert!(err.contains("redirect"), "stderr={err:?}");
    assert_eq!(
        std::fs::read(std::path::Path::new(dir).join("w")).unwrap(),
        b"",
        "bash creates nothing here; fdshell's pass had opened `w` before the walk failed"
    );
    let dir = scratch("redirect-magic_fail_noclobber");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run_fd3_closed(&format!(
        "cd {dir}; set -C; echo e 3> z 2> /dev/fd/3; echo rc=$?"
    ));
    assert_eq!(
        (out.as_str(), code),
        ("rc=1\n", 0),
        "bash and fdshell both refuse at rc=1 for the command"
    );
    assert!(err.contains("noclobber"), "stderr={err:?}");
    assert_eq!(
        std::fs::read(std::path::Path::new(dir).join("z")).unwrap(),
        b"",
        "bash and fdshell agree on the filesystem state"
    );
}

#[test]
fn bare_write_redirect_quoted_operator_operand_is_a_file() {
    let dir = scratch("redirect-qwrite");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run(&format!("cd {dir}; echo hi > \"&f\"; cat \"&f\""));
    let body = std::fs::read_to_string(std::path::Path::new(dir).join("&f")).unwrap();
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert_eq!(body, "hi\n");
}

#[test]
fn bare_read_redirect_quoted_operator_operand_is_a_file() {
    let dir = scratch("redirect-qread");
    let dir = dir.to_str().unwrap();
    std::fs::write(std::path::Path::new(dir).join("&f"), b"data\n").unwrap();
    let (out, err, code) = run(&format!("cd {dir}; cat < \"&f\""));
    assert_eq!((out.as_str(), code), ("data\n", 0), "stderr={err:?}");
}

#[test]
fn bare_append_redirect_quoted_operator_operand_appends() {
    let dir = scratch("redirect-qappend");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run(&format!(
        "cd {dir}; echo a >> \"&f\"; echo b >> \"&f\"; cat \"&f\""
    ));
    assert_eq!((out.as_str(), code), ("a\nb\n", 0), "stderr={err:?}");
}

#[test]
fn numbered_readwrite_clobber_quoted_operator_operands_are_files() {
    let dir = scratch("redirect-qforms");
    let dir = dir.to_str().unwrap();
    // `3>` and `<>` redirect fd 3 / fd 0 — stdout keeps `hi`, and the operand
    // keeps its content (`<>` opens read-write, writing nothing); `>|` and `>`
    // redirect stdout into it. All four open the `&`-leading file (bash rc 0).
    std::fs::write(std::path::Path::new(dir).join("&f<>"), b"keep\n").unwrap();
    for (op, want_out, want_body) in [
        ("3>", "hi\n", ""),
        ("<>", "hi\nkeep\n", "keep\n"),
        (">|", "hi\n", "hi\n"),
        (">", "hi\n", "hi\n"),
    ] {
        let (out, err, code) = run(&format!(
            "cd {dir}; echo hi {op} \"&f{op}\"; cat \"&f{op}\""
        ));
        let body =
            std::fs::read_to_string(std::path::Path::new(dir).join(format!("&f{op}"))).unwrap();
        assert_eq!((out.as_str(), code), (want_out, 0), "{op}: stderr={err:?}");
        assert_eq!(body, want_body, "{op}");
    }
}

#[test]
fn combined_redirect_quoted_operator_operand_is_a_file() {
    let dir = scratch("redirect-qcombined");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run(&format!("cd {dir}; echo hi &> \"&f\"; cat \"&f\""));
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    let (out, err, code) = run(&format!(
        "cd {dir}; echo a &>> \"&g\"; echo e 2>&1 &>> \"&g\"; cat \"&g\""
    ));
    assert_eq!((out.as_str(), code), ("a\ne\n", 0), "stderr={err:?}");
}

#[test]
fn partially_quoted_operator_operand_is_a_file() {
    // `"&"f`: the quoted leading byte is what the mask gate reads; the word
    // is `&f` and bash creates the file `&f` (rc 0).
    let dir = scratch("redirect-qpartial");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run(&format!("cd {dir}; echo hi > \"&\"f; cat \"&f\""));
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
}

#[test]
fn multi_redirect_quoted_operator_operands_match_bash() {
    let dir = scratch("redirect-qmulti");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run(&format!(
        "cd {dir}; echo seed > \"&f\"; cat > \"&f\" < \"&f\""
    ));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run(&format!("cd {dir}; cat >> \"&f\" << \"Q\"\nbody\nQ"));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let body = std::fs::read_to_string(std::path::Path::new(dir).join("&f")).unwrap();
    assert_eq!(body, "body\n", "the `>` truncated, the heredoc appended");
    let (out, err, code) = run(&format!("cd {dir}; cat <<< \">x\" 2> \"&g\""));
    assert!(
        std::path::Path::new(dir).join("&g").exists(),
        "the stderr redirect created its file"
    );
    assert_eq!((out.as_str(), code), (">x\n", 0), "stderr={err:?}");
}

#[test]
fn unquoted_operator_operands_stay_syntax_errors() {
    // The unquoted operands keep their current rc: bash gives rc 2 for the
    // `&`/`<`/`>` shapes (fdshell's parse error is rc 1), `> ""&f` is bash's
    // `>` taking `""` then `&` as a control operator (rc 127), and `> %v` /
    // `<<< %v` is fdshell's deliberate `%`-namespace guard arm (POSIX_COMPATIBILITY:
    // the spaced `%var` operand is rejected so it never silently creates a file
    // named `%v`; where bash creates it, rc 0). The quoted empty operand
    // `> ""` stays the guard's empty arm by the **family split** of task #330:
    // the path families pass the guard's raw-span flag as `false`, so the
    // quoted pair that delimits a here-document (`<< ""`, task #330) is not a
    // path operand here. bash parses `> ""` and fails at the open
    // (`bash: : No such file`, rc 1); fdshell's rc 1 is the parse — the rc
    // agrees, only the message differs.
    for script in [
        "cat > &f",
        "cat > &\"f\"",
        "cat > \"\"&f",
        "cat > %v",
        "cat <<< %v",
        "cat > \"\"",
    ] {
        let dir = scratch("redirect-unquoted");
        let dir = dir.to_str().unwrap();
        let (out, err, code) = run(&format!("cd {dir}; {script}"));
        let files: Vec<_> = std::fs::read_dir(dir).unwrap().collect();
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains("invalid redirect"), "{script}: stderr={err:?}");
        assert!(
            files.is_empty(),
            "{script}: the rejected operand created a file in {dir:?}"
        );
    }
}

/// Task #530 (bug #475): a **quoted separator word as a bare operand** is the file
/// name, exactly as bash reads it. The shared bare-operand guard
/// (`scan::heredoc::op::invalid_delimiter`) read its `;`/`|` arms as **text**, one
/// family at a time, so the path families rejected `> ";"` where bash writes the file
/// `;`. The arms now answer through the operand's own quote mask — the ONE predicate
/// the guard's operator-byte arm already used — so all three families answer alike: the
/// here-doc family keeps task #336's `cat << ";"` delimiter (pinned in
/// `tests/heredoc.rs::a_quoted_delimiter_may_be_a_separator_word`), and the path
/// families take the word as their file.
///
/// Every row is `bash -c` 5.3.9 and this tree's build, measured 2026-11-06 in a
/// scratch dir; the listing and the file's body are the asserts. The escape spellings
/// need no gate (`\;`, `\&` keep the pair in the word text, `parse/token/escape.rs`)
/// and stay parity; `> "|z"` is parity because no whole-word arm reads a longer text.
/// Two rows keep their own owners and are pinned as measured: `> %v` is fdshell's
/// `%`-namespace guard (`unquoted_percent_targets_stay_fd_variable_lookups`,
/// POSIX_COMPATIBILITY "`%` is a file descriptor namespace") and `> ""` the **empty**
/// arm's raw-span gate (`quoted_empty_target_stays_a_parse_error` — an empty quoted
/// region has no mask bit, which is why that arm cannot read the mask).
#[test]
fn a_quoted_separator_operand_is_the_file_name() {
    let dir = scratch("redirect-qsep_operand");
    let dir = dir.to_str().unwrap();
    for (script, want_file, body, stdout) in [
        ("echo x > \";\"", ";", "x\n", ""),
        ("echo x > ';'", ";", "x\n", ""),
        ("echo x > \\;", ";", "x\n", ""),
        ("echo x > \"|\"", "|", "x\n", ""),
        ("echo x > \"|z\"", "|z", "x\n", ""),
        ("echo x > \"&\"", "&", "x\n", ""),
        ("echo x > \\&", "&", "x\n", ""),
        ("echo x >> \";\"", ";", "x\n", ""),
        ("echo x &> \";\"", ";", "x\n", ""),
        // `<>` opens for reading and writing and never truncates: the file is born
        // empty, and `x` reaches stdout.
        ("echo x <> \";\"", ";", "", "x\n"),
        ("echo x > \";\" ; echo after", ";", "x\n", "after\n"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (out.as_str(), code),
            (stdout, 0),
            "{script}: stderr={err:?}"
        );
        assert_eq!(
            created(&files),
            vec![want_file.to_string()],
            "{script}: {files:?}"
        );
        assert_eq!(
            std::fs::read(std::path::Path::new(dir).join(want_file)).unwrap(),
            body.as_bytes(),
            "{script}: the body of the file `{want_file}`"
        );
    }
    // `<` takes the quoted word as the name to **open**, so the row is the open
    // failure bash reports: rc 1 both, and both say the file is not there — bash
    // `bash: line 1: ;: No such file or directory`, fdshell its own chain ending in
    // `No such file or directory` (STYLE §4.7).
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "cat < \";\"");
    assert_eq!((out.as_str(), code), ("", 1), "bash agrees on the number");
    assert!(
        err.contains("No such file or directory"),
        "the chain must name the cause: {err:?}"
    );
    assert!(created(&files).is_empty(), "{files:?}");
    // The two documented divergences, restated here so the table is complete:
    // bash creates `%v` (rc 0) and fails the open of `""` (rc 1); fdshell parses both
    // as the guard's arms — the `%` arm unconditionally, the empty arm by its span
    // flag — and creates nothing, rc 1 for each.
    for (script, want_code) in [("echo x > %v", 1), ("echo x > \"\"", 1)] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (out.as_str(), code),
            ("", want_code),
            "{script}: stderr={err:?}"
        );
        assert!(err.contains("invalid redirect"), "{script}: {err:?}");
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
}

// --- quoted bytes end a redirect operator (tasks #250, #264) -----------------
//
// POSIX XCU 2.9.1 builds a redirection out of **unquoted** bytes: the
// io-number digits and every operator byte. A quote byte ends the operator
// and begins the word, so a fully quoted word — and any word with a quote
// byte in its operator — is a plain argument. The parsers gate on the
// token's quote mask (`redirect::quoted_bytes`, subsuming #250's `fq` flag).
// Every value below is `bash -c` (5.3.9) and this tree's build, measured
// 2026-10-20 in a scratch dir; the scratch listing is the assert that kills
// the redirect arms.

/// Run `script` in `dir` and assert its stdout/rc plus the bash-measured fact
/// that the fully quoted `&>`-family word created **no** file.
fn assert_word_opens_no_file(dir: &str, script: &str, want_out: &str) {
    let (out, err, code) = run(&format!("cd {dir}; {script}"));
    assert_eq!(
        (out.as_str(), code),
        (want_out, 0),
        "{script}: stderr={err:?}"
    );
    let files: Vec<_> = std::fs::read_dir(dir).unwrap().collect();
    assert!(
        files.is_empty(),
        "{script}: the fully quoted word created a file in {dir:?}"
    );
}

#[test]
fn fully_quoted_combined_word_is_an_argument() {
    let dir = scratch("redirect-fq_combined");
    let dir = dir.to_str().unwrap();
    for (word, want) in [
        ("'&>q.txt'", "&>q.txt\n"),
        ("\"&>q.txt\"", "&>q.txt\n"),
        ("'&>>q.txt'", "&>>q.txt\n"),
    ] {
        assert_word_opens_no_file(dir, &format!("echo {word}"), want);
    }
}

#[test]
fn fully_quoted_bare_combined_operator_is_an_argument() {
    // The bare arms take the next token as their operand: both words stay
    // arguments, and bash opens nothing.
    let dir = scratch("redirect-fq_bare");
    let dir = dir.to_str().unwrap();
    for (script, want) in [
        ("echo hi '&>' f", "hi &> f\n"),
        ("echo hi '&>>' f", "hi &>> f\n"),
    ] {
        assert_word_opens_no_file(dir, script, want);
    }
}

#[test]
fn fully_quoted_pidvar_word_is_an_argument() {
    // The unquoted `&>&p` form *backgrounds* its command, which is what makes
    // the full-stdout assert the discriminator: the ungated tree eats the
    // literal word and prints `tail\nhi\n`, the gated tree keeps the literal
    // and prints it first. Probing the pid variable asserts nothing —
    // measured, it reads empty for a `&>&p` job too.
    let dir = scratch("redirect-fq_pidvar");
    let dir = dir.to_str().unwrap();
    for (word, want) in [
        ("'&>&p'", "hi &>&p\ntail\n"),
        ("'&>|&p'", "hi &>|&p\ntail\n"),
    ] {
        let script = format!("echo hi {word}; builtin echo tail");
        assert_word_opens_no_file(dir, &script, want);
    }
}

#[test]
fn fully_quoted_bare_combined_operator_with_a_heredoc_is_an_argument() {
    // The byte-level heredoc scan honors quotes, so the body was already one
    // region; the token layer turned the quoted `&>` into a bare operator that
    // took the next word (`b`) — or the `<<EOF` itself, the second row's
    // `invalid redirect` parse error (rc 1) — as its operand. After the gate
    // the two layers count the same words and the line runs, as bash does.
    let dir = scratch("redirect-fq_heredoc");
    let dir = dir.to_str().unwrap();
    for (script, want) in [
        ("echo a '&>' b <<EOF\nbody\nEOF", "a &> b\n"),
        ("echo '&>' <<EOF\nbody\nEOF", "&>\n"),
    ] {
        assert_word_opens_no_file(dir, script, want);
    }
}

#[test]
fn quoted_combined_operator_bytes_are_an_argument() {
    // Task #264 flips the deviation #250 pinned as-is: a quote byte inside
    // the `&>` operator ends the operator (POSIX XCU 2.9.1 reads only
    // unquoted operator bytes), so the word is an argument. `'&>'f` is bash
    // parity: bash prints `&>f` and opens nothing (measured 2026-10-20).
    // `"&">y` is the documented divergence: bash splits the word at the
    // unquoted `>` and writes `y` = `x &`; fdshell never splits a word at an
    // operator byte, so the whole word prints (`POSIX_COMPATIBILITY.md`
    // "Operators are recognized at word starts", the word-split family).
    let dir = scratch("redirect-partial_operator_word");
    let dir = dir.to_str().unwrap();
    assert_word_opens_no_file(dir, "echo '&>'f", "&>f\n");
    assert_word_opens_no_file(dir, "echo x \"&\">y", "x &>y\n");
    // The append and var twins: `'&>>'f` and `'&>'%v` print their literal
    // text in bash, and the gate keeps them arguments here too — the `%v`
    // twin no longer dies on the unset fd variable (bash rc 0).
    assert_word_opens_no_file(dir, "echo a '&>>'f", "a &>>f\n");
    assert_word_opens_no_file(dir, "echo a '&>'%v", "a &>%v\n");
}

// --- an io-number glued to `&>` / `&>>` stays word data (task #314) ----------
//
// bash's `io_number` is digits **immediately** before a `<`/`>` operator byte,
// so digits glued to `&>` are an ordinary word in bash's grammar too: bash
// reads `cat 3&>f` as the word `3`, the plain combined operator `&>`, and the
// operand `f` — and it is the *word split* that files both streams. fdshell
// never splits a word at an operator byte (`parse/bg_redirect.rs` opens with
// `strip_prefix(b"&>")`), so the whole token is one argument and nothing
// opens: the divergence is the split, never the descriptor. The quoting gate
// is the same gate, so the quote/escape rows below ride it unchanged. Every
// value is `bash -c` (5.3.9) and this tree's build, measured 2026-12-01 in a
// scratch dir, one dir per row group with `clean` between rows. External
// `cat` wording is matched with `contains` on the word — its quoting of `&`
// and `>` is not ours — so rc, stdout and the created-set stay the primary
// asserts.

#[test]
fn an_io_number_glued_to_the_combined_operator_stays_one_word() {
    let dir = seeded("ionumber_glued");
    let dir = dir.to_str().unwrap();
    // The token is one argument of the external command: rc 1, nothing created,
    // the report names the whole token. bash files `f` / `%v` with its own
    // `cat: 3: No such file or directory` report.
    for (script, word) in [
        ("cat 3&>f", "cat: '3&>f'"),
        ("cat 3&>>f", "cat: '3&>>f'"),
        ("cat 3&>%v", "cat: '3&>%v'"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains(word), "{script}: stderr={err:?}");
        assert!(created(&files).is_empty(), "{script}: bash files the word");
    }
    // An `echo` word prints the whole token, and still opens nothing: bash
    // files `x 3` and `a 3` (its io-number arm never sees the digit).
    for (script, want) in [
        ("echo x 3&>f", "x 3&>f\n"),
        ("echo a 2>&1 3&>f", "a 3&>f\n"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
        assert!(created(&files).is_empty(), "{script}: bash files it");
    }
    // A space in front of the operand splits the words but not the rule: the
    // token stays word data, so `cat` gets two words and opens nothing, while
    // bash — reading its operator at the split — files both streams in `f`.
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "cat 3&> f");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(
        err.contains("cat: '3&>'") && err.contains("cat: f:"),
        "stderr={err:?}"
    );
    assert!(
        created(&files).is_empty(),
        "bash: `f` holds its own cat report"
    );

    // The quote-mask and escape rows ride the existing gate (bash splits the
    // word and files `a 3`; `3&">f"` backgrounds at the `&` and runs `>f`, so
    // bash answers rc 127 `>f: command not found`). `echo a 3"&>f"` — the one
    // row whose operator bytes are all quoted — is plain **bash parity**.
    let qdir = scratch("redirect-ionumber_quote");
    let qdir = qdir.to_str().unwrap();
    for script in [
        "echo a \"3\"&>f",
        "echo a 3&\">f\"",
        "echo a 3&>\"f\"",
        "echo a 3\"&>f\"",
        "echo a \\3&>f",
    ] {
        assert_word_opens_no_file(qdir, script, "a 3&>f\n");
    }
    // The pidvar arm must not fire on a digit-prefixed word, and the pin shows
    // the word was not eaten: the line prints it, then `tail` prints. bash
    // rejects the line outright (rc 2, syntax error at the `&`).
    assert_word_opens_no_file(qdir, "echo a 3&>&p; builtin echo tail", "a 3&>&p\ntail\n");

    // The async spelling: the job record plus the filesystem are the only
    // observables (LESSONS: "A background-job pin must pin the **job record**,
    // never the output"), so the row ends with `wait` and asserts rc and the
    // listing. bash files `f` with its own report at rc 0.
    let (out, err, code) = run_cwd(dir, "cat 3&>f &\nwait");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert!(err.contains("cat: '3&>f'"), "stderr={err:?}");
    assert!(
        created(&listing(dir)).is_empty(),
        "bash files its own report"
    );

    // The spaced controls show where the rule stops: with the operator at a real
    // word start fdshell claims it, and bash's digit is an ordinary argument
    // there too (its io-number needs the digits adjacent to the operator byte),
    // so the rows are **bash parity**, byte-for-byte. The last row's body is the
    // external `cat`'s report.
    for (script, want, rc, want_body) in [
        ("echo x 3 &>f", "", 0, "x 3\n"),
        ("echo x 3 &>>f", "", 0, "x 3\n"),
        ("cat 3 &>f", "", 1, "cat: 3: No such file or directory\n"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: stderr={err:?}");
        assert_eq!(created(&files), names(&["f"]), "{script}: bash parity");
        assert_eq!(body(dir, "f"), want_body, "{script}: bash parity");
    }
}

// --- the partial-quoting family, task #264 -----------------------------------
//
// POSIX XCU 2.9.1: `<redirection> ::= [[io-number] redirection-operator] word`
// over **unquoted** bytes. A quoted first operator byte makes the whole word
// an argument; a quoted *continuation* byte ends the operator there and the
// rest is the operand word; quoted digits are no io-number, so the operator
// takes its default descriptor. Every row is `bash -c` (5.3.9) and this
// tree's build, measured 2026-10-20, each shell in its own scratch dir.

#[test]
fn quoted_operator_byte_is_an_argument() {
    // R1, first operator byte quoted: bash prints the literal and opens
    // nothing; the gate makes fdshell do exactly that (bash parity).
    let dir = scratch("redirect-q_op_first");
    let dir = dir.to_str().unwrap();
    for (script, want) in [
        ("echo y 2'>'g2", "y 2>g2\n"),
        ("echo w 1'>'g4", "w 1>g4\n"),
        ("echo a 1\">\"f", "a 1>f\n"),
        ("echo a 1\">f\"g", "a 1>fg\n"),
        ("echo a 1'>>'g", "a 1>>g\n"),
        ("echo a 1'<>'g", "a 1<>g\n"),
        ("echo a '>'f", "a >f\n"),
        ("echo a '>>'f", "a >>f\n"),
        ("echo a '>|'f", "a >|f\n"),
        ("echo a 2'>&1'", "a 2>&1\n"),
    ] {
        assert_word_opens_no_file(dir, script, want);
    }
}

#[test]
fn quoted_clobber_byte_is_an_argument() {
    // The `>|` twin of the same rule, with and without `noclobber`: bash
    // prints `a 1>|f` and opens nothing in both.
    let dir = scratch("redirect-q_clobber");
    let dir = dir.to_str().unwrap();
    assert_word_opens_no_file(dir, "echo a 1\">|\"f", "a 1>|f\n");
    assert_word_opens_no_file(dir, "set -o noclobber; echo a 1\">|\"f", "a 1>|f\n");
}

#[test]
fn quoted_dup_byte_makes_the_operand_a_path() {
    // R1's continuation clause: the quoted `&` ends the operator, so the
    // operand is the *word* from that byte — bash opens the files `&1` and
    // `&f` (measured: `&1` empty from fd 2, `&f` = `a` from fd 1).
    let dir = scratch("redirect-q_dup_path");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run(&format!("cd {dir}; echo a 2>\"&\"1"));
    assert_eq!((out.as_str(), code), ("a\n", 0), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("&1")).unwrap(),
        "",
        "fd 2 opens the file `&1`"
    );
    let (out, err, code) = run(&format!("cd {dir}; echo a >\"&\"f"));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("&f")).unwrap(),
        "a\n",
        "fd 1 opens the file `&f`"
    );
}

#[test]
fn quoted_read_operator_is_an_argument() {
    // `<` first byte quoted: bash prints the literal (rc 0) and `cat` takes
    // the word as its *file argument* — the report names the argument, not a
    // redirect open. rc 1 → rc 0 flips (`echo a '<'f`) and the report-text
    // flip (`cat "<f_in"x`) are the intentional ones (bash parity).
    let dir = scratch("redirect-q_read");
    let dir = dir.to_str().unwrap();
    assert_word_opens_no_file(dir, "echo a '<'f", "a <f\n");
    let (out, err, code) = run(&format!("cd {dir}; cat \"<f_in\"x"));
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(
        err.contains("<f_inx"),
        "the report names the argument: {err:?}"
    );
    // The mixed row: the quoted-`>` word is an argument; the `<` word stays
    // a redirect of the *word* `1h` (unquoted `<`), which fails to open —
    // rc 1 in both shells (bash reports `1h: No such file`, fdshell the
    // redirect open; the message text is fdshell's chain).
    let (out, err, code) = run(&format!("cd {dir}; cat 2'>'g <'1'h"));
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    let files: Vec<_> = std::fs::read_dir(dir).unwrap().collect();
    assert!(files.is_empty(), "the failed open created no file: {err:?}");
}

#[test]
fn quoted_io_number_takes_the_default_descriptor() {
    // R2: quoted digits are no io-number, so `>` / `>|` take their default
    // fd 1 — the file gets the stdout and stdout goes empty (fd 1 really
    // moved). The surviving divergence is the *argument list*: bash splits
    // `'2'>g` into the argument `2` plus the operator, so bash's `g` =
    // `x 2` (POSIX_COMPATIBILITY "Operators are recognized at word starts").
    let dir = scratch("redirect-q_fd");
    let dir = dir.to_str().unwrap();
    for (script, file, want) in [
        ("echo x '2'>g", "g", "x\n"),
        ("echo x \"2\">g", "g", "x\n"),
        ("echo a \"2\">|f", "f", "a\n"),
    ] {
        let (out, err, code) = run(&format!("cd {dir}; {script}"));
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(
            std::fs::read_to_string(std::path::Path::new(dir).join(file)).unwrap(),
            want,
            "{script}: the default fd 1 moved into `{file}`"
        );
        std::fs::remove_file(std::path::Path::new(dir).join(file)).ok();
    }
}

#[test]
fn quoted_io_number_keeps_the_clobber_parity() {
    // `'1'>|f` is bash-parity today and stays it: the `>|` bytes are unquoted
    // (the redirect stands, the `|` is absorbed by `clobber_word` at byte
    // level too), the quoted digit is no io-number, so fd 1 — the descriptor
    // bash used — is clobbered. bash's `f` = `a 1` is the argument-list
    // divergence; fdshell's `f` = `a`.
    let dir = scratch("redirect-q_clobber_parity");
    let dir = dir.to_str().unwrap();
    for script in ["echo a '1'>|f", "set -o noclobber; echo a '1'>|f"] {
        let (out, err, code) = run(&format!("cd {dir}; {script}"));
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(
            std::fs::read_to_string(std::path::Path::new(dir).join("f")).unwrap(),
            "a\n",
            "{script}: fd 1 clobbered `f`"
        );
        std::fs::remove_file(std::path::Path::new(dir).join("f")).ok();
    }
}

#[test]
fn bare_quoted_operator_is_an_argument() {
    // `1'>'` is the bare-token shape of R1: rc 1 `invalid redirect syntax`
    // (the operator bailing on its missing operand) flips to rc 0 printing
    // `hi 1>`, the bash parity the task measured.
    let dir = scratch("redirect-bare_quoted");
    let dir = dir.to_str().unwrap();
    assert_word_opens_no_file(dir, "echo hi 1'>'", "hi 1>\n");
}

#[test]
fn quoted_third_operator_byte_starts_no_background_job() {
    // The 3-byte arms (`&>>`, `&>&name`, `&>|&name`) gate their third byte
    // too: a word quoting it is an argument — it prints before the next
    // statement and records **no** background job (a shortened gate turns the
    // pidvar words into jobs, whose output arrives after `tail`). bash
    // splits the leading `&` into a control operator here (the word-split
    // family: rc 0/2 with syntax noise, `&p`/`|` files); fdshell's word rule
    // keeps the whole word an argument, measured 2026-10-20.
    let dir = scratch("redirect-q_third");
    let dir = dir.to_str().unwrap();
    for (script, want) in [
        ("echo &\">\">f; echo tail", "&>>f\ntail\n"),
        ("echo &\">\"&p; echo tail", "&>&p\ntail\n"),
        ("echo &>\"&\"p; echo tail", "&>&p\ntail\n"),
        ("echo &>\"|\"&p; echo tail", "&>|&p\ntail\n"),
    ] {
        assert_word_opens_no_file(dir, script, want);
    }
}

#[test]
fn quoted_dup_ampersand_after_a_multi_digit_fd_opens_the_path() {
    // `12> "&" x`: the quoted `&` ends the operator, fd 12 opens the file
    // `&x` (empty) — bash creates the same file (measured 2026-10-20).
    let dir = scratch("redirect-q_multi_fd");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run(&format!("cd {dir}; echo a 12>\"&\"x"));
    assert_eq!((out.as_str(), code), ("a\n", 0), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("&x")).unwrap(),
        "",
        "fd 12 opens the file `&x`"
    );
}

#[test]
fn accepted_quoted_io_number_argument_list_divergences() {
    // What this task does NOT fix (the word-split family): fdshell never
    // splits a word at an operator byte, so the quoted digits never become
    // arguments. The descriptor is bash's (R2) but the argument list is
    // fdshell's, and the files differ from bash's by exactly the digits.
    // Pinned deliberately (POSIX_COMPATIBILITY "Operators are recognized at
    // word starts" owns the family).
    let dir = scratch("redirect-q_diverge");
    let dir = dir.to_str().unwrap();
    // bash: `g1 = "x 1"`.
    let (out, err, code) = run(&format!("cd {dir}; echo x '1'>g1"));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("g1")).unwrap(),
        "x\n",
        "bash's g1 = `x 1` (the word-split family)"
    );
    std::fs::remove_file(std::path::Path::new(dir).join("g1")).ok();
    // bash: `f` empty, `g = "a 1 2"` — two redirects, the last to fd 1 wins.
    let (out, err, code) = run(&format!("cd {dir}; echo a '1'>f '2'>g"));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("f")).unwrap(),
        "",
        "the earlier `>f` was opened and truncated"
    );
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("g")).unwrap(),
        "a\n",
        "bash's g = `a 1 2`"
    );
    std::fs::remove_file(std::path::Path::new(dir).join("f")).ok();
    std::fs::remove_file(std::path::Path::new(dir).join("g")).ok();
    // bash: `f = "1"` (`printf %s` gets the digit argument).
    let (out, err, code) = run(&format!("cd {dir}; printf %s '1'>f"));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("f")).unwrap(),
        "",
        "bash's f = `1` (the digit is an argument there, not here)"
    );
    // The `2'>'&3` word-split row: bash splits into `2>` + backgrounded `&3`
    // (stdout `a 2>`, rc 127); fdshell keeps the word an argument, rc 0.
    let (out, err, code) = run(&format!("cd {dir}; echo a 2'>'&3"));
    assert_eq!(
        (out.as_str(), code),
        ("a 2>&3\n", 0),
        "bash: `a 2>` + rc 127 (the word-split family), stderr={err:?}"
    );
}

// --- the redirect target is a substitution surface (task #278) --------------
//
// The target word goes through the word pipeline: `$( … )`, `` ` … ` ``,
// `$(( … ))`, `$name`, `${name…}`, `~` expand, the result is split on `IFS`,
// and every field is globbed (README "Redirection"). The target must expand to
// **exactly one** word: 0 words (`> $(true)`) and >1 (`n="a b"; > $n`) are
// bash's `ambiguous redirect`, and the glob-option policy applies per field
// (task #369). Every value below is `bash -c` 5.3.9
// and this tree's build, measured 2026-10-21 in a scratch dir seeded with
// `a1 a2 sub/`; the scratch listing is the assert.

/// A scratch dir seeded with `a1 a2 sub/`, the shape the glob rows need.
fn seeded(tag: &str) -> Scratch {
    let dir = scratch(&format!("redirect-{tag}"));
    for name in ["a1", "a2"] {
        std::fs::write(dir.join(name), b"").unwrap();
    }
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    dir
}

/// The sorted directory listing of `dir`.
fn listing(dir: &str) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_str().unwrap().to_string())
        .collect();
    files.sort();
    files
}

/// Run `script` in `dir` and return its `(stdout, stderr, rc)` plus the sorted
/// directory listing.
fn run_ls(dir: &str, script: &str) -> (String, String, i32, Vec<String>) {
    let (out, err, code) = run(&format!("cd {dir}; {script}"));
    (out, err, code, listing(dir))
}

/// `run_ls` through `run_fd3_closed`, for the one row whose expected output
/// depends on fd 3 being **closed** in the child's start state.
fn run_ls_fd3_closed(dir: &str, script: &str) -> (String, String, i32, Vec<String>) {
    let (out, err, code) = run_fd3_closed(&format!("cd {dir}; {script}"));
    (out, err, code, listing(dir))
}

/// The names `dir` holds beyond the seeded `a1 a2 sub`: what the script created.
fn created(files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|f| !matches!(f.as_str(), "a1" | "a2" | "sub"))
        .cloned()
        .collect()
}

/// Drop every file the rows create, keeping the seed: rows share one dir.
fn clean(dir: &str) {
    for name in created(&listing(dir)) {
        std::fs::remove_file(std::path::Path::new(dir).join(name)).ok();
    }
}

/// The expansions bash runs in a redirection word, each producing exactly one
/// name. `> $(echo f)` is the report's headline: bash writes `f`, and fdshell
/// used to create a file named `$(echo f)`. The arithmetic rows (task #213) are
/// the target's arith surface: `> $((1+1))` and the glued `>$((1+1))` both
/// write `2`, and an attached `$(( … ))` in a longer name writes the expanded
/// name (`>f$((1))` → `f1`). Every row is `bash -c` 5.3.20, measured 2026-12-10.
#[test]
fn substituted_target_creates_the_expanded_name() {
    let dir = seeded("sub_target");
    let dir = dir.to_str().unwrap();
    for (script, want, stdout) in [
        ("echo hi > $(echo f)", "f", ""),
        ("echo hi >$(echo f)", "f", ""),
        ("echo hi >> $(echo f)", "f", ""),
        ("echo hi >| $(echo f)", "f", ""),
        ("echo hi &> $(echo f)", "f", ""),
        // `<>` with no io-number is fd **0** (POSIX's `<> file` opens it for
        // reading and writing on the input side), so `echo` keeps stdout.
        ("echo hi <> $(echo f)", "f", "hi\n"),
        ("echo hi 2> $(echo f)", "f", "hi\n"),
        ("echo hi > `echo f`", "f", ""),
        ("echo hi > a`echo b`", "ab", ""),
        ("n=f; echo hi > $n", "f", ""),
        ("echo hi > ${n}", "f", ""),
        ("echo hi > pre$(echo mid)post", "premidpost", ""),
        ("echo hi > $(echo a)$(echo b)", "ab", ""),
        ("echo hi > $((1+1))", "2", ""),
        ("echo hi >$((1+1))", "2", ""),
        ("echo hi >f$((1))", "f1", ""),
        ("echo hi > a\\*b$(true)", "a*b", ""),
        ("echo hi >\\|$(echo f)", "|f", ""),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, &format!("n=f; {script}"));
        assert_eq!(
            (out.as_str(), code),
            (stdout, 0),
            "{script}: stderr={err:?}"
        );
        assert_eq!(created(&files), vec![want.to_string()], "{script}");
    }
}

/// The two quoted-target rules bash draws between the quote kinds: double
/// quotes do **not** suppress `$( … )` (`> "$(echo f)"` writes `f`), single
/// quotes do (`> '$(echo f)'` writes `$(echo f)`), and a quoted pattern byte
/// never globs (`> "$p"` with `p='a*'` writes the file `a*`). The same rule
/// governs `$(( … ))` (task #213): `> "$((1+1))"` writes `2` — quoting never
/// suppresses an arithmetic expansion — while `> '$((1+1))'` writes the literal
/// text. Every row is `bash -c` 5.3.20, measured 2026-12-10.
#[test]
fn quoted_target_rules_follow_the_quote_kind() {
    let dir = seeded("sub_quoted");
    let dir = dir.to_str().unwrap();
    for (script, want) in [
        ("echo hi > \"$(echo f)\"", "f"),
        ("echo hi > '$(echo f)'", "$(echo f)"),
        ("echo hi > \"$((1+1))\"", "2"),
        ("echo hi > '$((1+1))'", "$((1+1))"),
        ("echo hi > \"$(echo a; echo b)\"", "a\nb"),
        ("p='a*'; echo hi > \"$p\"", "a*"),
        ("echo hi > '~'", "~"),
        ("echo hi > ~\"\"", "~"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(created(&files), vec![want.to_string()], "{script}");
    }
}

/// The `ambiguous redirect` arms, 0 and >1 fields alike: nothing is created and
/// rc is 1. `$(echo \*)` shows the expansion being globbed **again**, `a*` the
/// two-match glob the rule has always covered.
#[test]
fn target_expanding_to_zero_or_several_fields_is_ambiguous() {
    let dir = seeded("sub_ambiguous");
    let dir = dir.to_str().unwrap();
    for script in [
        "n=\"a b\"; echo hi > $n",
        "echo hi > $(echo a; echo b)",
        "echo hi > $(true)",
        "n=; echo hi > $n",
        "set --; echo hi > $@",
        "echo hi > $(echo \"f g\")",
        "echo hi > $(echo \\*)",
        "echo hi > a*",
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains("ambiguous redirect"), "{script}: {err:?}");
        assert!(created(&files).is_empty(), "{script}: created a file");
    }
}

/// Every brace spelling in a redirect operand (task #324): bash's `worddef`
/// rule refuses it, rc 1, and **nothing** is opened — not the operand's own
/// targets, not a second redirect on the same command (`>{a,b} 2>z` leaves `z`
/// absent, because fdshell's guard runs on the pre-parse text, before the
/// parse). The message names the operand **as written**, quotes included, which
/// is what bash prints. Every row is `bash -c` 5.3.9, measured 2026-10-26.
#[test]
fn brace_expanded_redirect_operand_is_ambiguous() {
    let dir = seeded("brace_operand");
    let dir = dir.to_str().unwrap();
    for (script, operand) in [
        // the path arms, every operator, with and without an io-number prefix
        ("echo hi >{a,b}", "{a,b}"),
        ("echo hi > {a,b}", "{a,b}"),
        ("echo hi >>{a,b}", "{a,b}"),
        ("echo hi <{a,b}", "{a,b}"),
        ("echo hi <> {a,b}", "{a,b}"),
        ("echo hi >|{a,b}", "{a,b}"),
        ("echo hi 2>{a,b}", "{a,b}"),
        ("echo hi 2> {a,b}", "{a,b}"),
        ("exec 3<{a,b}", "{a,b}"),
        ("exec >{a,b}", "{a,b}"),
        // braces glued to the group stay one operand word, braces in a
        // substitution-bearing group count too
        ("echo hi >x{a,b}", "x{a,b}"),
        ("echo hi >{a,b}x", "{a,b}x"),
        ("echo hi >{a,b}c{d,e}", "{a,b}c{d,e}"),
        ("echo hi >{a,b}\"c\"", "{a,b}\"c\""),
        ("echo hi >'a'b{c,d}", "'a'b{c,d}"),
        ("echo hi >{a,$n}", "{a,$n}"),
        ("n=q; echo hi >{a,$n}", "{a,$n}"),
        // the sequence form, and a group whose words carry glob bytes
        ("echo hi >{a..b}", "{a..b}"),
        ("echo hi >{1..3}", "{1..3}"),
        ("echo hi >{a,b*}", "{a,b*}"),
        ("echo hi >{a,b,c}", "{a,b,c}"),
        // a second redirect on the command is not reached either
        ("echo hi >{a,b} 2>z", "{a,b}"),
        ("echo hi >{a,b} <&0", "{a,b}"),
        // the `%var` arms, the dup arms and the `/dev/fd` path arm
        ("echo hi >%{a,b}", "%{a,b}"),
        ("echo hi 3>%{a,b}", "%{a,b}"),
        ("cat >&%{a,b}", "%{a,b}"),
        ("cat <&%{a,b}", "%{a,b}"),
        ("cat <&{3,4}", "{3,4}"),
        ("cat >&{3,4}", "{3,4}"),
        ("cat 2>&{3,4}", "{3,4}"),
        ("cat <&{3..5}", "{3..5}"),
        ("cat <&{3,-}", "{3,-}"),
        ("cat <&{3,{4,5}}", "{3,{4,5}}"),
        ("cat <&{3,4}x", "{3,4}x"),
        ("exec 3<<<x 4<<<y; cat <&{3,4}", "{3,4}"),
        ("exec 3<<<x 4<<<y; exec 4<&{3,5}", "{3,5}"),
        ("echo hi > /dev/fd/{3,4}", "/dev/fd/{3,4}"),
        // the `&>` family, attached and bare
        ("echo hi &>{a,b}", "{a,b}"),
        ("echo hi &> {a,b}", "{a,b}"),
        ("echo hi &>>{a,b}", "{a,b}"),
        // zero non-empty words are ambiguous too
        ("echo hi >{,}", "{,}"),
        ("echo hi >{,,}", "{,,}"),
        // the guard wins over the parse error, and bash is a syntax error here
        // (fdshell's parse-error rc is 1, POSIX_COMPATIBILITY's rc-2 convention)
        ("cat > >{a,b}", "{a,b}"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(
            err.contains(&format!("ambiguous redirect: {operand}")),
            "{script}: stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: opened {files:?}");
    }
}

/// The operand rows bash accepts, and the shapes whose behaviour is **kept** as
/// a documented divergence (task #324): the attached one-non-empty-word form,
/// the brace words in an io-number prefix, the redirect that *precedes* the
/// ambiguous one (unopened, where bash opens it), and the `<&word` / `>&word`
/// operands that need a real expansion (task #370 owns them, and the brace
/// guard must not claim them — a word with no brace group never reaches the rule;
/// since task #461 the **parse** arm answers them, naming the literal word it
/// read). The **quoted** io-number prefix is no longer a divergence (task
/// #458): the operand offset is mapped into the raw span, so the quoted prefix
/// falls outside the rule *after* the mapping and both arms name `{a,b}` as
/// bash does. The fd arms pin **both** sides of the fd 3 state, each in a state
/// the test itself creates: the closed one through `run_ls_fd3_closed` (the
/// harness does not guarantee fd 3 is closed), the open one by occupying fd 3 in
/// the script.
#[test]
fn brace_expanded_redirect_operand_parity_rows() {
    let dir = seeded("brace_parity");
    let dir = dir.to_str().unwrap();
    // One expanded word is a normal target: bash opens it, fdshell opens it.
    for (script, want) in [
        ("echo hi >{a}", "{a}"),
        ("echo hi >x{a}y", "x{a}y"),
        ("echo hi >{a..a}", "a"),
        ("echo hi >'{a,b}'", "{a,b}"),
        ("echo hi >\"{a,b}\"", "{a,b}"),
        ("echo hi >{a\\,b}", "{a,b}"),
        ("echo hi >{ 1 , 2 }", "{"),
        ("echo hi > {,zz}", "zz"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(created(&files), vec![want.to_string()], "{script}");
    }
    // The attached `{,zz}`: bash counts the **non-empty** words of the operand
    // and opens `zz`; fdshell's textual rewrite yields `> >zz`, so the token is
    // a syntax error (rc parity, the only surviving rc-level divergence here).
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo hi >{,zz}");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("invalid redirect syntax"), "stderr={err:?}");
    assert!(created(&files).is_empty(), "bash opens `zz`: {files:?}");
    // A redirect that **precedes** the ambiguous one is not opened either: the
    // guard fires on the pre-parse text, so the whole command is refused before
    // any target is opened. Bash opens `out` first, then fails on `{a,b}`, so
    // the rc is parity and the file list is the kept divergence (#324).
    clean(dir);
    let (_out, err, code, files) = run_ls(dir, "echo x >out >{a,b}");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("ambiguous redirect: {a,b}"), "stderr={err:?}");
    assert!(created(&files).is_empty(), "bash opens `out`: {files:?}");
    // Braces in the io-number **prefix** expand to several redirect words
    // (POSIX_COMPATIBILITY "Operators are recognized at word starts"): bash
    // runs `cat 3` and `cat 4` (rc 1), fdshell runs `cat` with fds 3 and 4 on
    // `f` (rc 0). The operand rule must not reach the prefix.
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "cat {3,4}>f");
    assert_eq!(
        (out.as_str(), code),
        ("", 0),
        "cat {{3,4}}>f: stderr={err:?}"
    );
    assert_eq!(created(&files), vec!["f".to_string()], "cat {{3,4}}>f");
    // A **quoted** io-number prefix reaches the rule through the span↔token
    // offset map (#458): each stripped quote pair before the operand adds its
    // two delimiters, so the region starts after the prefix's quotes, the brace
    // is seen, and the row is bash parity (measured 2026-11-07): rc 1,
    // `ambiguous redirect: {a,b}`, nothing opened.
    for script in ["cat \"2\">{a,b}", "cat '2'>{a,b}", "echo x \"2\">{a,b}"] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(
            err.contains("ambiguous redirect: {a,b}"),
            "{script}: stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // The **dup** arm goes through the same map, so its message names the
    // operand alone — `{a,b}` — exactly what bash writes (measured 2026-11-07);
    // rc parity and nothing opened, as before.
    for script in ["echo x \"2\">&{a,b}", "echo x '2'>&{a,b}"] {
        clean(dir);
        let (_out, err, code, files) = run_ls(dir, script);
        assert_eq!(code, 1, "{script}: stderr={err:?}");
        assert!(
            err.contains("ambiguous redirect: {a,b}"),
            "{script}: stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // A `<&word` operand that is not a dup number never files a word: the answer
    // is bash's `ambiguous redirect` naming the word **as it was written** — the
    // open pass's reading now (task #370), which is why the expanded row below is
    // parity too. The brace guard still does not claim these operands (a word
    // with no brace group never reaches the rule). Nothing is created anywhere.
    for (script, word) in [("cat <&abc", "abc"), ("cat <&\"{3,4}\"", "{3,4}")] {
        clean(dir);
        let (_out, err, code, files) = run_ls(dir, &format!("n=1; {script}"));
        assert_eq!(code, 1, "{script}: stderr={err:?}");
        assert!(
            err.contains(&format!("ambiguous redirect: {word}")),
            "{script}: the parse arm names the word it read: {err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // The **expanded** `<&` operand is the same arm one step later: with `n=1`
    // the word is the number `1`, so fdshell dups fd 1 and `cat` reports
    // `Bad file descriptor` at rc 1 — full parity with bash, which reads the same
    // fd (task #370, measured 2026-12-13).
    clean(dir);
    let (_out, err, code, files) = run_ls(dir, "n=1; cat <&$n");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("Bad file descriptor"), "stderr={err:?}");
    assert!(created(&files).is_empty(), "{files:?}");
    // The `{,N}` rewrite gives the bare `&` family the **same** answer the bare
    // `>` family gives `{,zz}` (above): the textual rewrite yields `<& <&3`, and
    // an operand that starts with an operator byte is the operand guard's
    // `invalid redirect`. Bash counts the non-empty words instead (`{,3}: Bad
    // file descriptor` at rc 1 with fd 3 closed; it reads fd 3 with it open), so
    // the rc is parity on the closed row and the message is the divergence —
    // the family's, not the operator's.
    clean(dir);
    let (_out, err, code, files) = run_ls_fd3_closed(dir, "cat <&{,3}");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
    assert!(created(&files).is_empty());
    clean(dir);
    let (_out, err, code, files) = run_ls(dir, "exec 3<<<x; cat <&{,3}");
    assert_eq!((code, created(&files)), (1, names(&[])), "stderr={err:?}");
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
    // The `&>&name` pidvar arm carries no redirect operand, so a brace there is
    // an ordinary word (bash rejects the form outright: rc 2).
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo x &>&{a,b}");
    assert_eq!((out.as_str(), code), ("x\n", 0), "stderr={err:?}");
    assert!(created(&files).is_empty(), "bash: rc 2 syntax error");
    // `&>|` is no redirect either: fdshell keeps its parse error.
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo x &>|{a,b}");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("invalid redirect syntax"), "stderr={err:?}");
    assert!(created(&files).is_empty(), "bash: rc 2 syntax error");
}

/// The failed redirection fails only the command (task #179, bash parity): the
/// shell prints `after` and ends at rc 0, and no target of the ambiguous
/// operand is created.
#[test]
fn ambiguous_redirect_fails_the_command_and_continues() {
    let dir = seeded("sub_abort");
    let dir = dir.to_str().unwrap();
    let (out, err, code, files) = run_ls(dir, "echo hi > $(true); echo after");
    assert_eq!((out.as_str(), code), ("after\n", 0), "stderr={err:?}");
    assert!(err.contains("ambiguous redirect"), "stderr={err:?}");
    assert!(created(&files).is_empty());
    // The brace form is the same frame (task #324): the guard fires on the
    // pre-parse text, so the command fails before the body and no target of
    // the operand is created either.
    let (out, err, code, files) = run_ls(dir, "echo hi >{a,b}; echo after");
    assert_eq!((out.as_str(), code), ("after\n", 0), "stderr={err:?}");
    assert!(err.contains("ambiguous redirect: {a,b}"), "stderr={err:?}");
    assert!(created(&files).is_empty());
}

/// The redirect's glob at its own base with the shared no-match policy (task
/// #369): an unmatched pattern opens the pattern word and `set -f` passes the
/// pattern through, while `nullglob` deletes the word — 0 words is the
/// ambiguous redirect — and `failglob` errors naming the field, exactly as the
/// argument words obey them.
#[test]
fn unmatched_pattern_target_follows_the_glob_options() {
    let dir = seeded("sub_pattern");
    let dir = dir.to_str().unwrap();
    for (script, want) in [("echo hi > zzz*", "zzz*"), ("set -f; echo hi > a*", "a*")] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(created(&files), vec![want.to_string()], "{script}");
    }
    // The options now apply (the flipped rows, bash 5.3.20 measured
    // 2026-12-13): neither creates a file.
    for (script, want) in [
        (
            "shopt -s nullglob; echo hi > zzz*",
            "ambiguous redirect: zzz*",
        ),
        ("shopt -s failglob; echo hi > zzz*", "no match: zzz*"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains(want), "{script}: stderr={err:?}");
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // One match opens the match (`a1*` → `a1`), and an expansion landing in a
    // subdirectory opens there (`$d/x` → `sub/x`); both write into seeded
    // names, so the created-set stays empty and `cat` is the assert.
    for script in ["d=sub; echo hi > $d/x; cat sub/x", "echo hi > a1*; cat a1"] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (out.as_str(), code),
            ("hi\n", 0),
            "{script}: stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
}

/// The full glob-option matrix on target words (task #369), every row
/// measured against bash 5.3.20 on 2026-12-13 in a dir seeded `a1 a2 sub/`:
/// the policy is **per field** (`$(echo "zzz* w")` opens `w`), `failglob`
/// names the field while `nullglob`'s ambiguous names the word **as written**,
/// `set -f` outranks both, `dotglob` only touches the walk, a quoted pattern
/// byte never globs, and a failed redirect fails only the command (#179:
/// `echo after` prints at rc 0). The two `strict` rows have no bash
/// counterpart: they are pinned against README "Strict mode", the ban
/// firing **before** the policy.
#[test]
fn redirect_targets_obey_the_glob_option_matrix() {
    let dir = seeded("sub_matrix");
    let dir = dir.to_str().unwrap();
    // (script, rc, stdout, stderr substring, created)
    for (script, rc, want_out, err_want, files) in [
        ("echo hi > zzz*", 0, "", "", vec!["zzz*"]),
        ("set -f; echo hi > zzz*", 0, "", "", vec!["zzz*"]),
        // `set -f` answers the word verbatim: the list is never empty, so
        // the policy never runs.
        (
            "set -f; shopt -s failglob; echo hi > zzz*",
            0,
            "",
            "",
            vec!["zzz*"],
        ),
        // `dotglob` only touches the walk.
        ("shopt -s dotglob; echo hi > zzz*", 0, "", "", vec!["zzz*"]),
        // nullglob deletes the word: 0 words is the field-count rule.
        (
            "shopt -s nullglob; echo hi > zzz*",
            1,
            "",
            "ambiguous redirect: zzz*",
            vec![],
        ),
        // failglob names the field; both set, failglob wins.
        (
            "shopt -s failglob; echo hi > zzz*",
            1,
            "",
            "no match: zzz*",
            vec![],
        ),
        (
            "shopt -s nullglob; shopt -s failglob; echo hi > zzz*",
            1,
            "",
            "no match: zzz*",
            vec![],
        ),
        // A matched pattern is unaffected (writes the seeded `a1`).
        (
            "shopt -s nullglob; echo hi > a1*; cat a1",
            0,
            "hi\n",
            "",
            vec![],
        ),
        // Per field: the deleted half contributes 0 names, `w` its own.
        (
            "shopt -s nullglob; echo hi > $(echo \"zzz* w\")",
            0,
            "",
            "",
            vec!["w"],
        ),
        (
            "shopt -s nullglob; echo hi > $(echo \"zzz* zzz*\")",
            1,
            "",
            "ambiguous redirect",
            vec![],
        ),
        (
            "shopt -s failglob; echo hi > $(echo \"zzz* a1\")",
            1,
            "",
            "no match: zzz*",
            vec![],
        ),
        // The field is `sub/zzz*`; the ambiguous word is `$d/zzz*` as written.
        (
            "shopt -s nullglob; d=sub; echo hi > $d/zzz*",
            1,
            "",
            "ambiguous redirect: $d/zzz*",
            vec![],
        ),
        (
            "shopt -s failglob; d=sub; echo hi > $d/zzz*",
            1,
            "",
            "no match: sub/zzz*",
            vec![],
        ),
        // A quoted pattern byte never globs: the word is one literal name.
        (
            "p='zzz*'; shopt -s nullglob; echo hi > \"$p\"",
            0,
            "",
            "",
            vec!["zzz*"],
        ),
        // The failure fails only the command (#179).
        (
            "shopt -s nullglob; echo hi > zzz*; echo after",
            0,
            "after\n",
            "ambiguous redirect: zzz*",
            vec![],
        ),
        // Strict's own rows (README "Strict mode"): the policy runs at the
        // pinned `%CWD` base, and the absolute ban fires **before** it.
        (
            "shopt -s strict; shopt -s failglob; echo hi > zzz*",
            1,
            "",
            "no match: zzz*",
            vec![],
        ),
        (
            "shopt -s strict; shopt -s failglob; echo hi > /etc/zzz*",
            1,
            "",
            "absolute",
            vec![],
        ),
    ] {
        clean(dir);
        let (out, err, code, got) = run_ls(dir, script);
        assert_eq!(
            (out.as_str(), code),
            (want_out, rc),
            "{script}: stderr={err:?}"
        );
        if !err_want.is_empty() {
            assert!(err.contains(err_want), "{script}: stderr={err:?}");
        }
        assert_eq!(created(&got), files, "{script}");
    }
}

/// The leading `~` of a target expands (bash: `> ~` opens `$HOME` and fails
/// `Is a directory`), a `~name` stays literal (no password database here), and
/// a quoted tilde stays literal (task #269's rule, same mask).
#[test]
fn tilde_in_a_target_expands_with_its_own_rules() {
    let dir = seeded("sub_tilde");
    let dir = dir.to_str().unwrap();
    for (script, want) in [
        ("echo hi > ~x", "~x"),
        ("n=f; echo hi > ~$n", "~f"),
        ("echo hi > ~/sub/x", ""),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, &format!("HOME={dir}; {script}"));
        if want.is_empty() {
            // `~/sub/x` opens under the expanded HOME: one level deep, so the
            // top-level listing is unchanged and the open succeeds.
            assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
            assert!(created(&files).is_empty(), "{script}: {files:?}");
            continue;
        }
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(created(&files), vec![want.to_string()], "{script}");
    }
    clean(dir);
    let (out, err, code, files) = run_ls(dir, &format!("HOME={dir}; echo hi > ~"));
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "bash: `/home/…: Is a directory', rc 1; stderr={err:?}"
    );
    assert!(
        err.contains("Is a directory"),
        "bash: '…: Is a directory'; stderr={err:?}"
    );
    assert!(
        created(&files).is_empty(),
        "the expanded HOME is the dir itself"
    );
}

/// The leaf frame of an open failure renders the standard description — bash
/// 5.3.9 spells each row this way (measured: rc 1 in both shells, nothing
/// created): `dir: Is a directory`, `reg/x: Not a directory`, `loop: Too many
/// levels of symbolic links`, `<300 x's>: File name too long`. Substrings, not
/// whole lines (the frames are ANSI-wrapped). The `EACCES` row
/// (`Permission denied`) is environment-dependent — the sandbox runs as root
/// and writes a `000` file (`openat2_path.rs::can_read`) — so it is pinned by
/// the sys table pin `display_renders_standard_descriptions`, not here.
///
/// Every row also names its target, as bash does (task #462): the frame is
/// `failed to open redirection path '<target>'`, so the same substring test
/// covers the word bash prints before the colon.
#[test]
fn open_failures_render_their_standard_descriptions() {
    let (file, scratch) = temp_path("errno_leaf");
    let dir = scratch.to_path_buf();
    std::fs::write(&file, b"").unwrap();
    let link = dir.join("loop");
    std::os::unix::fs::symlink("loop", &link).unwrap();
    for (target, want) in [
        (dir.to_str().unwrap().to_string(), "Is a directory"),
        (format!("{file}/x"), "Not a directory"),
        (
            link.to_str().unwrap().to_string(),
            "Too many levels of symbolic links",
        ),
        (
            dir.join("x".repeat(300)).to_str().unwrap().to_string(),
            "File name too long",
        ),
    ] {
        let (out, err, code) = run(&format!("echo hi > {target}"));
        assert_eq!(
            (out.as_str(), code),
            ("", 1),
            "{target}: bash says '{want}'; stderr={err:?}"
        );
        assert!(err.contains(want), "bash says '{want}'; stderr={err:?}");
        assert!(
            err.contains(target.as_str()),
            "bash names the target; stderr={err:?}"
        );
    }
    // Nothing was created: only the seeded file and the seeded symlink are left.
    let mut left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_str().unwrap().to_string())
        .collect();
    left.sort();
    assert_eq!(left, vec!["errno_leaf.txt".to_string(), "loop".to_string()]);
}

/// The target expands in the **pipeline child** too, where the open happens in
/// the forked stage: a `$( … )` there forks a grandchild (the shape argument
/// substitution already has in the child).
#[test]
fn pipeline_stage_target_expands_in_the_child() {
    let dir = seeded("sub_pipe");
    let dir = dir.to_str().unwrap();
    let (out, err, code, files) = run_ls(dir, "echo a | echo b > $(echo f)");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), vec!["f".to_string()]);
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("f")).unwrap(),
        "b\n"
    );
}

/// `exec >$(echo f)` has no command to run, so the redirection (and its
/// expansion) stays for the rest of the script.
#[test]
fn exec_target_expands_and_stays() {
    let dir = seeded("sub_exec");
    let dir = dir.to_str().unwrap();
    let (out, err, code, files) = run_ls(dir, "exec > $(echo f); echo hi");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), vec!["f".to_string()]);
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("f")).unwrap(),
        "hi\n"
    );
}

/// The `%` byte stays out of the target's trigger gate, measured in bash:
/// `> a%b` and `> a%CWD/x` are file names, not fd lookups, and the spaced `%v`
/// operand stays the `%`-namespace guard's syntax error (POSIX_COMPATIBILITY
/// "Operators are recognized at word starts", #323).
///
/// The two rows with a **live** `%log` fd are what pins the gate: `%` alone
/// never triggers the expansion, so `> a%log` keeps its bytes (bash agrees, and
/// expanding the fd would create `a<fd>`), and a word carrying *another*
/// trigger reaches the pipeline with the `%` arm **off** — task #371's
/// per-surface policy, so `> a%log$(echo x)` writes the literal `a%logx`
/// exactly as bash does.
#[test]
fn percent_bytes_in_a_target_stay_file_name_data() {
    let dir = seeded("sub_percent");
    let dir = dir.to_str().unwrap();
    // Opening `%log` is the fdshell extension bash has no equivalent of; the
    // `openat2` command itself creates `log`, so both names are expected.
    const OPEN: &str =
        "builtin openat2 --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 log";
    for (script, want) in [
        ("echo hi > a%b", &["a%b"][..]),
        // `%log` unset: the fd name collapses to nothing, so bash and fdshell
        // agree on `a%logx` here — the live-fd row below pins the same rule
        // with the fd bound.
        ("echo hi > a%log$(echo x)", &["a%logx"]),
        ("echo hi > $(echo \"%log\")", &["%log"]),
        // The `%fd` target the shell *does* own is a parse-time variable
        // source (the attached `>%name` form), never a word to expand.
        (&format!("{OPEN} %>%log; echo x >%log"), &["log"]),
        // `%` is the word's only trigger byte: no live arm on this surface, so
        // no expansion and the fd variable name stays file-name data. A gate
        // that kept `%` (`has_trigger -> true`) creates `a<fd>`.
        (
            &format!("{OPEN} %>%log; echo hi > a%log"),
            &["a%log", "log"],
        ),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        let want: Vec<String> = want.iter().map(|w| w.to_string()).collect();
        assert_eq!(created(&files), want, "{script}");
    }
    // Task #371: with the fd **open** and a `$` trigger putting the whole word
    // through substitution, bash writes the file `a%logx` — and fdshell now
    // agrees: the `%` arm is off on this surface, so only the `$(echo x)` half
    // expands (`log` is the file the `openat2` command itself creates).
    clean(dir);
    let (out, err, code, files) = run_ls(dir, &format!("{OPEN} %>%log; echo hi > a%log$(echo x)"));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(
        created(&files),
        vec!["a%logx".to_string(), "log".to_string()]
    );
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo hi > a%CWD/x");
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "bash: ENOENT for that name, rc 1; stderr={err:?}"
    );
    assert!(created(&files).is_empty(), "{files:?}");
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "printf x > %3");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("invalid redirect"), "the #323 gate: {err:?}");
    assert!(created(&files).is_empty(), "{files:?}");
}

/// Two shapes pinned side by side: the `>&` operand word rides the target
/// surface end to end (task #370 — `>&$(echo 1)` dups fd 1 and prints `hi`, the
/// row this test used to pin as fdshell's divergence), and a `<>` glued after a
/// non-digit prefix stays an argument (POSIX_COMPATIBILITY "Operators are
/// recognized at word starts"), where bash redirects.
#[test]
fn the_dup_word_expands_and_the_glued_operator_stays_an_argument() {
    let dir = seeded("sub_dup");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo hi >&$(echo 1)");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert!(created(&files).is_empty(), "{files:?}");
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo hi<>$(echo f)");
    assert_eq!(
        (out.as_str(), code),
        ("hi<>f\n", 0),
        "bash creates `f` and prints `hi` (the word rule); stderr={err:?}"
    );
    assert!(created(&files).is_empty(), "{files:?}");
}

/// A quoted empty operand stays the operand gate's parse error, where bash
/// opens `''` and fails `ENOENT` (#323 owns the operand shapes): the
/// quoted-empty word rule the target expansion adds is therefore unreachable
/// for the bare and attached forms, and this pin keeps that true.
#[test]
fn quoted_empty_target_stays_a_parse_error() {
    let dir = seeded("sub_empty");
    let dir = dir.to_str().unwrap();
    for script in ["echo hi > \"\"", "echo hi >\"\""] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains("invalid redirect"), "{script}: {err:?}");
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
}

/// A target whose expansion **fails** keeps its cause in the chain and creates
/// nothing: the arith error rides under `failed to expand the redirect target`
/// (`OpenRedirectError::TargetExpand`) at rc 1, where bash reports the same
/// arithmetic failure at rc 1. An unsupported parameter form is a 0-field
/// expansion, so `${x@}` lands on bash's `ambiguous redirect` instead. The arith
/// rows are task #213's redirect half, measured in bash 5.3.9.
#[test]
fn a_failing_target_expansion_keeps_its_cause() {
    let dir = seeded("sub_expand_fail");
    let dir = dir.to_str().unwrap();
    for (script, needle) in [
        ("echo hi > $((1/0))", "division"),
        ("echo hi > $((x+))", "syntax"),
        ("echo hi > a$((1/0))", "division"),
        ("echo hi > $(echo a)$((1/0))", "division"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(
            err.contains("failed to expand the redirect target"),
            "{script}: the chain must name the target, stderr={err}"
        );
        assert!(err.contains(needle), "{script}: stderr={err}");
        assert!(created(&files).is_empty(), "{script}: created a file");
    }
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo hi > ${x@}");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("ambiguous redirect"), "stderr={err}");
    assert!(created(&files).is_empty(), "{files:?}");
}
// --- a redirections-only statement is a command (task #303) ------------------
//
// POSIX #2.9: a simple command may be **redirections only**. The redirections
// apply (the file is created/truncated), the shell's own descriptors come back,
// the status is **0**, and **no fork** happens. fdshell used to resolve the
// operator token as word 0: rc 1 `failed to resolve command path: ">f"` /
// `">f" not found`. Every row below is `bash -c` 5.3.9 and this tree's build,
// measured 2026-10-23 in a scratch dir seeded with `a1 a2 sub` (the `seeded`
// helper above), so the directory listing is part of the assert.
//
// The **no-fork** half is observable: a `NAME=value` prefix **persists**
// (`VAR=x >f` keeps `VAR=x`, as bash, because there is no command for the prefix
// to scope to), and the descriptor-only shapes restore the shell's own fds —
// `tests/herestring.rs::prefixed_here_string_at_a_run_start_is_a_redirection_only_command`
// pins the restore through a closed fd 3.

/// The names `created` reports, from a literal list.
fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_string()).collect()
}

/// Run `script` with the process's working directory set to `dir`. `run_ls`
/// prefixes `cd {dir}; `, and a statement terminated by `&` does not survive
/// that prefix plus a following newline segment (the tokenizer's pre-existing
/// quirk, which `echo a &` hits exactly the same way), so the async row below
/// runs in the directory instead.
fn run_cwd(dir: &str, script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .current_dir(dir)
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

/// Run with the shell's fd 3 **closed from the start** (the same helper as
/// `tests/heredoc.rs` and `tests/herestring.rs`): `sh` closes it before
/// `exec`-ing fdshell, so the fd table the child sees is deterministic whatever
/// the harness inherited. A pin that asserts fd 3 is *closed* in the parent
/// needs this — cargo-mutants hands every test process its jobserver pipes as
/// open fds ≥ 3, which would make a `>&3` dup succeed (LESSONS, task #276).
fn run_fd3_closed(script: &str) -> (String, String, i32) {
    run_fd_closed(3, script)
}

/// The plain family: every operator shape, in every statement position, is a
/// command that applies its redirections and exits 0 (bash rc 0 in each row).
#[test]
fn a_redirect_only_statement_creates_its_file_and_exits_zero() {
    let dir = seeded("redirect_only");
    let dir = dir.to_str().unwrap();
    let rows: [(&str, &[&str]); 21] = [
        (">f", &["f"]),
        ("> f", &["f"]),
        (">>f", &["f"]),
        (">|f", &["f"]),
        ("2>f", &["f"]),
        ("&>f", &["f"]),
        ("&>>f", &["f"]),
        (">f 2>&1", &["f"]),
        ("> f 2>&1 3>&1", &["f"]),
        (">f >g", &["f", "g"]),
        (">f 2>g", &["f", "g"]),
        (">$(echo f)", &["f"]),
        ("{ >f; }", &["f"]),
        ("if true; then >f; fi", &["f"]),
        ("if false; then >f; else >g; fi", &["g"]),
        ("for i in a; do >f; done", &["f"]),
        ("case a in a) >f;; esac", &["f"]),
        ("true && >f", &["f"]),
        ("false || >f", &["f"]),
        (">f | cat", &["f"]),
        ("cat | >f", &["f"]),
    ];
    for (script, want) in rows {
        clean(dir);
        let (_out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (code, created(&files)),
            (0, names(want)),
            "{script}: stderr={err:?}"
        );
    }
    // The descriptor-only shapes — a dup, a close, a here-string — need no file
    // at all (bash rc 0, nothing created).
    clean(dir);
    for script in [">&2", ">&-", ">&1", "2>&1", "<<<x", "3<<<x", "0<&-"] {
        let (_out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (code, created(&files)),
            (0, names(&[])),
            "{script}: stderr={err:?}"
        );
    }
    // The async shape: the background job re-enters the interpreter, so the
    // same arm runs in the forked job and the file appears (bash rc 0).
    let dir = scratch("redirect-redirect_only_async");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run_cwd(dir, ">f &\nwait");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert!(std::path::Path::new(dir).join("f").exists(), "{dir}");
}

/// The **post-expansion** member of the family (task #426): a word 0 that expands
/// to **no word at all** — `$(true) >f`, `` `false` >f ``, `$unset >g`, `"$@" >f`
/// with no positionals — is bash's command with the *command name omitted*
/// (POSIX #2.9.1): the redirections apply, nothing launches, no fork happens, and
/// the status is that of the **last command substitution performed**, 0 when none
/// ran; `$_` takes the empty command name and a `NAME=value` prefix persists. Every
/// value below is `bash -c` 5.3.9's measurement, and every row asserts the report
/// too — a pin that only asserts the rc passes for the wrong reason (LESSONS,
/// "Word 0 is a substitution surface", rule 7). The quoted-empty family (`"" >f`,
/// bash 127) stays the documented lookup divergence, pinned by
/// `a_quoted_operator_or_heredoc_word_stays_a_command`; the `$_` rows live in
/// `tests/last_arg.rs`.
#[test]
fn a_word_that_expands_to_no_word_is_the_omitted_command_name() {
    let dir = seeded("omitted_name");
    let dir = dir.to_str().unwrap();
    let rows: [(&str, &str, i32, &[&str]); 15] = [
        ("$(true) >f", "", 0, &["f"]),
        ("$(false) >f", "", 1, &["f"]),
        ("$(true)", "", 0, &[]),
        ("$(false)", "", 1, &[]),
        ("`false` >f", "", 1, &["f"]),
        ("n=; $n >g", "", 0, &["g"]),
        ("set --; \"$@\" >f; echo rc=$?", "rc=0\n", 0, &["f"]),
        ("$(false); $unset; echo rc=$?", "rc=0\n", 0, &[]),
        (
            "$(false) >f; $(true) >g; echo rc=$?",
            "rc=0\n",
            0,
            &["f", "g"],
        ),
        (
            "$(true) >f; $(false) >g; echo rc=$?",
            "rc=1\n",
            0,
            &["f", "g"],
        ),
        ("VAR=x $(true); echo \"VAR=[$VAR]\"", "VAR=[x]\n", 0, &[]),
        ("cat | $(false) >f; echo rc=$?", "rc=1\n", 0, &["f"]),
        ("if $(false); then echo T; else echo F; fi", "F\n", 0, &[]),
        ("set -e; $(false) >f; echo after", "", 1, &["f"]),
        (">$(echo f; exit 3); echo rc=$?", "rc=3\n", 0, &["f"]),
    ];
    for (script, stdout, rc, want) in rows {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (out.as_str(), code, created(&files)),
            (stdout, rc, names(want)),
            "{script}: stderr={err:?}"
        );
        assert_eq!(err, "", "{script}: bash is silent");
    }
    // The pipeline row whose vanished word is **not** the last stage: the stage
    // keeps its fork, and the pipeline's code is the last stage's (`cat` → 0, as
    // bash). The message is the residual of the state carrier — the child's copy
    // is the parent's, taken after every stage's word 0 was expanded, so a middle
    // stage carries the last stage's value and falls back to the lookup; bash is
    // silent here. The mirror row above (`cat | $(false) >f`) is the same shape
    // with the vanished word **last**, and it is full parity.
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "$(false) >f | cat; echo rc=$?");
    assert_eq!(
        (out.as_str(), code, created(&files)),
        ("rc=0\n", 0, names(&["f"])),
        "stderr={err:?}"
    );
    assert!(
        err.contains("\"\""),
        "the middle stage still reports: {err:?}"
    );
}

/// The status is 0 and the statement is a full member of the lists: `$?`, the
/// `&&` / `||` chains, the `;` segments, the scoped prefix (which **persists**,
/// as bash keeps `VAR=x` from `VAR=x >f`), and the plain-command regression
/// row.
#[test]
fn a_redirect_only_statement_leaves_the_status_and_the_prefix() {
    let dir = seeded("redirect_only_status");
    let dir = dir.to_str().unwrap();
    let rows: [(&str, &str, &[&str]); 7] = [
        (">f; echo $?", "0\n", &["f"]),
        (">f && >g && echo both", "both\n", &["f", "g"]),
        ("true && >f && echo ok", "ok\n", &["f"]),
        (">f; >g; echo done", "done\n", &["f", "g"]),
        ("echo one; >f; echo two", "one\ntwo\n", &["f"]),
        ("VAR=x >f; echo $VAR; echo $?", "x\n0\n", &["f"]),
        ("echo a >f", "", &["f"]),
    ];
    for (script, stdout, want) in rows {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (out.as_str(), code, created(&files)),
            (stdout, 0, names(want)),
            "{script}: stderr={err:?}"
        );
    }
}

/// Run `script` in `dir` (the `run_ls` shape) with the child's environment
/// spelled out pair by pair — a `"\0"` value **removes** the key, so a row that
/// reads the *inherited* environment never relies on the harness's (the
/// `tests/ifs_startup.rs` discipline).
fn run_env_in(
    dir: &str,
    script: &str,
    pairs: &[(&str, &str)],
) -> (String, String, i32, Vec<String>) {
    let mut cmd = Command::new(BIN);
    cmd.args(["-c", &format!("cd {dir}; {script}")])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (key, value) in pairs {
        if *value == "\0" {
            cmd.env_remove(key);
        } else {
            cmd.env(key, value);
        }
    }
    let output = cmd.output().unwrap();
    let out = str::from_utf8(&output.stdout).unwrap().to_string();
    let err = str::from_utf8(&output.stderr).unwrap().to_string();
    (out, err, output.status.code().unwrap_or(-1), listing(dir))
}

/// A `NAME=value` prefix on a statement of redirections is a **shell variable
/// only** (LESSONS: "A statement of redirections **is** a command"; POSIX 2.9.1:
/// with the command name omitted, "the shell variables but not the execution
/// environment shall be adjusted"). It persists in the shell — across statements
/// — but never *adds* the export attribute, so a child sees nothing. A name
/// **already** visible to a child keeps its new value: the shell exported it, or
/// the inherited environment carries a row for it, which bash imports as an
/// export. The `>f g` rows are the control: a command word gives the prefix
/// something to scope to, so it is restored (`[]` in both shells; the rc-127/1
/// lookup divergence of that row is pinned elsewhere). Every row measured against
/// `bash -c` 5.3.9; the two rows that read the inherited environment spell it out
/// via `run_env_in`.
#[test]
fn a_prefix_on_a_redirect_only_statement_stays_shell_local() {
    let dir = seeded("prefix_shell_local");
    let dir = dir.to_str().unwrap();
    let rows: [(&str, &str, i32, &[&str]); 10] = [
        ("VAR=x >f; printenv VAR; echo rc=$?", "rc=1\n", 0, &["f"]),
        ("x=1 >f; env | grep -c '^x=1$'", "0\n", 1, &["f"]),
        (
            "VAR=x >f; echo $VAR; >g; echo $VAR",
            "x\nx\n",
            0,
            &["f", "g"],
        ),
        ("VAR=x >f; echo $VAR; echo $?", "x\n0\n", 0, &["f"]),
        ("VAR=x >f g; echo [$VAR]", "[]\n", 0, &["f"]),
        (
            "VAR=x $(true) >f; printenv VAR; echo rc=$?",
            "rc=1\n",
            0,
            &["f"],
        ),
        (
            "export VAR=y; VAR=x >f; printenv VAR; echo rc=$?",
            "x\nrc=0\n",
            0,
            &["f"],
        ),
        (
            "export FOO=orig; FOO=1 FOO=2 >f; printenv FOO; echo [$FOO]",
            "2\n[2]\n",
            0,
            &["f"],
        ),
        (
            "FOO=1 FOO=2 >f; printenv FOO; echo [$FOO]",
            "[2]\n",
            0,
            &["f"],
        ),
        ("IFS=x >f; v=\"axb\"; set -- $v; echo $#", "2\n", 0, &["f"]),
    ];
    for (script, stdout, rc, want) in rows {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (out.as_str(), code, created(&files)),
            (stdout, rc, names(want)),
            "{script}: stderr={err:?}"
        );
    }
    // A name the inherited environment already carried stays visible: the apply
    // did not *add* that export, it updated one.
    clean(dir);
    let (out, err, code, files) = run_env_in(dir, "HOME=y >f; printenv HOME", &[("HOME", "/seed")]);
    assert_eq!(
        (out.as_str(), code, created(&files)),
        ("y\n", 0, names(&["f"])),
        "bash measures the same: {err:?}"
    );
    // And `IFS` — a name the shell seeds on its own, so the inherited row is
    // absent — keeps no export either (grep's no-match status, which bash
    // reports too).
    clean(dir);
    let (out, err, code, files) =
        run_env_in(dir, "IFS=x >f; env | grep -c '^IFS='", &[("IFS", "\0")]);
    assert_eq!(
        (out.as_str(), code, created(&files)),
        ("0\n", 1, names(&["f"])),
        "bash measures the same: {err:?}"
    );
}

/// A redirection that cannot open its target fails the statement at rc 1 with a
/// chain naming the path. The opens run in the order the redirections were
/// **written**, so the side effect of the earlier open survives the later
/// failure and the later target is never touched: `>f <nofile` leaves the
/// empty `f` (fd 1 opens first) and `<nofile >f` creates nothing, exactly as
/// bash 5.3.9 measures it (rc 1 in both, its own `No such file or directory`).
/// A target expanding to no word, or
/// to two, is bash's `ambiguous redirect`; `<file` on an existing file is the
/// success case of the same shape.
#[test]
fn a_redirect_only_statement_with_an_unopenable_target_fails() {
    let dir = seeded("redirect_only_fail");
    let dir = dir.to_str().unwrap();
    // The rows are ordered by which open runs first, and the created set is
    // the observable: the earlier open lands, the later target stays absent.
    for (script, want) in [
        ("<nofile", Vec::<String>::new()),
        ("2<nofile", Vec::new()),
        ("<nofile >f", Vec::new()),
        (">f <nofile", vec!["f".to_string()]),
        ("echo x 2>nodir/e >f", Vec::new()),
        ("echo x >f 2>nodir/e", vec!["f".to_string()]),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains("redirection"), "{script}: stderr={err:?}");
        assert_eq!(created(&files), want, "{script}: created {files:?}");
    }
    // The `>&3` family takes its source from the **parent's** fd table, so the
    // rows only fail when fd 3 is closed there (bash: rc 1 `3: Bad file
    // descriptor`, nothing created). They run through `run_fd3_closed`: under a
    // harness that inherited fd 3 — cargo-mutants hands every test process its
    // jobserver pipes as fds ≥ 3, LESSONS task #276 — the dup would succeed and
    // both statements would be rc 0 and silent.
    for script in [">&3", "2>&3"] {
        clean(dir);
        let (out, err, code) = run_fd3_closed(&format!("cd {dir}; {script}"));
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains("redirection"), "{script}: stderr={err:?}");
        let files = listing(dir);
        assert!(created(&files).is_empty(), "{script}: created {files:?}");
    }
    clean(dir);
    for script in [">$(echo)", "> $(true)", "n='a b'; >$n"] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains("ambiguous redirect"), "{script}: {err}");
        assert!(created(&files).is_empty(), "{script}: created {files:?}");
    }
    let dir = scratch("redirect-redirect_only_read");
    let dir = dir.to_str().unwrap();
    std::fs::write(std::path::Path::new(dir).join("pre"), b"x").unwrap();
    let (out, err, code) = run(&format!("cd {dir}; < pre; echo $?"));
    assert_eq!((out.as_str(), code), ("0\n", 0), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(dir).join("pre")).unwrap(),
        "x"
    );
}

/// A word **behind** the redirections is the command word: bash runs `g` with
/// the redirect (rc 127 there), fdshell reports its shell-wide not-found **1**
/// and the file is created all the same. A keyword behind the redirections is
/// no keyword at all (`>f for …` reaches the same lookup, and its `do`/`done`
/// words follow it; bash rejects the shape outright, rc 2). A `%` word keeps
/// the collection loop's own reading: the `%tag>%name` capture operator has no
/// command to attach to and is dropped (rc 0), while `%o` is no capture
/// operator at all, so it is the command word (bash reports job-control noise,
/// rc 1, on both).
#[test]
fn a_redirect_only_statement_with_a_word_runs_that_word() {
    let dir = seeded("redirect_only_word");
    let dir = dir.to_str().unwrap();
    let rows: [(&str, &str, &[&str]); 5] = [
        (">f g", "\"g\" not found", &["f"]),
        (">f /nope/x", "\"/nope/x\" not found", &["f"]),
        (">f g h", "\"g\" not found", &["f"]),
        (">f %o", "\"%o\" not found", &["f"]),
        // Task #436: the `done` closes no block, so the preflight refuses the
        // line — bash rc 2 — and no redirect runs, so no file is created.
        (
            ">f for i in a; do :; done",
            "stray 'done' — it closes no open block",
            &[],
        ),
    ];
    for (script, needle, want) in rows {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains(needle), "{script}: stderr={err:?}");
        assert_eq!(created(&files), names(want), "{script}");
    }
    clean(dir);
    let (out, err, code, files) = run_ls(dir, ">f %t>%v");
    assert_eq!(
        (out.as_str(), code, created(&files)),
        ("", 0, names(&["f"])),
        "stderr={err:?}"
    );
}

/// The **here-doc members of the redirections-only family** (task #345):
/// POSIX `simple_command = [NAME=value…] REDIRECT… [word…]` has no mandatory
/// command word, so a word-0 `<<` (the io-number form included) is a
/// redirection that feeds the body to the *empty* command's stdin. Every row is
/// bash 5.3.9's measurement: rc 0, silent, nothing created, the body consumed
/// (never a command of its own). The io-number opens the descriptor it names,
/// a second redirection joins it, and the shapes that stay rc 1 are the owners
/// named below (#275's missing body, the glued word, the operator-word family).
/// Task #488 added the **operator word carrying its operand** (`>f <<EOF`,
/// `>x <<EOF`, `>>x <<EOF`, `>| x <<EOF`) to the family: writing `>f` alone is
/// already this rule (task #303), so a here-doc body behind it changes nothing —
/// the four rows in the created-file group are bash parity.
#[test]
fn a_heredoc_only_statement_is_a_redirect_only_statement() {
    let dir = seeded("heredoc_only");
    let dir = dir.to_str().unwrap();
    // Silent, rc 0, nothing created. The block arms, the pipeline stage and the
    // cond-list parts all take the same arm.
    for script in [
        "<<EOF\nbody\nEOF",
        "<<'EOF'\n$HOME\nEOF",
        "<<-EOF\n\tbody\n\tEOF",
        "\n<<EOF\nbody\nEOF",
        "true && <<EOF\nbody\nEOF",
        "true &&\n<<EOF\nbody\nEOF",
        "if true\nthen\n<<EOF\nbody\nEOF\nfi",
        "for i in a; do\n<<EOF\nbody\nEOF\ndone",
        "case a in a)\n<<EOF\nbody\nEOF\n;;\nesac",
        "{ <<EOF\nbody\nEOF\n}",
        "cat | <<EOF\nbody\nEOF",
        "<<EOF | cat\nbody\nEOF",
        "3<<EOF\nbody\nEOF",
        "0<<EOF\nbody\nEOF",
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((code, out.as_str()), (0, ""), "{script}: stderr={err:?}");
        assert!(created(&files).is_empty(), "{script}: created {files:?}");
        assert!(
            !err.contains("\"body\" not found"),
            "{script}: the body must never be a command: stderr={err:?}"
        );
    }
    // A redirection written behind the operator joins the same statement: both
    // files appear, empty, rc 0 (bash: the empty command's fds, then restored).
    // The last four rows are task #488's alignment: the **operator word carrying
    // its operand** is the same statement whether or not a here-doc body follows
    // (`>f` alone already is — task #303), so the operand file is created and the
    // body feeds the empty command; bash 5.3.9 measures rc 0, silence, the file.
    for (script, want) in [
        ("<<EOF >f\nbody\nEOF", &["f"][..]),
        ("<<EOF >f 2>g\nbody\nEOF", &["f", "g"]),
        (">f <<EOF\nbody\nEOF", &["f"]),
        (">x <<EOF\nbody\nEOF", &["x"]),
        (">>x <<EOF\nbody\nEOF", &["x"]),
        (">| x <<EOF\nbody\nEOF", &["x"]),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (code, out.as_str(), created(&files)),
            (0, "", names(want)),
            "{script}: stderr={err:?}"
        );
        assert!(
            !err.contains("\"body\" not found"),
            "{script}: the body must never be a command: stderr={err:?}"
        );
    }
    // The scoped `NAME=value` prefix **persists** through a redirections-only
    // statement (the #303 rule, bash's too): `VAR=x` survives the here-doc.
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "VAR=x <<EOF\nbody\nEOF\necho \"[$VAR]\" $?");
    assert_eq!(
        (out.as_str(), code, created(&files)),
        ("[x] 0\n", 0, names(&[])),
        "stderr={err:?}"
    );
    // The async member: the background job applies the redirection, its body is
    // consumed and the file appears (bash rc 0, `done`).
    let dir = seeded("heredoc_only_async");
    let dir = dir.to_str().unwrap();
    let (out, err, code) = run_cwd(dir, "<<EOF >f &\nbody\nEOF\necho done");
    assert_eq!((out.as_str(), code), ("done\n", 0), "stderr={err:?}");
    let path = std::path::Path::new(dir).join("f");
    assert!(
        path.exists(),
        "f must be created: {}",
        listing(dir).join(" ")
    );
    assert_eq!(std::fs::metadata(&path).ok().map(|m| m.len()), Some(0));
}

/// The same family with a **word behind** the redirections: the word is the
/// command (`>f g`'s rule, task #303), the here-doc body is its stdin, the
/// file is created, and the lookup fails at fdshell's shell-wide **1** where
/// bash reports 127. The body never runs as a command.
#[test]
fn a_heredoc_only_statement_with_a_word_runs_that_word() {
    let dir = seeded("heredoc_only_word");
    let dir = dir.to_str().unwrap();
    for (script, needle, want) in [
        ("<<EOF g\nbody\nEOF", "\"g\" not found", &[][..]),
        ("<<EOF >f g\nbody\nEOF", "\"g\" not found", &["f"]),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains(needle), "{script}: stderr={err:?}");
        assert_eq!(created(&files), names(want), "{script}: {files:?}");
        assert!(
            !err.contains("\"body\" not found"),
            "{script}: the body must never be a command: stderr={err:?}"
        );
    }
}

/// The guards of the same family, pinned **as measured** with their owners:
///
/// * `<<EOF` with **no body at all** reached bash parity with task **#364**:
///   the delimiter line never arrives, the statement is the word-0 operator's
///   redirections-only command (task #345's rule, kept), it runs at rc 0 with
///   the end-of-file warning, and still creates no file named `EOF` (measured
///   2026-10-29).
/// * A `<<` **glued inside a word** (`x<<EOF`) is word data at both levels (the
///   tokenizer never splits a word at an operator byte): the command lookup is
///   rc 1 and the body lines run as commands. Owner: the glued-pair family.
/// * The **`&&`-glued word-0** spellings (`true&&<<B`, `cat&&3<<T`, bash rc 0)
///   run the body lines as commands (the word's list claims them, the part
///   gets an end-of-file warning — task #364), pinned as measured — the members
///   diverge differently, with per-member owners in the comment at their rows
///   below: the chevron `true&&<<B` is the glued-pair family's byte-vs-byte
///   window/line count mismatch, the io-number `cat&&3<<T` has byte counts of 0
///   in both scopes and its 1 at the token level (the byte/token word-0
///   agreement for a part text beginning with an io-number operator).
/// * The **operator-token**-leading rows (`> <<EOF`, `>| <<EOF`) are the #185
///   family: word 0 is a **bare** operator with no operand, so the collection
///   loop's own parse error answers — the same report the `cat >| <<EOF` pin
///   records for the shape with a command word in front (task #488). rc stays 1,
///   the body stays consumed; bash is a rc-2 syntax error. The rows whose operator
///   word **carries its operand** (`>f <<EOF`, `>x <<EOF`, `>| x <<EOF`) are
///   parity rows now, pinned by the test above.
#[test]
fn a_heredoc_word_zero_keeps_its_owner_guards() {
    let dir = seeded("heredoc_only_guards");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "<<EOF");
    assert_eq!((out.as_str(), code), ("", 0), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    assert!(created(&files).is_empty(), "created {files:?}");
    // The glued word: no operator at either level, so the body is free.
    clean(dir);
    let (out, err, code) = run("x<<EOF\nbody\nEOF");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("\"x<<EOF\" not found"), "stderr={err:?}");
    // The `&&`-glued word-0 spellings, pinned as measured (bash: rc 0,
    // silent). Both end in the end-of-file shape of task **#364** (the part's
    // claim warns, the body lines run as commands), rc 1 — but their mechanisms
    // and owners differ. The cond
    // splitter cuts the part right after the `&` of the glued pair, and `&`
    // is a word byte for the tokenizer:
    // * chevron member `true&&<<B`: the part `<<B` **opens on the operator**,
    //   so the window-relative `run == from` arm of the site gate
    //   (`scan/heredoc/ops.rs::opens_word`) counts 1 in the window while the
    //   physical line counts 0 — a byte-vs-byte mismatch, and the part asks
    //   for a body region the line's list never claimed. Owner: the
    //   glued-pair family (the window must report the physical line's
    //   word-start status, i.e. the cond splitter cutting at a word boundary
    //   for a glued pair).
    // * io-number member `cat&&3<<T`: the part `3<<T` opens on the **digit
    //   run**, and the byte count is 0 in the window as on the line
    //   (`scan/heredoc/ops/tests.rs::io_number_prefixed_operators_carry_their_fd`)
    //   — the 1 comes from the **token** level: the part text begins with an
    //   operator and `parse::heredoc::is_operator` starts at index 0, a
    //   byte(0)-token(1) disagreement (the parse layer expects a body the
    //   byte layer never allocated; the part asks for **no** region at all).
    //   Owner: the byte/token word-0 agreement for a part text beginning
    //   with an io-number operator — the glued-pair word-boundary cut changes
    //   nothing for this member.
    for script in ["true&&<<B\nbody\nB", "cat&&3<<T\nbody\nT"] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(
            err.contains("delimited by end-of-file"),
            "{script}: stderr={err:?}"
        );
        assert!(
            err.contains("\"body\" not found"),
            "{script}: the body runs as a command on this family: stderr={err:?}"
        );
    }
    // The operator-token-leading twin of the #185 pins stays rc 1 — on the loop's
    // own parse error, since task #488 removed the spec-count guard.
    for (script, needle) in [
        ("> <<EOF\nbody\nEOF", "invalid redirect syntax"),
        (">| <<EOF\nbody\nEOF", "invalid redirect syntax"),
    ] {
        clean(dir);
        let (_out, err, code) = run_cwd(dir, script);
        assert_eq!(code, 1, "{script}: stderr={err:?}");
        assert!(err.contains(needle), "{script}: stderr={err:?}");
    }
}

/// The guards: a **quoted** operator word stays a command word (the
/// operator-quoting gate, task #250), a quoted empty word 0 stays a command
/// lookup (bash 127, `f` created by the redirection that still applies), an
/// io-number must be glued to its operator (`2 > f` is the command `2`), a bare
/// operator with no operand stays the parse error, and the **operator-token**-
/// leading here-doc family is now exactly that case: the **bare** operator words
/// (`> <<EOF`, `>| <<EOF`) stay rc 1 on the loop's own parse error — the same
/// report the `cat >| <<EOF` pin gives — where bash is a rc-2 syntax error
/// (task #488). The operator words **with their operand** (`>| x <<EOF`,
/// `>x <<EOF`, `>f <<EOF`) left this test with #488's decision: they are the
/// parity rows of the test above, rc 0, the operand file created.
/// A **word-0** here-doc operator is the other family: rc 0, the
/// redirections-only statement of task #345, pinned by the async row at the end.
#[test]
fn a_quoted_operator_or_heredoc_word_stays_a_command() {
    let dir = seeded("redirect_only_guard");
    let dir = dir.to_str().unwrap();
    for script in ["'>f'", "'&>f'", "\"2>f\"", "\">f\"", "'>>f'", "'<<<x'"] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(
            err.contains("failed to resolve command path"),
            "{script}: stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // A quoted empty word 0 with a redirection: the lookup fails at rc 1 (bash
    // 127) and the redirection still applies — the run-side arm is gated on
    // `command_quoted == false`, which is what keeps this shape out of it.
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "\"\" >f");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("\"\" not found"), "stderr={err:?}");
    assert_eq!(created(&files), names(&["f"]));
    // The io-number must be glued: `2 > f` is the command `2` with a redirect.
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "2 > f");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("\"2\" not found"), "stderr={err:?}");
    assert_eq!(created(&files), names(&["f"]));
    // A bare operator with no operand is the parse error (bash rc 2).
    for script in [">", ">>", "<", "&>", "> >"] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains("invalid redirect"), "{script}: {err}");
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // The operator-token-leading family — bare operators, no operand — stays with
    // the collection loop's own report (task #488). bash (5.3.9) is a rc-2 syntax
    // error near `<<`; fdshell maps it to its rc-1 parse error, and the body lines
    // never run. The rows whose operator carries its operand (`>| x <<EOF`,
    // `>x <<EOF`) moved to the parity test above.
    let rows: [(&str, &str); 2] = [
        ("> <<EOF\nbody\nEOF", "invalid redirect syntax"),
        (">| <<EOF\nbody\nEOF", "invalid redirect syntax"),
    ];
    for (script, needle) in rows {
        // `run_cwd`, not `run_ls`: the rows are `&`-terminated segments and
        // multi-line scripts, which the `cd {dir}; ` prefix of `run_ls` breaks
        // (the tokenizer quirk `run_cwd` exists for).
        let (_out, err, code) = run_cwd(dir, script);
        assert_eq!(code, 1, "{script}: stderr={err:?}");
        assert!(err.contains(needle), "{script}: stderr={err:?}");
    }
    // The async here-doc-only suffix: `<<B` is the second statement's word 0,
    // so it is the redirections-only command (rc 0), and the prefix job's body
    // prints. bash 5.3.9: rc 0, stdout `x`; no resolve report.
    let (out, err, code) = run_cwd(dir, "cat <<A & <<B\nx\nA\ny\nB");
    assert_eq!((code, out.as_str()), (0, "x\n"), "stderr={err:?}");
    assert!(!err.contains("not found"), "stderr={err:?}");
}

/// `>>&x` is the collection loop's own vocabulary: `>>` with the **path**
/// operand `&x` (fdshell never splits a word at an operator byte, so
/// `echo a >>&x` appends to the file `&x` today). Task #303 inherits that
/// reading at word 0, so the statement is an rc-0 redirections-only command;
/// bash rejects the word outright (rc 2, `syntax error near unexpected token
/// '&'`). The `>&x` twin is a file word too, by task #461's rule (`>&` with no
/// io-number files its non-numeric word): bash creates `x` at rc 0 and fdshell
/// now creates it too, so the statement is a redirections-only command on
/// parity (measured 2026-11-07, one fresh dir per shell).
#[test]
fn an_ampersand_operand_follows_the_loops_own_vocabulary() {
    let dir = seeded("redirect_only_amp");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code, files) = run_ls(dir, ">>&x");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["&x"]));
    clean(dir);
    let (out, err, code, files) = run_ls(dir, ">&x");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["x"]), "{files:?}");
    assert_eq!(body(dir, "x"), "", "bash creates the same empty `x`");
    // The pid-var background forms are the same token family, and with no
    // command word they launch nothing: the statement is rc 0 and the task is
    // registered under its name (bash rejects both words outright, rc 2).
    let (out, err, code) = run_cwd(dir, "&>&x; echo rc=$?; waitpid &x; echo wp=$?");
    assert_eq!((out.as_str(), code), ("rc=0\nwp=0\n", 0), "stderr={err:?}");
}

// --- the attached `%var` target is mask-gated (task #329) -------------------
//
// The attached forms (`>%v`, `>|%v`, `>>%v`, `<%v`, the `&>` family) decide
// the fd-variable target from the operand's first byte **unquoted**: POSIX
// #4.1 removes quotes after tokenization, so bash opens/creates the file
// `%v` for `>"%v"` and every other quoted shape, while the unquoted `>%v`
// stays fdshell's fd lookup (POSIX_COMPATIBILITY "Operators are recognized
// at word starts"). The dup arm `2>&%v` is the deliberate asymmetry: bash
// answers `ambiguous redirect` rc 1 **quoted and unquoted alike** once the
// operator carries an io-number, so the mask gate is not applied there.
// Without one bash files the word (`>&%v` creates `%v`), and the `%` arm still
// answers first — task #461's `the_dup_word_files_only_without_an_io_number`.
// Every value below is `bash -c` 5.3.9 and this tree's build, measured
// 2026-10-26 (one scratch dir per shell).

/// The bytes of `dir`/`name` as a string.
fn body(dir: &str, name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(dir).join(name)).unwrap()
}

/// Every attached quoted write shape creates the file `%v` with exactly
/// bash's body — the write, append, clobber, the io-number form, the `\%`
/// twin (already parity: the text rule never sees a `%` at the start), and
/// the spaced form #323 fixed, kept as the in-family regression row.
#[test]
fn attached_quoted_percent_target_creates_the_plain_file() {
    let dir = scratch("redirect-att_pct_write");
    let dir = dir.to_str().unwrap();
    for script in [
        "echo x >\"%v\"",
        "echo x >'%v'",
        "echo x >\\%v",
        "echo x >|\"%v\"",
        "echo x > \"%v\"",
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(created(&files), names(&["%v"]), "{script}");
        assert_eq!(body(dir, "%v"), "x\n", "{script}");
    }
    // The append form twice into one file (bash appends; fdshell used to
    // reject every `>>`-attached `%` operand as invalid syntax).
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo a >>\"%v\"; echo b >>\"%v\"");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["%v"]));
    assert_eq!(body(dir, "%v"), "a\nb\n");
    // `exec 3>"%v"` rehomes fd 3 onto the file; `>&3` writes through it.
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "exec 3>\"%v\"; echo x >&3");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["%v"]));
    assert_eq!(body(dir, "%v"), "x\n");
}

/// The noclobber rule rides the direction, not the quote: `> "%v"` refuses an
/// existing `%v` (bash rc 1, body kept) and `>| "%v"` bypasses the refusal
/// (bash rc 0, truncates) — the quoted target reaches both because the fix
/// makes it a plain path word.
#[test]
fn quoted_clobber_target_carries_the_noclobber_rule() {
    let dir = scratch("redirect-att_pct_clobber");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code, files) =
        run_ls(dir, "printf old >\"%v\"; set -o noclobber; echo x >|\"%v\"");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["%v"]));
    assert_eq!(body(dir, "%v"), "x\n");
    clean(dir);
    let (out, err, code, files) =
        run_ls(dir, "printf old >\"%v\"; set -o noclobber; echo x >\"%v\"");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(
        err.contains("noclobber"),
        "bash: cannot overwrite existing file; stderr={err:?}"
    );
    assert_eq!(created(&files), names(&["%v"]));
    assert_eq!(
        body(dir, "%v"),
        "old",
        "the existing body is kept, as bash keeps it"
    );
}

/// `&>"%v"` is the combined redirect onto the file `%v`: fd 1 and fd 2 share
/// the one open (bash interleaves `o` before `e`; both orders are one file),
/// and the spaced `&> "%v"` is the bare form #323 fixed, kept as a row.
#[test]
fn quoted_combined_target_takes_stdout_and_stderr() {
    let dir = scratch("redirect-att_pct_bg");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "f(){ echo o; echo e >&2; }; f &>\"%v\"");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["%v"]));
    let got = body(dir, "%v");
    assert!(
        got == "o\ne\n" || got == "e\no\n",
        "one file holds both streams: {got:?}"
    );
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "f(){ echo o; echo e >&2; }; f &>> '%v'");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["%v"]));
    let got = body(dir, "%v");
    assert!(
        got == "o\ne\n" || got == "e\no\n",
        "one file holds both streams: {got:?}"
    );
}

/// `cat <"%v"` opens the file: a seeded `%v` prints its body (bash rc 0), a
/// missing one is rc 1 and **named** (bash: `%v: No such file or directory`;
/// fdshell's chain carries `failed to open redirection path '%v'`, task #462).
#[test]
fn quoted_read_target_opens_the_plain_file() {
    let dir = scratch("redirect-att_pct_read");
    let dir = dir.to_str().unwrap();
    clean(dir);
    std::fs::write(std::path::Path::new(dir).join("%v"), b"data\n").unwrap();
    let (out, err, code, files) = run_ls(dir, "cat <\"%v\"");
    assert_eq!((out.as_str(), code), ("data\n", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["%v"]));
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "cat <\"%v\"");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(
        err.contains("failed to open redirection path '%v'"),
        "bash names the file (`%v: No such file or directory`); stderr={err:?}"
    );
    assert!(created(&files).is_empty(), "{files:?}");
}

/// The unquoted fd-variable rows, pinned **exactly as today**
/// (POSIX_COMPATIBILITY "Operators are recognized at word starts"): the
/// lookup runs, `%v` is unbound, rc 1, no file is created.
#[test]
fn unquoted_percent_targets_stay_fd_variable_lookups() {
    let dir = scratch("redirect-att_pct_var");
    let dir = dir.to_str().unwrap();
    for script in ["echo x >%v", "echo x >|%v", "cat &>%v", "cat <%v"] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(
            err.contains("fd variable 'v' is not set"),
            "{script}: stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // `>>%v` keeps the parse-error arm of `redirect_op` (bash appends to the
    // file `%v`, rc 0 — the append-to-fd form fdshell has no operator for).
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo x >>%v");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
    assert!(created(&files).is_empty(), "{files:?}");
}

/// The dup arm `2>&%v` stays **mask-blind** (measured 2026-10-26): bash gives
/// `ambiguous redirect` rc 1 quoted *and* unquoted, because with an io-number
/// `>&word`'s operand is never a file name — quoting offers no file-word escape
/// there. Gating this arm would print the word at rc 0, breaking the rc parity;
/// the fd lookup's rc 1 is the parity we keep (message differs, file never
/// created). The io-number-less `>&%v` is where bash's file-word rule reaches —
/// it files `%v` — and the `%` arm answers first there too, pinned by
/// `the_dup_word_files_only_without_an_io_number` (task #461).
#[test]
fn the_dup_percent_target_stays_mask_blind() {
    let dir = scratch("redirect-att_pct_dup");
    let dir = dir.to_str().unwrap();
    for script in ["echo a 2>&%v", "echo a 2>&\"%v\""] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(
            err.contains("fd variable 'v' is not set"),
            "{script}: bash: ambiguous redirect; stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
}

// --- the dup word is a file word only without an io-number (task #461) -----
//
// bash's `>&word` rule is **not** one rule: only `>&` with **no** io-number
// files a non-numeric word (through the shared target surface — fold, glob,
// expand), while every spelling with an io-number, and every `<&` spelling,
// answers `ambiguous redirect` at rc 1 and opens nothing. The `%` arm sits in
// front of both (POSIX_COMPATIBILITY "`%` is a file descriptor namespace").
// Task #370 moved the classification from the parse site to the open pass, so
// the operand expands first (`>&$(echo 1)` dups, the section's own rows) and
// the `ambiguous redirect` rows below come from the same place bash reads them.
// Every value below is `bash -c` 5.3.9 measured against this tree's build,
// one scratch dir per row: the io-number and the operator byte each change the
// answer, so never generalise from a single spelling.

/// The file-word half and its `ambiguous redirect` twin, plus the arms that stay
/// exactly as pinned (the digits, the close `-`, the `%` namespace).
#[test]
fn the_dup_word_files_only_without_an_io_number() {
    let dir = scratch("redirect-dup_word");
    let dir = dir.to_str().unwrap();
    // bash creates the word and writes the body; fdshell now answers the same.
    // Quoting is not an escape, a digit run plus text is not a number, and the
    // zero-match glob and the expansion ride the target surface.
    for (script, name, want) in [
        ("echo a >&x", "x", "a\n"),
        ("echo b >&\"x\"", "x", "b\n"),
        ("echo c >&1x", "1x", "c\n"),
        ("echo x* >&x*", "x*", "x*\n"),
        ("n=x; echo hi >&$n", "x", "hi\n"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(created(&files), names(&[name]), "{script}");
        assert_eq!(body(dir, name), want, "{script}");
    }
    // With an io-number, and on the `<&` side always, the same word is bash's
    // `ambiguous redirect` naming the word, rc 1, nothing opened. fdshell reports
    // its own house shape of the same message at the same rc, from the open pass
    // that classified the resolved word (task #370).
    for (script, name) in [("echo e 2>&x", "x"), ("cat <&x", "x"), ("cat 3<&x", "x")] {
        clean(dir);
        let (_out, err, code, files) = run_ls(dir, script);
        assert_eq!(code, 1, "{script}: stderr={err:?}");
        assert!(
            err.contains(&format!("ambiguous redirect: {name}")),
            "bash writes `{name}: ambiguous redirect`; stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // The `%` arm sits in front of both answers, unchanged: bash *files* the word
    // for `>&%v` (rc 0) and is ambiguous for `<&%v`, while fdshell runs its fd
    // lookup in both (rc 1, nothing created) — the documented extension.
    for script in ["echo d >&%v", "cat <&%v"] {
        clean(dir);
        let (_out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (code, created(&files)),
            (1, names(&[])),
            "{script}: stderr={err:?}"
        );
        assert!(
            err.contains("fd variable 'v' is not set"),
            "{script}: {err:?}"
        );
    }
    // A **bound** fd variable is the same extension: bash, with no fd layer, files
    // `%v` with the body at rc 0, and fdshell dups the fd the name refers to (a
    // read-only one here, so the write fails at rc 1 and no file appears).
    clean(dir);
    let (_out, err, code, files) = run_ls(
        dir,
        "builtin openat2 --flags O_RDONLY /dev/null %>%v; echo x >&%v",
    );
    assert_eq!(
        (code, created(&files)),
        (1, names(&[])),
        "bash: rc 0, `%v` holds `x`; stderr={err:?}"
    );
    assert!(
        err.contains("write error"),
        "bash's body is the file: {err:?}"
    );
    // The digit and close arms stay exactly as pinned (`cat 3<<T <&3` keeps
    // task #363's here-doc-dup half in `tests/heredoc.rs`).
    for (script, want) in [
        ("echo a 2>&1", "a\n"),
        ("exec 0</dev/null; echo a >&0; echo rc=$?", "rc=1\n"),
        ("echo a >&-; echo rc=$?", "rc=1\n"),
        ("cat <&-; echo rc=$?", "rc=1\n"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // The word-no-split family: bash's parser splits these words at the operator
    // byte and stops at a syntax error (rc 2) or takes the tail as a separate
    // word, so only the empty word is unchanged (it is not a word at all).
    // `cat >&`: the bare `&`-operator family has no operand, so the answer is
    // the dangling-operator parse error — the same arm `cat >` gives (bash: rc 2).
    clean(dir);
    let (_out, err, code, files) = run_ls(dir, "cat >&");
    assert_eq!(
        (code, created(&files)),
        (1, names(&[])),
        "bash: rc 2; stderr={err:?}"
    );
    assert!(
        err.contains("invalid redirect"),
        "bash is a syntax error: {err:?}"
    );
    // `>&>f`: bash rc 2; fdshell's operand word is the tail `>f` — the operator
    // is `>&`, the word is word data (the no-split rule), and the open pass files
    // it as a non-numeric name.
    clean(dir);
    let (_out, err, code, files) = run_ls(dir, "echo a >&>f");
    assert_eq!(
        (code, created(&files)),
        (0, names(&[">f"])),
        "bash: rc 2; stderr={err:?}"
    );
    assert_eq!(body(dir, ">f"), "a\n", "bash rejects the word outright");
    // `>&-5` / `2>&-5`: bash splits at the close `-` (`>&-` + the word `5`, so the
    // write fails at rc 1) and prints `a 5` with an io-number at rc 0; fdshell
    // keeps the whole tail as one word and answers per the rule above — the file
    // word without an io-number, `ambiguous redirect` with one.
    clean(dir);
    let (_out, err, code, files) = run_ls(dir, "echo a >&-5");
    assert_eq!(
        (code, created(&files)),
        (0, names(&["-5"])),
        "bash: rc 1, no file (it closes stdout and files nothing); stderr={err:?}"
    );
    assert_eq!(body(dir, "-5"), "a\n");
    clean(dir);
    let (_out, err, code, files) = run_ls(dir, "echo a 2>&-5");
    assert_eq!(
        (code, created(&files)),
        (1, names(&[])),
        "bash: rc 0, prints `a 5`; stderr={err:?}"
    );
    assert!(err.contains("ambiguous redirect: -5"), "bash: {err:?}");
}

/// The operand word of a `&`-operator rides the target surface end to end
/// (task #370): the word expands **before** it is classified, so every spelling
/// bash expands fdshell expands the same way. Every row is `bash -c` 5.3.20
/// measured 2026-12-13, one scratch dir per row.
#[test]
fn the_amp_operator_operand_expands_before_it_is_classified() {
    let dir = scratch("redirect-dup_word_expanded");
    let dir = dir.to_str().unwrap();
    // The digit arm: a dup of the fd the expansion names, leading zeros and an
    // arithmetic expression included, glued and spaced alike.
    for (script, stdout) in [
        ("echo hi >&$(echo 1)", "hi\n"),
        ("echo hi >& $(echo 2)", ""),
        ("echo hi >&$((1+1))", ""),
        ("echo hi 2>&$(echo 1)", "hi\n"),
        ("echo hi >&$(echo 01)", "hi\n"),
        ("n=1; echo hi >&$n", "hi\n"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!(
            (out.as_str(), code),
            (stdout, 0),
            "{script}: stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // fd 9 is not open, so the dup fails where bash's `dup2` does — the fd's own
    // report, at the same rc.
    clean(dir);
    let (_out, err, code, files) = run_ls(dir, "echo hi >&$(echo 9)");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("fd 9 is not open"), "stderr={err:?}");
    assert!(created(&files).is_empty(), "{files:?}");
    // The read side, through a pipe: `<&$(echo 0)` dups the descriptor 0 the
    // pipeline installed.
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "printf x | cat <&$(echo 0)");
    assert_eq!((out.as_str(), code), ("x", 0), "stderr={err:?}");
    assert!(created(&files).is_empty(), "{files:?}");
    // The file arm keeps the def's direction: a non-numeric word is a file only
    // without an io-number and only on the write side, and the name is the
    // **expanded** one.
    for (script, name) in [
        ("echo hi >&$(echo x)", "x"),
        ("echo hi >&+1", "+1"),
        ("echo hi >& foo", "foo"),
    ] {
        clean(dir);
        let (out, err, code, files) = run_ls(dir, script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(created(&files), names(&[name]), "{script}");
        assert_eq!(body(dir, name), "hi\n", "{script}");
    }
    // The ambiguous arms: an io-number, the read side, and a two-field expansion
    // — each names the word **as written**, at rc 1, opening nothing.
    for (script, word) in [
        ("echo hi 2>&$(echo x)", "$(echo x)"),
        ("echo hi <&$(echo x)", "$(echo x)"),
        ("echo hi >&$(echo 1 2)", "$(echo 1 2)"),
        ("echo hi 2>& foo", "foo"),
    ] {
        clean(dir);
        let (_out, err, code, files) = run_ls(dir, script);
        assert_eq!(code, 1, "{script}: stderr={err:?}");
        assert!(
            err.contains(&format!("ambiguous redirect: {word}")),
            "{script}: stderr={err:?}"
        );
        assert!(created(&files).is_empty(), "{script}: {files:?}");
    }
    // A word-0 statement is a redirection-only statement, and the closer of a
    // block reads the operator the same way (the block's own row is
    // `tests/block_redirect.rs::a_glued_closer_takes_its_redirection`).
    clean(dir);
    let (_out, err, code, files) = run_ls(dir, ">&$(echo 1); echo rc=$?");
    assert_eq!((_out.as_str(), code), ("rc=0\n", 0), "stderr={err:?}");
    assert!(created(&files).is_empty(), "{files:?}");
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "while :; do echo a; break; done >& $(echo f)");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["f"]), "{files:?}");
    assert_eq!(body(dir, "f"), "a\n");
}

/// A **bound** fd variable does not capture the quoted target: the target
/// word's gate is `substitute::has_trigger` with the `%` arm **off** (task
/// #371), so `>"%v"` reaches the opener as literal file-name data (the same
/// gate `> a%log` pins in `percent_bytes_in_a_target_stay_file_name_data`).
/// bash, with no fd layer at all, creates the file `%v` (rc 0) — parity.
#[test]
fn a_bound_fd_variable_does_not_capture_a_quoted_target() {
    let dir = scratch("redirect-att_pct_bound");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code, files) = run_ls(
        dir,
        "builtin openat2 --flags O_RDONLY /dev/null %>%v; echo x >\"%v\"",
    );
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(created(&files), names(&["%v"]));
    assert_eq!(body(dir, "%v"), "x\n");
}

/// The two shapes that stay documented divergences, pinned as-is with the
/// owner named: `> ""%v` (bash creates `%v`, rc 0; fdshell parse error rc 1 —
/// the empty quoted pair contributes no mask bit, LESSONS "An empty quoted
/// region contributes no bytes", the same reading as #323's `> ""&f`) and
/// `> %`/`>%` (bash creates `%`; fdshell looks the empty name up, rc 1).
#[test]
fn the_empty_pair_and_the_bare_percent_stay_documented_divergences() {
    let dir = scratch("redirect-att_pct_edges");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo x > \"\"%v");
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "bash: rc 0, creates `%v`; stderr={err:?}"
    );
    assert!(err.contains("invalid redirect"), "stderr={err:?}");
    assert!(created(&files).is_empty(), "{files:?}");
    clean(dir);
    let (out, err, code, files) = run_ls(dir, "echo x >%");
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "bash: rc 0, creates `%`; stderr={err:?}"
    );
    assert!(err.contains("fd variable '' is not set"), "stderr={err:?}");
    assert!(created(&files).is_empty(), "{files:?}");
}

/// The join × redirection row of task #492 (POSIX #2.9): the short-circuited
/// side of a line-ending operator never runs, and its redirect goes with it.
/// Measured 2026-10-30 against bash 5.3.9 and this build; the row is
/// `a_heredoc_only_statement_is_a_redirect_only_statement`'s neighbour.
#[test]
fn a_line_ending_on_a_cond_operator_skips_the_redirected_command() {
    for (script, want, rc) in [
        ("false &&\necho b > /dev/null", "", 1),
        ("false &&\necho b", "", 1),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
    }
}

/// A failing open on a regular command fails **only the command**: the report
/// goes to stderr, the command's status is 1, and the shell continues with the
/// next statement (task #179 — every value below is bash 5.3.9's own, measured
/// on this build). The POSIX specials convert here too, because this battery runs
/// in bash's **default** mode (task #631); the posix-mode aborts are pinned in
/// `a_posix_special_builtin_open_ends_the_run`. The EACCES rows are gated on the
/// `noperm` read probe (the nix sandbox runs as root, LESSONS,
/// `openat2_path.rs::can_read`; the mutants gate runs as a normal uid, where the
/// rows assert). The `&&`-position row is the gate-exempt shape: `echo yes`
/// short-circuits and only `after` prints. The assignment row pins bash's kept
/// assignment (`[1] rc=1`) — its order must not be "fixed".
#[test]
fn failing_open_fails_the_command_and_continues() {
    let dir = seeded("failing_open");
    std::fs::create_dir_all(dir.join("adir")).unwrap();
    std::fs::write(dir.join("existing"), b"old").unwrap();
    std::fs::write(dir.join("noperm"), b"").unwrap();
    std::fs::set_permissions(dir.join("noperm"), std::fs::Permissions::from_mode(0o000)).unwrap();
    let dir = dir.to_str().unwrap();
    let gated = std::fs::File::open(std::path::Path::new(dir).join("noperm")).is_ok();
    if gated {
        eprintln!("the test process can read the 000 file; skipping the EACCES rows");
    }
    // (script, want stdout, want rc, want stderr substring, gated-on-the-000-file)
    for (script, want, rc, errsub, skip) in [
        (
            "echo hi >adir; echo after",
            "after\n",
            0,
            "Is a directory",
            false,
        ),
        (
            "set -o noclobber; echo hi >existing; echo after",
            "after\n",
            0,
            "noclobber",
            false,
        ),
        ("echo hi >missing; echo after", "after\n", 0, "", false),
        (
            "echo hi >noperm; echo after",
            "after\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "echo hi >noperm; echo rc=$?",
            "rc=1\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "if true; then echo hi >noperm; fi; echo after",
            "after\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "{ echo hi >noperm; echo A; }; echo after",
            "A\nafter\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "f() { echo hi >noperm; echo infn; }; f; echo after",
            "infn\nafter\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "echo hi >noperm | cat; echo after",
            "after\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "true >noperm && echo yes; echo after",
            "after\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "X=1 >noperm; echo [$X] rc=$?",
            "[1] rc=1\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "set -e; echo hi >noperm; echo after",
            "",
            1,
            "Permission denied",
            true,
        ),
        (
            "trap 'echo caught' EXIT; echo hi >noperm; echo after",
            "after\ncaught\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "command true >noperm; echo after",
            "after\n",
            0,
            "Permission denied",
            true,
        ),
        // POSIX specials: the default mode converts them like every other command
        // (bash 5.3.20 measured, task #631); `set -o posix` keeps the abort, which
        // `a_posix_special_builtin_open_ends_the_run` pins.
        (
            ": >noperm; echo after",
            "after\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "export X=1 >noperm; echo after",
            "after\n",
            0,
            "Permission denied",
            true,
        ),
        (
            "exec >noperm; echo after",
            "after\n",
            0,
            "Permission denied",
            true,
        ),
        // Deterministic arm pins, measured on bash 5.3.20 and this build: the
        // EACCES-gated rows above only run off-sandbox, so each arm the battery
        // plans to feed also gets a deterministic EISDIR row. Every assignment
        // row matches bash — the scalars are applied before the open
        // (`run_name_omitted`) and the array arm applies its assignment before
        // the failing-open conversion too (task #612), so the array is kept at
        // status 1. The successful-open row pins the same parity on the open
        // that succeeds: the array persists and the status is 0. The `:` row
        // converts in the default mode (bash's `set -o posix` keeps the abort,
        // task #631), and the `wait` row matches bash at parity. The two `%`
        // rows are fdshell's own (bash reads the word as a job spec, rc 1, no
        // file): the forms are simple commands too, so the open converts here
        // and the successful one leaves status 0 (task #709).
        (
            "X=1 >adir; echo [$X] rc=$?",
            "[1] rc=1\n",
            0,
            "Is a directory",
            false,
        ),
        (
            "X=1 Y=2 >adir; echo [$X][$Y] rc=$?",
            "[1][2] rc=1\n",
            0,
            "Is a directory",
            false,
        ),
        (
            "A=(1) >adir; echo [${A[@]}] rc=$?",
            "[1] rc=1\n",
            0,
            "Is a directory",
            false,
        ),
        (
            "%v=%CWD >adir; echo after",
            "after\n",
            0,
            "Is a directory",
            false,
        ),
        ("%v=%CWD >existing; echo rc=$?", "rc=0\n", 0, "", false),
        // The three array forms convert too, through their own dispatch arm's
        // `failing::pass` (`run_dispatch/array_ops.rs`): the open fails before
        // the empty array is stored, so the statement reports and the run goes on.
        (
            "%arr=[] >adir; echo after",
            "after\n",
            0,
            "Is a directory",
            false,
        ),
        (": >adir; echo after", "after\n", 0, "Is a directory", false),
        (
            "wait >adir; echo after",
            "after\n",
            0,
            "Is a directory",
            false,
        ),
    ] {
        if skip && gated {
            continue;
        }
        let (out, err, code) = run(&format!("cd {dir}; {script}"));
        assert_eq!((out.as_str(), code), (want, rc), "{script}: stderr={err:?}");
        if errsub.is_empty() {
            assert!(err.is_empty(), "{script}: stderr={err:?}");
        } else {
            assert!(err.contains(errsub), "{script}: stderr={err:?}");
        }
    }
}

/// Under `set -o posix` a failing open on a **special builtin** ends the run
/// (task #631): the report goes to stderr and the shell exits at rc 1 — bash
/// 5.3.20's own answer, measured on this host. The default mode converts (the
/// battery above); the two never-opened-close control rows are the task's own,
/// and they do **not** move: a close of a never-opened fd is not an error to
/// abort on. The EISDIR rows are deterministic; the EACCES rows are gated on the
/// `noperm` read probe like the battery above.
///
/// Two rows pin fdshell's own shape where it differs from bash, both named:
/// the subshell's abort stays inside the child (bash agrees, rc 0), and the EXIT
/// trap does **not** run on the abort channel at all — fdshell's pre-existing
/// property of every abort, measured with `trap 'echo caught' EXIT; if ; fi`
/// (a parse error still aborts; bash prints `caught` there too). Since task
/// #771 the default-mode runtime family no longer aborts, so the residual
/// shapes are the parse error and a posix special builtin's abort.
#[test]
fn a_posix_special_builtin_open_ends_the_run() {
    let dir = seeded("posix_special");
    std::fs::create_dir_all(dir.join("adir")).unwrap();
    std::fs::write(dir.join("noperm"), b"").unwrap();
    std::fs::set_permissions(dir.join("noperm"), std::fs::Permissions::from_mode(0o000)).unwrap();
    let dir = dir.to_str().unwrap();
    let gated = std::fs::File::open(std::path::Path::new(dir).join("noperm")).is_ok();
    if gated {
        eprintln!("the test process can read the 000 file; skipping the EACCES rows");
    }
    // (script, want stdout, want rc, want stderr substring, gated-on-the-000-file)
    for (script, want, rc, errsub, skip) in [
        // The abort is not protected by a control operator.
        (
            "set -o posix; : >adir; echo after",
            "",
            1,
            "Is a directory",
            false,
        ),
        (
            "set -o posix; export X=1 >adir; echo after",
            "",
            1,
            "Is a directory",
            false,
        ),
        (
            "set -o posix; exec >adir; echo after",
            "",
            1,
            "Is a directory",
            false,
        ),
        (
            "set -o posix; : >adir && echo yes; echo after",
            "",
            1,
            "Is a directory",
            false,
        ),
        (
            "set -o posix; : >adir || echo handled; echo after",
            "",
            1,
            "Is a directory",
            false,
        ),
        // The function frame propagates the body's abort: the whole run ends.
        (
            "set -o posix; f(){ : >adir; }; f; echo after",
            "",
            1,
            "Is a directory",
            false,
        ),
        // The abort is confined to the subshell, and the toggle-back restores.
        (
            "set -o posix; ( : >adir ); echo after",
            "after\n",
            0,
            "Is a directory",
            false,
        ),
        (
            "set -o posix; set +o posix; : >adir; echo after",
            "after\n",
            0,
            "Is a directory",
            false,
        ),
        // fdshell's abort channel runs no EXIT trap (named above).
        (
            "set -o posix; trap 'echo caught' EXIT; : >adir; echo after",
            "",
            1,
            "Is a directory",
            false,
        ),
        // The task's own control rows: a close of a never-opened fd is silent.
        (
            "set -o posix; exec 4>&-; echo rc=$?",
            "rc=0\n",
            0,
            "",
            false,
        ),
        (
            "set -o posix; f(){ exec 4>&-; }; f; echo rc=$?",
            "rc=0\n",
            0,
            "",
            false,
        ),
        (
            "set -o posix; : >noperm; echo after",
            "",
            1,
            "Permission denied",
            true,
        ),
        (
            "set -o posix; shift >noperm; echo after",
            "",
            1,
            "Permission denied",
            true,
        ),
        (
            "set -o posix; set -- a >noperm; echo after",
            "",
            1,
            "Permission denied",
            true,
        ),
        // The default-mode twin of the row above, and the option's own listing,
        // in the same scratch dir.
        (": >adir; echo after", "after\n", 0, "Is a directory", false),
        (
            "set -o posix; set -o | grep posix",
            "posix on\n",
            0,
            "",
            false,
        ),
    ] {
        if skip && gated {
            continue;
        }
        let (out, err, code) = run(&format!("cd {dir}; {script}"));
        assert_eq!((out.as_str(), code), (want, rc), "{script}: stderr={err:?}");
        if errsub.is_empty() {
            assert!(err.is_empty(), "{script}: stderr={err:?}");
        } else {
            assert!(err.contains(errsub), "{script}: stderr={err:?}");
        }
    }
}

/// The two halves of task #771's decision, measured against bash 5.3.20 on this
/// host: in the default mode every runtime report converts — `cd /nope/x` keeps
/// the tail at rc 0 — and under `set -o posix` a special builtin's runtime
/// report keeps the abort (`set -Z`: no tail, rc 1; bash's usage rc is 2, the
/// conversion rule of task #179 owns the value).
#[test]
fn the_decision_halves_convert_in_default_and_abort_under_posix() {
    let (out, err, code) = run("cd /nope/x; echo after");
    assert_eq!((out.as_str(), code), ("after\n", 0), "stderr={err:?}");
    assert!(err.contains("cd"), "the report prints: {err:?}");

    let (out, err, code) = run("set -o posix; set -Z; echo after");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("set"), "the report prints: {err:?}");
}

/// The partial-scope row of task #179: the def list opens `ok1` **before** the
/// failing open, and the scope restores the fds before the shell continues —
/// bash prints `after` and the unchanged cwd at rc 0, `ok1` is created empty,
/// and nothing lands in it. Gated on the `noperm` read probe like
/// `failing_open_fails_the_command_and_continues`.
#[test]
fn the_partial_scope_restores_before_the_shell_continues() {
    let dir = seeded("partial_scope");
    std::fs::write(dir.join("noperm"), b"").unwrap();
    std::fs::set_permissions(dir.join("noperm"), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(dir.join("noperm")).is_ok() {
        eprintln!("the test process can read the 000 file; skipping the EACCES row");
        return;
    }
    let dir_str = dir.to_str().unwrap();
    let (out, err, code) = run(&format!(
        "cd {dir_str}; cd /nonexistent > ok1 > noperm; echo after; pwd"
    ));
    let want = format!("after\n{dir_str}\n");
    assert_eq!((out.as_str(), code), (want.as_str(), 0), "stderr={err:?}");
    assert!(err.contains("Permission denied"), "stderr={err:?}");
    assert_eq!(
        std::fs::read(dir.join("ok1")).unwrap(),
        b"",
        "bash creates the empty ok1 too; nothing lands in it"
    );
}

/// The `%`-namespace assignment forms are simple commands, so their redirections
/// apply for the statement's duration and the fds come back when it finishes
/// (POSIX #2.4, task #709). Both rows are fdshell's own: bash reads the word as
/// a job spec (`fg: no job control`, rc 1, no file), the accepted `%`-namespace
/// divergence — what lands here is the **redirection**.
///
/// The first row is the restore proof: had the scope left fd 1 on the file, `hi`
/// would land in `a` and stdout would be empty. The second pins the open-first
/// ordering — the copy fails (`fd variable not set`, a runtime report that
/// converts, task #771), yet the file exists, empty: the redirection happens
/// before the handler, which is what the description's row asks for.
#[test]
fn fd_assign_forms_apply_their_redirections_and_restore() {
    let dir = scratch("redirect-fd_assign");
    let dir = dir.to_str().unwrap();
    clean(dir);
    let (out, err, code) = run(&format!("cd {dir}; %v=%CWD > a; echo hi"));
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert_eq!(
        body(dir, "a"),
        "",
        "the scope restored fd 1; nothing landed in `a`"
    );
    clean(dir);
    let (out, err, code) = run(&format!("cd {dir}; x=1; %v=%x > a; echo after"));
    assert_eq!((out.as_str(), code), ("after\n", 0), "stderr={err:?}");
    assert!(err.contains("fd variable not set"), "stderr={err:?}");
    assert_eq!(body(dir, "a"), "", "the open ran before the failing copy");
}
