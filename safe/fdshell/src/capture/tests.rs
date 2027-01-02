#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use alloc::vec;

use super::commit::CapturedValue;
use super::{Capture, CapturedFd, do_captures, do_captures_with_grace};
use crate::error::capture::CaptureError;
use crate::state::{FdArrayEntry, FdVar, ShellState};
use sys::ShortCStr;
use sys::net::socketpair;

fn short_cstr(s: &'static [u8]) -> ShortCStr {
    ShortCStr::from_vec(s.to_vec()).unwrap()
}

fn pos() -> sys::Position {
    sys::Position::new(1, 1)
}

fn self_pid() -> sys::Pid {
    sys::Pid::from_raw(std::process::id() as i32)
}

fn fd_count() -> usize {
    std::fs::read_dir("/proc/self/fd").unwrap().count()
}

fn now_us() -> u64 {
    sys::clock::monotonic_us().unwrap()
}

/// Fork a descendant that inherits a clone of the sender end, sleeps, then
/// sends one `openat2` fd. Returns the parent's pidfd for reaping; the
/// child branch never returns (`sys::exit`, sentinel 100 on panic).
fn spawn_late_sender(shell_sock: &sys::LocalFd) -> Option<sys::LocalFd> {
    let (_, pidfd_opt) = sys::fork_pidfd::fork_pidfd().expect("fork_pidfd");
    match pidfd_opt {
        None => {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let (a, b) = socketpair().expect("socketpair");
                shell_sock.send_fd(&a, c"openat2").expect("send_fd");
                drop(a);
                drop(b);
            }))
            .is_ok();
            sys::exit(if ok { 0 } else { 100 });
        }
        Some(pidfd) => Some(pidfd),
    }
}

fn send_one(shell: &sys::LocalFd, tag: &core::ffi::CStr) {
    let (a, b) = socketpair().expect("socketpair");
    a.verify().expect("verify a");
    b.verify().expect("verify b");
    shell.send_fd(&a, tag).expect("send_fd");
    drop(a);
    drop(b);
}

#[test]
fn test_captures_exists() {
    // Create a shell socket to send through and receive from
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    shell_b.verify().expect("verify shell_b");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    // Send an fd so recv_fd succeeds and reaches the Exists check.
    let (test_a, test_b) = socketpair().expect("socketpair");
    test_a.verify().expect("verify test_a");
    test_b.verify().expect("verify test_b");
    shell_sock.send_fd(&test_a, c"openat2").expect("send_fd");
    drop(test_a);
    drop(test_b);

    let mut state = ShellState::new();
    state.fds.insert(
        short_cstr(b"OUT"),
        FdVar {
            fd: receiver.try_clone().expect("clone"),
            trace: sys::Trace::boundary(sys::Origin::Shell),
        },
    );

    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];

    let result = do_captures(receiver, self_pid(), captures, &mut state);
    match result {
        Err(e) if matches!(*e.current_context(), CaptureError::Exists) => {}
        _other => panic!("expected Exists"),
    }
}

#[test]
fn test_captures_success() {
    // Create a shell socket to send through and receive from
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    shell_b.verify().expect("verify shell_b");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    let (test_a, test_b) = socketpair().expect("socketpair");
    test_a.verify().expect("verify test_a");
    test_b.verify().expect("verify test_b");

    shell_sock.send_fd(&test_a, c"openat2").expect("send_fd");
    drop(test_a);
    drop(test_b);

    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];

    let result = do_captures(receiver, self_pid(), captures, &mut ShellState::new());
    assert!(result.is_ok());
    let captured = result.unwrap();
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].var.as_bytes().expect("as_bytes"), b"OUT");
    assert!(matches!(captured[0].value, CapturedValue::Fd(_)));
}

#[test]
fn test_captures_incomplete_zero() {
    // Socket closes before any fd is sent — expect Incomplete { expected: 1, received: 0 }
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    shell_b.verify().expect("verify shell_b");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    drop(shell_a);

    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];

    let result = do_captures(receiver, self_pid(), captures, &mut ShellState::new());
    match result {
        Err(e)
            if matches!(
                *e.current_context(),
                CaptureError::Incomplete {
                    expected: 1,
                    received: 0
                }
            ) => {}
        _other => panic!("expected Incomplete {{ expected: 1, received: 0 }}"),
    }
}

#[test]
fn test_captures_incomplete_partial() {
    // 2 captures, only 1 fd sent — expect Incomplete { expected: 2, received: 1 }
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    shell_b.verify().expect("verify shell_b");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    // Send first fd with matching tag
    send_one(&shell_sock, c"tag1");

    // Second sender — export then drop to close the socket (no second fd)
    let (test2_a, test2_b) = socketpair().expect("socketpair");
    test2_a.verify().expect("verify test2_a");
    test2_b.verify().expect("verify test2_b");
    test2_a.export().expect("export test2_a");
    drop(test2_a);
    drop(test2_b);

    let captures = vec![
        Capture {
            var: short_cstr(b"OUT1"),
            tag: Some(short_cstr(b"tag1")),
            force: false,
            cap: None,
            set_at: pos(),
        },
        Capture {
            var: short_cstr(b"OUT2"),
            tag: Some(short_cstr(b"tag2")),
            force: false,
            cap: None,
            set_at: pos(),
        },
    ];

    let result = do_captures(receiver, self_pid(), captures, &mut ShellState::new());
    match result {
        Err(e)
            if matches!(
                *e.current_context(),
                CaptureError::Incomplete {
                    expected: 2,
                    received: 1
                }
            ) => {}
        _other => panic!("expected Incomplete {{ expected: 2, received: 1 }}"),
    }
}

#[test]
fn test_bounded_capture_collects_up_to_cap() {
    // cap 2, 3 fds sent: 2 collected, the third closed.
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    shell_b.verify().expect("verify shell_b");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    for _ in 0..3 {
        send_one(&shell_sock, c"conn");
    }
    drop(shell_sock);

    let before = fd_count();
    let captures = vec![Capture {
        var: short_cstr(b"arr"),
        tag: Some(short_cstr(b"conn")),
        force: false,
        cap: Some(2),
        set_at: pos(),
    }];
    let captured = do_captures(receiver, self_pid(), captures, &mut ShellState::new())
        .expect("bounded capture");
    assert_eq!(captured.len(), 1);
    match &captured[0].value {
        CapturedValue::Array(entries) => assert_eq!(entries.len(), 2),
        _other => panic!("expected Array value"),
    }
    // Two fds are open in `captured`, the receiver socket is closed: net +1.
    assert_eq!(fd_count(), before + 1);
}

#[test]
fn test_bounded_capture_fewer_than_cap_is_ok() {
    // cap 3, 1 fd sent: succeeds with one entry.
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    send_one(&shell_sock, c"conn");
    drop(shell_sock);

    let captures = vec![Capture {
        var: short_cstr(b"arr"),
        tag: Some(short_cstr(b"conn")),
        force: false,
        cap: Some(3),
        set_at: pos(),
    }];
    let captured = do_captures(receiver, self_pid(), captures, &mut ShellState::new())
        .expect("bounded capture under cap");
    match &captured[0].value {
        CapturedValue::Array(entries) => assert_eq!(entries.len(), 1),
        _other => panic!("expected Array value"),
    }
}

#[test]
fn test_bounded_capture_respects_existing_array_length() {
    // existing array of 1, cap 3: at most 2 more collected.
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    for _ in 0..3 {
        send_one(&shell_sock, c"conn");
    }
    drop(shell_sock);

    let mut state = ShellState::new();
    let (seed_a, seed_b) = socketpair().expect("socketpair");
    seed_a.verify().expect("verify seed_a");
    seed_b.verify().expect("verify seed_b");
    state.arrays.insert(
        short_cstr(b"arr"),
        vec![FdArrayEntry {
            fd: seed_b,
            source: short_cstr(b"seed"),
            trace: sys::Trace::boundary(sys::Origin::Shell),
        }],
    );
    drop(seed_a);

    let captures = vec![Capture {
        var: short_cstr(b"arr"),
        tag: Some(short_cstr(b"conn")),
        force: false,
        cap: Some(3),
        set_at: pos(),
    }];
    let captured = do_captures(receiver, self_pid(), captures, &mut state)
        .expect("bounded capture with existing array");
    match &captured[0].value {
        CapturedValue::Array(entries) => assert_eq!(entries.len(), 2),
        _other => panic!("expected Array value"),
    }
}

#[test]
fn test_bounded_capture_full_array_closes_all() {
    // existing array already at cap: every received fd is closed.
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    for _ in 0..2 {
        send_one(&shell_sock, c"conn");
    }
    drop(shell_sock);

    let mut state = ShellState::new();
    let (s1a, s1b) = socketpair().expect("socketpair");
    let (s2a, s2b) = socketpair().expect("socketpair");
    state.arrays.insert(
        short_cstr(b"arr"),
        vec![
            FdArrayEntry {
                fd: s1b,
                source: short_cstr(b"s1"),
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
            FdArrayEntry {
                fd: s2b,
                source: short_cstr(b"s2"),
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        ],
    );
    drop(s1a);
    drop(s2a);

    let before = fd_count();
    let captures = vec![Capture {
        var: short_cstr(b"arr"),
        tag: Some(short_cstr(b"conn")),
        force: false,
        cap: Some(2),
        set_at: pos(),
    }];
    let captured =
        do_captures(receiver, self_pid(), captures, &mut state).expect("full bounded capture");
    match &captured[0].value {
        CapturedValue::Array(entries) => assert!(entries.is_empty()),
        _other => panic!("expected Array value"),
    }
    // Receiver closed; the two buffered fds were never taken into the process: net -1.
    assert_eq!(fd_count(), before - 1);
}

#[test]
fn test_bounded_capture_scalar_conflict_is_exists() {
    // Target is a scalar fd var and force is off — Exists.
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    shell_b.verify().expect("verify shell_b");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    drop(shell_a);

    let mut state = ShellState::new();
    state.fds.insert(
        short_cstr(b"arr"),
        FdVar {
            fd: receiver.try_clone().expect("clone"),
            trace: sys::Trace::boundary(sys::Origin::Shell),
        },
    );

    let captures = vec![Capture {
        var: short_cstr(b"arr"),
        tag: None,
        force: false,
        cap: Some(2),
        set_at: pos(),
    }];
    let result = do_captures(receiver, self_pid(), captures, &mut state);
    match result {
        Err(e) if matches!(*e.current_context(), CaptureError::Exists) => {}
        _other => panic!("expected Exists"),
    }
}

#[test]
fn test_bounded_capture_untagged_accepts_any_tag() {
    // `%>%arr[N]` (no tag) captures the first fd of any tag.
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    send_one(&shell_sock, c"whatever");
    drop(shell_sock);

    let captures = vec![Capture {
        var: short_cstr(b"arr"),
        tag: None,
        force: false,
        cap: Some(1),
        set_at: pos(),
    }];
    let captured = do_captures(receiver, self_pid(), captures, &mut ShellState::new())
        .expect("untagged bounded capture");
    let entries = match &captured[0].value {
        CapturedValue::Array(entries) => entries,
        _other => panic!("expected Array value"),
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].source.as_bytes().expect("as_bytes"), b"whatever");
}

#[test]
fn test_commit_captured_array() {
    // Array values commit into `arrays`, displacing a scalar of the same name.
    let (a1, b1) = socketpair().expect("socketpair");
    a1.verify().expect("verify a1");
    b1.verify().expect("verify b1");
    let (a2, b2) = socketpair().expect("socketpair");
    a2.verify().expect("verify a2");
    b2.verify().expect("verify b2");
    let (sa, sb) = socketpair().expect("socketpair");
    sa.verify().expect("verify sa");
    sb.verify().expect("verify sb");

    let mut state = ShellState::new();
    state.fds.insert(
        short_cstr(b"arr"),
        FdVar {
            fd: sa,
            trace: sys::Trace::boundary(sys::Origin::Shell),
        },
    );

    let captured = vec![CapturedFd {
        var: short_cstr(b"arr"),
        value: CapturedValue::Array(vec![
            FdArrayEntry {
                fd: b1,
                source: short_cstr(b"t1"),
                trace: sys::Trace::boundary(sys::Origin::Captured(short_cstr(b"t1"))),
            },
            FdArrayEntry {
                fd: b2,
                source: short_cstr(b"t2"),
                trace: sys::Trace::boundary(sys::Origin::Captured(short_cstr(b"t2"))),
            },
        ]),
    }];
    state.commit_captured(captured).unwrap();

    assert!(!state.fds.contains_key(&short_cstr(b"arr")));
    let arr = state
        .arrays
        .get(&short_cstr(b"arr"))
        .expect("array committed");
    assert_eq!(arr.len(), 2);
    drop(a1);
    drop(a2);
    drop(sb);
}

#[test]
fn test_tag_mismatch_is_not_captured() {
    // Slot expects tag "openat2"; an fd tagged "mkdirat" must not land in it.
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    send_one(&shell_sock, c"mkdirat");
    drop(shell_sock);

    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: Some(1),
        set_at: pos(),
    }];
    let captured = do_captures(receiver, self_pid(), captures, &mut ShellState::new())
        .expect("tag mismatch leaves slot empty but satisfied");
    match &captured[0].value {
        CapturedValue::Array(entries) => assert!(entries.is_empty()),
        _other => panic!("expected Array value"),
    }
}

#[test]
fn test_multi_slot_full_slot_does_not_steal_matching_tag() {
    // Slot A (tag "a", cap 1) fills; a second "a" fd must go to the
    // untagged slot B, not be absorbed by the full slot A.
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    shell_b.verify().expect("verify shell_b");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);

    send_one(&shell_sock, c"a");
    send_one(&shell_sock, c"a");
    drop(shell_sock);

    let captures = vec![
        Capture {
            var: short_cstr(b"arr_a"),
            tag: Some(short_cstr(b"a")),
            force: false,
            cap: Some(1),
            set_at: pos(),
        },
        Capture {
            var: short_cstr(b"arr_b"),
            tag: None,
            force: false,
            cap: Some(1),
            set_at: pos(),
        },
    ];
    let captured = do_captures(receiver, self_pid(), captures, &mut ShellState::new())
        .expect("multi-slot capture");
    assert_eq!(captured.len(), 2);
    let count = |c: &CapturedFd| match &c.value {
        CapturedValue::Array(entries) => entries.len(),
        _other => panic!("expected Array value"),
    };
    assert_eq!(count(&captured[0]), 1);
    assert_eq!(count(&captured[1]), 1);
}

// `:=` reports no longer share the capture stream (task #842): the rows
// that pinned the sharing live in `state/report/tests.rs`, on the dedicated
// socketpair.

/// The loop ends when the slots fill, not at the peer's close: with the
/// sender still open, `do_captures` returns once the capture has landed.
#[test]
fn captures_return_without_the_peers_close() {
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);
    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);
    send_one(&shell_sock, c"openat2");
    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];
    let captured = do_captures(receiver, self_pid(), captures, &mut ShellState::new())
        .expect("the capture lands while the sender is still open");
    assert_eq!(captured.len(), 1);
    drop(shell_sock);
}

/// A receive failure other than a closed peer (here: the credential's pid
/// is this process, not the one asked for) is a `ReceiveFailed` error,
/// not a quiet end of the stream.
#[test]
fn a_receive_error_other_than_a_closed_peer_is_reported() {
    // The passcred end is the first: the receiver is `sender`, the shell
    // side is a clone of the second end.
    let (receiver, sender) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let shell_sock = sender.try_clone().expect("clone sender");
    drop(sender);
    send_one(&shell_sock, c"openat2");
    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];
    let not_us = sys::Pid::from_raw(self_pid().as_raw() + 1);
    let result = do_captures(receiver, not_us, captures, &mut ShellState::new());
    match result {
        Err(e) if matches!(*e.current_context(), CaptureError::ReceiveFailed) => {}
        Err(e) => panic!("expected ReceiveFailed, got {e:?}"),
        Ok(_) => panic!("expected ReceiveFailed, got a capture"),
    }
    drop(shell_sock);
}

/// A descendant that outlives the direct child and sends after the
/// parent's first `recv_fd` still lands: the grace poll waits for it
/// instead of draining on `WouldBlock` and reporting `Incomplete`.
#[test]
fn a_late_send_from_a_living_holder_lands_within_the_grace() {
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);
    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);
    let pidfd = spawn_late_sender(&shell_sock);
    drop(shell_sock);
    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];
    let captured = do_captures_with_grace(
        receiver,
        self_pid(),
        captures,
        &mut ShellState::new(),
        5_000_000,
    )
    .expect("the late send lands");
    assert_eq!(captured.len(), 1);
    match pidfd.expect("parent pidfd").wait_pidfd().unwrap() {
        sys::siginfo::WaitStatus::Exited(0) => {}
        other => panic!("late sender failed: {}", other.exit_code()),
    }
}

/// A holder that stays open but never sends costs one short grace, then
/// the capture is `Incomplete` — not a stall on the production grace.
#[test]
fn a_lingering_holder_costs_only_the_grace_then_incomplete() {
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);
    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);
    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];
    let start = now_us();
    let result = do_captures_with_grace(
        receiver,
        self_pid(),
        captures,
        &mut ShellState::new(),
        20_000,
    );
    let elapsed = now_us() - start;
    match result {
        Err(e)
            if matches!(
                *e.current_context(),
                CaptureError::Incomplete {
                    expected: 1,
                    received: 0
                }
            ) => {}
        _other => panic!("expected Incomplete {{ expected: 1, received: 0 }}"),
    }
    assert!(elapsed >= 15_000, "the grace was waited, elapsed {elapsed}");
    assert!(
        elapsed < 100_000,
        "no production-grace stall, elapsed {elapsed}"
    );
    drop(shell_sock);
}

/// Every holder closed is `Closed`, not `WouldBlock`: no grace is paid.
#[test]
fn a_closed_peer_returns_without_waiting_the_grace() {
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);
    // No export: `export()` leaks its dup (ExportedFd has no Drop), so
    // dropping the only sender end is what makes the peer closed here.
    drop(shell_a);
    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];
    let start = now_us();
    let result = do_captures_with_grace(
        receiver,
        self_pid(),
        captures,
        &mut ShellState::new(),
        5_000_000,
    );
    assert!(
        now_us() - start < 1_000_000,
        "Closed must not wait the grace"
    );
    match result {
        Err(e)
            if matches!(
                *e.current_context(),
                CaptureError::Incomplete {
                    expected: 1,
                    received: 0
                }
            ) => {}
        _other => panic!("expected Incomplete {{ expected: 1, received: 0 }}"),
    }
}

/// Bounded under-cap with a live holder: grace expiry feeds the
/// `satisfied()` path with what arrived, not `Incomplete`.
#[test]
fn a_bounded_under_cap_capture_with_a_live_holder_keeps_what_arrived() {
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);
    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);
    send_one(&shell_sock, c"conn");
    let captures = vec![Capture {
        var: short_cstr(b"arr"),
        tag: Some(short_cstr(b"conn")),
        force: false,
        cap: Some(3),
        set_at: pos(),
    }];
    let start = now_us();
    let captured = do_captures_with_grace(
        receiver,
        self_pid(),
        captures,
        &mut ShellState::new(),
        20_000,
    )
    .expect("bounded capture under cap");
    assert!(now_us() - start >= 15_000, "the grace was waited");
    match &captured[0].value {
        CapturedValue::Array(entries) => assert_eq!(entries.len(), 1),
        _other => panic!("expected Array value"),
    }
    drop(shell_sock);
}

fn send_ready(shell: &sys::LocalFd) {
    shell.send_ready().expect("send_ready");
}

/// A `ready` queued in the kernel before `do_captures` runs (no fork,
/// no wait) is tolerated: the fd capture that follows still lands.
/// This is the race-freedom pin for the readiness convention.
#[test]
fn ready_queued_before_capture_is_tolerated() {
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);
    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);
    send_ready(&shell_sock);
    send_one(&shell_sock, c"openat2");
    drop(shell_sock);
    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];
    let captured = do_captures(receiver, self_pid(), captures, &mut ShellState::new())
        .expect("ready before the fd does not fail the capture");
    assert_eq!(captured.len(), 1);
}

/// Only a `ready`, no fd: capture is `Incomplete`, not `ReceiveFailed`.
#[test]
fn ready_only_is_incomplete_not_receive_failed() {
    let (shell_a, shell_b) = socketpair().expect("socketpair");
    shell_a.verify().expect("verify shell_a");
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);
    shell_a.export().expect("export shell_a");
    let shell_sock = shell_a.try_clone().expect("clone shell");
    drop(shell_a);
    send_ready(&shell_sock);
    let captures = vec![Capture {
        var: short_cstr(b"OUT"),
        tag: Some(short_cstr(b"openat2")),
        force: false,
        cap: None,
        set_at: pos(),
    }];
    let result = do_captures_with_grace(
        receiver,
        self_pid(),
        captures,
        &mut ShellState::new(),
        20_000,
    );
    match result {
        Err(e)
            if matches!(
                *e.current_context(),
                CaptureError::Incomplete {
                    expected: 1,
                    received: 0
                }
            ) => {}
        _other => panic!("expected Incomplete {{ expected: 1, received: 0 }}"),
    }
    drop(shell_sock);
}
