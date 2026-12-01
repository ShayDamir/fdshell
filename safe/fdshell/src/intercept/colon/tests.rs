#![allow(clippy::unwrap_used)]
use super::*;
use crate::mask::MaskBit;
use crate::state::ShellState;
use alloc::vec;
use alloc::vec::Vec;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

fn make_cmdline() -> crate::parse::CommandLine {
    crate::parse::CommandLine {
        prefix: crate::parse::BuiltinPrefix::None,
        command: ShortCStr::from(c":"),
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

/// The whole word, unquoted: the mask is one bit per word byte, so a test that
/// means "unquoted" has to spell all of them out (LESSONS "No substitution surface
/// takes an empty mask: the mask travels with the text").
fn word(text: &[u8]) -> (ShortCStr, Vec<MaskBit>) {
    (
        ShortCStr::from_vec(text.to_vec()).unwrap(),
        vec![MaskBit::Unquoted; text.len()],
    )
}

fn one_word(cmdline: &mut crate::parse::CommandLine, text: &[u8]) {
    let (arg, mask) = word(text);
    cmdline.args = vec![arg];
    cmdline.args_mask = vec![mask];
}

#[test]
fn run_colon_is_handled_and_sets_zero() {
    let cell = ForkCell::new(ShellState::new());
    // Seed a nonzero status so the assertion below is not tautological:
    // `:` must reset a failed status to 0.
    cell.borrow_mut().unwrap().set_last_exit(1);
    let cmdline = make_cmdline();
    // The wordless `:` has no fields to hand back, and `None` there would read as
    // "not intercepted" — so it answers with its own (empty) field list.
    assert_eq!(run_colon(b":", &cmdline, &cell).unwrap(), Some(vec![]));
    let state = cell.borrow().unwrap();
    assert_eq!(state.last_status.exit_code(), 0);
}

/// POSIX puts expansion before the utility, so `:`'s words are ordinary words and
/// the **expanded** list is what the frame sets `$_` from — bash measures
/// `: ${q:-s}; echo "$_"` as `s`. The fields are otherwise discarded; the utility's
/// job is the expansion and the redirects.
#[test]
fn run_colon_hands_the_expanded_fields_to_the_frame() {
    let cell = ForkCell::new(ShellState::new());
    let mut cmdline = make_cmdline();
    one_word(&mut cmdline, b"${q:-s}");
    let fields = run_colon(b": ${q:-s}", &cmdline, &cell).unwrap().unwrap();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields.first().unwrap().as_bytes().unwrap(), b"s");
    // A `:-` word only supplies a value; it never writes the name (bash:
    // `: ${q:-s}; echo "[${q-unset}]"` answers `[unset]`).
    let state = cell.borrow().unwrap();
    assert_eq!(state.last_status.exit_code(), 0);
    assert!(state.strings.get(&ShortCStr::from(c"q")).is_none());
}

/// The idiom the null utility exists for: `:` runs on the parent side, so a `:=`
/// word writes straight into the shell's own store — the write the next command
/// sees, with the shell boundary the arm writes (task #153).
#[test]
fn a_colon_word_that_assigns_writes_through_the_pipeline() {
    let cell = ForkCell::new(ShellState::new());
    let mut cmdline = make_cmdline();
    one_word(&mut cmdline, b"${q:=d}");
    let fields = run_colon(b": ${q:=d}", &cmdline, &cell).unwrap().unwrap();
    assert_eq!(fields.first().unwrap().as_bytes().unwrap(), b"d");
    let state = cell.borrow().unwrap();
    let row = state.strings.get(&ShortCStr::from(c"q")).unwrap();
    assert_eq!(row.value.as_bytes().unwrap(), b"d");
}

/// `:` is an intercept, so a capture stays rejected (`CapturesNotSupported`):
/// a capture needs a forked child to send the fd over the shell socket.
#[test]
fn captures_are_rejected() {
    let cell = ForkCell::new(ShellState::new());
    let mut cmdline = make_cmdline();
    cmdline.captures = vec![crate::capture::Capture {
        var: c"x".into(),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }];
    let report = run_colon(b": %>%x", &cmdline, &cell).unwrap_err();
    assert!(matches!(
        report.current_context(),
        crate::error::cmd::CmdError::CapturesNotSupported { .. }
    ));
}
