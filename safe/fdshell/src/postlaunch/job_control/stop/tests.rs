#![allow(clippy::unwrap_used)]

use alloc::vec;
use sys::ShortCStr;

use crate::mask::MaskBit;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::state::ShellState;
use sys::{Origin, Position, ScriptText};

fn word(bytes: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(bytes.to_vec()).unwrap()
}

fn cmdline() -> CommandLine {
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: word(b"sleep"),
        command_mask: vec![MaskBit::Unquoted; 5],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![],
        args: vec![],
        args_mask: vec![],
        args_span: vec![],
        args_quoted: vec![],
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

/// A stopped job keeps its capture and report channels in the table: the
/// resume's capture commit and report drain read them back from the Task.
#[test]
fn a_stopped_job_keeps_its_capture_and_report_channels() {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    if pidfd_opt.is_none() {
        sys::exit(0);
    }
    let pidfd = pidfd_opt.unwrap();
    let (cap, _cap_peer) = sys::net::socketpair_with_passcred().unwrap();
    let (rep, _rep_peer) = sys::net::socketpair_with_passcred().unwrap();
    let cap_raw = cap.as_raw();
    let rep_raw = rep.as_raw();
    let text = ScriptText::new(word(b"sleep 30"), Position::new(1, 1), Origin::Shell);
    let mut state = ShellState::new();
    super::record_and_report(
        cmdline(),
        &text,
        pidfd,
        Some(cap),
        Some(rep),
        pid,
        &mut state,
    )
    .unwrap();
    let task = state.jobs.remove_by_pid(pid).unwrap();
    assert_eq!(task.capture_fd.as_ref().unwrap().as_raw(), cap_raw);
    assert_eq!(task.report_fd.as_ref().unwrap().as_raw(), rep_raw);
}
