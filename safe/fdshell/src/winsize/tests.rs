#![allow(clippy::unwrap_used)]

//! The rule table of [`super`], row by row, in-process and with the answer handed
//! over as data — the LESSONS recipe behind the whole module ("Test tty-gated
//! behavior from safe-crate integration tests via `script`"): the syscall runs at
//! one site, and every branch it decides is a parameter here. The rows that need a
//! real terminal (the seed, the handler, the live boundary) are
//! `safe/fdshell/tests/winsize.rs`.

use super::*;
use alloc::string::String;

use crate::options::set;
use sys::SyscallError;
use sys::errno;
use sys::pipe::pipe2;
use sys::siginfo::WaitStatus;
use sys::signalfd::SIGWINCH;

/// The answer a real terminal gives when someone has set a size (bash copies it
/// verbatim, measured).
fn real() -> sys::Winsize {
    sys::Winsize {
        rows: 40,
        cols: 132,
        xpixel: 0,
        ypixel: 0,
    }
}

/// The size a fresh pty answers — measured on this box, and the reason no test may
/// assume a non-zero size (LESSONS: "A pty's termios baseline is host state, so pins
/// are deltas against a snapshot").
fn zero() -> sys::Winsize {
    sys::Winsize::default()
}

/// The `[0 rows, 132 columns]` case: not a size bash would report, and the row that
/// keeps the two conditions of [`chosen`] from being one.
fn half_zero() -> sys::Winsize {
    sys::Winsize {
        rows: 0,
        cols: 132,
        xpixel: 0,
        ypixel: 0,
    }
}

fn column_row(state: &ShellState, name: &ShortCStr) -> Option<String> {
    state
        .strings
        .get(name)
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn exported_row(state: &ShellState, name: &ShortCStr) -> Option<String> {
    state
        .exports
        .get(name)
        .and_then(Option::as_ref)
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

// The rule table, through the pure half.

#[test]
fn a_real_answer_writes_the_pair_to_both_stores() {
    // The store that owns the visible name gets the row, and the export gets it too —
    // the `export` builtin's own shape, so the existing child-env path ships it.
    let mut state = ShellState::new();
    let columns: ShortCStr = c"COLUMNS".into();
    let lines: ShortCStr = c"LINES".into();
    assert!(apply(&mut state, real(), true), "the width changed");
    assert_eq!(column_row(&state, &columns).as_deref(), Some("132"));
    assert_eq!(column_row(&state, &lines).as_deref(), Some("40"));
    assert_eq!(exported_row(&state, &columns).as_deref(), Some("132"));
    assert_eq!(exported_row(&state, &lines).as_deref(), Some("40"));
}

#[test]
fn a_zero_answer_at_the_seed_takes_the_measured_default() {
    // bash 5.3.9 measured on a fresh pty, interactive: `COLUMNS=80`, `LINES=24`.
    let mut state = ShellState::new();
    let columns: ShortCStr = c"COLUMNS".into();
    let lines: ShortCStr = c"LINES".into();
    assert!(
        apply(&mut state, zero(), true),
        "the layout default is a change"
    );
    assert_eq!(column_row(&state, &columns).as_deref(), Some("80"));
    assert_eq!(column_row(&state, &lines).as_deref(), Some("24"));
}

#[test]
fn a_zero_answer_after_a_real_size_keeps_the_previous_numbers() {
    // Measured: `stty rows 0 cols 0` succeeds and the numbers keep the last real ones,
    // so the `0 x 0` fallback is the seed's rule and never a refresh rule.
    let mut state = ShellState::new();
    let columns: ShortCStr = c"COLUMNS".into();
    let lines: ShortCStr = c"LINES".into();
    apply(&mut state, real(), true);
    assert!(!apply(&mut state, zero(), true), "nothing moved");
    assert_eq!(column_row(&state, &columns).as_deref(), Some("132"));
    assert_eq!(column_row(&state, &lines).as_deref(), Some("40"));
}

#[test]
fn a_half_zero_answer_is_not_a_real_size() {
    // Rows and columns are one answer, not two: a half-zero size is the fresh-pty case,
    // so the interactive seed still reports the measured default.
    let mut state = ShellState::new();
    let columns: ShortCStr = c"COLUMNS".into();
    let lines: ShortCStr = c"LINES".into();
    assert!(apply(&mut state, half_zero(), true));
    assert_eq!(column_row(&state, &columns).as_deref(), Some("80"));
    assert_eq!(column_row(&state, &lines).as_deref(), Some("24"));
}

#[test]
fn a_non_interactive_seed_reports_nothing() {
    // Measured: non-interactive bash on the same pty leaves both names unset — there is
    // no layout default to write.
    let mut state = ShellState::new();
    let columns: ShortCStr = c"COLUMNS".into();
    let lines: ShortCStr = c"LINES".into();
    assert!(!apply(&mut state, zero(), false));
    assert_eq!(column_row(&state, &columns), None);
    assert_eq!(exported_row(&state, &columns), None);
    assert_eq!(column_row(&state, &lines), None);
}

#[test]
fn a_real_answer_updates_a_non_interactive_shell_too() {
    // The option is on for non-interactive bash on this box (measured), and so is the
    // post-command check: a real answer is copied verbatim in either mode.
    let mut state = ShellState::new();
    let columns: ShortCStr = c"COLUMNS".into();
    assert!(apply(&mut state, real(), false));
    assert_eq!(column_row(&state, &columns).as_deref(), Some("132"));
}

#[test]
fn an_answer_that_matches_the_cache_leaves_a_user_assignment_alone() {
    // One owner per fact: the cache owns "what the syscall answered", the store owns
    // "what `$COLUMNS` answers". A boundary that saw no change writes nothing, so a
    // user's `COLUMNS=40` survives it (bash's rule, measured).
    let mut state = ShellState::new();
    let columns: ShortCStr = c"COLUMNS".into();
    apply(&mut state, real(), true);
    state.set_var(columns.clone(), ImportedStr::shell(ShortCStr::from(c"40")));
    assert!(!apply(&mut state, real(), true), "no change, no write");
    assert_eq!(column_row(&state, &columns).as_deref(), Some("40"));
}

#[test]
fn a_height_only_change_writes_both_names_and_reports_no_repaint() {
    // The repaint signal is the **layout width**: a height that moved rewrites the pair
    // and says nothing about a repaint.
    let mut state = ShellState::new();
    let columns: ShortCStr = c"COLUMNS".into();
    let lines: ShortCStr = c"LINES".into();
    apply(&mut state, real(), true);
    let taller = sys::Winsize {
        rows: 30,
        cols: 132,
        xpixel: 0,
        ypixel: 0,
    };
    assert!(!apply(&mut state, taller, true), "the width stayed put");
    assert_eq!(column_row(&state, &columns).as_deref(), Some("132"));
    assert_eq!(column_row(&state, &lines).as_deref(), Some("30"));
}

// The boundary's two gates, pinnable without a terminal.

#[test]
fn the_option_gate_stops_the_refresh() {
    // Measured both ways: `shopt -u checkwinsize` before the change stops it, and
    // re-enabling the option afterwards does not apply what passed while it was off.
    let cell = cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options = set(state.options, CHECKWINSIZE, false);
    }
    assert!(!check(&cell, true), "the gate is closed");
    let state = cell.borrow().unwrap();
    assert_eq!(
        column_row(&state, &c"COLUMNS".into()),
        None,
        "a closed gate writes nothing"
    );
}

#[test]
fn a_flagged_boundary_warrants_a_repaint() {
    // The option is on, so the boundary acts: a SIGWINCH is enough to redraw, whatever
    // the terminal answers (the seed's default, a real size, or no answer at all).
    let cell = cell();
    assert!(check(&cell, true));
}

#[test]
fn the_sigwinch_bit_of_the_mask_is_the_flag() {
    // The bit `sys::signal`'s handler sets for SIGWINCH, and nothing else's.
    let sigwinch = 1u64 << (sys::signalfd::SIGWINCH - 1);
    assert!(was_flagged(sigwinch));
    assert!(!was_flagged(0));
    assert!(!was_flagged(1u64 << (sys::signalfd::SIGUSR1 - 1)));
    assert!(!was_flagged(1u64 << (sys::signalfd::SIGCHLD - 1)));
}

// The registration itself, in a forked child — the `child_reports` pattern LESSONS: "A real signal handler relies on glibc's `sigaction` to fill the restorer" owns: the disposition is process-global, so install, deliver and report all run in the child, which reports the folded checks over a pipe and asserts the recorded flag, never the `kill` call's result. The other rows of this module register through `sys::signal::set_action` themselves (see `trap_exec/tests.rs`), so none of them ever runs [`install_handler`]; this row does.

/// Fork a child, let it report one `usize` over a pipe, and return what the parent read
/// (the `trap_exec/tests.rs` pattern, kept row-local). The pipe is built before the fork
/// and the child allocates only what the checked path needs, well under the 128 MB cap.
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

    // Parent: drop the write end, so the read returns 0 if the child dies before writing
    // anything instead of blocking forever.
    drop(wr);
    let mut buf = [0u8; 8];
    let n = rd.read(&mut buf).unwrap();

    let pidfd = pidfd_opt
        .ok_or(SyscallError::Other {
            errno: errno::EINVAL,
            syscall: "winsize_child",
        })
        .unwrap();
    match pidfd.wait_pidfd().unwrap() {
        WaitStatus::Exited(0) => {}
        other => {
            // The child's report failed (a panic it swallowed, a failed check, or a write
            // error): the parent's panic reports the status; the bytes read are meaningless
            // then.
            panic!("child exited with status {}", other.exit_code());
        }
    }
    assert_eq!(n, 8, "child reported {n} of 8 bytes");
    usize::from_ne_bytes(buf)
}

/// The row the retired registry entry asked for: [`install_handler`]'s **own** registration
/// is what flags SIGWINCH. The child installs, self-`kill`s across a syscall boundary, and
/// reports the folded pair — the flag arrived, and the boundary `check` on `checkwinsize`'s
/// default acts on the flag alone. Under the emptied-body mutant no registration happens,
/// SIGWINCH keeps this box's measured `Ign` default, the mask stays 0 and the row fails.
#[test]
fn the_installed_registration_flags_the_signal() {
    let cell = cell();
    let report = child_reports(&cell, || {
        install_handler();
        let _ = sys::signal::kill(sys::env::getpid(), SIGWINCH);
        // One syscall boundary makes the delivery definite (task #582's rule).
        let _ = sys::env::getpid();
        let mask = sys::signal::take_pending().unwrap();
        let flagged = was_flagged(mask);
        usize::from(flagged && check(&cell, flagged))
    });
    assert_eq!(
        report, 1,
        "the flag came from the registration, and the boundary acts on it"
    );
}
