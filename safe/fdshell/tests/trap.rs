#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::io::AsRawFd;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
use std::str;
use std::time::{Duration, Instant};

use sys::Pid;
use sys::poll::{POLLIN, PollFd, poll};
use sys::signalfd::{SIGINT, SIGTERM, SIGUSR1};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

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

/// Run `setup` in a spawned shell, wait for its `ready` line (so the registration
/// has happened), deliver `sig`, then poke stdin and collect the exit status.
///
/// What is observable through the exit status alone is survival: a shell that
/// survives a signal whose default action is terminate had the disposition
/// installed, and one that dies of it did not. Each row lives in its own process,
/// so no test reads the dispositions of the test process itself (LESSONS, task
/// #582).
fn deliver(setup: &str, sig: i32) -> std::process::ExitStatus {
    let script = format!("{setup}; builtin echo ready; read x; builtin echo [{{x}}]");
    let mut child = Command::new(BIN)
        .args(["-c", &script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let ready = lines.next().unwrap().unwrap();
    assert_eq!(
        ready, "ready",
        "the registration must print its marker first"
    );

    sys::signal::kill(Pid::from_raw(child.id() as i32), sig).unwrap();

    // Poke stdin: it is how the shell gets to finish in every case that reaches
    // here. An ignored signal leaves a blocked `read` blocked; a recorded one
    // interrupts it (`sa_flags` is 0 — no `SA_RESTART`) and the site resumes, so
    // the poked line is what ends that read too (task #581). A reset one never
    // got here.
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"ping\n").ok();
    stdin.flush().ok();
    drop(stdin);
    child.wait_with_output().unwrap().status
}

// ---- registration and the list form ---------------------------------------

/// One pin covers the format, the quoting and the input grammar: the printed line
/// re-inputs as itself, so the second listing is byte-identical to the first
/// (`eval "$(trap)"` is the round trip POSIX promises, bash-measured quoting).
#[test]
fn the_list_form_re_inputs() {
    let (out, err, code) = run(r#"trap "echo a'b" USR1; trap; eval "$(trap)"; trap"#);
    assert_eq!(code, 0, "stderr={err:?}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "out={out:?} stderr={err:?}");
    assert_eq!(
        lines.first().copied(),
        Some("trap -- 'echo a'\\''b' SIGUSR1"),
        "out={out:?} stderr={err:?}"
    );
    assert_eq!(
        lines.get(1).copied(),
        lines.first().copied(),
        "the printed form must re-input"
    );
}

/// A shared action prints one line per condition, in the store's order — ascending
/// condition number, which puts `EXIT` first (bash 5.3.9, measured).
#[test]
fn one_action_prints_one_line_per_condition() {
    let (out, err, code) = run("trap 'echo x' USR1 INT; trap");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "trap -- 'echo x' SIGINT\ntrap -- 'echo x' SIGUSR1\n",
        "the store's order is the print order (stderr={err:?})"
    );

    let (out, err, code) = run("trap 'echo y' EXIT; trap 'echo x' USR1; trap");
    assert_eq!(code, 0, "stderr={err:?}");
    // bash 5.3.9 (measured): the two list lines, then the natural end runs the
    // EXIT action (task #585's executor).
    assert_eq!(
        out, "trap -- 'echo y' EXIT\ntrap -- 'echo x' SIGUSR1\ny\n",
        "EXIT comes first (stderr={err:?})"
    );
}

/// POSIX's null action **is** printed: an empty pair of quotes is the ignore form's
/// own line, not an absent entry (measured, and pinned in the unit tests too).
#[test]
fn the_ignore_form_prints_its_line() {
    let (out, err, code) = run("trap '' USR1; trap");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "trap -- '' SIGUSR1\n");
}

/// The reset form prints nothing afterwards: the condition has no entry, and the
/// default prints no line (measured; and the reset is real, pinned below by the
/// signal that kills the shell again).
#[test]
fn a_reset_condition_prints_nothing() {
    let (out, err, code) = run("trap 'x' USR1; trap - USR1; trap");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");

    // POSIX: a first operand that is a decimal integer makes every operand a
    // condition, and the action the default — `trap 0` resets `EXIT`.
    let (out, err, code) = run("trap 'x' 0; trap 0; trap");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "", "the leading integer is a reset, not an action");
}

/// The `EXIT` slot registers without a `sigaction` — `sigaction` answers `EINVAL`
/// for `0`, so the entry is storage for the executor and nothing else (task #583).
#[test]
fn exit_registration_needs_no_sigaction() {
    let (out, err, code) = run("trap 'x' EXIT; trap");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "trap -- 'x' EXIT\n");
}

// ---- the words go through the expansion pipeline --------------------------

/// Operands are expanded at registration (bash-measured): a `$name` value becomes
/// the action, a quoted glob character stays itself, and an escaped `$` is not
/// expanded. The stored bytes are printed verbatim, which is what makes the list
/// form re-inputtable.
#[test]
fn the_operands_are_expanded_like_any_command_words() {
    let (out, err, code) = run(r#"X="echo hi"; trap "$X" USR1; trap"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "trap -- 'echo hi' SIGUSR1\n");

    let (out, err, code) = run(r#"trap '*' USR1; trap"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "trap -- '*' SIGUSR1\n", "a quoted word is not globbed");

    let (out, err, code) = run(r#"trap "echo \$f" USR1; trap"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "trap -- 'echo $f' SIGUSR1\n");
}

/// `$_` is the last **expanded** field the command consumed — the rule the field
/// list the handler hands back exists for.
#[test]
fn trap_leaves_last_arg_to_its_last_operand() {
    let (out, err, code) = run("trap 'echo hi' USR1; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[USR1]\n");
}

// ---- errors: report, non-zero status, no abort ----------------------------

/// POSIX XCU 2.15: an invalid name or number is a non-zero status and must not
/// abort the shell (bash's measured numbers: 1 for a bad condition, 2 for usage).
#[test]
fn an_invalid_condition_is_reported_and_the_script_carries_on() {
    let (out, err, code) = run("trap 'echo x' BADSIG; echo rc=$?; echo continued");
    assert_eq!(code, 0, "the script must still run (stderr={err:?})");
    assert!(err.contains("BADSIG"), "stderr={err:?}");
    assert!(
        err.contains("invalid signal specification"),
        "stderr={err:?}"
    );
    assert_eq!(out, "rc=1\ncontinued\n", "bash's measured status is 1");
}

/// Conditions are processed one at a time: the good one is registered before the
/// bad one is reported (measured in bash, and the reason the grammar hands the
/// operands over as a list rather than resolving them all up front).
#[test]
fn a_bad_condition_does_not_undo_the_ones_before_it() {
    let (out, err, code) = run("trap 'x' USR1 BADSIG; echo rc=$?; trap");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("BADSIG"), "stderr={err:?}");
    assert_eq!(out, "rc=1\ntrap -- 'x' SIGUSR1\n");
}

/// The usage forms (an action with nothing to apply it to) answer bash's 2, and the
/// script carries on.
#[test]
fn usage_is_reported_and_the_script_carries_on() {
    for (script, expected) in [
        ("trap -; echo rc=$?; echo continued", "rc=2\ncontinued\n"),
        (
            r#"trap 'x'; echo rc=$?; echo continued"#,
            "rc=2\ncontinued\n",
        ),
        (
            r#"trap ''; echo rc=$?; echo continued"#,
            "rc=2\ncontinued\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?}");
        assert!(err.contains("usage"), "stderr={err:?}");
        assert_eq!(out, expected, "script={script:?} stderr={err:?}");
    }
}

/// SIGKILL and SIGSTOP are POSIX's "undefined results"; bash accepts them silently,
/// fdshell rejects them — a deliberate task decision, pinned for both spellings of
/// each (the unit tests pin the numbers).
#[test]
fn the_reserved_pair_is_rejected_here_not_ignored() {
    for name in ["KILL", "SIGKILL", "STOP", "SIGSTOP"] {
        let (out, err, code) = run(&format!("trap 'x' {name}; echo rc=$?; echo continued"));
        assert_eq!(code, 0, "the script must still run (stderr={err:?})");
        assert!(err.contains(name), "stderr={err:?}");
        assert!(err.contains("cannot be trapped"), "stderr={err:?}");
        assert_eq!(
            out, "rc=1\ncontinued\n",
            "bash accepts it silently; fdshell says 1"
        );
    }
}

/// The one signal the name table cannot spell is a real `sigaction` argument on
/// this machine and answers `EINVAL` (glibc keeps 32 for itself). bash answers 0
/// there; fdshell reports the syscall and answers non-zero — the divergence
/// POSIX_COMPATIBILITY documents under "Signals ignored on entry stay
/// ignored".
#[test]
fn a_signal_glibc_reserves_reports_the_syscall() {
    let (out, err, code) = run("trap 'x' 32; echo rc=$?; echo continued");
    assert_eq!(
        code, 0,
        "the report does not abort the script (stderr={err:?})"
    );
    assert!(
        err.contains("failed to set the signal disposition"),
        "stderr={err:?}"
    );
    assert!(
        err.contains("Invalid argument"),
        "the errno stays in the chain: {err:?}"
    );
    assert_eq!(
        out, "rc=1\ncontinued\n",
        "bash answers 0 here, fdshell reports the syscall and says 1"
    );
}

/// POSIX XCU 2.15's entry rule: in a non-interactive shell a signal **ignored on
/// entry** cannot be trapped or reset, "although no error need be reported". The
/// set is not empty here the way bash's is — Rust's runtime ignores `SIGPIPE` — so
/// the refusal is observable: nothing is printed, and the status is 0.
#[test]
fn the_inherited_ignore_is_refused_silently() {
    let (out, err, code) = run("trap 'x' PIPE; trap; echo rc=$?");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "rc=0\n", "no line: the condition was refused");
    assert_eq!(err, "", "no error need be reported");

    let (out, err, code) = run("trap - PIPE; trap; echo rc=$?");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "rc=0\n", "a reset is refused the same way");
    assert_eq!(err, "");

    // A signal NOT ignored on entry is trapped normally, so the rule is a refusal
    // of one condition and not a shut-off of the builtin.
    let (out, err, code) = run("trap 'x' USR1; trap");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "trap -- 'x' SIGUSR1\n");
}

// ---- the dispositions are really installed --------------------------------

/// `Action::Record`: the shell survives SIGUSR1, whose default action terminates —
/// so the handler is installed (the body itself runs in task #585; a handled signal
/// interrupts the blocking `read` and the read resumes, so the poked line is what
/// ends it and the shell reaches its normal exit).
#[test]
fn a_registered_action_survives_the_signal() {
    let status = deliver("trap 'echo a' USR1", SIGUSR1);
    assert!(
        status.signal().is_none(),
        "the shell must survive a signal it traps; killed by {:?}",
        status.signal()
    );
}

/// `Action::Ignore`: SIGTERM is discarded, and the poked stdin lets the shell
/// finish (the ignore form is a disposition, not an entry in a table).
#[test]
fn the_ignore_form_survives_the_signal() {
    let status = deliver("trap '' TERM", SIGTERM);
    assert!(
        status.signal().is_none(),
        "an ignored signal must not kill the shell; killed by {:?}",
        status.signal()
    );
}

/// The reset arm calls `sigaction` too: after `trap - USR1` the shell dies of
/// SIGUSR1 again, exactly as an untrapped shell does — the pin that catches a reset
/// that only touches the table.
#[test]
fn a_reset_gives_the_signal_its_default_action_back() {
    let status = deliver("trap 'x' USR1; trap - USR1", SIGUSR1);
    assert_eq!(
        status.signal(),
        Some(SIGUSR1),
        "the disposition must be back to the kernel's own"
    );
}

/// The `EXIT` slot is table-only, so registering it must not disturb the process
/// disposition: the shell reaches its normal exit (status 0) instead of dying of a
/// signal.
#[test]
fn registering_exit_leaves_the_process_disposition_alone() {
    let status = deliver("trap 'echo a' EXIT", SIGUSR1);
    assert_eq!(
        status.signal(),
        Some(SIGUSR1),
        "`EXIT` is not a signal: SIGUSR1 keeps its default action"
    );
}

// ---- the deferred executor (task #585) -------------------------------------

/// Write `content` to a pid-uniqued script file and run it (the file mode,
/// task #291's entry), reporting stdout, stderr and the exit code.
fn run_script_file(tag: &str, content: &str) -> (String, String, i32) {
    let path = std::env::temp_dir().join(format!("fdshell-trap-{tag}-{}.sh", std::process::id()));
    std::fs::write(&path, content).unwrap();
    let output = Command::new(BIN)
        .arg(path.to_str().unwrap())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    std::fs::remove_file(&path).ok();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// Spawn the REPL (no `-c`), pipe `input` to stdin, close it, and capture
/// stdout/stderr/exit code (the shape of `tests/repl.rs::run_repl`).
fn run_repl(input: &str) -> (String, String, i32) {
    let mut child = Command::new(BIN)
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
    drop(child.stdin.take().unwrap());
    let output = child.wait_with_output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// The event loop's bound and cadence, and the read size — the `tests/repl.rs`
/// and `tests/ignoreeof.rs` numbers, so the pace behaves the same in all three.
const SETTLE: Duration = Duration::from_secs(5);
const POLL_STEP_MS: i32 = 50;
const CHUNK: usize = 1024;

/// Poll std's own stdout pipe for [`POLL_STEP_MS`] and append what a poll-guarded
/// read yields (the shared `tests/repl.rs` helper: readiness means data or EOF, so
/// the read cannot block, and the fd is std's own pipe — STYLE §5.1).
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

/// Block until the child has produced **something** — the first prompt landing — or
/// has exited, so the row's input is written only after the prompt session owns the
/// terminal and the echo has exactly one producer, the editor (LESSONS: "Test
/// tty-gated behavior from safe-crate integration tests via `script`"). Bytes read
/// here belong to the row's stream.
fn pace_first_output(child: &mut Child, observed: &mut Vec<u8>) {
    loop {
        poll_into(child, observed);
        if !observed.is_empty() || child.try_wait().unwrap().is_some() {
            return;
        }
    }
}

/// Spawn the REPL under a pty (`script -qec <bin>`, so `isatty(0)` is true), wait for
/// its first output, write `input`, close the pty's stdin (that does deliver a pty EOF),
/// wait for the child to exit (bounded by [`SETTLE`], the repo's event shape — the sleep
/// this harness used to read is what made a row about a **key** load-flaky: the input landed
/// in the startup mode and a killed `script` loses what its child had written), then `kill` a
/// live child and drain. Reports stdout — the paced bytes first — and whether the shell was
/// still alive. The pty echoes the input, so assertions `contains`, never exact equality.
fn run_tty(input: &str) -> (String, bool) {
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
        .write_all(input.as_bytes())
        .unwrap();
    drop(child.stdin.take().unwrap());
    let deadline = Instant::now() + SETTLE;
    while Instant::now() < deadline && child.try_wait().unwrap().is_none() {
        poll_into(&mut child, &mut observed);
    }
    let alive = child.try_wait().unwrap().is_none();
    if alive {
        let _ = child.kill();
    }
    let output = child.wait_with_output().unwrap();
    observed.extend_from_slice(&output.stdout);
    (str::from_utf8(&observed).unwrap().to_string(), alive)
}

/// The `deliver` shape extended to report what the shell printed (the plan's
/// pin 20: the signal lands while `read` blocks, the handler flags it, the read
/// answers `EINTR` and this site resumes (task #581), so the poked line is the
/// line `read x` takes, and the boundary that follows the finished `read` runs
/// the action — so the assertion is the printed action and status 0 (bash runs
/// the trap at the same boundary; its `read` returns 128+sig instead of
/// finishing — the shapes' statuses differ, the order is the same).
#[test]
fn a_signal_during_a_blocking_read_runs_the_action() {
    let mut child = Command::new(BIN)
        .args([
            "-c",
            "trap 'echo a' USR1; builtin echo ready; read x; builtin echo [{$x}]",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let ready = lines.next().unwrap().unwrap();
    assert_eq!(
        ready, "ready",
        "the registration must print its marker first"
    );
    sys::signal::kill(Pid::from_raw(child.id() as i32), SIGUSR1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    child.stdin.as_mut().unwrap().write_all(b"ping\n").unwrap();
    drop(child.stdin.take().unwrap());
    // The rest of stdout belongs to the reader that already took `ready`
    // (`wait_with_output` drains an empty pipe and loses buffered bytes). The
    // signal interrupts the blocked `read` (the handler flags it — `sa_flags`
    // is 0), this site resumes (task #581) and the poked line is what it takes,
    // so the boundary after the finished `read` runs the action: `a`, then the
    // script's own `[ping]` line (bash runs the trap at the same point; its
    // `read` answers 130 instead of finishing — the statuses differ, the order
    // is the same).
    let rest: Vec<String> = lines.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(
        rest,
        ["a", "[{ping}]"],
        "the action runs at the boundary after the read"
    );
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0), "the script finishes");
}

// ---- read loops a caught signal interrupts (task #581) -------------------------------

/// The `deliver` shape extended to report everything the shell printed: settle
/// first, so the signal lands while the shell really is blocked in its read or
/// its `-t` poll (the settle-then-signal shape of
/// `a_signal_during_the_blocking_poll_reports_its_own_chain`, ≥200 ms), deliver
/// `sig`, then poke stdin `poke_after_ms` later (`None` = no poke) and report the
/// lines printed after `ready`, stderr and the status.
fn deliver_report(
    script: &str,
    sig: i32,
    poke_after_ms: Option<u64>,
) -> (Vec<String>, String, i32) {
    let mut child = Command::new(BIN)
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let ready = lines.next().unwrap().unwrap();
    assert_eq!(
        ready, "ready",
        "the registration must print its marker first"
    );
    std::thread::sleep(std::time::Duration::from_millis(200));
    sys::signal::kill(Pid::from_raw(child.id() as i32), sig).unwrap();
    if let Some(ms) = poke_after_ms {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    {
        let mut stdin = child.stdin.take().unwrap();
        if poke_after_ms.is_some() {
            stdin.write_all(b"ping\n").ok();
            stdin.flush().ok();
        }
        drop(stdin);
    }
    let printed = lines.collect::<Result<Vec<_>, _>>().unwrap();
    let output = child.wait_with_output().unwrap();
    (
        printed,
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// Bug #587: the signal is delivered inside the capture, so it interrupts the
/// parent's capture read — and bash **keeps the bytes** (measured 2026-11-17,
/// 3/3, the read resuming after the handler ran: `X=[end]`). Before task #581 the
/// capture came back empty (`X=[]`) because the read's `EINTR` ended it. The order
/// of the two lines is fdshell's own and predates task #581: an assignment has no
/// boundary of its own, so the action runs at the next one
/// (`the_wait_boundary_runs_the_pending_action`); bash runs the trap first and
/// prints `hit`, `X=[end]`, `after`, rc 0.
#[test]
fn a_signal_during_the_capture_read_keeps_the_bytes() {
    let (out, err, code) = run_script_file(
        "capture-read",
        "trap 'echo hit' USR1\nX=$( kill -USR1 $$; echo end )\necho \"X=[$X]\"\necho after\n",
    );
    assert_eq!(out, "X=[end]\nhit\nafter\n", "stderr={err:?}");
    assert_eq!(err, "", "bash is silent here");
    assert_eq!(code, 0, "stderr={err:?}");
}

/// The `read` builtin's loop is the sibling that drifted: a caught signal answers
/// `EINTR` and bash's rule for this site is to **resume** the read, so the poked
/// line is what `read x` takes. Measured against bash 5.3.9 on this machine,
/// 2026-11-17, 3/3: `hit`, `x=[ping]`, `after`, rc 0, empty stderr. Before task
/// #581 the loop reported the interruption and stopped the script at rc 1.
#[test]
fn a_signal_during_a_blocking_read_restarts_it() {
    let (printed, err, code) = deliver_report(
        r#"trap 'echo hit' USR1; builtin echo ready; read x; echo "x=[$x]"; echo after"#,
        SIGUSR1,
        Some(200),
    );
    assert_eq!(printed, ["hit", "x=[ping]", "after"], "stderr={err:?}");
    assert_eq!(err, "", "bash is silent here");
    assert_eq!(code, 0, "stderr={err:?}");
}

/// The `-t` poll, same rule: the poll resumes with the time that is left, so the
/// timeout still decides. bash 5.3.9 measured 3/3: `hit`, `rc=142`, `tail`, rc 0,
/// empty stderr. The status of the timed-out `read` is the one divergence — it is
/// each shell's own status rule (fdshell answers 1, pinned for the plain timeout
/// by `tests/read.rs::timeout_zero_no_data_fifo`; bash's is 128+SIGALRM), not the
/// interrupt's.
#[test]
fn a_signal_during_the_read_poll_restarts_it() {
    let (printed, err, code) = deliver_report(
        "trap 'echo hit' USR1; builtin echo ready; read -t 1 x; echo rc=$?; echo tail",
        SIGUSR1,
        None,
    );
    assert_eq!(
        printed,
        ["hit", "rc=1", "tail"],
        "bash prints `rc=142` here (stderr={err:?})"
    );
    assert_eq!(err, "", "bash is silent here");
    assert_eq!(code, 0, "stderr={err:?}");
}

/// The resume is **bounded**: the poll re-waits with the time that is left, so
/// data arriving inside the original deadline is still read. Measured against bash
/// 5.3.9 on this machine 2026-11-17, 3/3, both shells byte for byte: `hit`,
/// `rc=0`, `x=[ping]`, `tail`, rc 0, empty stderr (signal 200 ms after `ready`,
/// stdin poked 300 ms after the signal — well inside the 3 s deadline).
#[test]
fn a_signal_during_the_read_poll_keeps_the_time_that_is_left() {
    let (printed, err, code) = deliver_report(
        "trap 'echo hit' USR1; builtin echo ready; read -t 3 x; echo rc=$?; echo \"x=[$x]\"; echo tail",
        SIGUSR1,
        Some(300),
    );
    assert_eq!(
        printed,
        ["hit", "rc=0", "x=[ping]", "tail"],
        "stderr={err:?}"
    );
    assert_eq!(err, "", "bash is silent here");
    assert_eq!(code, 0, "stderr={err:?}");
}

/// And the deadline is **kept**, not restarted: data that arrives after it has
/// passed is never read by the timed-out `read`. Measured 3/3, signal 200 ms after
/// `ready`, stdin poked 1500 ms later — past the 1 s deadline, so the timeout
/// decides and the poked line belongs to the plain `read y` that follows. Both
/// shells print `hit`, `x=[]`, `y=[ping]`, `tail`, rc 0, empty stderr; only the
/// timed-out `read`'s own status differs (fdshell 1, bash 128+SIGALRM — the same
/// divergence as `a_signal_during_the_read_poll_restarts_it`).
#[test]
fn a_signal_during_the_read_poll_keeps_the_deadline() {
    let (printed, err, code) = deliver_report(
        "trap 'echo hit' USR1; builtin echo ready; read -t 1 x; echo rc=$?; echo \"x=[$x]\"; \
         read y; echo \"y=[$y]\"; echo tail",
        SIGUSR1,
        Some(1500),
    );
    assert_eq!(
        printed,
        ["hit", "rc=1", "x=[]", "y=[ping]", "tail"],
        "bash prints `rc=142` here (stderr={err:?})"
    );
    assert_eq!(err, "", "bash is silent here");
    assert_eq!(code, 0, "stderr={err:?}");
}

/// The infinite arm of the poll (`-t` values that saturate, the same parse as
/// `test_parse_flags_t_overflow_saturates_infinite`) has no deadline to keep, so a
/// caught signal just resumes the wait and the poked line is read. Measured 3/3,
/// both shells byte for byte: `hit`, `rc=0`, `x=[ping]`, `tail`, rc 0, empty
/// stderr.
#[test]
fn a_signal_during_the_read_poll_with_no_deadline_waits_for_the_data() {
    let (printed, err, code) = deliver_report(
        "trap 'echo hit' USR1; builtin echo ready; read -t 4294967295 x; echo rc=$?; echo \"x=[$x]\"; echo tail",
        SIGUSR1,
        Some(300),
    );
    assert_eq!(
        printed,
        ["hit", "rc=0", "x=[ping]", "tail"],
        "stderr={err:?}"
    );
    assert_eq!(err, "", "bash is silent here");
    assert_eq!(code, 0, "stderr={err:?}");
}

// ---- the exit paths ----------------------------------------------------------------

/// The `exit` builtin runs the EXIT trap before the process ends, and the
/// requested status wins (bash 5.3.9, measured: `bye`, rc 3).
#[test]
fn exit_runs_the_exit_trap_with_the_requested_status() {
    let (out, err, code) = run("trap 'echo bye' EXIT; exit 3");
    assert_eq!(code, 3, "stderr={err:?}");
    assert_eq!(out, "bye\n", "stderr={err:?}");
}

/// The `-c` mode's natural end (status 0) runs the trap (measured: `hi`,
/// `bye`, rc 0).
#[test]
fn a_natural_end_at_zero_runs_the_exit_trap() {
    let (out, err, code) = run("trap 'echo bye' EXIT; echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\nbye\n", "stderr={err:?}");
}

/// A non-zero last status is what the shell exits with, trap printed first
/// (measured: `bye`, rc 1).
#[test]
fn a_natural_end_at_a_nonzero_status_keeps_it() {
    let (out, err, code) = run("trap 'echo bye' EXIT; false");
    assert_eq!(code, 1, "stderr={err:?}");
    assert_eq!(out, "bye\n", "stderr={err:?}");
}

/// A script file's EOF is an exit path (measured: `bye`, rc 0).
#[test]
fn script_eof_runs_the_exit_trap() {
    let (out, err, code) = run_script_file("eof", "trap 'echo bye' EXIT\n");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "bye\n", "stderr={err:?}");
}

/// The REPL's piped-EOF exit path runs the trap (measured against
/// `bash --noediting`: `bye`, rc 0; the prompts echo on stdout, hence
/// `contains`).
#[test]
fn repl_eof_on_a_pipe_runs_the_exit_trap() {
    let (out, err, code) = run_repl("trap 'echo bye' EXIT\n");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("bye\n"), "stdout={out:?} stderr={err:?}");
}

/// The interactive exit path, gated on `ignoreeof` (on for a tty, so the row
/// turns it off first — that is the whole point). The LESSONS tty shape:
/// `script -qec`, `contains` assertions only (the pty echoes the input).
#[test]
fn repl_eof_on_a_tty_runs_the_exit_trap() {
    let (out, alive) = run_tty("set +o ignoreeof\ntrap 'echo bye' EXIT\n");
    assert!(!alive, "the shell exits by itself after the trap: {out:?}");
    assert!(
        out.contains("bye"),
        "the trap runs at the EOF exit: {out:?}"
    );
}

/// Ctrl+`C` with an action registered for `INT`: the caret and the newline first (the prompt
/// session's own bytes — raw mode took the kernel's echo, task #643), then the action, then the
/// prompt back with the buffer abandoned (measured on this host 2026-11-25, bash 5.3.9 answers the
/// same shape with caret + newline + `hit` + a fresh prompt and survives). The order of the caret
/// line and the action is deterministic — both are written by the shell, in order — so the pinned
/// segment is the plan's point: the action lands **between** the newline and the new prompt.
#[test]
fn a_trapped_ctrl_c_echoes_the_caret_then_runs_its_action() {
    let (out, alive) = run_tty("trap 'echo hit' INT\necho MARK\x03\nexit\n");
    assert!(!alive, "the row ends with `exit`: {out:?}");
    assert!(
        out.contains("^C\r\nhit\r\n"),
        "the caret line, then the action, in that order: {out:?}"
    );
    assert!(
        !out.contains("\r\nMARK\r\n"),
        "the interrupted buffer is abandoned, `MARK` never runs: {out:?}"
    );
}

/// Ctrl+`C` with `trap '' INT`: the answer is silence — no caret, no newline for the key — and the
/// line **continues**: `abc` + Ctrl+`C` + `def` is one line, and it runs as `abcdef` (bash measures
/// exactly this, 2026-11-25, and `$?` is left alone — the `Silent` decision is pinned in-process by
/// `safe/fdshell/src/interrupt/tests.rs`). The pty echoes the line as one unit, which is the pin
/// that the key added nothing to the buffer and consumed nothing from it.
#[test]
fn an_ignored_ctrl_c_adds_nothing_and_the_line_continues() {
    let (out, alive) = run_tty("trap '' INT\nabc\x03def\nexit\n");
    assert!(!alive, "the row ends with `exit`: {out:?}");
    assert!(!out.contains("^C"), "silence is no byte at all: {out:?}");
    assert!(
        out.contains("abcdef\r\n"),
        "the line continued and ran as one line: {out:?}"
    );
}

// ---- the boundary and the `$?` rule --------------------------------------------------

/// The task's pin shape (measured, bash 5.3.9): the action runs at the
/// boundary after the `kill` command, and the shell's `$?` afterwards predates
/// the action — the `[ "$?" = 1 ]` test sees `false`'s status, so status 0
/// proves the restore.
#[test]
fn status_restore_after_a_signal_trap() {
    let (out, err, code) = run(r#"trap 'echo hit' USR1; kill -USR1 $$; false; [ "$?" = 1 ]"#);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert!(out.contains("hit"), "the action ran: {out:?}");
}

/// Inside the action, `$?` is the status the shell held when the action was
/// invoked (the status `kill` left: 0 — measured); the action's own commands
/// change it live (`false` → 1 inside); and the shell sees its pre-action
/// value again after the action (measured, bash 5.3.9, line for line).
#[test]
fn the_action_sees_the_pre_trap_status_and_restore_is_exact() {
    let (out, err, code) = run(
        r#"trap 'echo in-trap-rc=$?; false; echo post-rc=$?' USR1; kill -USR1 $$; echo rc-after-trap=$?; echo tail"#,
    );
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(
        out, "in-trap-rc=0\npost-rc=1\nrc-after-trap=0\ntail\n",
        "stderr={err:?}"
    );
}

/// The action runs through the in-process runner, so an assignment inside it
/// lands in the shell's own store (measured: `X=set`).
#[test]
fn the_action_runs_in_the_current_environment() {
    let (out, err, code) = run(r#"trap 'X=set' USR1; kill -USR1 $$; echo X=$X"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "X=set\n", "stderr={err:?}");
}

/// An `exit` inside a running trap action exits with that status, the EXIT
/// trap running for the process's end (measured: `hit`, `bye`, rc 2).
#[test]
fn exit_inside_a_trap_action_exits_with_its_status() {
    let (out, err, code) =
        run("trap 'echo bye' EXIT; trap 'echo hit; exit 2' USR1; kill -USR1 $$; echo not-reached");
    assert_eq!(code, 2, "stdout={out:?} stderr={err:?}");
    assert_eq!(out, "hit\nbye\n", "stderr={err:?}");
}

/// The EXIT trap runs at most once per shell: an `exit` inside the action
/// ends the shell without re-entering the trap, and that status wins
/// (measured: `bye` once, rc 5).
#[test]
fn the_exit_trap_runs_at_most_once_per_shell() {
    let (out, err, code) = run("trap 'echo bye; exit 5' EXIT; exit 3");
    assert_eq!(code, 5, "stderr={err:?}");
    assert_eq!(out, "bye\n", "one line only: {out:?} stderr={err:?}");
}

/// An empty action is the ignore disposition: it consumes its signal and runs
/// nothing (the pin against the executor running `Ignore` entries).
#[test]
fn the_ignore_form_needs_no_execution() {
    let (out, err, code) = run("trap '' USR1; kill -USR1 $$; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n", "the disposition did the work: {out:?}");
}

/// `0` and `EXIT` are the same slot (task #583/#584's key `0`), so registering
/// the numeric spelling reaches the same executor path (measured: `bye`, rc 3).
#[test]
fn zero_and_exit_are_the_same_slot_at_the_exit_path() {
    let (out, err, code) = run("trap 'echo bye' 0; exit 3");
    assert_eq!(code, 3, "stderr={err:?}");
    assert_eq!(out, "bye\n", "stderr={err:?}");
}

/// A bad action is reported and the shell carries on. bash reports it at
/// registration (`trap: line 1: syntax error …`, then `after`, rc 0); fdshell
/// stores the bytes verbatim (task #584's decision), so the report surfaces at
/// execution instead — same continuation, same status.
#[test]
fn a_bad_action_is_reported_and_the_shell_carries_on() {
    let (out, err, code) = run("trap 'echo hit &&' USR1; kill -USR1 $$; echo after");
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(out, "after\n");
    assert!(err.contains("parse error"), "stderr={err:?}");
    assert!(err.contains("expected command after"), "stderr={err:?}");
}

/// Loop control raised inside an action propagates through the boundary like
/// any other control the runner returns (measured: `loop-1`, `hit`,
/// `after-loop` — the `break` stops the loop).
#[test]
fn loop_control_raised_inside_an_action_propagates() {
    let (out, err, code) = run(
        r#"trap 'echo hit; break' USR1; for i in 1 2 3; do echo loop-$i; kill -USR1 $$; done; echo after-loop"#,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "loop-1\nhit\nafter-loop\n", "stderr={err:?}");
}

// ---- the block-executor boundaries -------------------------------------------------

/// The plain `run.rs` boundary: a signal flagged by the command before it is
/// the next check.
#[test]
fn the_run_boundary_is_the_first_check() {
    let (out, err, code) = run("trap 'echo hit' USR1; kill -USR1 $$");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hit\n", "stderr={err:?}");
}

/// The `for_run` boundary: the signal is flagged inside the body (the
/// boundary inside the body's statement runs first — §4 — and the loop's own
/// merge line is next in line), so the action prints before the loop's tail.
#[test]
fn the_for_run_boundary_runs_the_pending_action() {
    let (out, err, code) =
        run("trap 'echo hit' USR1; for i in one; do kill -USR1 $$; done; echo tail");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hit\ntail\n", "stderr={err:?}");
}

/// The `case_exec` boundary, same shape through a clause body.
#[test]
fn the_case_exec_boundary_runs_the_pending_action() {
    let (out, err, code) =
        run("trap 'echo hit' USR1; case a in a) kill -USR1 $$;; esac; echo tail");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hit\ntail\n", "stderr={err:?}");
}

/// The `wait` boundary: the flag is set during the assignment's substitution
/// (the handler runs when the shell's `waitid` is interrupted — the resume
/// path, §5's syscall-wake rule — and the assignment has no boundary of its
/// own), the poll times out into its `after` arm, and the round's boundary
/// line runs the action. The action prints **twice**: the arm child inherits
/// the flagged pending mask through its fork (the mask was set before the
/// dispatch) and runs the action at its own boundary, and the parent's round
/// line runs it from the parent's copy (the plan's pins 16/17 substitute
/// shapes measured unstable across this mechanism; the direct-kill rows above
/// are the deterministic boundary pins).
#[test]
fn the_wait_boundary_runs_the_pending_action() {
    let (out, err, code) = run(
        "trap 'echo hit' USR1; signalfd %v PIPE; X=$(kill -USR1 $$; echo); \
         wait readable %v) echo armed;; after 50) echo ready;; done; echo tail",
    );
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(out, "ready\nhit\nhit\ntail\n", "stderr={err:?}");
}

/// A signal arriving during a **blocking** poll is `wait`'s own report, not a
/// trap (plan §5.7: the poll's reporting stays as it is — `sa_flags == 0`
/// means the `poll` answers `EINTR` after the handler flags). bash runs the
/// trap first and reports `128+sig` (measured 138); fdshell flags the bit,
/// reports its own `poll failed` chain, exits 1, and nothing runs — the gap
/// predates task #585 and is not silently fixed here.
#[test]
fn a_signal_during_the_blocking_poll_reports_its_own_chain() {
    let mut child = Command::new(BIN)
        .args([
            "-c",
            "trap 'echo hit' USR1; signalfd %s PIPE; builtin echo ready; \
             wait readable %s) echo fired;; done",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let ready = lines.next().unwrap().unwrap();
    assert_eq!(
        ready, "ready",
        "the registration must print its marker first"
    );
    // Settle first: the signal must land while the shell is blocked in the
    // `poll` (the kernel delivers pending signals at syscall exits — a signal
    // that arrives during userspace time flags the executor's static but never
    // interrupts the `poll`, and the block then waits forever).
    std::thread::sleep(std::time::Duration::from_millis(200));
    sys::signal::kill(Pid::from_raw(child.id() as i32), SIGUSR1).unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = str::from_utf8(&output.stdout).unwrap().to_string();
    let stderr = str::from_utf8(&output.stderr).unwrap().to_string();
    assert!(
        !stdout.contains("hit"),
        "the trap does not run first: {stdout:?}"
    );
    assert!(!stdout.contains("fired"), "no arm ran: {stdout:?}");
    assert!(stderr.contains("poll failed"), "stderr={stderr:?}");
    assert!(stderr.contains("errno 4"), "the EINTR chain: {stderr:?}");
    assert_eq!(output.status.code(), Some(1), "stderr={stderr:?}");
}

// ---- the entry rules (task #586) -------------------------------------------

/// Run `script` in a shell whose **parent** `sh` runs `parent` and then `exec`s
/// the binary, so the shell starts with that disposition already set — the only
/// way to put a signal into the entry-ignored set besides `SIGPIPE`, which Rust's
/// runtime ignores for its own reasons (LESSONS "fdshell's inherited-ignored set
/// is not empty, so POSIX's entry rule is observable here (task #584)").
/// `parent = "true"` is the control: nothing is inherited. Every bash row quoted
/// below was measured with `bash` in the parent's place on this host, 2026-11-16
/// (the suite does not spawn bash, so bash rows stay comments).
fn run_under(parent: &str, script: &str) -> (String, String, i32) {
    let cmd = format!("{parent}; exec \"$0\" -c \"$1\"");
    let output = Command::new("sh")
        .args(["-c", &cmd, BIN, script])
        .stdin(Stdio::null())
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

/// Run `script` and report the **signal** that ended the shell — a shell killed by
/// a default-dispositioned signal never reaches an exit code, so `run()` cannot
/// see it (stdout is what the kill did not take with it).
fn run_to_signal(script: &str) -> (String, Option<i32>, String) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        output.status.signal(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
    )
}

/// POSIX XCU 2.15: a signal ignored on entry to a non-interactive shell cannot be
/// trapped, "although no error need be reported" — fdshell prints nothing, answers
/// 0, and the signal **stays** ignored, so the `kill` does not kill. bash reaches
/// the same status and the same survival, and additionally *lists* the inherited
/// ignore (`trap -- '' SIGINT` before `after`), because in bash that set is empty
/// and the rule never fires; here it fires because of Rust's `SIGPIPE` and, in this
/// row, because the parent put `INT` in it (`the_inherited_ignore_is_refused_silently`
/// is the SIGPIPE row of the same rule).
#[test]
fn an_entry_ignored_condition_is_refused_and_stays_ignored() {
    let (out, err, code) = run_under(
        r#"trap "" INT"#,
        "trap 'echo hit' INT; trap; kill -INT $$; echo after",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "after\n",
        "no list line: the condition was refused (bash prints `trap -- '' SIGINT` here)"
    );
    assert_eq!(err, "", "no error need be reported");
}

/// The reset form is refused the same way, so the ignore survives and the shell is
/// never killed: `trap -` on an entry-ignored condition is a silent no-op at status
/// 0. bash honours its own reset — measured silence at rc 130 (its parent's number
/// for a SIGINT death), the divergence POSIX_COMPATIBILITY documents.
#[test]
fn an_entry_ignored_reset_is_refused_and_stays_ignored() {
    let (out, err, code) = run_under(r#"trap "" INT"#, "trap - INT; kill -INT $$; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "after\n",
        "bash prints nothing at all: it died of the signal"
    );
    assert_eq!(err, "");
}

/// A signal **not** in the inherited set is trapped normally, so the entry rule
/// refuses one condition and does not shut off the builtin: the registration prints
/// and the action runs. bash prints one line more, the inherited ignore of its own.
#[test]
fn a_signal_not_ignored_on_entry_is_trapped_as_usual() {
    let (out, err, code) = run_under(
        r#"trap "" INT"#,
        "trap 'echo hit' USR1; trap; kill -USR1 $$; echo after",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "trap -- 'echo hit' SIGUSR1\nhit\nafter\n",
        "bash prepends `trap -- '' SIGINT` (stderr={err:?})"
    );
}

/// The rule is about the **inherited** set only: with nothing inherited, all three
/// shapes are ordinary registrations and every row is byte-identical to bash's
/// measured answer — the list line and the action for the registration, the default
/// action (a SIGINT death, bash's parent sees 130) for the reset.
#[test]
fn the_entry_rule_needs_the_parent_to_ignore_the_signal() {
    let (out, err, code) = run_under(
        "true",
        "trap 'echo hit' INT; trap; kill -INT $$; echo after",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "trap -- 'echo hit' SIGINT\nhit\nafter\n");

    let (out, signal, err) = run_to_signal("trap - INT; kill -INT $$; echo after");
    assert_eq!(signal, Some(SIGINT), "the default action is back: {out:?}");
    assert_eq!(out, "", "bash prints nothing here either");
    assert_eq!(err, "");

    let (out, err, code) = run_under(
        "true",
        "trap 'echo hit' USR1; trap; kill -USR1 $$; echo after",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "trap -- 'echo hit' SIGUSR1\nhit\nafter\n");
}

// ---- the signalfd overlap (task #586) --------------------------------------

/// The decision, stated in README "Signals and traps": a signal that is both
/// `signalfd`ed and `trap`ped belongs to the **fd**. `sys::signalfd::signalfd`
/// blocks its signals with `sigprocmask(SIG_BLOCK)`, and a blocked signal is never
/// delivered to an installed handler, so the trap action cannot run while the fd is
/// readable. Registration order is irrelevant — the block decides. bash has no
/// `signalfd`, so this is fdshell's own contract, and both orders are pinned.
#[test]
fn a_blocked_signal_goes_to_the_signalfd_not_the_trap() {
    let (out, err, code) = run(
        "signalfd %s USR1; trap 'echo trap-hit' USR1; kill -USR1 $$; \
         wait readable %s) echo arm-fired;; after 300) echo timeout;; done; echo tail",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "arm-fired\ntail\n", "the fd owns the signal");
    assert_eq!(err, "");

    // The same shape with no `signalfd`: nothing blocks USR1, so the handler flags
    // it and the action runs at the next boundary — and the `wait` has no fd
    // variable to resolve, which is its own report (status 1).
    let (out, err, code) = run("trap 'echo trap-hit' USR1; kill -USR1 $$; \
         wait readable %s) echo arm-fired;; after 300) echo timeout;; done; echo tail");
    assert_eq!(
        code, 1,
        "the `wait` names the fd it cannot resolve: {err:?}"
    );
    assert_eq!(out, "trap-hit\n", "unblocked, the action runs");
    assert!(err.contains("s is not set"), "stderr={err:?}");
}

#[test]
fn registering_the_trap_first_changes_nothing_for_a_blocked_signal() {
    let (out, err, code) = run(
        "trap 'echo trap-hit' USR1; signalfd %s USR1; kill -USR1 $$; \
         wait readable %s) echo arm-fired;; after 300) echo timeout;; done; echo tail",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "arm-fired\ntail\n", "the block decides, not the order");
    assert_eq!(err, "");
}

/// No arm reads the fd, so the signal stays pending in it and the action never
/// runs — the shell simply carries on at status 0. The control row is the same
/// script without the `signalfd`.
#[test]
fn a_blocked_signal_runs_no_action_when_no_arm_reads_it() {
    let (out, err, code) = run("trap 'echo hit' USR1; signalfd %s USR1; kill -USR1 $$; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "after\n",
        "the action never runs while the signal is blocked"
    );
    assert_eq!(err, "");

    let (out, err, code) = run("trap 'echo hit' USR1; kill -USR1 $$; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hit\nafter\n", "the control: unblocked, it runs");
}

/// The table keeps its entry even when the fd owns the delivery, so the list form
/// still prints it (and re-inputs it) — registration and delivery are separate
/// mechanisms, and only the delivery is decided by the mask.
#[test]
fn a_blocked_signal_keeps_its_table_entry() {
    let (out, err, code) = run("trap 'echo x' USR1; signalfd %s USR1; trap; echo tail");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "trap -- 'echo x' SIGUSR1\ntail\n");
    assert_eq!(err, "");
}

/// `EXIT` is not a signal, so blocking `USR1` cannot hold the `EXIT` trap: the
/// action runs on the exit path (the same slot `zero_and_exit_are_the_same_slot_at_the_exit_path`
/// and `exit_runs_the_exit_trap_with_the_requested_status` pin).
#[test]
fn the_exit_trap_runs_even_while_a_signal_is_blocked() {
    let (out, err, code) = run("signalfd %s USR1; trap 'echo bye' EXIT; kill -USR1 $$; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\nbye\n");
    assert_eq!(err, "");
}

// ---- what crosses into a forked subshell (task #586) -----------------------

/// Spawn `script` with stdin a **pipe held open** for the whole run, so a
/// backgrounded `read` blocks instead of seeing an immediate EOF (the `deliver`
/// pattern's live-stdin half; here the script delivers the signal itself).
fn run_with_live_stdin(script: &str) -> (String, String, i32) {
    let mut child = Command::new(BIN)
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let output = child.wait_with_output().unwrap();
    drop(stdin);
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// Spawn `script` and report the pid the harness sees, so a row can tell the top
/// shell's own pid from a forked child's (`run()` cannot: `.output()` never learns
/// the pid).
fn run_for_pid(script: &str) -> (u32, String, String, i32) {
    let child = Command::new(BIN)
        .args(["-c", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let output = child.wait_with_output().unwrap();
    (
        pid,
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// POSIX (XCU 2.12) resets *trapped* signals in a child process and bash follows
/// that for its subshells; fdshell's pure-fork children keep both the disposition
/// (kernel inheritance) and the table (the `ShellState` copy-on-write copy), so a
/// trap **does** cross into a forked subshell and the action runs there —
/// `the_wait_boundary_runs_the_pending_action` already pins the same crossing
/// through a `wait` arm. Here the grandchild's `kill -USR1 $PPID` lands on
/// fdshell's forked child, which prints `hit` into the same capture pipe as its own
/// `alive`; the top shell only assembles the capture. bash measures `hit` from
/// itself, `captured=[alive]` (its subshell has no trap), `after`. The control —
/// no trap — is the pure-fork child dying of `USR1` while the parent carries on at
/// rc 0; bash's top shell dies there, rc 138.
#[test]
fn a_trap_crosses_into_a_forked_subshell() {
    let (pid, out, err, code) = run_for_pid(
        "trap 'echo hit' USR1; X=$( sh -c 'kill -USR1 $PPID; echo alive' ); \
         echo \"top=$$ captured=[$X]\"; echo after",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("alive"), "the grandchild's own line: {out:?}");
    assert!(
        out.contains("hit"),
        "the forked child ran the parent's action: {out:?}"
    );
    assert!(
        out.starts_with(&format!("top={pid} captured=[")),
        "the capture is printed by the top shell the harness spawned: {out:?}"
    );

    let (pid, out, err, code) = run_for_pid(
        "X=$( sh -c 'kill -USR1 $PPID; echo alive' ); \
         echo \"top=$$ captured=[$X]\"; echo after",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out,
        format!("top={pid} captured=[alive]\nafter\n"),
        "no trap: the child died and printed nothing (bash's top shell dies here)"
    );
    assert_eq!(err, "");
}

/// Spawn `script` with stdin a pipe, hold it open for `settle_ms` — so the script's
/// own `kill` lands while its read is blocked — then close stdin and collect
/// everything. The close is what ends a read that resumed after its handler (task
/// #581), and the pending action runs at that boundary, so the action's line comes
/// after the EOF rather than before it.
fn run_with_stdin_closed_after(script: &str, settle_ms: u64) -> (Vec<String>, String, i32) {
    let mut child = Command::new(BIN)
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(settle_ms));
    drop(child.stdin.take().unwrap());
    let output = child.wait_with_output().unwrap();
    (
        str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// A backgrounded **builtin** is a pure fork too, so the child runs the parent's
/// action; its `read` answers `EINTR` (no `SA_RESTART` — LESSONS "A real signal
/// handler relies on glibc's `sigaction` to fill the restorer (task #582)"), the
/// handler has run, and the read **resumes** (task #581) — so it ends at the closed
/// stdin and reports nothing, and the action prints at that boundary. bash runs no
/// action there — its subshell reset the trap and the signal killed the child — and
/// prints only `after`, empty stderr, rc 0 (measured 2026-11-17, 3/3, stdin held
/// 400 ms then closed). The `&` keeps a line to itself because
/// a `&` behind a `;` on one line is a parse error here (bash backgrounds the job).
#[test]
fn a_backgrounded_builtin_runs_the_parents_action() {
    let (printed, err, code) = run_with_stdin_closed_after(
        "trap 'echo hit' USR1\nread x &\npid=$!\nkill -USR1 $pid\nwait $pid\necho after",
        400,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        printed,
        ["hit", "after"],
        "the child ran the action, the parent reaped it: {printed:?}"
    );
    assert_eq!(
        err, "",
        "the resumed read reports nothing: bash's job line is its own"
    );

    let (out, err, code) =
        run_with_live_stdin("read x &\npid=$!\nkill -USR1 $pid\nwait $pid\necho after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n", "no trap: the child died of USR1 silently");
    assert_eq!(err, "");
}

// ---- the bash-verified matrix (task #586) ----------------------------------

// The whole feature, end to end, every row measured against bash 5.3.9 first. The
// single-mechanism rows stay where they are (`the_list_form_re_inputs`,
// `status_restore_after_a_signal_trap`, `the_exit_trap_runs_at_most_once_per_shell`,
// `the_ignore_form_survives_the_signal`,
// `a_reset_gives_the_signal_its_default_action_back`,
// `the_reserved_pair_is_rejected_here_not_ignored`,
// `zero_and_exit_are_the_same_slot_at_the_exit_path`,
// `a_signal_glibc_reserves_reports_the_syscall`); what is added here is the
// cross-check that runs registration, delivery, the `$?` rule and the `EXIT` path
// in one script, the `$(trap)`-to-a-variable-`eval` spelling, the `INT`
// ignore/reset rows, and the `ERR` row.

/// Registration, a real `EXIT` path, and the requested status winning (bash: `work`,
/// `bye`, rc 3 — byte for byte the same).
#[test]
fn the_matrix_exit_trap_runs_before_exit_status() {
    let (out, err, code) = run("trap 'echo bye' EXIT; echo work; exit 3");
    assert_eq!(code, 3, "stderr={err:?}");
    assert_eq!(out, "work\nbye\n", "stderr={err:?}");
}

/// `trap ''` is the ignore disposition and `trap -` hands the signal back to the
/// kernel, and the two rows cross-check each other on `INT`: the ignored signal is
/// consumed and the shell survives at 0 (bash identical), while the reset one kills
/// — nothing is printed because the kill takes the pending `echo` with it, and
/// bash's parent sees 130 for the same death.
#[test]
fn the_matrix_ignore_and_reset_with_sigint() {
    let (out, err, code) = run("trap '' INT; kill -INT $$; echo survived");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "survived\n", "bash answers the same");
    assert_eq!(err, "");

    let (out, signal, err) = run_to_signal("trap - INT; kill -INT $$; echo survived");
    assert_eq!(
        signal,
        Some(SIGINT),
        "killed by the signal it gave back: {out:?}"
    );
    assert_eq!(out, "");
    assert_eq!(err, "");
}

/// The list form's re-input contract through a **variable** (`save=$(trap)` then
/// `eval "$save"`), the shape POSIX promises; the reset in the middle is what makes
/// the re-input the thing that restores the action, so the action runs only because
/// the printed line parsed back. bash prints `hit`, `after`, rc 0.
#[test]
fn the_matrix_list_form_round_trips_through_a_variable() {
    let (out, err, code) = run(
        "trap 'echo hit' USR1; save=$(trap); trap - USR1; eval \"$save\"; \
         kill -USR1 $$; echo after",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hit\nafter\n", "bash answers the same");
    assert_eq!(err, "");
}

/// An invalid condition is reported at status 1 and must not abort the shell — the
/// status is parity with bash, the wording is each shell's own (bash:
/// `trap: BADSIG: invalid signal specification`). `the_reserved_pair_is_rejected_here_not_ignored`
/// and `a_signal_glibc_reserves_reports_the_syscall` are the neighbouring decisions.
#[test]
fn the_matrix_bad_condition_reports_at_1_and_keeps_the_shell_alive() {
    let (out, err, code) = run("trap 'echo x' BADSIG; echo rc=$?; echo alive");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("BADSIG"), "stderr={err:?}");
    assert!(
        err.contains("invalid signal specification"),
        "stderr={err:?}"
    );
    assert_eq!(out, "rc=1\nalive\n");
}

/// The `$?` rule across the whole path: the action **sees** the status the shell
/// held when it was invoked (`kill`'s 0), changes it live inside itself (`false` →
/// 1), and the shell sees its own value again afterwards — every line byte-identical
/// to bash.
#[test]
fn the_matrix_status_restore_after_a_signal_trap_end_to_end() {
    let (out, err, code) = run(
        "trap 'echo in-trap-rc=$?; false; echo action-rc=$?' USR1; kill -USR1 $$; \
         echo rc-after=$?; echo tail",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "in-trap-rc=0\naction-rc=1\nrc-after=0\ntail\n",
        "bash answers the same, line for line (stderr={err:?})"
    );
}

/// One script, four mechanisms: register an action, deliver the signal, keep the
/// shell's status as it was, and run the `EXIT` trap at the exit with the requested
/// status 7 — bash's answer is byte for byte this.
#[test]
fn the_matrix_one_script_registration_delivery_status_exit_trap() {
    let (out, err, code) = run(
        "trap 'echo bye' EXIT; trap 'echo hit' USR1; kill -USR1 $$; \
         echo status-after-trap=$?; exit 7",
    );
    assert_eq!(code, 7, "stderr={err:?}");
    assert_eq!(out, "hit\nstatus-after-trap=0\nbye\n", "stderr={err:?}");
}

/// `ERR` is a ksh extension, not POSIX (`DEBUG` too), so fdshell refuses both as an
/// invalid condition — reported at status 1, the shell alive at 0 — where bash
/// registers `trap -- 'echo x' ERR` and runs it. `errexit` itself is task #118's.
#[test]
fn the_err_trap_is_out_of_scope_ksh_not_posix() {
    let (out, err, code) = run("trap 'x' ERR; echo rc=$?; echo alive");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("ERR"), "stderr={err:?}");
    assert!(
        err.contains("invalid signal specification"),
        "stderr={err:?}"
    );
    assert_eq!(
        out, "rc=1\nalive\n",
        "bash registers it and answers rc=0 for the trap"
    );
}
