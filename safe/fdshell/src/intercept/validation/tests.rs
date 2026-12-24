use super::*;
use crate::capture::Capture;
use crate::parse::{BuiltinPrefix, CommandLine};
use alloc::vec;
use sys::{ShortCStr, fork_cell::ForkCell};

fn make_cmdline(prefix: BuiltinPrefix, command: &[u8]) -> CommandLine {
    CommandLine {
        prefix,
        command: ShortCStr::from_vec(command.to_vec()).unwrap(),
        command_mask: vec![],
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

fn capture_cmdline() -> CommandLine {
    let mut cmdline = make_cmdline(BuiltinPrefix::None, b"cd");
    cmdline.captures = vec![Capture {
        var: c"fd".into(),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }];
    cmdline
}

#[test]
fn validate_intercept_accepts_a_plain_form() {
    let cmdline = make_cmdline(BuiltinPrefix::None, b"cd");
    assert!(validate_intercept(b"cd /tmp", "cd", &cmdline).is_ok());
}

#[test]
fn validate_intercept_rejects_builtin_and_command_prefixes() {
    for prefix in [BuiltinPrefix::Builtin, BuiltinPrefix::Command] {
        let cmdline = make_cmdline(prefix, b"cd");
        assert!(validate_intercept(b"builtin cd /tmp", "cd", &cmdline).is_err());
    }
}

#[test]
fn validate_intercept_rejects_a_capture() {
    let cmdline = capture_cmdline();
    assert!(validate_intercept(b"cd %>fd /tmp", "cd", &cmdline).is_err());
}

#[test]
fn no_builtin_form_accepts_a_prefix_but_rejects_a_capture() {
    let cmdline = make_cmdline(BuiltinPrefix::Builtin, b"local");
    assert!(validate_intercept_no_builtin(b"builtin local x", "local", &cmdline).is_ok());
    let cmdline = capture_cmdline();
    assert!(validate_intercept_no_builtin(b"cd %>fd", "cd", &cmdline).is_err());
}

#[test]
fn captures_check_accepts_an_empty_list_and_rejects_a_capture() {
    assert!(check_captures_not_supported(b"cd /tmp", "cd", &[]).is_ok());
    let cmdline = capture_cmdline();
    assert!(check_captures_not_supported(b"cd %>fd /tmp", "cd", &cmdline.captures).is_err());
}

#[test]
fn traced_wrappers_propagate_the_check_verdict() {
    let cell = ForkCell::new(crate::state::ShellState::new());
    let plain = make_cmdline(BuiltinPrefix::None, b"cd");
    assert!(validate_intercept_traced(b"cd /tmp", "cd", &plain, &cell).is_ok());
    assert!(validate_intercept_no_builtin_traced(b"cd /tmp", "cd", &plain, &cell).is_ok());
    assert!(check_captures_traced(b"cd /tmp", "cd", &[], &plain, &cell).is_ok());

    let prefixed = make_cmdline(BuiltinPrefix::Builtin, b"cd");
    assert!(validate_intercept_traced(b"builtin cd", "cd", &prefixed, &cell).is_err());
    let captured = capture_cmdline();
    assert!(validate_intercept_no_builtin_traced(b"cd %>fd", "cd", &captured, &cell).is_err());
    assert!(check_captures_traced(b"cd %>fd", "cd", &captured.captures, &captured, &cell).is_err());
}

fn error_pos(report: &error_stack::Report<CmdError>) -> usize {
    report
        .downcast_ref::<ParsePosition>()
        .map(|position| position.pos)
        .unwrap()
}

#[test]
fn builtin_position_is_the_keyword_offset() {
    for (line, keyword) in [
        (b"builtin cd /tmp".as_slice(), 0usize),
        (b"cmd builtin cd".as_slice(), 4),
        (b"cmd command cd".as_slice(), 4),
    ] {
        let cmdline = make_cmdline(BuiltinPrefix::Builtin, b"cd");
        let report = validate_intercept(line, "cd", &cmdline).unwrap_err();
        assert_eq!(error_pos(&report), keyword, "line={line:?}");
    }
}

#[test]
fn capture_position_is_the_operator_offset() {
    let cmdline = capture_cmdline();
    let report = check_captures_not_supported(b"cd %>fd", "cd", &cmdline.captures).unwrap_err();
    assert_eq!(error_pos(&report), 3);
}
