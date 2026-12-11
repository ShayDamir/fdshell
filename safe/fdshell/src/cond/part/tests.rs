//! Tests for the conditional part runner.

#![allow(clippy::unwrap_used)]

use super::{reconstruct, run_part};
use crate::state::ShellState;
use alloc::vec::Vec;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;
use sys::{Origin, Position, ScriptText, ShortCStr};

fn stext(bytes: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn capture_stdout(f: impl FnOnce()) -> Vec<u8> {
    let (out_r, out_w) = sys::pipe::pipe2(0).unwrap();
    match sys::fork_pidfd::fork_pidfd().unwrap().1 {
        None => {
            out_w.export_to(1).unwrap();
            drop(out_w);
            f();
            sys::exit(0);
        }
        Some(pidfd) => {
            drop(out_w);
            let mut out = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = out_r.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                if let Some(part) = chunk.get(..n) {
                    out.extend_from_slice(part);
                }
            }
            match pidfd.wait_pidfd().unwrap() {
                WaitStatus::Exited(0) => {}
                other => panic!("child failed: {}", other.exit_code()),
            }
            out
        }
    }
}

/// A right part with **zero** leading whitespace starts its subslice at its own
/// start byte, not at the line start: the `part_start = start + lead` sum at
/// lead 0 is exactly the part's start. The `+`→`*` mutant (`start * lead`)
/// collapses the sum to 0, so `run_one` is handed the whole line — the left
/// part's bytes ride along and the captured stdout is no longer the right part's
/// `x` alone (CATCHING_MUTANTS rule 2's direct probe of the computation site,
/// rule 3's zero-lead row, rule 9's exact-stdout pin).
#[test]
fn the_part_start_sum_at_zero_lead_keeps_the_part_at_its_start() {
    let line = b"builtin echo L &&builtin echo x";
    let cell = make_cell();
    // `builtin echo L` = 0..14, ` &&` = 14..17, `builtin echo x` = 17..31.
    // The right part is (17, 31), lead 0: its text is `builtin echo x`.
    let out = capture_stdout(|| {
        run_part(&stext(line), line, 17, 31, &[], &cell, false).unwrap();
    });
    assert_eq!(out, b"x\n");
}

/// A part that **opens with leading whitespace** skips its lead bytes and stays
/// in range: the `part_start = start + lead` sum with start 0 and lead 1 is 1,
/// and the length `i - part_start` is 14. The `+`→`-` mutant underflows at 0 (a
/// debug panic; a release wrap to `usize::MAX` makes the subslice fall out of
/// range) and the `-`→`+` mutant over-reads past the text end; both make the
/// subslice return `None`, `run_part` return `Err`, and the `.unwrap()` fail the
/// run (CATCHING_MUTANTS rule 3's nonzero-lead row, rule 9's exact pin).
#[test]
fn a_leading_whitespace_part_skips_its_lead_and_stays_in_range() {
    let line = b" builtin echo x";
    let cell = make_cell();
    // A first part at index 0 with one leading space: start 0, lead 1, end 15.
    // The part's text is `builtin echo x` (1..15).
    let out = capture_stdout(|| {
        run_part(&stext(line), line, 0, 15, &[], &cell, false).unwrap();
    });
    assert_eq!(out, b"x\n");
}

/// A part with bodies is reconstructed as the command bytes plus a newline
/// plus the bodies (in order), positioned at the part's start.
#[test]
fn reconstruct_appends_newline_and_bodies() {
    let line = b"cat <<A && cat <<B\nbodyA\nA\nbodyB\nB";
    let text = stext(line);
    // Part 1: `cat <<A` (0..8), body `bodyA\nA\n`.
    // The part bytes keep their original trailing whitespace (the space
    // before the `&&`), then a newline, then the body.
    let out = reconstruct(&text, line, 0, 8, &[b"bodyA\nA\n".to_vec()]).unwrap();
    assert_eq!(out.as_bytes().unwrap(), b"cat <<A \nbodyA\nA\n");
    // Part 2: `cat <<B` (11..18), body `bodyB\nB`.
    let out = reconstruct(&text, line, 11, 18, &[b"bodyB\nB".to_vec()]).unwrap();
    assert_eq!(out.as_bytes().unwrap(), b"cat <<B\nbodyB\nB");
}

/// A part with no bodies is not reconstructed (the caller subslices).
#[test]
fn reconstruct_empty_bodies_is_command_only() {
    let line = b"echo hello";
    let text = stext(line);
    let out = reconstruct(&text, line, 0, 10, &[]).unwrap();
    assert_eq!(out.as_bytes().unwrap(), b"echo hello\n");
}
