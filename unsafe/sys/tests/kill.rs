#![cfg_attr(test, allow(clippy::unwrap_used))]

use sys::siginfo::WaitStatus;
use sys::signalfd::{SIGCONT, SIGSTOP, SIGUSR1};

/// `kill` must actually deliver the signal. A child creates a signalfd for
/// SIGUSR1 (blocking it), signals readiness over a pipe, then polls the
/// signalfd and exits 42. The parent waits for readiness, sends SIGUSR1, and
/// checks the child exited 42. A stub `kill` returning `Ok(())` without
/// sending would leave the child polling forever.
#[test]
fn kill_delivers_signal_to_child() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            // child
            drop(rd);
            let fd = sys::signalfd::signalfd(&[SIGUSR1], 0).unwrap();
            wr.write_all(b"r").unwrap();
            let mut pfd = [sys::poll::PollFd::new(fd.as_raw(), sys::poll::POLLIN)];
            let n = sys::poll::poll(&mut pfd, 5000).unwrap();
            let got = n > 0 && pfd.first().unwrap().revents & sys::poll::POLLIN != 0;
            // Exit 42 only if the signal actually arrived; a stub `kill` that
            // never sends would leave the poll empty and the child exits 0.
            sys::exit(if got { 42 } else { 0 });
        }
        Some(pidfd) => {
            // parent
            drop(wr);
            let mut buf = [0u8; 1];
            rd.read(&mut buf).unwrap();
            sys::signal::kill(child_pid, SIGUSR1).unwrap();
            let status = pidfd.wait_pidfd().unwrap();
            assert!(
                matches!(status, WaitStatus::Exited(42)),
                "child must exit 42 after SIGUSR1"
            );
        }
    }
}

/// The `EINTR`-only guard of the `waitid` retry (task #585): a reaped child's
/// pidfd answers a *different* errno (`ECHILD`) on a second wait, and it must
/// propagate, not retry forever. An unconditional retry swallows it and the
/// wait spins.
#[test]
fn second_reap_of_the_same_child_reports_echild() {
    let (_child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            sys::exit(7);
        }
        Some(pidfd) => {
            let first = pidfd.wait_pidfd().unwrap();
            assert!(
                matches!(first, WaitStatus::Exited(7)),
                "first reap must succeed"
            );
            let err = match pidfd.wait_pidfd() {
                Ok(_status) => panic!("the second reap of a reaped child must fail"),
                Err(err) => err,
            };
            assert_eq!(
                err.errno(),
                libc::ECHILD,
                "the guard retries only EINTR, got {err}"
            );
            let _ = _child_pid;
        }
    }
}

/// The `CLD_KILLED` arm: a child killed by `SIGUSR1` (default action: terminate)
/// reports `Signaled`, not the `EINVAL` fallback for unknown `si_code`s. Deleting
/// the arm sends it into that fallback.
#[test]
fn a_signal_killed_child_reports_signaled() {
    let (_child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            // `Pid::from_raw(0)` on the child path, so signal *self*, not pid 0.
            sys::signal::kill(sys::env::getpid(), SIGUSR1).unwrap();
            sys::exit(0);
        }
        Some(pidfd) => {
            let status = pidfd.wait_pidfd().unwrap();
            assert!(
                matches!(status, WaitStatus::Signaled(SIGUSR1)),
                "a child killed by SIGUSR1 must report Signaled(SIGUSR1)"
            );
        }
    }
}

/// The stop-aware `waitid` pair. A child blocks in `pause()`; the parent stops it
/// and probes. The first probe that answers reports `CLD_STOPPED` with the stopping
/// signal as its payload, and it is the **only** probe that can: reading a state
/// change consumes it, so the next probe answers `None`. The bound is the repo's
/// event-bounded shape — the stop lands asynchronously, so the first answer is the
/// event, never a fixed sleep.
#[test]
fn a_stop_is_reported_once_and_the_next_probe_finds_nothing() {
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            // SAFETY: `pause()` takes no arguments and blocks; the parent's SIGSTOP
            // stops this child, and its SIGCONT resumes it out of the call.
            unsafe { libc::pause() };
            sys::exit(0);
        }
        Some(pidfd) => {
            sys::signal::kill(child_pid, SIGSTOP).unwrap();
            let reported = poll_until_answered(&pidfd);
            assert_eq!(
                reported,
                Some(WaitStatus::Stopped(SIGSTOP)),
                "the payload is the stopping signal"
            );
            assert_eq!(
                pidfd.poll_stop_or_exit().unwrap(),
                None,
                "the probe consumed the change it reported"
            );
            sys::signal::kill(child_pid, SIGCONT).unwrap();
            sys::signal::kill(child_pid, sys::signal::SIGKILL).unwrap();
            assert_eq!(
                pidfd.wait_stop_or_exit().unwrap(),
                WaitStatus::Signaled(sys::signal::SIGKILL),
                "the death is the next change, and the continuation is not reported"
            );
        }
    }
}

/// The blocking `waitid(WEXITED + WUNTRACED)` answers an ordinary exit through the
/// shared mapping's `CLD_EXITED` arm (deleting that arm drops it into the `None`
/// fallback, and the wait reports `EINVAL`).
#[test]
fn the_stop_aware_wait_answers_an_exit() {
    let (_child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => sys::exit(7),
        Some(pidfd) => assert_eq!(pidfd.wait_stop_or_exit().unwrap(), WaitStatus::Exited(7)),
    }
}

/// Poll the stop-aware probe until it answers, bounded so a lost report fails the
/// row instead of hanging it.
fn poll_until_answered(pidfd: &sys::LocalFd) -> Option<WaitStatus> {
    for _ in 0..40 {
        if let Some(status) = pidfd.poll_stop_or_exit().unwrap() {
            return Some(status);
        }
        let mut remainder = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: a valid `timespec`; `nanosleep` reads it and writes the remainder.
        unsafe {
            libc::nanosleep(
                &libc::timespec {
                    tv_sec: 0,
                    tv_nsec: 50_000_000,
                },
                &mut remainder,
            )
        };
    }
    None
}

/// `poll_exit` answers `None` while the child lives, reaps it once it has
/// exited, and a second probe answers `ECHILD` (the exit report is consumed
/// by the reap, as with every `waitid`). The live side is deterministic: the
/// child blocks in `pause()` after signalling readiness, so it cannot exit
/// before the first probe.
#[test]
fn poll_exit_answers_none_while_live_then_reaps_the_exit() {
    let (_child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => sys::exit(11),
        Some(pidfd) => {
            assert_eq!(
                poll_exit_until(&pidfd),
                Some(WaitStatus::Exited(11)),
                "the exit is the change"
            );
            let err = match pidfd.poll_exit() {
                Ok(answer) => panic!("a reaped child answers no change, got {answer:?}"),
                Err(err) => err,
            };
            assert_eq!(
                err.errno(),
                libc::ECHILD,
                "the guard retries only EINTR, got {err}"
            );
        }
    }
}

/// `poll_exit` carries the reaped child's CPU times: a child that burns
/// CPU, signals readiness, then exits answers `Some` with non-zero
/// times — passing `NULL` for the rusage out-parameter (the `Some` →
/// `None` mutant) would report zeroes.
#[test]
fn poll_exit_reports_the_reaped_childs_cpu_times() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            drop(rd);
            burn_cpu(BURN_ITERATIONS);
            let _ = wr.write_all(b"r");
            sys::exit(42);
        }
        Some(pidfd) => {
            drop(wr);
            let mut buf = [0u8; 1];
            rd.read(&mut buf).unwrap();
            let mut reaped = None;
            for _ in 0..40 {
                if let Ok(Some((status, times))) = pidfd.poll_exit() {
                    reaped = Some((status, times));
                    break;
                }
                sleep_50ms();
            }
            let (status, times) = reaped.unwrap();
            assert_eq!(status, WaitStatus::Exited(42));
            assert!(
                times.utime + times.stime > 0,
                "the child's burned CPU is in the report: {times:?}"
            );
            let _ = child_pid;
        }
    }
}

/// `poll_exit` is exit-only: a stopped child answers `None`, and the stop
/// report is **not** consumed — the next `poll_stop_or_exit` still reports
/// it. Adding `WUNTRACED` to the poll's flag sum breaks both halves.
#[test]
fn poll_exit_ignores_a_stop_and_leaves_the_report() {
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            // SAFETY: `pause()` takes no arguments and blocks; the parent's
            // SIGSTOP stops this child, and its SIGKILL ends it.
            unsafe { libc::pause() };
            sys::exit(0);
        }
        Some(pidfd) => {
            sys::signal::kill(child_pid, SIGSTOP).unwrap();
            // Probe exit-only first, then stop-aware: the exit-only probe
            // must answer `None` (a stop is not an exit) and must not
            // consume the stop, so `poll_stop_or_exit` still reports it.
            // A `None` from the stop-aware probe means the stop had not
            // landed yet — retry; if the exit-only probe consumed it, the
            // stop never reports and the bound fails the row.
            let mut reported = None;
            for _ in 0..40 {
                assert_eq!(
                    pidfd.poll_exit().unwrap(),
                    None,
                    "a stopped child is still live"
                );
                if let Some(status) = pidfd.poll_stop_or_exit().unwrap() {
                    reported = Some(status);
                    break;
                }
                sleep_50ms();
            }
            assert_eq!(
                reported,
                Some(WaitStatus::Stopped(SIGSTOP)),
                "poll_exit left the stop report for the stop-aware probe"
            );
            sys::signal::kill(child_pid, SIGCONT).unwrap();
            sys::signal::kill(child_pid, sys::signal::SIGKILL).unwrap();
            assert_eq!(
                poll_exit_until(&pidfd),
                Some(WaitStatus::Signaled(sys::signal::SIGKILL)),
                "the kill is the exit the probe reaps"
            );
        }
    }
}

/// Poll `poll_exit` until it answers, bounded so a lost report fails the
/// row instead of hanging it.
fn poll_exit_until(pidfd: &sys::LocalFd) -> Option<WaitStatus> {
    for _ in 0..40 {
        if let Ok(Some((status, _))) = pidfd.poll_exit() {
            return Some(status);
        }
        sleep_50ms();
    }
    None
}

fn sleep_50ms() {
    let mut remainder = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: a valid `timespec`; `nanosleep` reads it and writes the
    // remainder.
    unsafe {
        libc::nanosleep(
            &libc::timespec {
                tv_sec: 0,
                tv_nsec: 50_000_000,
            },
            &mut remainder,
        )
    };
}

/// The stop-aware waits propagate a reaped child's `ECHILD` instead of
/// panicking on it: a second `wait_stop_or_exit` (and the rusage variant)
/// after the reap answers `Err(ECHILD)`.
#[test]
fn the_stop_aware_waits_propagate_a_reaped_childs_echild() {
    let (_child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => sys::exit(7),
        Some(pidfd) => {
            assert_eq!(pidfd.wait_stop_or_exit().unwrap(), WaitStatus::Exited(7));
            assert_eq!(
                pidfd.wait_stop_or_exit().unwrap_err().errno(),
                libc::ECHILD,
                "the second wait propagates the reap"
            );
            // The rusage variant's own `waitid_change` call propagates it too.
            assert_eq!(
                pidfd.wait_stop_or_exit_rusage().unwrap_err().errno(),
                libc::ECHILD,
                "the rusage wait propagates the reap"
            );
        }
    }
}

/// The `WEXITED` half of the poll's flag sum: a child that exits is a state change
/// the probe answers — `Some(Exited)`, in the child's own exit code. Dropping
/// `WEXITED` from the sum (the `+` mutants) answers `None` and the bounded wait for
/// the first answer runs out.
#[test]
fn the_probe_answers_an_exit() {
    let (_child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => sys::exit(9),
        Some(pidfd) => {
            let answered = poll_until_answered(&pidfd);
            assert_eq!(
                answered,
                Some(WaitStatus::Exited(9)),
                "the exit is the change"
            );
        }
    }
}

/// The probe's non-`EINTR` path: a child already reaped answers `ECHILD`, and the
/// guard propagates it instead of retrying forever (the rule the plain reap pins,
/// now for the stop-aware call).
#[test]
fn the_probe_of_a_reaped_child_reports_echild() {
    let (_child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => sys::exit(7),
        Some(pidfd) => {
            assert_eq!(pidfd.wait_stop_or_exit().unwrap(), WaitStatus::Exited(7));
            let err = match pidfd.poll_stop_or_exit() {
                Ok(answer) => panic!("a reaped child answers no change, got {answer:?}"),
                Err(err) => err,
            };
            assert_eq!(
                err.errno(),
                libc::ECHILD,
                "the guard retries only EINTR, got {err}"
            );
        }
    }
}

/// The blocking stop-aware wait that also wants the `rusage` out-parameter: the child
/// burns CPU, says so over a pipe, then blocks; the parent stops it and the wait
/// answers the stop **and** the child's CPU so far — the shape the shell's children
/// accounting needs, because a stopped job is not finished and its times must not be
/// lost when the shell wakes at the stop. The burn helper and its sizing are
/// `tests/getrusage.rs`'s (each test binary is its own, so the helper is copied).
#[test]
fn the_stop_aware_wait_reports_a_stop_with_the_cpu_so_far() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            drop(rd);
            burn_cpu(BURN_ITERATIONS);
            wr.write_all(b"r").unwrap();
            // SAFETY: `pause()` takes no arguments and blocks; the parent's SIGSTOP
            // stops this child, and its SIGCONT resumes it out of the call.
            unsafe { libc::pause() };
            sys::exit(0);
        }
        Some(pidfd) => {
            drop(wr);
            let mut buf = [0u8; 1];
            rd.read(&mut buf).unwrap();
            sys::signal::kill(child_pid, SIGSTOP).unwrap();
            let (status, times) = pidfd.wait_stop_or_exit_rusage().unwrap();
            assert_eq!(
                status,
                WaitStatus::Stopped(SIGSTOP),
                "the stop, with the stopping signal as its payload"
            );
            assert!(
                times.utime + times.stime > 0,
                "the child's burned CPU is in the report: {times:?}"
            );
            sys::signal::kill(child_pid, SIGCONT).unwrap();
            sys::signal::kill(child_pid, sys::signal::SIGKILL).unwrap();
            assert_eq!(
                pidfd.wait_stop_or_exit().unwrap(),
                WaitStatus::Signaled(sys::signal::SIGKILL),
                "the child is reaped as the next change"
            );
        }
    }
}

/// Copied from `tests/getrusage.rs`: the accumulator is fed through `black_box` on
/// every iteration, so the burned time is real in a release build too.
fn burn_cpu(iterations: u64) -> u64 {
    let mut n = 0u64;
    while n < iterations {
        n = core::hint::black_box(n.wrapping_add(1));
    }
    core::hint::black_box(&n);
    n
}

/// The round count `tests/getrusage.rs` sized (≥ 1 µs of reported CPU in release,
/// ≥ 40× margin under full-suite load).
const BURN_ITERATIONS: u64 = 5_000_000;
