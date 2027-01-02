#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use alloc::vec;

use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;
use sys::{Origin, Position, ScriptText, ShortCStr};

use super::Kind;
use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::state::{FdVar, ShellState};
use error_stack::Report;

fn st(b: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(b.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn run_script(
    b: &[u8],
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    crate::script::run_script(&st(b), cell)
}

/// Run `f` in a forked child (the `wait` engine forks arm children, which must
/// not touch the test harness). The child exits a sentinel on a panic.
fn in_child(f: impl FnOnce()) {
    let (_, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok();
            sys::exit(if ok { 0 } else { 100 });
        }
        Some(pidfd) => {
            let status = pidfd.wait_pidfd().unwrap();
            match status {
                WaitStatus::Exited(0) => {}
                other => panic!("test child failed: {}", other.exit_code()),
            }
        }
    }
}

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn insert_rd(cell: &ForkCell<ShellState>, name: &ShortCStr, fd: sys::LocalFd) {
    let mut s = cell.borrow_mut().unwrap();
    s.fds.insert(
        name.clone(),
        FdVar {
            fd,
            trace: sys::Trace::boundary(Origin::Shell),
        },
    );
}

/// Pin the exact event bits each arm kind polls for and treats as "ready".
#[test]
fn events_bits_per_kind() {
    use sys::poll::*;
    assert_eq!(
        super::events(Kind::Readable, false),
        (POLLIN, POLLIN + POLLERR + POLLHUP + POLLNVAL)
    );
    assert_eq!(
        super::events(Kind::Writable, false),
        (POLLOUT, POLLOUT + POLLERR + POLLHUP + POLLNVAL)
    );
    assert_eq!(
        super::events(Kind::Finished, false),
        (POLLRDHUP + POLLHUP, POLLRDHUP + POLLHUP)
    );
    assert_eq!(super::events(Kind::Finished, true), (POLLIN, POLLIN));
}

/// A pending arm joins the poll set on its pidfd and its descriptor leaves
/// it (task #49): `build` yields exactly one entry — the reap entry — and a
/// non-owner (a forked arm child) gets no reap entry at all.
#[test]
fn pending_arm_joins_the_poll_set_and_excludes_its_fd() {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            std::thread::sleep(std::time::Duration::from_millis(200));
            sys::exit(0);
        }
        Some(pidfd) => {
            let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
            let rd_raw = rd.as_raw();
            let pidfd_raw = pidfd.as_raw();
            let (_, parent_end) = sys::net::socketpair_with_passcred().unwrap();
            let (control, _ctrl_wr) = sys::pipe::pipe2(0).unwrap();
            drop(_ctrl_wr);
            let cell = make_cell();
            insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
            {
                let mut s = cell.borrow_mut().unwrap();
                s.pending_arms.push(crate::wait::pending::PendingArm {
                    pidfd,
                    child_pid: pid,
                    parent_end,
                    control,
                    captures: vec![],
                    release: crate::wait::round::ReleaseKey::None,
                    finished: false,
                    raw: Some(rd_raw),
                });
            }
            let block = crate::parse::wait_block::WaitBlock {
                arms: vec![crate::parse::wait_block::WaitArm {
                    pattern: crate::parse::wait_block::WaitPattern::Readable(
                        crate::parse::wait_block::FdRef::Var(ShortCStr::from(c"rd")),
                    ),
                    captures: vec![],
                    body: st(b"true"),
                }],
                redirects: vec![],
            };
            let round = super::build(&block, &cell).unwrap();
            assert_eq!(round.entries.len(), 1);
            assert!(round.entries[0].reap);
            assert_eq!(round.entries[0].raw, pidfd_raw);
            assert_eq!(round.entries[0].events, sys::poll::POLLIN);
            assert_eq!(round.entries[0].ready_mask, sys::poll::POLLIN);
            // A forked child inherits the table but not the ownership: no
            // reap entry, and the excluded descriptor leaves nothing to
            // poll, so the build answers `EmptyPoll`.
            {
                let mut s = cell.borrow_mut().unwrap();
                s.shell_pid = sys::Pid::from_raw(s.shell_pid.as_raw() + 1);
            }
            match super::build(&block, &cell) {
                Err(err) => assert!(matches!(
                    *err.current_context(),
                    crate::error::wait::WaitError::EmptyPoll
                )),
                Ok(_) => panic!("a non-owner must not poll the inherited arm"),
            }
            // Drop the pending arm and reap the helper child.
            let pidfd = cell.borrow_mut().unwrap().pending_arms.pop().unwrap().pidfd;
            let _ = pidfd.wait_pidfd().unwrap();
        }
    }
}

/// The round's deadline is the smallest `after` arm's (the first one does
/// not win by position).
#[test]
fn build_takes_the_smallest_after_deadline() {
    let cell = make_cell();
    let block = crate::parse::wait_block::WaitBlock {
        arms: vec![
            crate::parse::wait_block::WaitArm {
                pattern: crate::parse::wait_block::WaitPattern::After(1000),
                captures: vec![],
                body: st(b"true"),
            },
            crate::parse::wait_block::WaitArm {
                pattern: crate::parse::wait_block::WaitPattern::After(50),
                captures: vec![],
                body: st(b"true"),
            },
        ],
        redirects: vec![],
    };
    assert_eq!(super::build(&block, &cell).unwrap().timeout, 50);
}

/// An empty array resolves to no entries and no `after` arms: `EmptyPoll`.
#[test]
fn build_with_no_resolvable_entries_is_empty_poll() {
    let cell = make_cell();
    {
        let mut s = cell.borrow_mut().unwrap();
        s.arrays.insert(ShortCStr::from(c"arr"), vec![]);
    }
    let block = crate::parse::wait_block::WaitBlock {
        arms: vec![crate::parse::wait_block::WaitArm {
            pattern: crate::parse::wait_block::WaitPattern::Readable(
                crate::parse::wait_block::FdRef::Array(ShortCStr::from(c"arr")),
            ),
            captures: vec![],
            body: st(b"true"),
        }],
        redirects: vec![],
    };
    match super::build(&block, &cell) {
        Err(err) => assert!(matches!(
            *err.current_context(),
            crate::error::wait::WaitError::EmptyPoll
        )),
        Ok(_) => panic!("an empty poll set must error"),
    }
}

/// With no `after` arm the deadline is block-until-ready, not poll-once. A
/// background writer posts data after a delay, so a timeout-0 mutation would
/// poll once, see nothing, and skip the arm (leaving last_status at 0).
#[test]
fn readable_arm_waits_for_late_data() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        let (_, helper_pidfd) = sys::fork_pidfd::fork_pidfd().unwrap();
        match helper_pidfd {
            None => {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let _ = wr.write(b"hi\n");
                sys::exit(0);
            }
            Some(pidfd) => {
                let cell = make_cell();
                insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
                // First round blocks for the late data and dispatches; the
                // second finalizes the arm (task #49).
                run_script(b"wait\n readable %rd) builtin false ;;\n done", &cell).unwrap();
                run_script(b"wait\n readable %rd) builtin false ;;\n done", &cell).unwrap();
                let s = cell.borrow().unwrap();
                assert_eq!(s.last_status.exit_code(), 1);
                let _ = pidfd.wait_pidfd().unwrap();
            }
        }
    });
}
