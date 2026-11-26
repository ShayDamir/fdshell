#![allow(clippy::unwrap_used)]

//! `$CMD_DURATION` on a real terminal: what one run leaves, what a prompt draws,
//! and what the empty cases, the hook, a blank line and a signal do to the number.
//! Every row drives the binary under util-linux `script` (the pty shape of LESSONS:
//! "Test tty-gated behavior from safe-crate integration tests via `script`"), paces
//! its write at the first prompt, decides on a bounded event — the child exiting,
//! never a wall-clock sleep — and asserts with `contains`, because the pty echoes
//! the input and inserts `\r\n`.
//!
//! **Every window is a window.** Nothing here asserts an exact millisecond (LESSONS:
//! "A test that measures wall-clock under load cannot pin the number (task #484)");
//! the measured command blocks in `sleep`, never a CPU burn (LESSONS: "A CPU-burn
//! timing test measures nothing in a release build"), and every clock-measured bound
//! sits well above the truncation floor — a whole-millisecond value answers `0` for a
//! sub-millisecond run — and below the worst scheduler delay under load. The two
//! load-sensitive rows are the signal row (settle-then-signal, the `tests/trap.rs`
//! shape) and the `&` row (the shell did not wait, so the number is the fork). The
//! in-process half — the decision, the render, the store-not-export rule — is
//! `safe/fdshell/src/cmd_duration/tests.rs`.

use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::str;
use std::time::{Duration, Instant};

use sys::poll::{POLLIN, PollFd, poll};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// The event loop's bound: strictly under nextest's 10 s slow-timeout, like the
/// other bounded rows (`tests/repl.rs`, `tests/ignoreeof.rs`).
const SETTLE: Duration = Duration::from_secs(5);

/// The `poll` cadence, i.e. how often the loop checks for the event.
const POLL_STEP_MS: i32 = 50;

/// Bytes one poll-guarded read takes; pty lines are far shorter.
const CHUNK: usize = 1024;

/// The prompt the rows below set via `env` — the name drawn through the existing
/// expansion pipeline (`promptvars` is on by default), so no new seam is involved.
const PS1: &str = "[$CMD_DURATION]$ ";

/// The window the headline rows use around a `sleep 0.2`: the lower bound is 50× the
/// truncation floor and half the sleep; the upper bound is 10× the sleep, so scheduler
/// delay rides inside it, never through it (LESSONS: "A test that measures wall-clock
/// under load cannot pin the number (task #484)").
const WINDOW: &str = "$CMD_DURATION >= 100 && $CMD_DURATION < 2000";

/// Poll std's own stdout pipe for [`POLL_STEP_MS`] and append what a poll-guarded read
/// yields: readiness means data or EOF is available, so the read cannot block. Reads
/// happen only while waiting for the event, and the event is the child exiting — no
/// stdout read loop after it.
fn poll_into(child: &mut Child, observed: &mut Vec<u8>) {
    let Some(pipe) = child.stdout.as_mut() else {
        return;
    };
    let mut pfd = [PollFd::new(pipe.as_raw_fd(), POLLIN)];
    if poll(&mut pfd, POLL_STEP_MS).unwrap() == 0 {
        return;
    }
    let mut buf = vec![0u8; CHUNK];
    let read = pipe.read(&mut buf).unwrap();
    buf.truncate(read);
    observed.append(&mut buf);
}

/// The pace before the input lands: wait for the child's first output — the first
/// prompt, which the session draws after it has entered raw mode (task #643) — so the
/// bytes the rows write arrive under the mode the rows are about, and are echoed once
/// (by the editor) instead of twice. The wait is an event, never a sleep, and what it
/// reads is kept as part of the observed output.
fn pace_first_output(child: &mut Child, observed: &mut Vec<u8>) {
    let deadline = Instant::now() + SETTLE;
    while observed.is_empty() && Instant::now() < deadline {
        poll_into(child, observed);
    }
}

/// Write, then close the pty's stdin. Closing is what delivers the pty's end of input;
/// on a prompt session it arrives as the Ctrl+`D` byte (task #643).
fn write_and_close(child: &mut Child, input: &str) {
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    drop(child.stdin.take().unwrap());
}

/// The pty run the rows share: `command` is what `script -qec` runs (the binary, or
/// `env PS1=… <bin>` / `env PS1=… PROMPT_COMMAND=… <bin>` for a row whose prompt-time
/// values have to be in place before its first prompt). Pace the first prompt, write
/// `input`, close stdin; every row ends with `exit`, so the child's exit is the event
/// — the drain itself, no sleep, no kill. The stream is the pty's bytes (paced ones
/// first), echoed input included, so assert `contains`, never exact equality.
fn run_tty(command: &str, input: &str) -> (String, Option<i32>) {
    let mut child = Command::new("script")
        .args(["-qec", command, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    write_and_close(&mut child, input);
    let output = child.wait_with_output().unwrap();
    observed.extend_from_slice(&output.stdout);
    (
        String::from_utf8_lossy(&observed).to_string(),
        output.status.code(),
    )
}

/// The settle-then-signal shape of `tests/trap.rs`, on the pty: pace the first prompt,
/// write `first`, pace again with a bounded [`SETTLE`] so the shell really is inside its
/// blocking wait, write the Ctrl+`C` byte, then the rest and the row's `exit`. The
/// settle is input pacing, not an assertion; the decision stays the child's exit.
fn run_tty_signal(first: &str, ctrl_c: &str, rest: &str) -> (String, Option<i32>) {
    let mut child = Command::new("script")
        .args(["-qec", BIN, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(first.as_bytes())
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(ctrl_c.as_bytes())
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(rest.as_bytes())
        .unwrap();
    drop(child.stdin.take().unwrap());
    let output = child.wait_with_output().unwrap();
    observed.extend_from_slice(&output.stdout);
    (
        String::from_utf8_lossy(&observed).to_string(),
        output.status.code(),
    )
}

/// The two deterministic non-pty runs of the pipe row: stdin is not a terminal, no
/// prompt is drawn, and stdout is the body alone (the `tests/repl.rs` `run_repl`
/// shape; `bash -c` parity is pinned there too).
fn run_pipe(args: &[&str], input: &str) -> (String, Option<i32>) {
    let mut child = Command::new(BIN)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    write_and_close(&mut child, input);
    let output = child.wait_with_output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        output.status.code(),
    )
}

/// The first prompt of a session has no number: nothing has run, the name is unset,
/// so it expands empty. bash's protocol would print an epoch-ms start stamp here and
/// `starship time` at every prompt (two forks); fdshell draws the store's nothing and
/// pays for nothing.
#[test]
fn the_first_prompt_of_a_session_has_no_number() {
    let (out, code) = run_tty(&format!("env PS1='{PS1}' {BIN}"), "exit\n");
    assert_eq!(code, Some(0), "the row ends with `exit`: {out:?}");
    assert!(
        out.contains("[]"),
        "the first prompt draws an empty expansion: {out:?}"
    );
}

/// The prompt draws the number the last command left — asserted through
/// `${#CMD_DURATION} > 0`, not through its digits (the drawn prompt's digits are a
/// measurement, and measurements are windows; LESSONS: "A test that measures
/// wall-clock under load cannot pin the number (task #484)").
#[test]
fn the_prompt_draws_the_number_the_last_command_left() {
    let input = "sleep 0.2\necho [$((${#CMD_DURATION} > 0))]\nexit\n";
    let (out, code) = run_tty(&format!("env PS1='{PS1}' {BIN}"), input);
    assert_eq!(code, Some(0), "the row ends with `exit`: {out:?}");
    assert!(
        out.contains("[1]"),
        "the length is positive after a blocking sleep: {out:?}"
    );
}

/// The headline: a blocked syscall lands in the window. The command blocks in `sleep`
/// — never a CPU burn (LESSONS: "A CPU-burn timing test measures nothing in a release
/// build") — and the window bounds on both sides.
#[test]
fn a_blocked_syscall_lands_in_the_window() {
    let input = format!("sleep 0.2\necho [$(({WINDOW}))]\nexit\n");
    let (out, code) = run_tty(BIN, &input);
    assert_eq!(code, Some(0), "the row ends with `exit`: {out:?}");
    assert!(
        out.contains("[1]"),
        "the sleep's span is inside the window: {out:?}"
    );
}

/// A multi-command line is **one** span: `sleep 0.1; sleep 0.1` answers the sum, while
/// bash re-stamps per command (its `DEBUG` trap fires per command), so bash's number
/// here is the last command alone — the first of the recorded divergences, pinned.
#[test]
fn a_multi_command_line_is_one_span() {
    let input =
        "sleep 0.1; sleep 0.1\necho [$(($CMD_DURATION >= 150 && $CMD_DURATION < 2000))]\nexit\n";
    let (out, code) = run_tty(BIN, input);
    assert_eq!(code, Some(0), "the row ends with `exit`: {out:?}");
    assert!(out.contains("[1]"), "the whole line is one span: {out:?}");
}

/// A blank line runs nothing, so nothing is written and the name keeps the value the
/// last real command left (bash's number grows by the idle time instead — its stamp is
/// still the last command's start — divergence). The window is the one the row above
/// uses.
#[test]
fn a_blank_line_writes_nothing() {
    let input = format!("sleep 0.2\n\necho [$(({WINDOW}))]\nexit\n");
    let (out, code) = run_tty(BIN, &input);
    assert_eq!(code, Some(0), "the row ends with `exit`: {out:?}");
    assert!(
        out.contains("[1]"),
        "the blank line kept the sleep's value: {out:?}"
    );
}

/// The hook reads the span of the command **before** it: the value is complete before
/// `PROMPT_COMMAND` runs — that is what makes it readable by the hook — so the hook
/// after a `sleep 0.2` prints `1`. bash's number at hook time is `0`, because its
/// `DEBUG` trap fires per command including the hook's own — divergence, pinned. The
/// hook before the first prompt sees the unset name (arithmetic answers 0 for it, no
/// report), and the counts pin both.
#[test]
fn the_hook_reads_the_span_of_the_command_before_it() {
    let hook = "echo \"[hook=$(($CMD_DURATION >= 100))]\"";
    let command = format!("env PS1='p> ' PROMPT_COMMAND='{hook}' {BIN}");
    let (out, code) = run_tty(&command, "sleep 0.2\nexit\n");
    assert_eq!(code, Some(0), "the row ends with `exit`: {out:?}");
    assert_eq!(
        out.matches("[hook=0]").count(),
        1,
        "the first hook sees the unset name as 0: {out:?}"
    );
    assert_eq!(
        out.matches("[hook=1]").count(),
        1,
        "bash would print 0 here: {out:?}"
    );
}

/// A signal death is the span the shell **waited**: Ctrl+`C` lands during `sleep 2`
/// (settle first, so it lands during the run), the shell notices at its safe point,
/// and the window answers stamp-to-notice — both bounds generous, and the window also
/// admits the shell having waited the child's whole life. What the two shells part on
/// is the status: bash reports the `130`, fdshell's exec layer leaves the run's status
/// where its own rules put it (measured `0` on this path), and the number does not
/// care (the in-process pin `the_answer_does_not_care_how_the_run_ended` covers the
/// decision).
#[test]
fn a_signal_death_is_the_span_the_shell_waited() {
    let assert_line = "echo [$(($CMD_DURATION >= 300 && $CMD_DURATION < 4000))]\nexit\n";
    let (out, code) = run_tty_signal("sleep 2\n", "\x03", assert_line);
    assert_eq!(
        code,
        Some(0),
        "the row ends with `exit` and the shell served it: {out:?}"
    );
    assert!(
        out.contains("[1]"),
        "the window covers the settle and the notice: {out:?}"
    );
}

/// A `&` job is the same rule at the other end: the shell did **not** wait, so the
/// number is the fork, not the child's runtime. The bound is a generous upper limit
/// for a fork plus prompt latency, and it is the plan's riskiest row — if it cannot
/// hold under load, the in-process pins and the README carry the rule.
#[test]
fn a_backgrounded_command_is_the_time_the_shell_waited() {
    let input = "sleep 0.3 &\necho [$(($CMD_DURATION < 100))]\nexit\n";
    let (out, code) = run_tty(BIN, input);
    assert_eq!(code, Some(0), "the row ends with `exit`: {out:?}");
    assert!(
        out.contains("[1]"),
        "the shell waited only the fork: {out:?}"
    );
}

/// The pipe row, deterministic both ends: a piped REPL run **writes** it (the run loop
/// is the mechanism; no prompt is drawn off a terminal, so stdout is the body alone),
/// and a `-c` run never does — `handle` is the wrapper's only caller, so the name
/// stays unset there and expands empty. The non-empty side is asserted as a shape, not
/// as a number (sub-millisecond runs answer `0`, so the digits are not pinnable).
#[test]
fn a_piped_repl_run_writes_and_a_c_run_never_does() {
    let (out, code) = run_pipe(&[], "true\necho [$CMD_DURATION]\nexit\n");
    assert_eq!(code, Some(0), "the row ends with `exit`: {out:?}");
    let digits = out
        .lines()
        .find_map(|l| l.strip_prefix('[').and_then(|r| r.strip_suffix(']')))
        .unwrap_or_default();
    assert!(
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
        "a piped REPL run leaves a decimal number: {out:?}"
    );

    let (out, code) = run_pipe(&["-c", "echo [$CMD_DURATION]"], "");
    assert_eq!(code, Some(0), "the `-c` run is clean: {out:?}");
    assert_eq!(out, "[]\n", "non-interactive runs never write it: {out:?}");
}

/// The nounset interaction with the new name, measured: the report is the existing
/// rule's, and it fires for a reference **inside a run** — the window closes after the
/// run, so a reference during the run is the only moment the name is unbound once any
/// run has happened (a prompt drawing after a real run sees the number the run left,
/// and draws it — no report). The shell keeps prompting (the existing prompt rule's
/// answer on this surface), and the status the report leaves is fdshell's own (the
/// `nounset` rows of `tests/` carry the status rule; this pins the new name only).
#[test]
fn nounset_reports_the_unset_name_and_the_prompt_keeps_drawing() {
    let input = "set -u\nunset CMD_DURATION; echo [ref$((${#CMD_DURATION}))]\nexit\n";
    let (out, code) = run_tty(BIN, input);
    assert!(
        out.contains("CMD_DURATION: unbound variable"),
        "the report names the new name: {out:?}"
    );
    assert!(
        out.contains(" exit\r\n"),
        "the shell kept prompting and served the row's `exit`: {out:?}"
    );
    assert_eq!(
        code,
        Some(1),
        "the report's status survived to the row's end: {out:?}"
    );
}
