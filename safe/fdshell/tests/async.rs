#![cfg_attr(test, allow(clippy::unwrap_used))]

//! The plain `&` async operator (task #326): the statement before it becomes
//! a background job (the shell forks itself, the child runs the identical
//! foreground path), the parent continues with status 0. Every async pin ends
//! with `wait` so the harness's stdout pipe closes deterministically
//! (background children inherit stdout, LESSONS), and asserts output *sets*
//! for async output — parent and child interleave, order is never pinned.

use std::io::Write as _;
use std::process::Command;
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> std::process::Output {
    Command::new(BIN).args(["-c", script]).output().unwrap()
}

/// Run with `input` piped into the child's stdin, closing it before the wait
/// (task #919): the async stdin rows need a stdin that would answer, so a
/// shell that inherits it instead of reading `/dev/null` is observable.
fn run_with_stdin(script: &str, input: &str) -> (String, i32) {
    let mut child = Command::new(BIN)
        .args(["-c", script])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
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
        str::from_utf8(&out.stdout).unwrap().to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// The output lines as a set (async output has no order).
fn lines(out: &std::process::Output) -> Vec<String> {
    let stdout = str::from_utf8(&out.stdout).unwrap();
    let mut v: Vec<String> = stdout.lines().map(str::to_string).collect();
    v.sort();
    v
}

fn scratch_dir() -> Scratch {
    testutil::scratch("async")
}

/// The path of `name` inside the guard's dir (the old `Scratch::file` method:
/// the shared guard is a foreign type, so the helper is a free function).
fn scratch_file(guard: &Scratch, name: &str) -> String {
    guard.0.join(name).to_str().unwrap().to_string()
}

/// A per-test scratch file **inside** the guarded dir (background children
/// write their own stdout redirect, so a multi-job pin never depends on
/// interleaving). Returns the path and the guard that removes the dir — bind
/// both (`let (f, _s) = …`; a bare `let _ = …` drops at once, LESSONS).
fn scratch(tag: &str) -> (String, Scratch) {
    let dir = scratch_dir();
    let path = scratch_file(&dir, &format!("async-{tag}"));
    (path, dir)
}

/// Two scratch files in **one** guarded dir — one guard per test, bind all
/// three (`let (a, b, _s) = two_paths("2a", "2b");`, the `two_paths` shape in
/// `tests/redirect.rs`).
fn two_paths(ta: &str, tb: &str) -> (String, String, Scratch) {
    let dir = scratch_dir();
    (
        scratch_file(&dir, &format!("async-{ta}")),
        scratch_file(&dir, &format!("async-{tb}")),
        dir,
    )
}

/// Read a scratch file: **read-only** — the dir's `Drop` owns the files'
/// lifetime, so there is no per-file `remove_file` teardown (LESSONS, the
/// pid + counter entry's corollary).
fn contents(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn rc(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

/// Run with the shell's fd 3 **closed from the start**: `sh` closes it before
/// `exec`-ing fdshell, so the fd 3 the child (and every background child it
/// forks) inherits is deterministic whatever the harness held. A pin that
/// asserts fd 3 is *closed* goes through this helper — `cargo-mutants` hands
/// every test process its jobserver pipes as open fds ≥ 3, which would flip
/// those outcomes and break the unmutated baseline (LESSONS, task #276).
/// stdin is `/dev/null` too: a backgrounded `cat` inherits it, and a stdin
/// that never reaches EOF would keep the pin's own `wait` blocked.
fn run_fd3_closed(script: &str) -> (String, String, i32) {
    let output = Command::new("sh")
        .args(["-c", "exec 3>&-; exec \"$0\" -c \"$1\"", BIN, script])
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

fn contains_all(out: &std::process::Output, want: &[&str]) {
    let stdout = str::from_utf8(&out.stdout).unwrap().to_string();
    for w in want {
        assert!(stdout.contains(w), "want {w} in stdout={stdout}");
    }
}

/// The number behind the first `pid=` in stdout, read digit-by-digit: the
/// background child shares the pipe, so its line may land *before* the
/// parent's, and only the digits of the parent's own line are the pid.
fn reported_pid(out: &std::process::Output) -> i64 {
    let stdout = str::from_utf8(&out.stdout).unwrap().to_string();
    let tail = stdout.split("pid=").nth(1).unwrap_or_default();
    let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(-1)
}

/// `echo hi &` is a background job: it runs, the shell continues, `wait` reaps
/// it, and the script's status is 0.
#[test]
fn async_statement_runs_and_is_reaped_by_wait() {
    let out = run("builtin echo hi &\nwait");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), ["hi"]);
}

/// A shell function with a trailing `&` runs **in the forked child** (bash
/// parity, measured identical: `in`, rc 0) — the child's copy of the state
/// carries the function table the parent defined, so the async job is the
/// whole command, not an external lookup.
#[test]
fn function_in_background_runs_in_the_child() {
    let out = run("f(){ builtin echo in; }; f &\nwait");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), ["in"]);
}

/// Two `&` on one line are two jobs (bash parity): both run, `wait` reaps both.
#[test]
fn two_ampersands_are_two_jobs() {
    let (a, b, _s) = two_paths("2a", "2b");
    let out = run(&format!(
        "builtin echo a >{a} & builtin echo b >{b} &\nwait"
    ));
    let got = (contents(&a), contents(&b));
    assert_eq!(rc(&out), 0);
    assert_eq!(got, (String::from("a\n"), String::from("b\n")));
}

/// The parent does not wait: the statement after the `&` runs alongside.
#[test]
fn parent_continues_without_waiting() {
    let out = run("builtin echo bg & builtin echo fg");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["bg", "fg"]);
}

/// POSIX 2.14: `wait` with no operands returns 0 whatever the reaped jobs'
/// statuses were (measured bash 5.3.9: `false & wait; echo $?` → `0`).
#[test]
fn wait_without_operands_returns_zero() {
    let out = run("builtin false &\nwait; builtin echo rc=$?");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc=0"]);
}

/// `wait <pid>` on a nameless job reaps it and reports the child's status.
#[test]
fn wait_by_pid_reports_the_failing_child() {
    let out = run("builtin false &\nwait $!; builtin echo rc=$?");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc=1"]);
}

/// `$!` reports the last background job's pid: numeric and non-zero (a
/// backgrounded pipeline's `$!` is the job's shell pid, not the last stage's —
/// measured divergence, so only "numeric and > 0" is pinned).
#[test]
fn last_bg_pid_is_reported_numerically() {
    let out = run("builtin true &\nbuiltin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// A pipeline with a trailing `&` is one job, reaped by one `wait`, and `$!`
/// reports the job's pid (numeric, > 0 — for a pipeline it is the job's shell
/// pid, not the last stage's: measured divergence, so only "numeric" pins).
#[test]
fn pipeline_is_one_async_job() {
    let out = run("builtin echo a | builtin echo b &\nbuiltin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["b"]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// `echo a && echo b &` is **one** job (bash parity, task #716): the whole
/// AND-list is forked, `$!` reports the job, both files carry their output and
/// the parent continues at rc 0. The job's recorded text is the list's — the
/// scanner strips the `&`, as every backgrounded statement's record does.
#[test]
fn and_list_with_trailing_ampersand_is_one_job() {
    let (a, b, _s) = two_paths("ala", "alb");
    let out = run(&format!(
        "builtin echo a >{a} && builtin echo b >{b} & builtin echo pid=$!; wait"
    ));
    let got = (contents(&a), contents(&b));
    assert_eq!(rc(&out), 0);
    assert_eq!(got, (String::from("a\n"), String::from("b\n")));
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// The list's side effects die with the child (bash parity, measured 2026-12-16:
/// bash 5.3.20 prints `v=`): both assignments run inside the job, so the
/// parent's `x` stays unset — the same rule as `x=1 &` (task #705).
#[test]
fn an_and_list_background_leaves_the_parent_unset() {
    let out = run("x=1 && x=2 & builtin echo v=$x; builtin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["v="]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// A top-level compound with a trailing `&` is **one job** (bash parity,
/// measured 2026-12-09 against bash 5.3.20): the whole compound runs in the
/// forked child, `$!` reports the job, and the parent continues (owner #352,
/// closed by task #705's uniform wrap). The output order races (the child
/// shares the pipe), so only the record is pinned.
#[test]
fn compound_with_trailing_ampersand_is_one_job() {
    let out = run("if :; then builtin echo x; fi & builtin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["x"]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
    let out = run("for i in 1; do builtin echo y; done & builtin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["y"]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// An assignment-only statement with a trailing `&` is a job (bash parity): the
/// assignment dies with the child, so the parent's `x` stays unset, and `$!`
/// reports the job (owner #353, closed by task #705).
#[test]
fn assignment_only_statement_with_ampersand_is_a_job() {
    let out = run("x=1 & builtin echo v=$x; builtin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["v="]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// The substitution half of that shape (bash parity, measured 2026-12-09: bash
/// 5.3.20 prints `rc0=0` then `rc=1`): the shell forks the job, so `$?` right
/// after the `&` is 0 and `wait $!` reports the **job's** status — the last
/// substitution's, run inside the child (task #533's rule rides along).
#[test]
fn a_backgrounded_assignment_reports_the_job_status() {
    let out = run("x=$(false) & builtin echo rc0=$?; wait $!; builtin echo rc=$?");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc0=0", "rc=1"]);
}

// --- the statement forms the per-arm guards used to skip (task #705) ---
//
// Each row below is a shape that had **no board task**: the `&` guard was copied
// per dispatch arm and these forms never got the copy, so they ran foreground
// and recorded no job. Measured against bash 5.3.20 on 2026-12-09 the same way
// as the rows above; every pin is record-based (the job record: `$!` + `wait`),
// because the child's output and the parent's status are deliberately the
// foreground run's.

/// `unset nosuchvar &` is a job (bash parity, measured 2026-12-09: `$!`
/// numeric, rc 0) — the statement form the `_ => run_simple` arm skipped.
#[test]
fn an_unset_statement_with_ampersand_is_a_job() {
    let out = run("unset nosuchvar & builtin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// `umask 077 &` is a job (bash parity, measured 2026-12-09): the child's
/// umask never reaches the parent, and `$!` reports the job.
#[test]
fn a_umask_statement_with_ampersand_is_a_job() {
    let out = run("umask 077 & builtin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// An array-literal assignment with a trailing `&` is a job whose assignment
/// dies with the child (bash parity, measured 2026-12-09: the parent's `x`
/// stays unset and `$!` reports the job).
#[test]
fn an_array_assignment_with_ampersand_is_a_job() {
    let out = run("x=(1 2) & builtin echo pid=$!; wait; builtin echo v=${x-unset}");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["v=unset"]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// An arithmetic command with a trailing `&` is a job (bash parity, measured
/// 2026-12-09): the statement form the `ArithCommand` arm skipped.
#[test]
fn an_arithmetic_command_with_ampersand_is_a_job() {
    let out = run("((1+1)) & builtin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// A definition with a trailing `&` is a job whose definition dies with the
/// child (bash parity, measured 2026-12-09): the parent loses the function and
/// the call reports it. bash prints `f: command not found` at rc 127; fdshell
/// reports its own "not found" at rc 1 — the wording and rc are fdshell's, the
/// **state fact** (the function is gone) is the parity.
#[test]
fn a_definition_with_ampersand_is_a_job_and_the_parent_loses_it() {
    let out = run("f() { builtin echo d; } & builtin echo pid=$!; wait; f");
    assert_eq!(rc(&out), 1);
    contains_all(&out, &["pid="]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("\"f\" not found"),
        "stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// The fd-variable copy (`%dst=%src`) with a trailing `&` is a job too —
/// fdshell's own extension, so there is **no bash analogue** (bash reads
/// `%dst=%src` as a job specification); the pin is the family's consistency:
/// every statement form is a job, which is what the uniform wrap above the
/// dispatch match guarantees (task #705). Measured 2026-12-09.
#[test]
fn an_fd_variable_copy_with_ampersand_is_a_job() {
    let dir = scratch_dir();
    let path = dir.join("fdvar-job").to_str().unwrap().to_string();
    let out = run(&format!(
        "builtin mkdirat --dirfd %CWD --mode 0755 {path} %>%src; %copy=%src & builtin echo pid=$!; wait; builtin echo done"
    ));
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["done"]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// bash's preflight property: an invalid split runs **nothing** and exits 1 —
/// validated at the split, before any statement executes (`script.rs`'s
/// pre-pass).
#[test]
fn invalid_splits_run_nothing() {
    for script in [
        "builtin echo a & ; builtin echo b",
        "builtin echo a & | builtin cat",
        "builtin echo a & & builtin b",
        "builtin echo a ; & builtin b",
        "& builtin echo b",
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 1, "script={script}");
        assert_eq!(str::from_utf8(&out.stdout).unwrap(), "", "script={script}");
        assert!(
            str::from_utf8(&out.stderr)
                .unwrap()
                .contains("unexpected character"),
            "script={script} stderr={:?}",
            str::from_utf8(&out.stderr)
        );
    }
}

/// A `;` **before** the `&` is the family above's boundary, and this row is not
/// in it: bash **accepts** it (measured 5.3.9, rc 0 — every member of the pinned
/// family above is a shape bash itself rejects at rc 2). The run the `;` closed
/// is not the `&`'s target; the word written **between** the `;` and the `&` is
/// (`segment/bg/split.rs`, the pending word wins the tie), and the rest of the
/// text runs. Each writer gets its own scratch file — async output has no order,
/// and a killed fix shows up as a missing file, never as an interleaving flake.
#[test]
fn the_word_between_a_separator_and_the_ampersand_is_the_job() {
    let dir = scratch_dir();
    let a = scratch_file(&dir, "async-semi-a");
    let b = scratch_file(&dir, "async-semi-b");
    let c = scratch_file(&dir, "async-semi-c");
    let out = run(&format!(
        "builtin echo a >{a}; builtin echo b >{b} & builtin echo c >{c}\nwait"
    ));
    assert_eq!(rc(&out), 0, "stderr={:?}", str::from_utf8(&out.stderr));
    assert_eq!(
        (contents(&a), contents(&b), contents(&c)),
        (
            String::from("a\n"),
            String::from("b\n"),
            String::from("c\n")
        ),
        "bash runs all three statements"
    );

    // The same row with the `&` last: the text ends at the operator and both
    // writers still run.
    let out = run(&format!("builtin echo a >{a}; builtin echo b >{b} &\nwait"));
    assert_eq!(rc(&out), 0, "stderr={:?}", str::from_utf8(&out.stderr));
    assert_eq!(
        (contents(&a), contents(&b)),
        (String::from("a\n"), String::from("b\n")),
        "bash runs both statements"
    );
}

/// A `&` glued to a word character is fdshell's task-name word (the
/// `&>&name`/`waitpid &name` convention), never the async operator.
#[test]
fn ampersand_glued_to_a_word_is_name_data() {
    let out = run("waitpid &nope");
    assert_eq!(rc(&out), 1);
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("task not found"),
        "stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// The named background-capture form (`&>&name`) is unchanged by the plain `&`:
/// the task is stored by name and reaped by name.
#[test]
fn named_background_capture_still_works() {
    let out = run("builtin echo hi &>&j; waitpid &j; builtin echo done");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["hi", "done"]);
}

/// `>&` is one operator token in bash across spaces (`cat > &f` is a redirect,
/// never an async split): fdshell keeps its "invalid redirect" error.
#[test]
fn redirect_operator_owns_a_later_ampersand() {
    let out = run("cat > &f");
    assert_eq!(rc(&out), 1);
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("invalid redirect"),
        "stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// A here-doc line with a trailing `&` works (the #313 parse error is closed):
/// the child prints its body, `wait` reaps it.
#[test]
fn here_doc_with_trailing_ampersand_prints_its_body() {
    let out = run("cat <<EOF &\nbody\nEOF\nwait");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), ["body"]);
}

/// A here-string on fd 3 with a trailing `&` runs the job at rc 0 and prints
/// nothing — bash parity (`cat 3<<<x` puts the text on fd 3, `cat` reads
/// stdin; measured identical in both, with and without the `&`). The #313
/// family row in `POSIX_COMPATIBILITY.md` (a parse error) is retired. Run
/// through [`run_fd3_closed`]: the outcome is fd-3-state-dependent (an
/// inherited open fd 3 would change what the child's `cat` inherits) and its
/// stdin is the harness's, so the run is made deterministic at both.
#[test]
fn here_string_on_fd3_with_trailing_ampersand_matches_bash() {
    let (out, _err, code) = run_fd3_closed("cat 3<<<x &\nwait");
    assert_eq!(code, 0);
    assert!(out.lines().next().is_none(), "want no stdout, got {out:?}");
}

/// Quoting and escaping own the `&`: a quoted/escaped `&` is word data, never
/// a control operator.
#[test]
fn quoted_and_escaped_ampersand_stay_word_data() {
    for (script, want) in [("builtin echo \"&\"", "&"), ("builtin echo a \\&", "a &")] {
        let out = run(script);
        assert_eq!(rc(&out), 0, "script={script}");
        assert_eq!(
            str::from_utf8(&out.stdout).unwrap().trim(),
            want,
            "script={script}"
        );
    }
}

/// Arithmetic and parenthesised `&` are untouched: inside `$((…))` and `$( … )`
/// the byte is data (the scan's bare-gate excludes it).
#[test]
fn ampersand_inside_expansions_is_untouched() {
    let out = run("builtin echo $((6 & 3)); builtin echo $(builtin echo x)");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), ["2", "x"]);
}

/// A `&` glued to a preceding operator byte is that operator, not async:
/// `&&`'s second byte, `N>&file`, `|&`, `<&`, `>&`-shaped words.
#[test]
fn ampersand_glued_to_an_operator_is_not_async() {
    // `&&`'s second byte is the AND operator: `and` prints, rc 0.
    let out = run("builtin true && builtin echo and");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), ["and"]);
    // `N>&N` is the fd-dup operator: fd 3 is closed, so the *redirect* fails
    // (an async `&` here would have launched `echo` in the background). Run
    // through [`run_fd3_closed`]: the assertion is about the inherited fd 3.
    let (_out, err, code) = run_fd3_closed("builtin echo three 1>&3");
    assert_eq!(code, 1);
    assert!(err.contains("fd 3 is not open"), "{err}");
}

/// `cd x &` (a parent-side builtin in the discarded child): the child's `cd`
/// never reaches the parent (measured bash parity).
#[test]
fn cd_in_background_leaves_the_parent_cwd() {
    let cwd = std::env::current_dir().unwrap();
    let out = run("cd /tmp & builtin pwd");
    assert_eq!(rc(&out), 0);
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap().trim(),
        cwd.to_string_lossy().trim_end_matches('/'),
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// `exit &` terminates the child only (the child's copy of the shell): the
/// parent keeps running with status 0.
#[test]
fn exit_in_background_leaves_the_parent_alive() {
    let out = run("exit & builtin echo alive; wait");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["alive"]);
}

/// `time cmd &` is a job too (bash parity, measured 2026-12-09): the report is
/// the child's, `$!` reports the job and the parent continues (owner #352,
/// closed by task #705).
#[test]
fn time_with_trailing_ampersand_is_a_job() {
    let out = run("time builtin echo t & builtin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["t"]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// A capture on a backgrounded command commits in the **discarded child**: the
/// parent never sees the fd variable (measured divergence; the named capture
/// form for background stays `&>&name`).
#[test]
fn capture_of_a_backgrounded_command_stays_in_the_child() {
    let (name, _s) = scratch("capture");
    let out = run(&format!(
        "builtin openat2 --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 {name} %>%{name} &\nwait; builtin echo v=%{name}; builtin echo done"
    ));
    assert_eq!(rc(&out), 0);
    let tail = format!("v=%{name}");
    contains_all(&out, &[&tail, "done"]);
}

/// The multi-line streaming shape (`echo a &\n; echo b`): line 1 executes and
/// the `;` line is fdshell's accepted empty-statement divergence (bash stops
/// with rc 2 and runs only line 1; the same-line `& ;` form matches bash and
/// is pinned by [`invalid_splits_run_nothing`]). Task **#487** decided the
/// line-leading family and kept this divergence: its mark fires at a scan
/// unit's head, and the top level delivers this shape as one ScriptText, so
/// the `;` line is mid-scan and the head-gate holds (owners #326/#468).
#[test]
fn multi_line_ampersand_then_semicolon_streams() {
    let (a, b, _s) = two_paths("sla", "slb");
    let out = run(&format!("builtin echo a >{a} &\n; builtin echo b >{b}"));
    let got = (contents(&a), contents(&b));
    assert_eq!(rc(&out), 0);
    assert_eq!(got, (String::from("a\n"), String::from("b\n")));
}

/// A `&` whose next line opens with `&` claims the statement above it
/// (the deferral): `echo a &\n& echo b` is `echo a` async twice over, both
/// print, `wait` reaps, rc 0.
#[test]
fn ampersand_on_the_next_line_claims_the_statement_above_it() {
    let (a, b, _s) = two_paths("mla", "mlb");
    let out = run(&format!(
        "builtin echo a >{a} &\n& builtin echo b >{b}\nwait"
    ));
    let got = (contents(&a), contents(&b));
    assert_eq!(rc(&out), 0);
    assert_eq!(got, (String::from("a\n"), String::from("b\n")));
}

/// The deferral claims the statement above a `&` that opens its line **after
/// indentation**: the newline-to-`&` gap is spaces and tabs, so the claim
/// depends on `bg::async_ahead` skipping exactly the blanks between them.
/// Both statements run, `wait` reaps, rc 0 (bash: `a` then rc 2 — the
/// deferral divergence documented in POSIX_COMPATIBILITY).
#[test]
fn indented_ampersand_on_the_next_line_claims_the_statement_above_it() {
    for indent in [" ", "\t", " \t "] {
        let (a, b, _s) = two_paths("mla", "mlb");
        let out = run(&format!(
            "builtin echo a >{a}\n{indent}& builtin echo b >{b}\nwait"
        ));
        let got = (contents(&a), contents(&b));
        assert_eq!(
            rc(&out),
            0,
            "indent {indent:?}: {:?}",
            str::from_utf8(&out.stderr)
        );
        assert_eq!(
            got,
            (String::from("a\n"), String::from("b\n")),
            "indent {indent:?}"
        );
    }
}

/// No stray background child survives the script: the parent's own `wait`
/// reaps every job, so the harness's pipe closes (hermeticity).
#[test]
fn jobs_do_not_outlive_the_script() {
    let dir = scratch_dir();
    let (a, b, c) = (
        scratch_file(&dir, "async-j1"),
        scratch_file(&dir, "async-j2"),
        scratch_file(&dir, "async-j3"),
    );
    let out = run(&format!(
        "builtin echo one >{a} & builtin echo two >{b} & builtin echo three >{c} &\nwait"
    ));
    let got = [contents(&a), contents(&b), contents(&c)];
    assert_eq!(rc(&out), 0);
    assert_eq!(
        got,
        [
            String::from("one\n"),
            String::from("two\n"),
            String::from("three\n")
        ]
    );
}

// --- a plain `&` inside a block's text (task #354) ---

/// The shapes of the block family: the `&` is written **inside** a single-line
/// block whose closing keyword follows it on the same line (the output file is
/// `{f}`), and the statement must run as a background job **inside the block
/// body** (bash 5.3.9 parity, measured). The multi-line shapes ride along: the
/// body line is its own statement there, and the two paths must not diverge.
fn block_shapes() -> Vec<String> {
    vec![
        "for i in 1; do builtin echo hi >{f} & done".into(),
        "{ builtin echo hi >{f} & }".into(),
        "f(){ builtin echo hi >{f} & }; f".into(),
        "function f { builtin echo hi >{f} & }; f".into(),
        "function f() { builtin echo hi >{f} & }; f".into(),
        "case x in x) builtin echo hi >{f} & ;; esac".into(),
        "case x in x) builtin echo hi >{f} & esac".into(),
        "case x in x) builtin echo hi >{f} &;; esac".into(),
        "case x in x) builtin echo hi >{f} & ;;esac".into(),
        "case x in x) builtin true && builtin echo hi >{f} & ;; esac".into(),
        "true && { builtin echo hi >{f} & }".into(),
        "while :; do builtin echo hi >{f} & break; done".into(),
        "if true; then builtin echo hi >{f} & fi".into(),
        "case x in x) builtin echo hi >{f} &\n;;\nesac".into(),
    ]
}

/// Every block shape runs its `&`-terminated statement as a job: the file
/// appears, `wait` reaps the job, rc 0.
#[test]
fn every_block_shape_backgrounds_its_ampersand_statement() {
    for shape in block_shapes() {
        let (f, _s) = scratch("blkshape");
        let script = shape.replace("{f}", &f);
        let out = run(&format!("{script}\nwait"));
        assert_eq!(
            rc(&out),
            0,
            "shape {shape:?}: {:?}",
            str::from_utf8(&out.stderr)
        );
        assert_eq!(contents(&f), "hi\n", "shape {shape:?}");
    }
}

/// The `& ;` **inside** a block body runs nothing (task #355): the body slice
/// keeps the glued `;`, the body's own scan marks the split invalid, and the
/// preflight bails before anything executes — rc 1, empty stdout, the
/// redirect target **absent** (the job never forked; LESSONS: pin at the
/// filesystem), stderr the scanner's `unexpected character` (bash rc 2).
#[test]
fn invalid_block_bodies_run_nothing() {
    for shape in [
        "for i in 1; do builtin echo a >{f} & ; done",
        "if true; then builtin echo a >{f} & ; fi",
        "{ builtin echo a >{f} & ; }",
        "f(){ builtin echo a >{f} & ; }; f",
        "case x in x) builtin echo a >{f} & ; ;; esac",
    ] {
        let (f, _s) = scratch("invalblk");
        let script = shape.replace("{f}", &f);
        let out = run(&script);
        assert_eq!(
            rc(&out),
            1,
            "shape {shape:?}: {:?}",
            str::from_utf8(&out.stderr)
        );
        assert_eq!(str::from_utf8(&out.stdout).unwrap(), "", "shape {shape:?}");
        assert!(
            str::from_utf8(&out.stderr)
                .unwrap()
                .contains("unexpected character"),
            "shape {shape:?}: {:?}",
            str::from_utf8(&out.stderr)
        );
        assert!(
            !std::path::Path::new(&f).exists(),
            "shape {shape:?}: the job ran"
        );
    }
}

/// A `for` body with two `&` is two jobs, and so is a group's body and a `case`
/// arm's: every iteration/arm runs both statements in the background.
#[test]
fn two_ampersands_in_one_block_body_are_two_jobs() {
    for shape in [
        "for i in 1; do builtin echo a >{a} & builtin echo b >{b} & done",
        "{ builtin echo a >{a} & builtin echo b >{b} & }",
        "case x in x) builtin echo a >{a} & builtin echo b >{b} & ;; esac",
        "case x in x) builtin echo a >{a} & builtin echo b >{b} & esac",
    ] {
        let (a, b, _s) = two_paths("blk2a", "blk2b");
        let script = shape.replace("{a}", &a).replace("{b}", &b);
        let out = run(&format!("{script}\nwait"));
        let got = (contents(&a), contents(&b));
        assert_eq!(
            rc(&out),
            0,
            "shape {shape:?}: {:?}",
            str::from_utf8(&out.stderr)
        );
        assert_eq!(
            got,
            (String::from("a\n"), String::from("b\n")),
            "shape {shape:?}"
        );
    }
}

/// A `for` loop runs the body's job on **every** iteration: two iterations
/// append twice, and one `wait` reaps both. (The count pins the iteration: a
/// `>` target carrying `$i` is fdshell's own expansion divergence, so the file
/// name stays fixed here.)
#[test]
fn for_loop_runs_the_body_job_every_iteration() {
    let (s, _s) = scratch("forbody");
    let out = run(&format!(
        "for i in 1 2; do builtin echo hi >>{s} & done\nwait"
    ));
    let body = contents(&s);
    assert_eq!(rc(&out), 0);
    assert_eq!(body.lines().count(), 2, "body={body:?}");
}

/// The block body's job is a real job record: `$!` reports its pid numerically
/// (the pins the "the `&` before a closer is eaten" mutant class — the body
/// text keeps the `&`).
#[test]
fn block_body_job_reports_its_pid() {
    for shape in [
        "for i in 1; do builtin true & done",
        "{ builtin true & }",
        "case x in x) builtin true & ;; esac",
        "if true; then builtin true & fi",
        "f(){ builtin true & }; f",
    ] {
        let out = run(&format!("{shape}\nbuiltin echo pid=$!; wait"));
        assert_eq!(rc(&out), 0, "shape {shape:?}");
        assert!(
            reported_pid(&out) > 0,
            "shape {shape:?}: stdout={}",
            str::from_utf8(&out.stdout).unwrap_or_default()
        );
    }
}

/// An `if` body whose `then` and `else` arms both end in `&`: the taken arm's
/// statement is a job, the untaken arm is not run at all (bash parity).
#[test]
fn if_arms_background_their_own_statements() {
    let (t, e, _s) = two_paths("ifthen", "ifelse");
    let script = format!("if true; then builtin echo a >{t} & else builtin echo b >{e} & fi\nwait");
    let out = run(&script);
    let (taken, untaken) = (contents(&t), contents(&e));
    assert_eq!(rc(&out), 0);
    assert_eq!(taken, "a\n");
    assert_eq!(untaken, "");
}

/// A block body with a `<<` operator and a trailing `&` keeps its heredoc body
/// (the append-mode offset moves with the `&` token, task #354's risk R5): the
/// empty line prints, rc 0, as bash. The `case` and `for` shapes are measured
/// identical; the group shape stays #313's seam.
#[test]
fn heredoc_in_a_block_body_with_a_trailing_ampersand() {
    for shape in [
        "for i in 1; do builtin echo <<T & done",
        "case x in x) builtin echo <<T & ;; esac",
        "if true; then builtin echo <<T & fi",
    ] {
        let out = run(&format!("{shape}\nT\nwait"));
        assert_eq!(rc(&out), 0, "shape {shape:?}");
        assert_eq!(
            lines(&out),
            [String::new()],
            "shape {shape:?}: stdout={}",
            str::from_utf8(&out.stdout).unwrap_or_default()
        );
    }
}

/// The `& ;;` peek guard stays closed to a `case` arm: a `;;` **outside** a
/// block (`echo a & ;; echo b`) is bash's syntax error, rc 2, fdshell rc 1 —
/// the relaxation `split.rs::peek` must never get.
#[test]
fn a_semi_semi_outside_a_block_stays_an_invalid_split() {
    for script in [
        "builtin echo a & ;; builtin echo b",
        "builtin echo a & ; builtin echo b",
        "builtin echo a & & builtin echo b",
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 1, "script {script:?}");
        assert!(
            str::from_utf8(&out.stderr)
                .unwrap_or_default()
                .contains("unexpected character in this context"),
            "script {script:?}"
        );
    }
    // The `case` twin: the opener gate owns the run, and the block the `&`
    // leaves behind is unclosed, so the script-level parse error is the report
    // (bash rc 2, fdshell rc 1 — the documented rc-1-vs-2 family).
    let out = run("case x in x) builtin echo a & ;; builtin echo b");
    assert_eq!(rc(&out), 1);
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap_or_default()
            .contains("parse error"),
        "stderr={}",
        str::from_utf8(&out.stderr).unwrap_or_default()
    );
}

/// Task #313: a here-doc statement written **behind** a plain `&` on the same
/// physical line is a statement of its own, with its own body region. bash
/// backgrounds the prefix and runs the suffix in the foreground; the measured
/// pair (both bodies, rc 0) is now identical. Before the fix the suffix's body
/// lines ran as statements (`"y" not found`, `"B" not found`): the flush the
/// `&` performed parked the cursor past the whole line's body regions, so the
/// suffix command text was never scanned.
///
/// Every row ends with `wait` as its **last** line: a bare `wait` at the end of
/// a line inside a multi-line script opens fdshell's event-`wait` block
/// (`POSIX_COMPATIBILITY.md` "`wait` is also a block keyword"), and the reap is
/// what closes the harness's stdout pipe. Output is compared as a **set**:
/// parent and child interleave, order is never pinned (LESSONS).
#[test]
fn a_heredoc_behind_an_ampersand_prints_both_bodies() {
    for (shape, want) in [
        ("cat <<A & cat <<B\nx\nA\ny\nB", vec!["x", "y"]),
        ("cat <<A & cat <<'B'\nx\nA\ny\nB", vec!["x", "y"]),
        ("cat <<A & cat <<-B\nx\nA\n\ty\n\tB", vec!["x", "y"]),
        ("cat <<A & cat <<B | wc -l\nx\nA\ny\nB", vec!["1", "x"]),
        (
            "cat <<A & cat <<B & cat <<C\nx\nA\ny\nB\nz\nC",
            vec!["x", "y", "z"],
        ),
        ("cat <<A & cat <<B\t\nx\nA\ny\nB", vec!["x", "y"]),
        ("cat <<A   &   cat <<B\nx\nA\ny\nB", vec!["x", "y"]),
    ] {
        let out = run(&format!("{shape}\nwait"));
        assert_eq!(
            rc(&out),
            0,
            "shape {shape:?}: {:?}",
            str::from_utf8(&out.stderr)
        );
        assert_eq!(
            lines(&out),
            want,
            "shape {shape:?}: stdout={}",
            str::from_utf8(&out.stdout).unwrap_or_default()
        );
    }
}

/// The io-number twin (`cat 3<<B` behind the `&`, the form task #276 measures):
/// the suffix body goes to the descriptor, so stdout carries the prefix's body
/// only. The fd 3 state goes through `run_fd3_closed` (LESSONS, task #312).
#[test]
fn a_heredoc_on_fd3_behind_an_ampersand_writes_to_the_descriptor() {
    let (out, err, code) = run_fd3_closed("cat <<A & cat 3<<B\nx\nA\ny\nB\nexec 3>&-\nwait");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out.lines().collect::<Vec<_>>(), ["x"], "stdout={out}");
}

/// A statement written after the pair runs once the bodies are reaped: all
/// three lines land, rc 0 (measured identical to bash). `wait;` is the
/// statement form — a bare `wait` at the line end opens the event-`wait` block.
#[test]
fn a_statement_follows_the_heredoc_pair_behind_an_ampersand() {
    let out = run("cat <<A & cat <<B\nx\nA\ny\nB\nwait;\nbuiltin echo tail");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), ["tail", "x", "y"]);
}

/// The async **ordering** rule for a here-doc job: the backgrounded body's
/// stdout has no order relative to the parent's, so the job's stdout goes to a
/// file (LESSONS: a background-job pin pins the job record, never the output).
/// bash writes the same bytes to the same file.
#[test]
fn the_backgrounded_heredoc_writes_its_body_to_its_own_file() {
    let (s, _s) = scratch("bgdoc");
    let out = run(&format!("cat <<T >{s} &\nbody\nT\nwait"));
    let body = contents(&s);
    assert_eq!(rc(&out), 0, "stderr={:?}", str::from_utf8(&out.stderr));
    assert_eq!(body, "body\n");
}

/// `$!` reports a here-doc-carrying async job numerically and `wait` reaps it
/// (the acceptance phrase "the background job is reaped"; fdshell, like
/// `bash -c`, never joins background jobs at shell exit — reaping is `wait`'s).
#[test]
fn a_backgrounded_heredoc_reports_and_reaps_its_job() {
    let out = run("cat <<T &\nbody\nT\nbuiltin echo pid=$!; wait");
    assert_eq!(rc(&out), 0);
    assert!(
        reported_pid(&out) > 0,
        "stdout={}",
        str::from_utf8(&out.stdout).unwrap_or_default()
    );
    contains_all(&out, &["body"]);
}

/// The block-position twins: a plain `&` **inside a block's text** terminates
/// its statement (task #354) and the here-doc statement behind it on the same
/// line is a new statement of the same body, owning its own region. All five
/// closers measured identical to bash: both bodies, rc 0.
#[test]
fn a_heredoc_behind_an_ampersand_inside_a_block_prints_both_bodies() {
    for shape in [
        "if true; then cat <<A & cat <<B\nx\nA\ny\nB\nfi",
        "{ cat <<A & cat <<B\nx\nA\ny\nB\n}",
        "f(){ cat <<A & cat <<B\nx\nA\ny\nB\n}\nf",
        "for i in 1; do cat <<A & cat <<B\nx\nA\ny\nB\ndone",
        "case x in x) cat <<A & cat <<B\nx\nA\ny\nB\n;;\nesac",
    ] {
        let out = run(shape);
        assert_eq!(
            rc(&out),
            0,
            "shape {shape:?}: {:?}",
            str::from_utf8(&out.stderr)
        );
        assert_eq!(
            lines(&out),
            ["x", "y"],
            "shape {shape:?}: stdout={}",
            str::from_utf8(&out.stdout).unwrap_or_default()
        );
    }
}

/// The **single-line group** twin of the same shape: a `&`-terminated here-doc in
/// a `{ …; }` body is a job of the group body, and its region rides with the job
/// (task **#315** closed the group body's region gap, so the group parses at all).
/// `cat` reads the region in the job and prints it, rc 0, exactly as bash.
#[test]
fn a_heredoc_behind_an_ampersand_inside_a_single_line_group_body() {
    let shape = "{ cat <<T & }\nbody\nT";
    let out = run(shape);
    assert_eq!(rc(&out), 0, "shape {shape:?}");
    assert_eq!(
        lines(&out),
        vec!["body".to_string()],
        "shape {shape:?}: stdout={}",
        str::from_utf8(&out.stdout).unwrap_or_default()
    );
}

// ─── Task #356: a `&`-terminated block **condition** is a background job ───
//
// POSIX 2.9/2.14 read a block condition as a compound list, whose terminators
// include the plain `&`. `trim_condition` cuts that `&` from the condition text,
// so the parsed block's `cond_background` flag is the fact's single owner and
// `run_cond_list`'s `background` argument makes the job (one per condition run,
// so a loop records one per iteration). Every pin ends with `wait`; async output
// is compared as a **set**, never as an order (LESSONS).

/// The acceptance shapes record one nameless job each: `$!` is a numeric pid for
/// the `if`, the `while`, the `until`, the `elif` arm, and the `&`-newline and
/// blank-line forms (bash reads `&` newline `then` exactly as `& then`).
#[test]
fn a_conditional_terminated_by_ampersand_records_one_job() {
    for shape in [
        "if true & then builtin true; fi",
        "while : & do break; done",
        "until : & do break; done",
        "if false; then :; elif true & then builtin true; fi",
        "if true &\nthen builtin true; fi",
        "if true &\n\nthen builtin true; fi",
    ] {
        let out = run(&format!("{shape}\nbuiltin echo pid=$!; wait"));
        assert_eq!(rc(&out), 0, "shape {shape:?}");
        assert!(
            reported_pid(&out) > 0,
            "shape {shape:?}: no job recorded, stdout={}",
            str::from_utf8(&out.stdout).unwrap_or_default()
        );
    }
}

/// The arm/loop that a `&`-terminated condition gates sees the **async status
/// 0** (bash parity, measured): `if false & then echo t; else echo f; fi` takes
/// the `then` arm, `while false &` runs its body once, and an `until` stops at
/// once — where master gated on the condition's own status.
#[test]
fn a_conditional_terminates_the_arm_it_gates() {
    let out = run("if false & then builtin echo t; else builtin echo f; fi\nwait");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), ["t"]);
    let out = run("while false & do builtin echo x; break; done\nwait");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), ["x"]);
    let out = run("until false & do builtin echo x; break; done\nwait");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), Vec::<String>::new());
}

/// The condition's side effects die with the child: a `cd` written in a
/// `&`-terminated condition never moves the parent's cwd (bash parity; master's
/// foreground condition moved it).
#[test]
fn a_conditional_job_leaves_the_parent_cwd() {
    let cwd = std::env::current_dir().unwrap();
    let out = run("if cd /tmp & then builtin true; fi\nbuiltin pwd\nwait");
    assert_eq!(rc(&out), 0);
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap().trim(),
        cwd.to_string_lossy().trim_end_matches('/'),
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// The **multi-part** twin (task #716): every part of a backgrounded condition
/// runs in the child, so a two-`cd` list leaves the parent's cwd alone too —
/// bash parity, measured 2026-12-16 (both shells print the parent's cwd).
#[test]
fn a_multi_part_conditional_job_leaves_the_parent_cwd() {
    let cwd = std::env::current_dir().unwrap();
    let out = run("if cd /tmp && cd /tmp & then builtin true; fi\nbuiltin pwd\nwait");
    assert_eq!(rc(&out), 0);
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap().trim(),
        cwd.to_string_lossy().trim_end_matches('/'),
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
}

/// `exit` in a `&`-terminated condition dies with the child: the script keeps
/// running and takes the arm (bash prints `x` then `tail`).
#[test]
fn exit_in_a_conditional_leaves_the_script_running() {
    let out = run("if exit & then builtin echo x; fi\nbuiltin echo tail\nwait");
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["x", "tail"]);
}

/// Bash parity (owner **#362**, closed 2026-10-29): a loop-control **keyword**
/// with the `&` is a job, so the condition's `break` dies with the child and the
/// parent's loop runs its body once — bash prints `x` then `tail`, and so does
/// fdshell now (the row #356 pinned as measured and named here). Every script
/// ends with `wait`; output is a set (async output has no order).
#[test]
fn a_loop_control_keyword_in_a_condition_is_a_job() {
    let out = run("while break & do builtin echo x; break; done\nbuiltin echo tail\nwait");
    assert_eq!(rc(&out), 0);
    assert_eq!(lines(&out), ["tail", "x"], "measured against bash 5.3.9");
}

/// The **multi-part** condition family (task #716), both rows measured against
/// bash 5.3.20 on this host (2026-12-16):
///
/// * `while false && true & do …` — the short-circuit dies **in the child**, so
///   the parent's launch status 0 gates the body: it runs once per iteration and
///   records one job per iteration (the count is the iteration pin). Master ran
///   the short-circuited part in the parent and recorded no job;
/// * `while break && true & do …` — the condition's `break` dies with the child,
///   so the parent's loop runs its body to its own bound: `n=2` where master's
///   parent consumed the break and ran nothing (`n=0`). Both shells answer `n=2`.
#[test]
fn a_multi_part_condition_is_one_job_per_iteration() {
    let out = run(
        "i=0; while false && true & do i=$((i+1)); [ $i -ge 2 ] && break; done\n\
         builtin echo n=$i; builtin echo pid=$!; wait",
    );
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["n=2"]);
    assert!(
        reported_pid(&out) > 0,
        "stdout={:?}",
        str::from_utf8(&out.stdout)
    );
    let out = run(
        "i=0; while break && true & do i=$((i+1)); [ $i -ge 2 ] && break; done\n\
         builtin echo n=$i; wait",
    );
    assert_eq!(rc(&out), 0);
    // The condition's break dies with the child, so the body runs to its bound.
    contains_all(&out, &["n=2"]);
}

/// The whole parity family of task **#362**: a loop-control keyword written with
/// the plain `&` is the job bash makes of it — the shell forks, the child's signal
/// dies with it, and the parent's loop, function frame or top level runs on. Rows
/// are chosen so the backgrounded child prints **nothing** (deterministic stdout)
/// and each keyword has a row whose value differs from its siblings': the **body**
/// position, the child's own status read through `wait $!`, and the top level.
/// Bash parity is stdout+rc only — the **stderr wording** differs (fdshell prints
/// its own report from the child for a top-level `break`/`continue`/`return`,
/// where bash warns and prints nothing from the child). The two `wait $!`
/// rows of the top-level spellings are pinned **as measured**: the outside-loop
/// rule (task #99 rule 7) reaches through the child (`break &` exits 1 where
/// bash's subshell exits 0), and `return &` outside a function frame is the
/// raise's own bail, whose report converts (task #771) at 1 where bash's
/// `return` warns and returns 2.
#[test]
fn a_loop_control_keyword_with_the_ampersand_is_a_job() {
    for (script, want) in [
        (
            "for i in 1; do break & builtin echo x; done\nbuiltin echo tail\nwait",
            &["tail", "x"][..],
        ),
        (
            "for i in 1 2; do continue & builtin echo x; done\nbuiltin echo tail\nwait",
            &["tail", "x", "x"],
        ),
        (
            "f(){ return & builtin echo in; }; f\nbuiltin echo tail\nwait",
            &["in", "tail"],
        ),
        (
            "for i in 1; do break & done\nwait $!; builtin echo rc=$?",
            &["rc=0"],
        ),
        (
            "f(){ return 3 & }; f\nwait $!; builtin echo rc=$?",
            &["rc=3"],
        ),
        ("break & builtin echo tail\nwait", &["tail"]),
        ("continue & builtin echo tail\nwait", &["tail"]),
        ("return & builtin echo tail\nwait", &["tail"]),
        ("break & wait $!; builtin echo rc=$?", &["rc=1"]),
        ("return & wait $!; builtin echo rc=$?", &["rc=1"]),
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 0, "{script}");
        assert_eq!(
            lines(&out),
            want,
            "{script}: bash stdout measured 2026-10-29"
        );
    }
}

/// A here-doc carried by a `&`-terminated condition keeps its body region (the
/// condition's bodies travel as `run_cond_list`'s `bodies`; the flag changes no
/// slice) and records its job: the child's body lands in **its own file**, the
/// arm prints in the parent, `$!` is the job. Task #463 moved the body pin off
/// the shared stdout pipe onto its own file (the family's rule: give each writer
/// its own file) — the parent is then the pipe's only writer, so its lines are
/// its own; the old set assertion on the shared pipe lost the child's line once
/// under full-suite load.
#[test]
fn a_conditional_with_a_heredoc_prints_its_body_and_records_a_job() {
    let (f, _s) = scratch("cond-heredoc");
    let out = run(&format!(
        "if cat <<A >{f} & then builtin echo x; fi\nbody\nA\nbuiltin echo pid=$!; wait"
    ));
    // Read before the asserts: the file lives in the guarded scratch dir, whose
    // drop cleans up even on a red assert (task #465).
    let body = contents(&f);
    assert_eq!(rc(&out), 0, "stderr={:?}", str::from_utf8(&out.stderr));
    assert!(
        reported_pid(&out) > 0,
        "stdout={}",
        str::from_utf8(&out.stdout).unwrap_or_default()
    );
    assert_eq!(body, "body\n");
    let mut got: Vec<String> = lines(&out)
        .into_iter()
        .filter(|l| !l.starts_with("pid="))
        .collect();
    got.sort();
    assert_eq!(got, ["x"]);
}

/// One job **per condition run**: a three-iteration loop records three jobs, so
/// the scratch file's line count is the iteration pin and `$!` reports the last
/// job (row 19).
#[test]
fn a_conditional_records_one_job_per_iteration() {
    let (f, _s) = scratch("cond-iter");
    let out = run(&format!(
        "i=0; while : & do i=$((i+1)); builtin echo $i >>{f}; [ $i -ge 3 ] && break; done\n\
         builtin echo pid=$!; wait"
    ));
    assert_eq!(rc(&out), 0);
    assert_eq!(contents(&f), "1\n2\n3\n");
    assert!(reported_pid(&out) > 0, "$! is the last job");
}

/// The residual divergences of the family, pinned as measured with their owners
/// (all measured against bash the same way as the rows above, 2026-12-09; the
/// short-circuit row re-measured 2026-12-16 after task #716):
///
/// * a **compound** condition other than a group used to run foreground; since
///   task **#705** every statement form carries the flag through the wrap above
///   the dispatch match, so `for … done &` as a condition records a job like the
///   group condition did in task **#188** (the row is pinned below);
/// * a condition whose last part is **short-circuited away** is **parity** since
///   task **#716** (owner #352, closed): the whole AND-list is one job, the arm
///   gates on the async launch status 0 and prints `x`, and the short-circuit
///   itself dies in the child (row pinned below);
/// * a `&` on its **own line** behind the condition is the deferral family
///   (owner **#313**): fdshell accepts it and, since the slice ends in the `&`,
///   records the job;
/// * an **empty** last part of the cond-list (`if true && &`) reported nothing and
///   recorded no job; since task **#367** it is the dangling-operator rule's — the
///   operator has no command behind it, so the list reports at fdshell's rc 1
///   (bash rc 2) and the flag is never consulted, which is why no job is recorded
///   either way. The fully empty **condition**
///   (`if & then`, `if ; then`) is a parse error since task #299 (bash rc 2),
///   so it is no longer a row here;
/// * `if true; & then` is the `; &` leniency (owner **#313**): the slice ends in
///   the plain `&`, so the job is recorded where bash stops with rc 2;
/// * a **malformed** backgrounded list reports from the **child** (task #716):
///   the wrap forks before the parts parse, so a bad non-final part's report dies
///   with the child, the job is recorded and the parent continues — bash stops
///   before running anything at rc 2, and all three differ (row pinned below).
///   An **unterminated quote** swallows the `&` as data (the quote region runs to
///   the line end), so such a list stays foreground and reports in the parent as
///   before (`echo a && "x &` prints `a` then the report at rc 1 — unchanged).
#[test]
fn a_conditional_family_pins_the_measured_divergences() {
    // The short-circuited twin is parity since task #716: the whole AND-list is
    // one job, the arm gates on the async launch status 0 (prints `x`), and the
    // short-circuit dies in the child. bash 5.3.20 measures the same shape.
    let out = run(
        "if false && true & then builtin echo x; else builtin echo f; fi\nbuiltin echo pid=$!; wait",
    );
    assert_eq!(rc(&out), 0);
    assert!(
        reported_pid(&out) > 0,
        "the list is one job, stdout={}",
        str::from_utf8(&out.stdout).unwrap_or_default()
    );
    contains_all(&out, &["x"]);
    // The malformed backgrounded list: the bad part (`| x`, an unexpected pipe)
    // is not the last one, so its parse report dies with the child — the job is
    // recorded and the parent continues at rc 0. bash: syntax error, rc 2,
    // nothing runs (all three differ; fdshell's measured shape is the pin).
    let out = run("| x && builtin echo a & builtin echo pid=$!; wait");
    assert_eq!(rc(&out), 0, "bash rc 2");
    assert!(
        reported_pid(&out) > 0,
        "the job is recorded, stdout={}",
        str::from_utf8(&out.stdout).unwrap_or_default()
    );
    // The compound condition is the shape task #705 moved to parity: the `for`
    // is one job, `$!` reports it and the child runs the body.
    let out = run(
        "if for i in 1; do builtin echo y; done & then builtin echo x; fi\nbuiltin echo pid=$!; wait",
    );
    assert_eq!(rc(&out), 0);
    assert!(
        reported_pid(&out) > 0,
        "stdout={}",
        str::from_utf8(&out.stdout).unwrap_or_default()
    );
    contains_all(&out, &["x"]);
    // The empty-last-part shape, reported since task #367: the report fires before
    // the flag's run, so the script dies there and no job record is produced (bash
    // rc 2, fdshell rc 1).
    let out = run("if true && & then builtin echo x; fi\nbuiltin echo pid=$!; wait");
    assert_eq!(rc(&out), 1, "bash rc 2");
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap_or_default(),
        "",
        "the report fires before the flag's run"
    );
    // The group condition is the compound that **did** leave this family (task
    // #188): its own `&` backgrounds it, so the job is recorded and `$!` reports
    // it, and the child runs the group body — its output goes to a file the
    // parent's `wait` closes over, so the pin is deterministic. The relative
    // **stdout** order of the two echoes races (the child shares the pipe —
    // `reported_pid`'s own note), so it is not asserted. Measured against bash
    // 5.3.20 on 2026-12-08: bash records the job too.
    let (f, _s) = scratch("cond-group");
    let out = run(&format!(
        "if {{ builtin echo g >{f}; }} & then builtin echo x; fi\nbuiltin echo pid=$!; wait"
    ));
    assert_eq!(rc(&out), 0, "{out:?}");
    assert!(reported_pid(&out) > 0, "stdout={}", lines(&out).join(" "));
    assert_eq!(contents(&f), "g\n");
    contains_all(&out, &["x"]);
    // The `&` on its own line and the `; &` form: accepted here, and the slice
    // ends in the plain `&`, so the job is recorded (#313; bash stops rc 2).
    for shape in [
        "if true\n&\nthen builtin echo x; fi",
        "if true; & then builtin echo x; fi",
    ] {
        let out = run(&format!("{shape}\nbuiltin echo pid=$!; wait"));
        assert_eq!(rc(&out), 0, "shape {shape:?}: bash rc 2");
        assert!(
            reported_pid(&out) > 0,
            "shape {shape:?}: stdout={}",
            str::from_utf8(&out.stdout).unwrap_or_default()
        );
    }
}

/// The plain `&` boundary of task #492: `&` is a list terminator, not an operator,
/// so a line ending on it is not a join point (task #326), and an async split
/// behind a line-ending operator keeps the preflight's granularity — the operator's
/// own report (task **#367**) fires before anything of the list runs, at fdshell's
/// rc 1 where bash reports a syntax error rc 2 (the accepted family of
/// #326/#352/#353/#360 is what the plain-`&` row stays in). Measured 2026-10-30
/// against bash 5.3.9 and this build.
#[test]
fn a_line_ending_on_the_plain_ampersand_does_not_join() {
    let out = run("false &\necho b");
    assert_eq!(lines(&out), vec!["b".to_string()]);
    assert_eq!(rc(&out), 0);
    // The `&` is not a join point, and the operator behind the line's end reports
    // before the async split runs: bash prints nothing at rc 2.
    for script in ["echo a &&\n& echo b", "echo a && &"] {
        let out = run(script);
        assert_eq!(lines(&out), Vec::<String>::new(), "script {script:?}");
        assert_eq!(rc(&out), 1, "script {script:?}: bash rc 2");
    }
}

// --- The signal actions an async list inherits (task #682) ---
//
// Austin Group **#750**: with job control **off**, the commands of an asynchronous list inherit
// from the shell a signal action of **ignored** for `SIGINT` and `SIGQUIT`; in every other case
// they inherit the shell's own actions. Its companion **#751**: the ignore the rule installs is
// not "ignored on entry", so `trap` inside the list may still set or reset it. Every row here is
// one async job with a `sleep 3` body; the list first creates a readiness marker (after the
// child's inheritance install — and, for the resettable row, after its `trap - INT`) and the
// parent polls for it **before** the `kill`, instead of settling `sleep 0.5`: the disposition is
// installed by the child after its own fork, so a fixed settle races it and the row is
// load-flaky in both directions. The poll is bounded (300 × 10 ms, inside the row's 10 s kill
// with the 3 s body) so a child that never starts still fails at the answer line. Then
// `wait $!`, then the answer line. Outcomes only, never durations (LESSONS: "A real signal
// handler relies on glibc's `sigaction` to fill the restorer (task #582)"). bash's numbers are
// comments; both shells were measured on this host on 2026-12-02 (bash 5.3.20), and the suite
// itself never spawns bash.

/// The readiness poll the parent runs before the `kill`: waits (bounded) for the
/// marker the async list creates as its first act — after the child's inheritance
/// install — instead of settling on a wall clock. The bound (300 × 10 ms) stays
/// inside the row's 10 s kill alongside the 3 s body.
fn ready_poll(marker: &str) -> String {
    format!("for ((i=0;i<300;i++)); do [ -e {marker} ] && break; sleep 0.01; done; ")
}

/// The mode-off `SIGINT` row: the `kill` is discarded, the job runs its full sleep, and `wait`
/// answers 0 — bash's answer (0) and fdshell's, both measured.
#[test]
fn with_the_mode_off_the_async_list_inherits_the_ignored_sigint() {
    let (marker, _guard) = scratch("sigint-off");
    let out = run(&format!(
        "{{ > {marker}; sleep 3; }} & {}kill -INT $!; wait $!; echo rc=$?",
        ready_poll(&marker)
    ));
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc=0"]);
}

/// The mode-off `SIGQUIT` row, same shape and the same answer (bash 0, fdshell 0 — bash adds its
/// own `Quit (core dumped)` job line, the documented channel divergence: fdshell prints no job
/// lines here, so only the answer line is pinned).
#[test]
fn with_the_mode_off_the_async_list_inherits_the_ignored_sigquit() {
    let (marker, _guard) = scratch("sigquit-off");
    let out = run(&format!(
        "{{ > {marker}; sleep 3; }} & {}kill -QUIT $!; wait $!; echo rc=$?",
        ready_poll(&marker)
    ));
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc=0"]);
}

/// With the mode **on** the list carries the shell's own actions, so the kernel's default answers
/// and the job dies: 130 in both shells (measured side by side).
#[test]
fn with_the_mode_on_the_async_list_keeps_the_default_sigint() {
    let (marker, _guard) = scratch("sigint-on");
    let out = run(&format!(
        "set -m; {{ > {marker}; sleep 3; }} & {}kill -INT $!; wait $!; echo rc=$?",
        ready_poll(&marker)
    ));
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc=130"]);
}

/// The same with `SIGQUIT`: 131 in both shells. `set -m` is what makes the mode reachable off a
/// prompt (task #684), and the mode is the whole difference between this row and the two above.
#[test]
fn with_the_mode_on_the_async_list_keeps_the_default_sigquit() {
    let (marker, _guard) = scratch("sigquit-on");
    let out = run(&format!(
        "set -m; {{ > {marker}; sleep 3; }} & {}kill -QUIT $!; wait $!; echo rc=$?",
        ready_poll(&marker)
    ));
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc=131"]);
}

/// The rule is a property of the **list**, so every command of it carries the disposition: the
/// pid `$!` names for a backgrounded pipeline is the job's own shell pid (the documented
/// divergence), the stages fork from it, and the `kill` lands on the pid the row can see. bash
/// answers 0 and so does fdshell (measured).
#[test]
fn the_inherited_ignore_reaches_every_command_of_an_async_pipeline() {
    let (marker, _guard) = scratch("pipeline");
    let out = run(&format!(
        "{{ > {marker}; sleep 3; }} | sleep 3 & {}kill -INT $!; wait $!; echo rc=$?",
        ready_poll(&marker)
    ));
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc=0"]);
}

/// An ignored disposition survives the child's `execve`, so a function that only execs answers the
/// rule too: bash 0, fdshell 0 (measured). The standard's wording covers "the commands in the
/// list"; bash's own maintainers call its exemption of async builtins and functions ad-hoc, and
/// fdshell's single child-side install is the faithful reading — which measures the same answer
/// here, so there is nothing to record as a divergence.
#[test]
fn the_inherited_ignore_survives_an_exec_inside_the_list() {
    let (marker, _guard) = scratch("exec");
    let out = run(&format!(
        "f(){{ > {marker}; exec sleep 3; }}; f & {}kill -INT $!; wait $!; echo rc=$?",
        ready_poll(&marker)
    ));
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc=0"]);
}

/// **#751**: the ignore the rule installs is the shell's own doing in a forked child, not
/// "ignored on entry" — fdshell's entry set is a startup snapshot with only `SIGPIPE` (task #584)
/// — so a `trap - INT` inside the list is honoured and the job dies: 130 in both shells (measured).
#[test]
fn the_async_ignore_is_resettable_from_inside_the_list() {
    let (marker, _guard) = scratch("resettable");
    let out = run(&format!(
        "f(){{ trap - INT; > {marker}; exec sleep 3; }}; f & {}kill -INT $!; wait $!; echo rc=$?",
        ready_poll(&marker)
    ));
    assert_eq!(rc(&out), 0);
    contains_all(&out, &["rc=130"]);
}

/// The row where #750 bites: with the mode off the child's disposition is the **discard**, so no
/// handler runs and no action runs — the parent's `trap 'echo HIT' INT` stays silent, at rc 0,
/// exactly as bash measures it. With the mode on, the same shape runs the parent's action here
/// (the existing divergence of a trap crossing a pure fork, task #585), pinned in `tests/trap.rs`.
#[test]
fn with_the_mode_off_no_action_runs_for_the_async_list() {
    let (marker, _guard) = scratch("no-action");
    let out = run(&format!(
        "trap 'echo HIT' INT; {{ > {marker}; sleep 3; }} & {}kill -INT $!; wait $!; echo rc=$?",
        ready_poll(&marker)
    ));
    assert_eq!(rc(&out), 0);
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "rc=0\n");
}

// --- The stdin an async list inherits (task #919) ---
//
// Austin Group #750's other half: with job control **off**, an asynchronous
// list's stdin is `/dev/null` (immediate EOF) unless the job itself redirects
// stdin; with the mode on, stdin is inherited. bash 5.3.20 on this host was
// measured 2026-12-31 for every row below (the suite itself never spawns
// bash). Two shapes the plan's first draft got wrong on measurement: `&`
// backgrounds only the last command of a `;` list, so the `read` rows use a
// brace group; and a bare pipeline's first stage keeps the shell's stdin in
// bash (measured `readlink /proc/self/fd/0` -> `pipe:[…]`, where the
// single-command form answers `/dev/null`) — the `spawn_list` child therefore
// redirects only a list that is not one bare pipeline part.

/// The mode-off `cat` row: the job reads EOF, so only the parent's `done`
/// prints. Inherited stdin would echo `hello`.
#[test]
fn with_the_mode_off_an_async_cat_reads_dev_null() {
    let (out, code) = run_with_stdin("cat & wait; echo done", "hello\n");
    assert_eq!(out, "done\n");
    assert_eq!(code, 0);
}

/// The mode-off `read` row: the group is the job, and its `read` sees EOF.
#[test]
fn with_the_mode_off_an_async_read_gets_eof() {
    let (out, code) = run_with_stdin(r#"{ read x; echo "got=[$x]"; } & wait"#, "hello\n");
    assert_eq!(out, "got=[]\n");
    assert_eq!(code, 0);
}

/// With the mode **on** the job inherits the shell's stdin, as before #919.
#[test]
fn with_the_mode_on_an_async_read_inherits_the_shells_stdin() {
    let (out, code) = run_with_stdin(r#"set -m; { read x; echo "got=[$x]"; } & wait"#, "hello\n");
    assert_eq!(out, "got=[hello]\n");
    assert_eq!(code, 0);
}

/// An explicit redirect opens after the child's `/dev/null` dup and overrides
/// it for its command.
#[test]
fn an_explicit_stdin_redirect_overrides_the_async_dev_null() {
    let (path, _guard) = scratch("919-redirect");
    std::fs::write(&path, "from-file\n").unwrap();
    let (out, code) = run_with_stdin(&format!("cat <{path} & wait; echo done"), "hello\n");
    assert_eq!(out, "from-file\ndone\n");
    assert_eq!(code, 0);
}

/// The cond-list shape (`spawn_list`): the whole `&&` list is one job, and
/// its `cat` reads `/dev/null` — bash answers `done` only, as for `cat &`.
#[test]
fn with_the_mode_off_an_async_cond_list_reads_dev_null() {
    let (out, code) = run_with_stdin("builtin true && cat & wait; echo done", "hello\n");
    assert_eq!(out, "done\n");
    assert_eq!(code, 0);
}

/// A pipeline inside a cond list is under the redirected stdin too: bash
/// answers `ok` (the pipeline succeeds at EOF) and never echoes `hello`.
#[test]
fn with_the_mode_off_a_pipeline_in_a_cond_list_reads_dev_null() {
    let (out, code) = run_with_stdin("cat | cat && echo ok & wait; echo done", "hello\n");
    assert_eq!(out, "ok\ndone\n");
    assert_eq!(code, 0);
}

/// The parent's read-ahead must not leak into the async child: the parent's
/// `read first` may buffer `two` in its putback, but the child's stdin is
/// `/dev/null`, whose identity differs, so the child's `read` sees EOF.
#[test]
fn a_parents_read_ahead_does_not_leak_into_an_async_child() {
    let (out, code) = run_with_stdin(
        r#"read first; { read x; echo "got=[$x]"; } & wait; echo done"#,
        "one\ntwo\n",
    );
    assert_eq!(out, "got=[]\ndone\n");
    assert_eq!(code, 0);
}

/// Bash's bare-pipeline exception, pinned as measured: the first stage of a
/// pipeline that is itself the whole async list inherits the shell's stdin,
/// so `hello` passes through the pipe.
#[test]
fn a_bare_async_pipeline_inherits_the_shells_stdin() {
    let (out, code) = run_with_stdin("cat | cat & wait; echo done", "hello\n");
    assert_eq!(out, "hello\ndone\n");
    assert_eq!(code, 0);
}

/// The exception is for the bare pipeline only: a pipeline inside a brace
/// group runs under the async child's redirected stdin, as bash's does.
#[test]
fn a_pipeline_inside_a_group_reads_dev_null() {
    let (out, code) = run_with_stdin("{ cat | cat; } & wait; echo done", "hello\n");
    assert_eq!(out, "done\n");
    assert_eq!(code, 0);
}

/// A `!` in front of a bare pipeline changes nothing, in either shell.
#[test]
fn a_negated_bare_async_pipeline_inherits_the_shells_stdin() {
    let (out, code) = run_with_stdin("! cat | cat & wait; echo done", "hello\n");
    assert_eq!(out, "hello\ndone\n");
    assert_eq!(code, 0);
}

/// The `/dev/null` copy survives the job's `exec` (`export_to` clears
/// `CLOEXEC`): an `exec`'d `cat` still reads EOF, not a closed stdin.
#[test]
fn an_exec_inside_the_async_list_keeps_the_dev_null_stdin() {
    let (out, code) = run_with_stdin("exec cat & wait; echo done", "hello\n");
    assert_eq!(out, "done\n");
    assert_eq!(code, 0);
}
