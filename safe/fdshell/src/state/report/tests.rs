#![allow(clippy::unwrap_used)]

use sys::Origin;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::capture::Capture;
use crate::state::ShellState;

fn word(bytes: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(bytes.to_vec()).unwrap()
}

fn self_pid() -> sys::Pid {
    sys::Pid::from_raw(std::process::id() as i32)
}

fn stored<'s>(state: &'s ShellState, name: &[u8]) -> Option<&'s ShortCStr> {
    state.strings.get(&word(name)).map(|row| &row.value)
}

fn capture() -> Capture {
    Capture {
        var: word(b"OUT"),
        tag: Some(word(b"openat2")),
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }
}

/// The recorder is the arm's memory of what it wrote: armed, it keeps the pair;
/// unarmed, the write stays with the process that made it.
#[test]
fn an_armed_recorder_keeps_every_write() {
    let mut state = ShellState::new();
    state.arm_report();
    state.record_report(word(b"x"), word(b"d"));
    state.record_report(word(b"y"), word(b""));
    let writes = state.take_report();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes.first().unwrap().0.as_bytes().unwrap(), b"x");
    assert_eq!(writes.first().unwrap().1.as_bytes().unwrap(), b"d");
    assert_eq!(writes.get(1).unwrap().0.as_bytes().unwrap(), b"y");
    // Taking it disarms: the arm writes nothing more.
    state.record_report(word(b"z"), word(b"e"));
    assert!(state.take_report().is_empty());
}

#[test]
fn an_unarmed_recorder_records_nothing() {
    let mut state = ShellState::new();
    state.record_report(word(b"x"), word(b"d"));
    assert!(state.take_report().is_empty());
}

/// The whole channel, one process: the recorder in the child's copy of the state,
/// the socket in between, the parent's `set_var` at the far end — with the shell
/// boundary the parent-side arm would have written.
#[test]
fn a_reported_write_lands_in_the_parent_state() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let cell = ForkCell::new(ShellState::new());

    super::arm(&cell).unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.record_report(word(b"x"), word(b"second"));
    }
    super::flush(&cell, &child).unwrap();

    let mut state = ShellState::new();
    super::drain(&parent, self_pid(), &[], &mut state).unwrap();
    assert_eq!(stored(&state, b"x").unwrap().as_bytes().unwrap(), b"second");
    let row = state.strings.get(&word(b"x")).unwrap();
    assert!(matches!(row.trace.origin, Origin::Shell));
}

/// A write the recorder never saw (unarmed, or taken already) sends nothing, and
/// the drain ends at EOF without touching the state.
#[test]
fn an_unarmed_expansion_reports_nothing() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let cell = ForkCell::new(ShellState::new());
    super::flush(&cell, &child).unwrap();

    let mut state = ShellState::new();
    super::drain(&parent, self_pid(), &[], &mut state).unwrap();
    assert!(stored(&state, b"x").is_none());
}

/// With a capture on the command line the capture loop owns the rest of the
/// socket, so the drain keeps its hands off the reports in it (task #153).
#[test]
fn the_drain_leaves_the_stream_to_the_capture_loop() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let cell = ForkCell::new(ShellState::new());
    super::arm(&cell).unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.record_report(word(b"x"), word(b"d"));
    }
    super::flush(&cell, &child).unwrap();

    let mut state = ShellState::new();
    super::drain(&parent, self_pid(), &[capture()], &mut state).unwrap();
    assert!(stored(&state, b"x").is_none());
}

/// A message the capture loop has received: ours is committed, a slot's tag is
/// handed back.
#[test]
fn consume_commits_our_tag_and_hands_back_a_slot_tag() {
    let (sender, receiver) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let cell = ForkCell::new(ShellState::new());
    super::arm(&cell).unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.record_report(word(b"x"), word(b"d"));
    }
    super::flush(&cell, &sender).unwrap();

    let mut state = ShellState::new();
    let mut buf = [0u8; sys::shellfd::TAG_MAX];
    let (fd, tag) = receiver.recv_fd(&mut buf, self_pid()).unwrap();
    assert!(super::consume(&fd, tag.to_bytes(), &mut state).unwrap());
    assert_eq!(
        stored(&state, b"x").unwrap().as_bytes().unwrap(),
        b"d",
        "the pair the child recorded is the parent's own write"
    );

    sender
        .send_fd(&sender.try_clone().unwrap(), c"openat2")
        .unwrap();
    let (fd, tag) = receiver.recv_fd(&mut buf, self_pid()).unwrap();
    assert!(!super::consume(&fd, tag.to_bytes(), &mut state).unwrap());
}
