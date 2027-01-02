#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use alloc::vec;

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::state::{FdVar, ShellState};
use crate::task::Task;
use error_stack::Report;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;
use sys::{Origin, Position, ScriptText, ShortCStr};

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
/// not touch the test harness). The child exits 0 on success or a sentinel on a
/// panic; the parent waits and re-panics if the child fails.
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

/// Dispatch on `b`, then run `after`-only rounds until every dispatched
/// arm has finalized (task #49): an arm child outlives the round that
/// fired it, so `$?` and the keep/release decision land only after a
/// later poll. The finalizing rounds poll only the reap entries, so a
/// short `after` in `b` cannot re-dispatch before the child exits.
fn dispatch_then_finalize(b: &[u8], cell: &ForkCell<ShellState>) {
    run_script(b, cell).unwrap();
    for _ in 0..20 {
        run_script(b"wait\n after 1000) builtin true ;;\n done", cell).unwrap();
        if cell.borrow().unwrap().pending_arms.is_empty() {
            return;
        }
    }
}

#[test]
fn readable_pipe_arm_releases_on_nonzero_exit() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        dispatch_then_finalize(b"wait\n readable %rd) builtin false ;;\n done", &cell);
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 1);
        assert!(!s.fds.contains_key(&ShortCStr::from(c"rd")));
    });
}

#[test]
fn writable_pipe_arm_fires() {
    in_child(|| {
        let (_rd, wr) = sys::pipe::pipe2(0).unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"wr"), wr);
        dispatch_then_finalize(b"wait\n writable %wr) builtin false ;;\n done", &cell);
        assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 1);
    });
}

#[test]
fn failing_redirect_after_done_fails_the_round_and_continues() {
    let cell = make_cell();
    run_script(
        b"wait\n readable %rd) builtin true ;;\ndone > /nope/x\nbuiltin test $? -eq 1",
        &cell,
    )
    .unwrap();
    assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 0);
}

#[test]
fn readable_pipe_arm_keeps_on_zero_exit() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        dispatch_then_finalize(b"wait\n readable %rd) builtin true ;;\n done", &cell);
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 0);
        assert!(s.fds.contains_key(&ShortCStr::from(c"rd")));
    });
}

#[test]
fn readable_arm_bounded_capture_appends() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        dispatch_then_finalize(
            b"wait\n readable %rd %rd>%ready[4])\n send_fd rd %? ;;\n done",
            &cell,
        );
        let s = cell.borrow().unwrap();
        assert!(s.fds.contains_key(&ShortCStr::from(c"rd")));
        assert_eq!(s.arrays.get(&ShortCStr::from(c"ready")).unwrap().len(), 1);
    });
}

#[test]
fn after_arm_fires_when_nothing_ready() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        // `wr` stays open: %rd is neither ready nor at EOF, so poll times out.
        // The `after` arm's exit becomes ` $? `; the readable arm never runs.
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        dispatch_then_finalize(
            b"wait\n readable %rd) builtin true ;;\n after 5) builtin false ;;\n done",
            &cell,
        );
        drop(wr);
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 1);
        assert!(s.fds.contains_key(&ShortCStr::from(c"rd")));
    });
}

#[test]
fn ready_fd_arm_suppresses_after() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap(); // %rd ready
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        dispatch_then_finalize(
            b"wait\n readable %rd) builtin false ;;\n after 5) builtin true ;;\n done",
            &cell,
        );
        let s = cell.borrow().unwrap();
        // The ready readable arm fires (exit 1); the `after` arm must not run.
        assert_eq!(s.last_status.exit_code(), 1);
    });
}

#[test]
fn unready_fd_arm_does_not_fire() {
    in_child(|| {
        let (a_rd, a_wr) = sys::pipe::pipe2(0).unwrap();
        a_wr.write(b"hi\n").unwrap(); // %a ready
        let (b_rd, b_wr) = sys::pipe::pipe2(0).unwrap();
        // %b stays unready: `b_wr` open, no data.
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"a"), a_rd);
        insert_rd(&cell, &ShortCStr::from(c"b"), b_rd);
        dispatch_then_finalize(
            b"wait\n readable %a) builtin true ;;\n readable %b) builtin false ;;\n done",
            &cell,
        );
        drop(b_wr);
        let s = cell.borrow().unwrap();
        // Only the ready arm (%a) fires; the unready arm (%b) is skipped, so
        // `$?` is the ready arm's 0, not the unready arm's 1.
        assert_eq!(s.last_status.exit_code(), 0);
    });
}

#[test]
fn readable_array_wildcard_fires() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap(); // the array's fd is ready
        let cell = make_cell();
        {
            let mut s = cell.borrow_mut().unwrap();
            s.append_array_entry(
                &ShortCStr::from(c"arr"),
                rd,
                &ShortCStr::from(c"rd"),
                sys::Trace::boundary(Origin::Shell),
            )
            .unwrap();
        }
        // `%arr[]` resolves the whole array; a wrong `[]` strip would look up a
        // nonexistent array name and fail to build the poll set.
        dispatch_then_finalize(b"wait\n readable %arr[]) builtin false ;;\n done", &cell);
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 1);
    });
}

#[test]
fn finished_fd_releases_unconditionally() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        drop(wr);
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"conn"), rd);
        dispatch_then_finalize(b"wait\n finished %conn) builtin false ;;\n done", &cell);
        let s = cell.borrow().unwrap();
        // `finished` releases even though the arm exited 0... here it exits 1,
        // but a finished arm always releases.
        assert!(!s.fds.contains_key(&ShortCStr::from(c"conn")));
    });
}

#[test]
fn finished_task_preloads_status_and_reaps() {
    in_child(|| {
        let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
        let pidfd = match pidfd_opt {
            Some(p) => p,
            None => {
                sys::exit(42);
            }
        };
        let cell = make_cell();
        {
            let mut s = cell.borrow_mut().unwrap();
            s.jobs.insert_named(
                c"job".into(),
                Task {
                    pidfd,
                    capture_fd: None,
                    report_fd: None,
                    child_pid,
                    captures: vec![],
                    cmd: ShortCStr::from(c""),
                    launch_seq: 0,
                },
            );
        }
        // First round: fire-time reap preloads `$?` and the arm runs. The
        // second round finalizes the arm child — an `after` block, since the
        // fire-time reap already removed `%&job` from the table.
        run_script(
            b"wait\n finished %&job) builtin test $? -eq 42 ;;\n done",
            &cell,
        )
        .unwrap();
        run_script(b"wait\n after 1000) builtin true ;;\n done", &cell).unwrap();
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 0);
        assert!(!s.jobs.contains_named(&ShortCStr::from(c"job")));
    });
}

/// A `finished` arm releases its fd even when the arm exits 0: the
/// `finished` flag, not the status, decides the release.
#[test]
fn finished_fd_releases_on_a_clean_exit() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        drop(wr);
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"conn"), rd);
        dispatch_then_finalize(b"wait\n finished %conn) builtin true ;;\n done", &cell);
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 0);
        assert!(!s.fds.contains_key(&ShortCStr::from(c"conn")));
    });
}

/// A `finished` arm sees the nameless `&` jobs too (task #351): the anon
/// entry fires the arm with `$?` preloaded from the reaped child, the arm
/// reaps the job (the deque empties — the record pin, per LESSONS "A
/// background-job pin must pin the **job record**, never the output"), and
/// `%rd` — unready (its write end stays open) — stays set: an anon fire
/// releases no fd.
#[test]
fn finished_arm_fires_on_a_nameless_job_and_reaps_it() {
    in_child(|| {
        let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
        let pidfd = match pidfd_opt {
            Some(p) => p,
            None => {
                sys::exit(42);
            }
        };
        let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
        let cell = make_cell();
        {
            let mut s = cell.borrow_mut().unwrap();
            s.jobs.push_anon(Task {
                pidfd,
                capture_fd: None,
                report_fd: None,
                child_pid,
                captures: vec![],
                cmd: ShortCStr::from(c""),
                launch_seq: 0,
            });
        }
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        // Only the anon entry can fire: %rd never becomes ready.
        dispatch_then_finalize(
            b"wait\n finished %rd) builtin test $? -eq 42 ;;\n done",
            &cell,
        );
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 0);
        assert_eq!(s.jobs.anon_len(), 0);
        assert!(s.fds.contains_key(&ShortCStr::from(c"rd")));
    });
}

/// Two `finished` arms over the same nameless job: only the first dispatches
/// (its reap removes the job; a second dispatch would hit `reap_anon`'s
/// miss), so the second arm's `builtin false` never runs.
#[test]
fn finished_arms_on_one_anon_job_dispatch_only_the_first() {
    in_child(|| {
        let (child_pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
        let pidfd = match pidfd_opt {
            Some(p) => p,
            None => {
                sys::exit(42);
            }
        };
        let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
        let cell = make_cell();
        {
            let mut s = cell.borrow_mut().unwrap();
            s.jobs.push_anon(Task {
                pidfd,
                capture_fd: None,
                report_fd: None,
                child_pid,
                captures: vec![],
                cmd: ShortCStr::from(c""),
                launch_seq: 0,
            });
        }
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        dispatch_then_finalize(
            b"wait\n finished %rd) builtin true ;;\n finished %rd) builtin false ;;\n done",
            &cell,
        );
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 0);
        assert_eq!(s.jobs.anon_len(), 0);
    });
}

/// A live arm child keeps its descriptor out of the poll set (task #49):
/// round 2's `after` arm answers while round 1's arm is still running, and
/// round 3 finalizes it. `$?` stays 0 through the dispatching and
/// `after`-answering rounds — only finalization reports the arm.
#[test]
fn live_arm_excludes_its_fd_and_after_fires_while_it_runs() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        let block = b"wait\n readable %rd) sleep 0.4 ;;\n after 50) builtin true ;;\n done";
        run_script(block, &cell).unwrap();
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 0);
        assert_eq!(s.pending_arms.len(), 1);
        assert!(s.fds.contains_key(&ShortCStr::from(c"rd")));
        drop(s);
        // %rd is excluded and the reap entry is not ready: `after` fires
        // (and registers its own pending arm, raw `None`).
        run_script(block, &cell).unwrap();
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 0);
        assert_eq!(s.pending_arms.len(), 2);
        drop(s);
        // A no-`after` round blocks on the reap entries; each round
        // finalizes the entries ready in that poll, so loop until both
        // arms (exit 0, kept) have finalized.
        for _ in 0..10 {
            if cell.borrow().unwrap().pending_arms.is_empty() {
                break;
            }
            run_script(b"wait\n readable %rd) sleep 0.4 ;;\n done", &cell).unwrap();
        }
        let s = cell.borrow().unwrap();
        assert_eq!(s.last_status.exit_code(), 0);
        assert!(s.pending_arms.is_empty());
        assert!(s.fds.contains_key(&ShortCStr::from(c"rd")));
    });
}

/// A round with only pending reap entries blocks until the arm exits
/// (task #49): with no `after` arm the timeout is the arm's pidfd, not a
/// poll-once.
#[test]
fn pending_only_round_blocks_for_the_arm() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        let block = b"wait\n readable %rd) sleep 0.2 ;;\n done";
        run_script(block, &cell).unwrap();
        assert_eq!(cell.borrow().unwrap().pending_arms.len(), 1);
        run_script(block, &cell).unwrap();
        let s = cell.borrow().unwrap();
        assert!(s.pending_arms.is_empty());
        assert!(s.fds.contains_key(&ShortCStr::from(c"rd")));
    });
}

fn var(cell: &ForkCell<ShellState>, name: &str) -> Option<sys::ShortCStr> {
    let key = ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap();
    cell.borrow()
        .unwrap()
        .strings
        .get::<ShortCStr>(&key)
        .map(|s| s.value.clone())
}

/// Run an `after`-only round until every pending arm has finalized.
fn finalize_pending_arms(cell: &ForkCell<ShellState>) {
    for _ in 0..20 {
        run_script(b"wait\n after 1000) builtin true ;;\n done", cell).unwrap();
        if cell.borrow().unwrap().pending_arms.is_empty() {
            return;
        }
    }
    panic!("pending arms did not finalize");
}

#[test]
fn break_in_an_arm_exits_the_enclosing_loop() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        let result = run_script(
            b"i=0; while [ $i -lt 5 ]; do i=$((i+1)); wait\n readable %rd) break ;;\n done; done",
            &cell,
        )
        .unwrap();
        assert_eq!(result, None);
        let s = cell.borrow().unwrap();
        // Dispatch round (i=1) + finalizing round (i=2): the break takes
        // effect only when the arm finalizes, not when it is dispatched.
        assert_eq!(
            var(&cell, "i").as_ref().map(|v| v.as_bytes().unwrap()),
            Some(b"2".as_slice())
        );
        assert!(s.pending_arms.is_empty());
        assert!(s.fds.contains_key(&ShortCStr::from(c"rd")));
    });
}

#[test]
fn continue_in_an_arm_advances_the_enclosing_loop() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        run_script(
            b"i=0; while [ $i -lt 5 ]; do i=$((i+1)); wait\n readable %rd) continue ;;\n done; done",
            &cell,
        )
        .unwrap();
        finalize_pending_arms(&cell);
        assert_eq!(
            var(&cell, "i").as_ref().map(|v| v.as_bytes().unwrap()),
            Some(b"5".as_slice())
        );
        assert!(cell.borrow().unwrap().pending_arms.is_empty());
    });
}

#[test]
fn break_finalized_outside_a_loop_is_dropped() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        let result = run_script(
            b"i=0; while [ $i -lt 1 ]; do i=$((i+1)); wait\n readable %rd) break ;;\n done; done\n\
             wait\n after 1000) builtin true ;;\n done\n\
             builtin true",
            &cell,
        )
        .unwrap();
        assert_eq!(result, None);
        assert_eq!(
            var(&cell, "i").as_ref().map(|v| v.as_bytes().unwrap()),
            Some(b"1".as_slice())
        );
        let s = cell.borrow().unwrap();
        assert!(s.pending_arms.is_empty());
        assert!(s.fds.contains_key(&ShortCStr::from(c"rd")));
    });
}

#[test]
fn break_2_in_an_arm_exits_both_enclosing_loops() {
    in_child(|| {
        let (rd, wr) = sys::pipe::pipe2(0).unwrap();
        wr.write(b"hi\n").unwrap();
        let cell = make_cell();
        insert_rd(&cell, &ShortCStr::from(c"rd"), rd);
        run_script(
            b"i=0; j=0; while [ $i -lt 5 ]; do i=$((i+1)); while [ $j -lt 5 ]; do j=$((j+1)); wait\n readable %rd) break 2 ;;\n done; done; done",
            &cell,
        )
        .unwrap();
        assert_eq!(
            var(&cell, "i").as_ref().map(|v| v.as_bytes().unwrap()),
            Some(b"1".as_slice())
        );
        assert_eq!(
            var(&cell, "j").as_ref().map(|v| v.as_bytes().unwrap()),
            Some(b"2".as_slice())
        );
        assert!(cell.borrow().unwrap().pending_arms.is_empty());
    });
}

#[test]
fn wait_block_requires_done() {
    let cell = make_cell();
    let e = run_script(b"wait\n readable %rd) builtin true ;;", &cell).unwrap_err();
    assert!(matches!(*e.current_context(), CmdError::Parse));
}

#[test]
fn wait_block_empty_errors() {
    let cell = make_cell();
    let e = run_script(b"wait\ndone", &cell).unwrap_err();
    assert!(matches!(*e.current_context(), CmdError::Parse));
}

#[test]
fn wait_unknown_pattern_errors() {
    let cell = make_cell();
    let e = run_script(b"wait\n sleeping %rd) builtin true ;;\n done", &cell).unwrap_err();
    assert!(matches!(*e.current_context(), CmdError::Parse));
}
