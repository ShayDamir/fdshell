#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;
use std::sync::atomic::{AtomicU64, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop. pid + counter is
/// unique among *live* processes only, so the scratch must die with its
/// process: pids are recycled, and a dir that outlives its process is a later
/// run's inherited dir with that run's files in it (LESSONS, task #255; sweep
/// task #342). Removal is `.ok()`-tolerant: teardown never panics, and it
/// runs on a failing test's unwind, which is exactly the test that used to
/// leak.
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl std::ops::Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsRef<std::path::Path> for Scratch {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

fn tmpdir() -> Scratch {
    let pid = std::process::id();
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut p = std::env::temp_dir();
    p.push(format!("fdshell_test_{}_{}", pid, id));
    std::fs::create_dir_all(&p).unwrap();
    Scratch(p)
}

fn run_fdshell(input: &str, dir: &std::path::Path) -> std::process::Output {
    let mut child = Command::new(BIN)
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();

    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn run_c(cmd: &str, dir: &std::path::Path) -> std::process::Output {
    Command::new(BIN)
        .args(["-c", cmd])
        .current_dir(dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap()
}

fn assert_ok(output: &std::process::Output, msg: &str) {
    assert!(
        output.status.success(),
        "{}: exit={:?} stderr={}",
        msg,
        output.status.code(),
        str::from_utf8(&output.stderr).unwrap()
    );
}

#[test]
fn c_echo() {
    let dir = tmpdir();
    let output = run_c("echo hello", &dir);
    assert_ok(&output, "c_echo");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "hello");
}

#[test]
fn c_echo_semicolon() {
    let dir = tmpdir();
    let output = run_c("echo a; echo b", &dir);
    assert_ok(&output, "c_echo_semicolon");
    assert_eq!(
        str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
}

#[test]
fn c_mkdirat_openat2() {
    let dir = tmpdir();
    let script = concat!(
        "builtin mkdirat --mode 0755 d %>%d; ",
        "builtin openat2 --dirfd %d --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 f %>%f; ",
        "echo hello >%f",
    );
    let output = run_c(script, &dir);
    assert_ok(&output, "c_mkdirat_openat2");

    let content = std::fs::read_to_string(dir.join("d").join("f")).unwrap();
    assert_eq!(content.trim(), "hello");
}

#[test]
fn c_pipeline() {
    let dir = tmpdir();
    let output = run_c("echo pipedata | cat", &dir);
    assert_ok(&output, "c_pipeline");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "pipedata");
}

#[test]
fn c_nonzero_exit() {
    let dir = tmpdir();
    let output = run_c("nonexistent_xyzzy", &dir);
    assert!(
        !output.status.success(),
        "expected non-zero exit for unknown command"
    );
}

#[test]
fn c_and_operator_both_succeed() {
    let dir = tmpdir();
    let output = run_c("echo a && echo b", &dir);
    assert_ok(&output, "c_and_operator_both_succeed");
    let lines: Vec<&str> = str::from_utf8(&output.stdout).unwrap().lines().collect();
    assert_eq!(lines, ["a", "b"]);
}

#[test]
fn c_and_operator_short_circuit() {
    let dir = tmpdir();
    let output = run_c("nonexistent_xyz && echo should_not_run", &dir);
    assert!(!output.status.success(), "expected non-zero exit");
    let stdout = str::from_utf8(&output.stdout).unwrap();
    assert_eq!(stdout.trim(), "", "second command should not run");
}

#[test]
fn c_false_and_true() {
    let dir = tmpdir();
    let output = run_c("false && true", &dir);
    assert!(!output.status.success(), "false should exit non-zero");
    let stdout = str::from_utf8(&output.stdout).unwrap();
    assert_eq!(stdout.trim(), "", "true should not run after false");
}

#[test]
fn c_or_operator_short_circuit() {
    let dir = tmpdir();
    let output = run_c("true || echo should_not_run", &dir);
    assert_ok(&output, "c_or_operator_short_circuit");
    let stdout = str::from_utf8(&output.stdout).unwrap();
    assert_eq!(stdout.trim(), "", "second should not run after true");
}

#[test]
fn c_or_operator_runs_on_fail() {
    let dir = tmpdir();
    let output = run_c("false || echo ran", &dir);
    assert_ok(&output, "c_or_operator_runs_on_fail");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "ran");
}

#[test]
fn c_or_and_chain() {
    let dir = tmpdir();
    let output = run_c("false || echo ran && echo also_ran", &dir);
    assert_ok(&output, "c_or_and_chain");
    let lines: Vec<&str> = str::from_utf8(&output.stdout).unwrap().lines().collect();
    assert_eq!(lines, ["ran", "also_ran"]);
}

#[test]
fn c_or_quoted() {
    let dir = tmpdir();
    let output = run_c("echo \"a || b\"", &dir);
    assert_ok(&output, "c_or_quoted");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "a || b");
}

#[test]
fn c_and_operator_quoted() {
    let dir = tmpdir();
    let output = run_c("echo \"a && b\"", &dir);
    assert_ok(&output, "c_and_operator_quoted");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "a && b");
}

#[test]
fn c_and_operator_chained() {
    let dir = tmpdir();
    let output = run_c("echo a && echo b && echo c", &dir);
    assert_ok(&output, "c_and_operator_chained");
    let lines: Vec<&str> = str::from_utf8(&output.stdout).unwrap().lines().collect();
    assert_eq!(lines, ["a", "b", "c"]);
}

#[test]
fn c_and_operator_chain_short_circuit() {
    let dir = tmpdir();
    let output = run_c("echo a && nonexistent_xyz && echo c", &dir);
    assert!(!output.status.success(), "expected non-zero exit");
    let stdout = str::from_utf8(&output.stdout).unwrap();
    assert_eq!(stdout.trim(), "a", "only first command should run");
}

#[test]
fn c_quoted_or_in_failed_and_branch() {
    // After a failing `&&` part the scan skips to the next `||`; a quoted
    // `||` inside that skipped branch must not desync the quote state.
    let dir = tmpdir();
    let output = run_c("false && \"a||b\" || echo WIN", &dir);
    assert_ok(&output, "c_quoted_or_in_failed_and_branch");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "WIN");
}

#[test]
fn c_empty_string() {
    let dir = tmpdir();
    let output = run_c("", &dir);
    assert_ok(&output, "c_empty_string");
    assert_eq!(str::from_utf8(&output.stdout).unwrap(), "");
}

#[test]
fn become_builtin_echo() {
    let dir = tmpdir();
    let output = run_c("become builtin echo hello", &dir);
    assert_ok(&output, "become_builtin_echo");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "hello");
}

#[test]
fn become_external_echo() {
    let dir = tmpdir();
    let output = run_c("become echo hello", &dir);
    assert_ok(&output, "become_external_echo");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "hello");
}

/// The control row for `exec` with no operands: `become` is fdshell's own verb,
/// it has no POSIX counterpart, and it keeps its missing-argument error. The
/// split with `exec_no_operands_is_a_no_op_at_status_zero` below is deliberate.
#[test]
fn become_no_args() {
    let dir = tmpdir();
    let output = run_c("become", &dir);
    assert!(!output.status.success(), "become with no args should fail");
}

/// POSIX's command-omitted rule for `exec` (not a README example; bash measured
/// `rc=0`, rc 0): with no operands there is no command to run, so the status is
/// **0**, nothing is reported, and the script continues.
#[test]
fn exec_no_operands_is_a_no_op_at_status_zero() {
    let dir = tmpdir();
    let output = run_c("exec; echo rc=$?", &dir);
    assert_ok(&output, "exec_no_operands_is_a_no_op_at_status_zero");
    assert_eq!(str::from_utf8(&output.stdout).unwrap(), "rc=0\n");
    assert_eq!(str::from_utf8(&output.stderr).unwrap(), "");
}

/// The row that pins the *body* of the no-operand `exec`: it **sets** the status
/// to 0 even behind a failing command (bash measured `rc=0`, rc 0).
#[test]
fn exec_no_operands_sets_the_status_to_zero_after_a_failure() {
    let dir = tmpdir();
    let output = run_c("false; exec; echo rc=$?", &dir);
    assert_ok(
        &output,
        "exec_no_operands_sets_the_status_to_zero_after_a_failure",
    );
    assert_eq!(str::from_utf8(&output.stdout).unwrap(), "rc=0\n");
}

/// And the shell is not left: bash measured both lines and rc 0.
#[test]
fn exec_no_operands_lets_the_shell_continue() {
    let dir = tmpdir();
    let output = run_c("exec; echo rc=$?; echo more", &dir);
    assert_ok(&output, "exec_no_operands_lets_the_shell_continue");
    assert_eq!(
        str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["rc=0", "more"]
    );
}

#[test]
fn become_builtin_no_name() {
    let dir = tmpdir();
    let output = run_c("become builtin", &dir);
    assert!(
        !output.status.success(),
        "become builtin with no name should fail"
    );
}

#[test]
fn become_redirect() {
    let dir = tmpdir();
    let output = run_c("become builtin echo hello >out.txt", &dir);
    assert_ok(&output, "become_redirect");
    let content = std::fs::read_to_string(dir.join("out.txt")).unwrap();
    assert_eq!(content.trim(), "hello");
}

#[test]
fn become_prevents_continuation() {
    let dir = tmpdir();
    // `become` replaces the shell; subsequent commands never run.
    let output = run_c("become builtin echo hello; echo world", &dir);
    assert_ok(&output, "become_prevents_continuation");
    let stdout = str::from_utf8(&output.stdout).unwrap().trim();
    assert_eq!(stdout, "hello");
}

#[test]
fn builtin_pipe_create() {
    let dir = tmpdir();
    let output = run_c("builtin pipe %rd>%r %wr>%w", &dir);
    assert_ok(&output, "builtin_pipe_create");
}

#[test]
fn builtin_pipe_write_read() {
    let dir = tmpdir();
    let cmd = concat!(
        "builtin pipe %rd>%r %wr>%w; ",
        "builtin echo hello >%w; ",
        "builtin echo world >%w; ",
        "unset %w; ",
        "cat <%r",
    );
    let output = run_c(cmd, &dir);
    assert_ok(&output, "builtin_pipe_write_read");
    let stdout = str::from_utf8(&output.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines, ["hello", "world"]);
}

#[test]
fn builtin_pipe_write_read_cmd_subst() {
    let dir = tmpdir();
    let cmd = concat!(
        "builtin pipe %rd>%r %wr>%w; ",
        "builtin echo hello >%w; ",
        "builtin echo world >%w; ",
        "unset %w; ",
        "MESSAGE=$(cat <%r); ",
        "builtin echo $MESSAGE",
    );
    let output = run_c(cmd, &dir);
    assert_ok(&output, "builtin_pipe_write_read_cmd_subst");
    let stdout = str::from_utf8(&output.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    // Unquoted $MESSAGE is word-split on IFS, so the two lines become two args.
    assert_eq!(lines, ["hello world"]);
}

#[test]
fn builtin_pipe_nonblock() {
    let dir = tmpdir();
    let output = run_c("builtin pipe --flags O_NONBLOCK %rd>%r %wr>%w", &dir);
    assert_ok(&output, "builtin_pipe_nonblock");
}

#[test]
fn builtin_resolve_success() {
    let dir = tmpdir();
    let output = run_c("builtin resolve echo %>%fd", &dir);
    assert_ok(&output, "builtin_resolve_success");
}

#[test]
fn builtin_resolve_and_exec() {
    let dir = tmpdir();
    let cmd = concat!(
        "builtin resolve echo %>%fd; ",
        "builtin exec_fd %fd echo hello",
    );
    let output = run_c(cmd, &dir);
    assert_ok(&output, "builtin_resolve_and_exec");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "hello");
}

#[test]
fn builtin_echo_simple() {
    let dir = tmpdir();
    let output = run_c("builtin echo hello", &dir);
    assert_ok(&output, "builtin_echo_simple");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "hello");
}

#[test]
fn builtin_echo_empty() {
    let dir = tmpdir();
    let output = run_c("builtin echo", &dir);
    assert_ok(&output, "builtin_echo_empty");
    assert_eq!(str::from_utf8(&output.stdout).unwrap(), "\n");
}

#[test]
fn builtin_echo_multiple() {
    let dir = tmpdir();
    let output = run_c("builtin echo hello world", &dir);
    assert_ok(&output, "builtin_echo_multiple");
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap().trim(),
        "hello world"
    );
}

#[test]
fn builtin_echo_redirect_file() {
    let dir = tmpdir();
    let output = run_c("builtin echo data >out.txt", &dir);
    assert_ok(&output, "builtin_echo_redirect_file");
    let content = std::fs::read_to_string(dir.join("out.txt")).unwrap();
    assert_eq!(content.trim(), "data");
}

#[test]
fn builtin_echo_semicolon() {
    let dir = tmpdir();
    let output = run_c("builtin echo a; builtin echo b", &dir);
    assert_ok(&output, "builtin_echo_semicolon");
    let lines: Vec<&str> = str::from_utf8(&output.stdout).unwrap().lines().collect();
    assert_eq!(lines, ["a", "b"]);
}

#[test]
fn builtin_nonexistent() {
    let dir = tmpdir();
    let output = run_c("builtin nonexistent", &dir);
    assert_eq!(
        output.status.code(),
        Some(1),
        "nonexistent builtin should exit with error code 1"
    );
}

#[test]
fn builtin_exec_at_script() {
    let dir = tmpdir();
    let cmd = concat!(
        "builtin mkdirat --mode 0755 foo %>%foo; ",
        "builtin openat2 --dirfd %foo --flags O_CREAT --flags O_RDWR --mode 0755 bar %>%bar; ",
        "builtin echo \"#!/bin/sh\" >%bar; ",
        "echo \"echo hello-world\" >%bar; ",
        "unset %bar; ",
        "builtin exec_at %foo bar",
    );
    let output = run_c(cmd, &dir);
    assert_ok(&output, "builtin_exec_at_script");
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap().trim(),
        "hello-world"
    );
}

#[test]
fn readme_first_example() {
    let dir = tmpdir();

    let script = r#"
builtin mkdirat --dirfd %CWD --mode 0755 foo %>%foo
builtin mkdirat --dirfd %CWD --mode 0755 bar %>%bar
builtin openat2 --dirfd %foo --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 baz %>%baz
builtin renameat2 --olddirfd %foo --newdirfd %bar baz qux
echo "test" >%baz
"#;

    let output = run_fdshell(script, &dir);

    assert!(
        output.status.success(),
        "exit: {:?}\nstderr: {}",
        output.status.code(),
        str::from_utf8(&output.stderr).unwrap()
    );

    let target = dir.join("bar").join("qux");
    assert!(target.exists(), "bar/qux should exist after renameat2");
    let content = std::fs::read_to_string(&target).unwrap();
    assert_eq!(content.trim(), "test");
}

#[test]
fn file_redirects_and_pipeline() {
    let dir = tmpdir();

    // Pipeline: builtin echo writes to pipe, cat reads from pipe to file.
    // Using `builtin` ensures the child exits normally (preserving coverage).
    let script = r#"
echo "line1" >a.txt
echo "line2" >>a.txt
cat <a.txt >b.txt
builtin echo "pipedata" | cat >result.txt
"#;

    let output = run_fdshell(script, &dir);
    assert!(
        output.status.success(),
        "exit: {:?}\nstderr: {}",
        output.status.code(),
        str::from_utf8(&output.stderr).unwrap()
    );

    let content = std::fs::read_to_string(dir.join("result.txt")).unwrap();
    assert_eq!(content.trim(), "pipedata");
    assert_eq!(
        std::fs::read_to_string(dir.join("b.txt"))
            .unwrap()
            .lines()
            .count(),
        2,
    );
}

#[test]
fn nested_simple_echo() {
    let dir = tmpdir();
    let fdshell_dir = std::path::Path::new(BIN).parent().unwrap();
    let mut cmd = std::process::Command::new(BIN);
    cmd.args(["-c", "fdshell -c \"echo hello\""]);
    cmd.current_dir(&dir);
    let path = std::env::var("PATH").unwrap_or_default();
    cmd.env("PATH", format!("{}:{}", fdshell_dir.display(), path));
    let output = cmd.output().unwrap();
    assert_ok(&output, "nested_simple_echo");
    assert_eq!(std::str::from_utf8(&output.stdout).unwrap().trim(), "hello");
}

#[test]
fn nested_import_export_roundtrip() {
    let dir = tmpdir();

    let script = concat!(
        "builtin openat2 --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 testfile %>%testfile; ",
        "fdshell -c \"builtin import_fd 5 %>%imported; builtin export_fd exported %imported\" ",
        "5>%testfile %>%captured; ",
        "builtin echo hello >%captured",
    );

    let fdshell_dir = std::path::Path::new(BIN).parent().unwrap();
    let mut cmd = std::process::Command::new(BIN);
    cmd.args(["-c", script]);
    cmd.current_dir(&dir);
    let path = std::env::var("PATH").unwrap_or_default();
    cmd.env("PATH", format!("{}:{}", fdshell_dir.display(), path));
    let output = cmd.output().unwrap();
    assert_ok(&output, "nested_import_export_roundtrip");

    let content = std::fs::read_to_string(dir.join("testfile")).unwrap();
    assert_eq!(content.trim(), "hello");
}
#[test]
fn exit_valid_code() {
    let dir = tmpdir();
    let output = run_c("exit 0", &dir);
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn exit_max_valid_code() {
    let dir = tmpdir();
    let output = run_c("exit 255", &dir);
    assert_eq!(output.status.code(), Some(255));
}

#[test]
fn exec_builtin_replaces_shell() {
    let dir = tmpdir();
    let output = run_c("exec builtin echo hello", &dir);
    assert_ok(&output, "exec_builtin_replaces_shell");
    assert_eq!(str::from_utf8(&output.stdout).unwrap().trim(), "hello");
}

#[test]
fn out_of_range_redirect_export_is_graceful_error() {
    let dir = tmpdir();
    let script = concat!(
        "builtin mkdirat --mode 0755 d %>%d; ",
        "builtin openat2 --dirfd %d --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 f %>%f; ",
        "true 2147483647>%f",
    );
    let output = run_c(script, &dir);
    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert!(
        !stderr.contains("panicked"),
        "must not panic: exit={:?} stderr={}",
        output.status.code(),
        stderr
    );
    assert!(
        stderr.contains("file descriptor number is out of range"),
        "expected actionable error, got: {}",
        stderr
    );
}
