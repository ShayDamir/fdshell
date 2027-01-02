#![allow(clippy::unwrap_used)]

use std::process::{Command, Stdio};
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// `fdshell -c script` → (stdout, stderr, exit code).
fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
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

/// A binding created inside a `{ …; }` group is closed at the group's end.
#[test]
fn a_group_binding_dies_at_the_groups_end() {
    let (out, err, code) = run("{ builtin memfd %>%m; builtin statx %m; }; builtin statx %m");
    assert!(out.contains("kind=file"), "stdout={out:?}");
    assert_eq!(code, 1, "the after-group statx must fail: stderr={err:?}");
    assert!(
        err.contains("no fd variable with that name is set"),
        "stderr={err:?}"
    );
}

/// A top-level binding is not scoped: it persists past the end of the script.
#[test]
fn a_top_level_binding_persists() {
    let (out, _err, code) = run("builtin memfd %>%m; builtin statx %m");
    assert_eq!(code, 0);
    assert!(out.contains("kind=file"), "stdout={out:?}");
}

/// Rebinding an outer name inside a group restores the outer binding:
/// the inner memfd is size 0, the outer one size 11.
#[test]
fn a_rebound_name_restores_the_outer_binding() {
    let (out, _err, code) = run(
        "builtin memfd --size 11 %>%x; { builtin memfd %>|%x; builtin statx %x; }; builtin statx %x",
    );
    assert_eq!(code, 0);
    let sizes: Vec<&str> = out.split("size=").skip(1).collect();
    assert_eq!(sizes.len(), 2, "stdout={out:?}");
    assert!(
        sizes.first().is_some_and(|s| s.starts_with("0 ")),
        "inner first: {out:?}"
    );
    assert!(
        sizes.get(1).is_some_and(|s| s.starts_with("11 ")),
        "outer restored: {out:?}"
    );
}

/// A copy made inside a group dies with the group; the source stays.
#[test]
fn a_copy_made_in_a_group_dies_with_it() {
    let (out, _err, code) =
        run("builtin memfd %>%x; { %y=%x; builtin statx %y; }; builtin statx %y");
    assert_eq!(code, 1);
    assert!(out.contains("kind=file"), "stdout={out:?}");
}

/// `if` arms are scoped, the condition is not: a binding made in the
/// condition stays visible past `fi`, the arm's own binding dies.
#[test]
fn an_if_arm_binding_dies_at_the_arms_end() {
    let (out, _err, code) = run(
        "if builtin memfd %>%c; then builtin memfd %>%d; builtin statx %d; fi; builtin statx %d",
    );
    assert_eq!(code, 1);
    assert!(out.contains("kind=file"), "stdout={out:?}");
    let (out, _err, code) = run("if builtin memfd %>%c; then :; fi; builtin statx %c");
    assert_eq!(code, 0, "the condition's binding is not scoped");
    assert!(out.contains("kind=file"), "stdout={out:?}");
}

/// A `while` body gets one scope per iteration, and nothing past `done`.
#[test]
fn a_while_body_is_scoped_per_iteration() {
    let (out, _err, code) = run(
        "i=0; while [ $i -lt 2 ]; do builtin memfd %>|%q; builtin statx %q; i=$((i+1)); done; builtin statx %q",
    );
    assert_eq!(code, 1);
    assert_eq!(out.matches("kind=file").count(), 2, "stdout={out:?}");
}

/// An arithmetic `for` body gets one scope per iteration, and nothing
/// past `done`: the capture reuses `%q` each iteration, and the final
/// `statx %q` finds no binding.
#[test]
fn an_arith_for_body_is_scoped_per_iteration() {
    let (out, err, code) = run(
        "for ((i=0;i<2;i++)); do builtin memfd --size 5 %>%q; builtin statx %q; done; builtin statx %q",
    );
    assert_eq!(code, 1, "the after-done statx must fail: stderr={err:?}");
    assert_eq!(out.matches("kind=file").count(), 2, "stdout={out:?}");
    assert_eq!(out.matches("size=5").count(), 2, "stdout={out:?}");
    assert!(
        err.contains("no fd variable with that name is set"),
        "stderr={err:?}"
    );
}

/// The fd loop variable is scoped to each iteration of a `for`.
#[test]
fn a_for_fd_variable_dies_with_the_loop() {
    let (out, _err, code) = run(
        "builtin pipe %rd>%r %wr>%w; %a+=%r; %a+=%w; for %x in %a; do builtin statx %x; done; builtin statx %x",
    );
    assert_eq!(code, 1);
    assert_eq!(out.matches("kind=fifo").count(), 2, "stdout={out:?}");
}

/// One scope per dup entry of a word-`for` over an fd array: a binding
/// the body makes for the first entry must not leak into the body run
/// for the next entry (or past `done`).
#[test]
fn a_word_for_body_is_scoped_per_dup_entry() {
    let (out, err, code) = run(
        "builtin pipe %rd>%r %wr>%w; %a+=%r; %a+=%w; for %x in %a; do builtin statx %x; builtin memfd --size 5 %>%q; builtin statx %q; done; builtin statx %q",
    );
    assert_eq!(code, 1, "the after-done statx must fail: stderr={err:?}");
    assert_eq!(out.matches("kind=fifo").count(), 2, "stdout={out:?}");
    assert_eq!(out.matches("size=5").count(), 2, "stdout={out:?}");
    assert!(
        err.contains("no fd variable with that name is set"),
        "stderr={err:?}"
    );
}

/// The taken `case` clause is scoped.
#[test]
fn a_case_clause_binding_dies_at_the_clauses_end() {
    let (out, _err, code) =
        run("case a in a) builtin memfd --size 3 %>%c; builtin statx %c;; esac; builtin statx %c");
    assert_eq!(code, 1);
    assert!(out.contains("size=3"), "stdout={out:?}");
}

/// A function call's fd bindings die at the return.
#[test]
fn a_function_binding_dies_at_the_return() {
    let (out, _err, code) =
        run("f(){ builtin memfd %>%f; builtin statx %f; }; f; builtin statx %f");
    assert_eq!(code, 1);
    assert!(out.contains("kind=file"), "stdout={out:?}");
}

/// `local %name` clears the binding for the call and restores it after.
#[test]
fn a_local_fd_declare_clears_and_restores() {
    let (out, _err, code) = run(
        "builtin memfd %>%a; f(){ local %a; builtin statx %a; }; f; echo done; builtin statx %a",
    );
    assert_eq!(code, 0, "the outer binding must come back");
    assert_eq!(
        out.matches("kind=file").count(),
        1,
        "only the after-call statx sees a binding: {out:?}"
    );
    assert!(out.contains("done"), "stdout={out:?}");
}

/// `local %name=%src` dups the source under the new name for the call;
/// the new name is gone after the return, the source stays.
#[test]
fn a_local_fd_copy_dups_the_source_for_the_call() {
    let (out, _err, code) = run(
        "builtin memfd --size 7 %>%a; f(){ local %b=%a; builtin statx %b; }; f; echo done; builtin statx %b",
    );
    assert_eq!(code, 1, "the local name must be gone after the call");
    assert!(out.contains("size=7"), "stdout={out:?}");
    assert!(out.contains("done"), "stdout={out:?}");
}

/// `local %name` over a name the caller never bound stays unbound after.
#[test]
fn a_local_fd_declare_of_an_unbound_name_stays_unbound() {
    let (out, _err, code) = run("f(){ local %n; echo in; }; f; builtin statx %n");
    assert_eq!(code, 1);
    assert!(out.contains("in"), "stdout={out:?}");
}

/// `unset %name` inside a scope restores the outer binding at the end.
#[test]
fn an_unset_inside_a_scope_restores_the_outer_binding() {
    let (out, _err, code) =
        run("builtin memfd %>%x; { unset %x; builtin statx %x; }; builtin statx %x");
    assert_eq!(code, 0);
    assert!(out.contains("kind=file"), "stdout={out:?}");
}

/// A use after `unset %name` reports at run time (the parse-time half of
/// the linear-use check is a follow-up: see session-summary.md).
#[test]
fn a_use_after_unset_reports() {
    let (_out, err, code) = run("builtin memfd %>%x; unset %x; builtin statx %x");
    assert_eq!(code, 1);
    assert!(
        err.contains("no fd variable with that name is set"),
        "stderr={err:?}"
    );
}

/// `%CWD` is shell-maintained and never scoped: `cd` re-binds it inside
/// a group and the prompt base survives the group.
#[test]
fn cwd_stays_global_inside_a_group() {
    let (out, _err, code) = run("cd /tmp; { builtin statx %CWD; }; builtin statx %CWD");
    assert_eq!(code, 0);
    assert_eq!(out.matches("kind=dir").count(), 2, "stdout={out:?}");
}
