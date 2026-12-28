#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use crate::state::ShellState;

/// Is `fd` open in this process? A `dup` is the cheapest probe: it fails only on
/// a closed descriptor, and the copy the probe creates drops (closes) at the end
/// of the statement.
fn is_open(fd: i32) -> bool {
    sys::dup::dup_cloexec(fd).is_ok()
}

/// A pidfd for a child that exits immediately — the dummy a kept-end row
/// pairs with, so its reaping (or not) is irrelevant to what it pins.
fn dummy_pidfd() -> sys::LocalFd {
    match sys::fork_pidfd::fork_pidfd().unwrap() {
        (_, None) => sys::exit(0),
        (_, Some(pidfd)) => pidfd,
    }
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
    state.procsub.keep(rd, dummy_pidfd());
    drop(wr);
    assert!(is_open(rd_raw), "the kept end is open while it is held");
    assert!(!is_open(wr_raw), "the other end closed with its owner");
    let _ = state.procsub.drain();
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
    state.procsub.keep(a_rd, dummy_pidfd());
    state.procsub.keep(b_rd, dummy_pidfd());
    drop((a_wr, b_wr));
    assert!(is_open(a_raw) && is_open(b_raw), "both kept ends are open");
    let _ = state.procsub.drain();
    assert!(!is_open(a_raw) && !is_open(b_raw), "the drain closes both");
}

// A body that has exited is reaped by the drain: the child's byte over the
// pipe synchronises the parent past the fork, and the drain loop then
// collects the exit (bounded, so a lost reap fails the row). Afterwards a
// second wait on a cloned pidfd answers `ECHILD` — the reap consumed it.
#[test]
fn an_exited_body_is_reaped_by_the_drain() {
    let mut state = ShellState::new();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    let pidfd = match pidfd_opt {
        None => {
            drop(rd);
            let _ = wr.write_all(b"r");
            sys::exit(7);
        }
        Some(pidfd) => pidfd,
    };
    let probe = pidfd.try_clone().unwrap();
    drop(wr);
    let mut buf = [0u8; 1];
    rd.read(&mut buf).unwrap();
    state.procsub.keep(rd, pidfd);
    let mut reaped = Vec::new();
    for _ in 0..40 {
        reaped = state.procsub.drain();
        if !reaped.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(reaped.len(), 1, "the drain reaped the exited body");
    assert!(state.procsub.bodies.is_empty(), "the reaped pidfd drops");
    assert_eq!(
        probe.wait_pidfd().unwrap_err().errno(),
        sys::errno::ECHILD,
        "the reap consumed the exit"
    );
    let _ = child_pid;
}

// A still-running body survives the drain: its pidfd is retained (unlike the
// kept ends), so a later drain, after the body exits, is the one that reaps
// it. The child writes its readiness byte, then blocks reading a pipe whose
// write end the parent holds open, until the parent kills it.
#[test]
fn a_live_body_survives_the_drain_until_it_exits() {
    let mut state = ShellState::new();
    let (ready_rd, ready_wr) = sys::pipe::pipe2(0).unwrap();
    let (block_rd, block_wr) = sys::pipe::pipe2(0).unwrap();
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    let pidfd = match pidfd_opt {
        None => {
            drop(ready_rd);
            drop(block_wr);
            let _ = ready_wr.write_all(b"r");
            let mut buf = [0u8; 1];
            let _ = block_rd.read(&mut buf);
            sys::exit(0);
        }
        Some(pidfd) => pidfd,
    };
    drop(ready_wr);
    let mut buf = [0u8; 1];
    ready_rd.read(&mut buf).unwrap();
    let pidfd_raw = pidfd.as_raw();
    state.procsub.keep(ready_rd, pidfd);
    assert!(state.procsub.drain().is_empty(), "nothing to reap yet");
    assert_eq!(state.procsub.bodies.len(), 1, "the live pidfd is retained");
    assert!(is_open(pidfd_raw), "the retained pidfd is still open");
    sys::signal::kill(child_pid, sys::signal::SIGKILL).unwrap();
    let mut reaped = Vec::new();
    for _ in 0..40 {
        reaped = state.procsub.reap_bodies();
        if !reaped.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(reaped.len(), 1, "the kill is reaped at a later boundary");
    assert!(state.procsub.bodies.is_empty(), "the reaped pidfd drops");
}

// A body already reaped elsewhere answers `ECHILD` on the sweep: the pidfd
// drops (it must not be retained, or every later sweep would re-probe a
// corpse) and no times are reported for it.
#[test]
fn an_already_reaped_body_drops_on_echild() {
    let mut state = ShellState::new();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    let pidfd = match pidfd_opt {
        None => sys::exit(3),
        Some(pidfd) => pidfd,
    };
    assert_eq!(
        pidfd.wait_pidfd().unwrap(),
        sys::siginfo::WaitStatus::Exited(3)
    );
    state.procsub.keep(rd, pidfd);
    drop(wr);
    assert!(state.procsub.drain().is_empty(), "already reaped");
    assert!(state.procsub.bodies.is_empty(), "ECHILD drops the pidfd");
    assert!(
        state.procsub.drain().is_empty(),
        "a second drain is a no-op"
    );
    let _ = child_pid;
}

// Any error other than `ECHILD` retains the entry: a pipe fd kept as a
// "pidfd" answers `EBADF` on the poll, and the sweep must keep it for the
// next boundary rather than drop it.
#[test]
fn a_non_echild_error_retains_the_entry() {
    let mut state = ShellState::new();
    let (kept, _kept_wr) = sys::pipe::pipe2(0).unwrap();
    let (fake_pidfd, _fake_wr) = sys::pipe::pipe2(0).unwrap();
    state.procsub.keep(kept, fake_pidfd);
    assert!(state.procsub.reap_bodies().is_empty(), "nothing reaped");
    assert_eq!(state.procsub.bodies.len(), 1, "the entry is retained");
}

// `reap_procsub_bodies` reaps an exited body and accrues its CPU times:
// the child burns CPU, signals readiness, then exits, and the sweep
// collects it (bounded polling, as with every asynchronous reap).
#[test]
fn reap_procsub_bodies_reaps_and_accrues() {
    let mut state = ShellState::new();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    let pidfd = match pidfd_opt {
        None => {
            drop(rd);
            burn_cpu(5_000_000);
            let _ = wr.write_all(b"r");
            sys::exit(42);
        }
        Some(pidfd) => pidfd,
    };
    drop(wr);
    let mut buf = [0u8; 1];
    rd.read(&mut buf).unwrap();
    state.procsub.keep(rd, pidfd);
    for _ in 0..40 {
        state.reap_procsub_bodies();
        if state.procsub.bodies.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(state.procsub.bodies.is_empty(), "the exited body is reaped");
    assert!(
        state.child_utime + state.child_stime > 0,
        "its CPU times accrue: utime={} stime={}",
        state.child_utime,
        state.child_stime
    );
    let _ = child_pid;
}

// The in-shell gate: a forked child inherits a copy of the pidfd list, but
// its bodies are not its children, so `reap_procsub_bodies` must do
// nothing when `shell_pid` is not this process. The child is reaped
// externally first, so the sweep's poll answers `ECHILD` deterministically
// — with the gate on it drops the entry, with it off it stays.
#[test]
fn reap_procsub_bodies_only_runs_in_the_shell() {
    let mut state = ShellState::new();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    let pidfd = match pidfd_opt {
        None => sys::exit(3),
        Some(pidfd) => pidfd,
    };
    assert_eq!(
        pidfd.wait_pidfd().unwrap(),
        sys::siginfo::WaitStatus::Exited(3)
    );
    state.procsub.keep(rd, pidfd);
    drop(wr);
    state.shell_pid = sys::Pid::from_raw(state.shell_pid.as_raw() + 1);
    state.reap_procsub_bodies();
    assert_eq!(
        state.procsub.bodies.len(),
        1,
        "the gate leaves the list alone"
    );
    // With the gate on, the same sweep drops the `ECHILD` entry.
    state.shell_pid = sys::Pid::from_raw(state.shell_pid.as_raw() - 1);
    state.reap_procsub_bodies();
    assert!(
        state.procsub.bodies.is_empty(),
        "in the shell, `ECHILD` drops it"
    );
    let _ = child_pid;
}

fn burn_cpu(iterations: u64) -> u64 {
    let mut n = 0u64;
    while n < iterations {
        n = core::hint::black_box(n.wrapping_add(1));
    }
    core::hint::black_box(&n);
    n
}
