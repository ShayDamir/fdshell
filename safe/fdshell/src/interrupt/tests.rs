use super::*;
use sys::ShortCStr;
use sys::SyscallError;
use sys::errno;
use sys::pipe::pipe2;
use sys::siginfo::WaitStatus;
use sys::signal::Action;
use sys::signalfd::SIGINT;

use crate::state::TrapDisposition;

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// Fork a child with `ForkCell::fork_pidfd`, let it report one `usize` over a pipe, and return
/// what the parent read — the `trap_exec/tests.rs` recipe this row set follows: the in-process
/// harness runtime of this `no_std` test binary never runs a `sigaction`ed handler, while its
/// forked children do (measured, task #585), so every row that installs a disposition, delivers
/// a signal or runs the executor measures inside the child — which also keeps the
/// process-global disposition and the pending mask row-local. A failed child-side check travels
/// as exit 1 and the parent's reap assertion reports it.
fn child_reports(cell: &ForkCell<ShellState>, report: impl FnOnce() -> usize) -> usize {
    let (rd, wr) = pipe2(0).unwrap();
    let (ret, pidfd_opt) = cell.fork_pidfd().unwrap();
    if ret.as_raw() == 0 {
        let value = report();
        if wr.write_all(&value.to_ne_bytes()).is_err() {
            sys::exit(1);
        }
        sys::exit(0);
    }

    drop(wr);
    let mut buf = [0u8; 8];
    let n = rd.read(&mut buf).unwrap();

    let pidfd = pidfd_opt
        .ok_or(SyscallError::Other {
            errno: errno::EINVAL,
            syscall: "interrupt_child",
        })
        .unwrap();
    match pidfd.wait_pidfd().unwrap() {
        WaitStatus::Exited(0) => {}
        other => panic!("child exited with status {}", other.exit_code()),
    }
    assert_eq!(n, 8, "child reported {n} of 8 bytes");
    usize::from_ne_bytes(buf)
}

/// The table answers for `INT`, and the answer is the decision — bash 5.3.9 on this host
/// (2026-11-25) measures each row: no entry → caret + newline + `$?` 130; `trap '' INT` →
/// silence; `trap 'echo hit' INT` → caret + newline + `hit` + `$?` 130. Every answer is data the
/// test reaches in-process, so the row needs no tty and no filesystem.
#[test]
fn the_table_answers_for_int_and_the_answer_is_the_decision() {
    let cell = make_cell();
    assert_eq!(
        answer(TrapDisposition::Default),
        Decision::Struck,
        "no entry is the default, and bash strikes"
    );
    assert_eq!(
        answer(TrapDisposition::Ignore),
        Decision::Silent,
        "the ignore form is silence"
    );
    assert_eq!(
        answer(TrapDisposition::Action(ShortCStr::from(c"echo hit"))),
        Decision::Struck,
        "an action is a strike, and the action runs"
    );
    // The read through the state, the same three answers: the store is what the session's seam
    // hands to this module as data.
    assert_eq!(decision(&cell), Decision::Struck, "unset: the default");
    {
        let mut state = cell.borrow_mut().unwrap();
        state.set_trap(SIGINT, TrapDisposition::Ignore);
    }
    assert_eq!(decision(&cell), Decision::Silent, "trap '' INT");
    {
        let mut state = cell.borrow_mut().unwrap();
        state.set_trap(
            SIGINT,
            TrapDisposition::Action(ShortCStr::from(c"echo hit")),
        );
    }
    assert_eq!(decision(&cell), Decision::Struck, "trap 'echo hit' INT");
}

/// The bytes the answer owes — one rule for both roads (the Ctrl+`C` byte and the delivered
/// signal). The caret is the shell's echo because the prompt session's raw mode took the
/// kernel's, and the newline is the shell's own byte, rendered as CRLF by `ONLCR` (task #643).
#[test]
fn the_struck_answer_owes_a_caret_and_a_newline() {
    assert_eq!(echo(Decision::Struck), b"^C\n");
    assert_eq!(echo(Decision::Silent), b"", "silence is no byte at all");
}

/// The strike sets the number bash measures — 128+`SIGINT` — and the trap layer leaves it alone:
/// the runner restores the number it was invoked with (the existing rule), so an action's own
/// status never lands in `$?`, and the number is set **after** the action has run (measured on
/// this host 2026-11-25: 130 with a `trap 'echo hit' INT` and 130 without one).
#[test]
fn the_struck_answer_sets_the_number_bash_measures() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.set_trap(
            SIGINT,
            TrapDisposition::Action(ShortCStr::from(c"X=set; false")),
        );
        state.set_last_exit(3);
    }
    let report = child_reports(&cell, || {
        sys::signal::set_action(SIGINT, Action::Record).unwrap();
        let struck = strike(&cell, Decision::Struck).is_ok();
        let state = cell.borrow().unwrap();
        let ran = state
            .strings
            .get(&ShortCStr::from(c"X"))
            .is_some_and(|v| v.value.as_bytes().unwrap() == b"set");
        usize::from(struck && ran && state.last_status.exit_code() == 130)
    });
    assert_eq!(
        report, 1,
        "the action ran and `$?` is the number bash measures"
    );

    // The `Silent` answer leaves `$?` alone: the raise is a no-op the kernel discards, the
    // executor runs nothing, and bash measures the same (2026-11-25).
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.set_trap(SIGINT, TrapDisposition::Ignore);
        state.set_last_exit(4);
    }
    let report = child_reports(&cell, || {
        sys::signal::set_action(SIGINT, Action::Ignore).unwrap();
        let silent = strike(&cell, Decision::Silent).is_ok();
        let untouched = cell.borrow().unwrap().last_status.exit_code() == 4;
        usize::from(silent && untouched)
    });
    assert_eq!(
        report, 1,
        "the silence the table promised, and `$?` untouched"
    );
}

/// The raise goes through the handler: the self-`kill` lands in the pending mask only when the
/// disposition is the handler, and an ignore discards it — the single mechanism the sigaction
/// machinery documents (`sa_flags == 0`, so the handler runs and the executor is the one that
/// acts), and bash measures silence for the ignore row.
#[test]
fn the_raise_goes_through_the_handler() {
    let cell = make_cell();
    let report = child_reports(&cell, || {
        sys::signal::set_action(SIGINT, Action::Record).unwrap();
        sys::signal::kill(sys::env::getpid(), SIGINT).unwrap();
        let flagged = sys::signal::take_pending().unwrap() & (1u64 << (SIGINT - 1)) != 0;
        sys::signal::set_action(SIGINT, Action::Ignore).unwrap();
        sys::signal::kill(sys::env::getpid(), SIGINT).unwrap();
        let discarded = sys::signal::take_pending().unwrap() == 0;
        usize::from(flagged && discarded)
    });
    assert_eq!(
        report, 1,
        "the handler flags a recorded signal, an ignore discards it"
    );
}
