#![allow(clippy::unwrap_used)]

use sys::Origin;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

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
    super::drain(&parent, self_pid(), &mut state).unwrap();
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
    super::drain(&parent, self_pid(), &mut state).unwrap();
    assert!(stored(&state, b"x").is_none());
}

/// With a capture on the command line the capture loop owns the rest of the
/// socket, so the drain keeps its hands off the reports in it (task #153).
/// The dedicated socket is the whole tail: every report the flush sent is
/// committed, in order, whatever the command's capture list holds — the
/// capture stream no longer carries reports at all (task #842).
#[test]
fn the_drain_commits_every_report_on_the_dedicated_socket() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let cell = ForkCell::new(ShellState::new());
    super::arm(&cell).unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.record_report(word(b"x"), word(b"first"));
        state.record_report(word(b"y"), word(b"second"));
    }
    super::flush(&cell, &child).unwrap();

    let mut state = ShellState::new();
    super::drain(&parent, self_pid(), &mut state).unwrap();
    assert_eq!(stored(&state, b"x").unwrap().as_bytes().unwrap(), b"first");
    assert_eq!(stored(&state, b"y").unwrap().as_bytes().unwrap(), b"second");
}

/// A report for a name the parent holds as a string array lands in
/// element 0, not as a scalar store (task #721's `printf -v` shape).
#[test]
fn a_report_for_an_array_name_lands_in_element_zero() {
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
    state.str_arrays.insert(word(b"x"), Default::default());
    super::drain(&parent, self_pid(), &mut state).unwrap();
    let Some(element) = state
        .str_arrays
        .get(&word(b"x"))
        .and_then(|store| store.get(&0))
    else {
        panic!("element 0 carries the report");
    };
    assert_eq!(element.value.as_bytes().unwrap(), b"d");
    assert!(
        stored(&state, b"x").is_none(),
        "no scalar store for an array name"
    );
}

/// A receive failure other than a closed peer (here: the credential's
/// pid is this process, not the one asked for) is reported by `drain`,
/// not mistaken for the child having exited.
#[test]
fn drain_reports_a_receive_error_other_than_a_closed_peer() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let cell = ForkCell::new(ShellState::new());
    super::arm(&cell).unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.record_report(word(b"x"), word(b"d"));
    }
    super::flush(&cell, &child).unwrap();
    let not_us = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(super::drain(&parent, not_us, &mut ShellState::new()).is_err());
}

/// `drain_resumed` reports a receive error the same way: the first
/// message's pid mismatch crosses as an error, not a silent skip.
#[test]
fn drain_resumed_reports_a_receive_error_other_than_a_closed_peer() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let last = word(b"last");
    let mem = sys::memfd::memfd_create().unwrap();
    mem.write_all(last.as_bytes().unwrap()).unwrap();
    child.send_fd(&mem, c"$_").unwrap();
    let not_us = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(super::drain_resumed(&parent, not_us, &mut ShellState::new()).is_err());
}

/// `flush` reports a send failure: with the parent end closed, the send
/// cannot land, and the error crosses instead of being swallowed.
#[test]
fn flush_reports_a_send_failure() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let cell = ForkCell::new(ShellState::new());
    super::arm(&cell).unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.record_report(word(b"x"), word(b"d"));
    }
    drop(parent);
    assert!(super::flush(&cell, &child).is_err());
}

/// A resumed child's reports land the same way: the first message (`$_`)
/// is consumed, then the `:=` tail is drained.
#[test]
fn drain_resumed_consumes_the_first_message_then_drains() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let last = word(b"last");
    let mem = sys::memfd::memfd_create().unwrap();
    mem.write_all(last.as_bytes().unwrap()).unwrap();
    child.send_fd(&mem, c"$_").unwrap();
    let cell = ForkCell::new(ShellState::new());
    super::arm(&cell).unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.record_report(word(b"x"), word(b"d"));
    }
    super::flush(&cell, &child).unwrap();

    let mut state = ShellState::new();
    super::drain_resumed(&parent, self_pid(), &mut state).unwrap();
    assert_eq!(
        stored(&state, b"x").unwrap().as_bytes().unwrap(),
        b"d",
        "the pair the child recorded is the parent's own write"
    );
}
