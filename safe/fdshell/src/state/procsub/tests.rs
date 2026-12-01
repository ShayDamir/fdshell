#![allow(clippy::unwrap_used)]

use crate::state::ShellState;

/// Is `fd` open in this process? A `dup` is the cheapest probe: it fails only on
/// a closed descriptor, and the copy the probe creates drops (closes) at the end
/// of the statement.
fn is_open(fd: i32) -> bool {
    sys::dup::dup_cloexec(fd).is_ok()
}

// A kept end lives as long as the command that used the path, and the drain at
// the command's boundary closes it (task #19 — the rule that makes bash's
// `x=<(echo hi); cat "$x"` fail the same way).
#[test]
fn a_kept_end_lives_until_the_drain() {
    let mut state = ShellState::new();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let rd_raw = rd.as_raw();
    let wr_raw = wr.as_raw();
    state.procsub.keep(rd);
    drop(wr);
    assert!(is_open(rd_raw), "the kept end is open while it is held");
    assert!(!is_open(wr_raw), "the other end closed with its owner");
    state.procsub.drain();
    assert!(!is_open(rd_raw), "the drain closes it");
}

// Every kept end closes, not just the last: the state owns one entry per
// substitution the shell performed.
#[test]
fn the_drain_closes_every_kept_end() {
    let mut state = ShellState::new();
    let (a_rd, a_wr) = sys::pipe::pipe2(0).unwrap();
    let (b_rd, b_wr) = sys::pipe::pipe2(0).unwrap();
    let (a_raw, b_raw) = (a_rd.as_raw(), b_rd.as_raw());
    state.procsub.keep(a_rd);
    state.procsub.keep(b_rd);
    drop((a_wr, b_wr));
    assert!(is_open(a_raw) && is_open(b_raw), "both kept ends are open");
    state.procsub.drain();
    assert!(!is_open(a_raw) && !is_open(b_raw), "the drain closes both");
}
