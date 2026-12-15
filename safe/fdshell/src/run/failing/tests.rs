#![allow(clippy::unwrap_used)]

use super::*;
use crate::error::redirect::OpenRedirectError;
use sys::ShortCStr;

fn new_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// A cell with the `posix` bit on (task #631): the special gate reads it.
fn posix_cell() -> ForkCell<ShellState> {
    let cell = new_cell();
    cell.borrow_mut().unwrap().options = crate::options::POSIX;
    cell
}

fn status(cell: &ForkCell<ShellState>) -> i32 {
    cell.borrow().unwrap().last_status.exit_code()
}

/// Every classification arm answers true (POSIX XCU 2.5); a non-redirect frame
/// answers false and stays on the abort channel (house rule 19: each arm has a
/// row that fails under its mutation).
#[test]
fn the_classification_arms_answer_true_and_the_non_redirect_arms_answer_false() {
    assert!(classifies(&Report::new(CmdError::Redirect)));
    let ambiguous = Report::new(CmdError::AmbiguousRedirect {
        name: ShortCStr::from(c"{a,b}"),
    });
    assert!(classifies(&ambiguous));
    // The report as the producers build it: the redirect frame rides on top of
    // the leaf context (`change_context` at the producer).
    let nested = Report::new(OpenRedirectError::Open).change_context(CmdError::Redirect);
    assert!(classifies(&nested));
    assert!(!classifies(&Report::new(CmdError::Parse)));
    assert!(!classifies(&Report::new(CmdError::Cd)));
}

/// The launch-path predicate: its arm answers true, every other launch frame
/// answers false (the match runs before the simple-command path re-contexts).
#[test]
fn the_launch_arm_answers_true_and_the_others_answer_false() {
    assert!(classifies_launch(&Report::new(LaunchError::Redirect)));
    assert!(!classifies_launch(&Report::new(LaunchError::Fork)));
    assert!(!classifies_launch(&Report::new(LaunchError::CaptureSocket)));
}

/// One row per gate arm (the POSIX #2.14 list plus `umask`), plus non-members.
#[test]
fn the_gate_names_the_special_builtins() {
    let gated: &[&[u8]] = &[
        b":",
        b".",
        b"eval",
        b"exec",
        b"export",
        b"readonly",
        b"set",
        b"shift",
        b"times",
        b"trap",
        b"unset",
        b"break",
        b"continue",
        b"return",
        b"umask",
    ];
    for name in gated {
        assert!(is_special(name), "{name:?} is on the gate");
    }
    let plain: &[&[u8]] = &[b"echo", b"cd", b"help", b"quit", b"cat", b""];
    for name in plain {
        assert!(!is_special(name), "{name:?} is not on the gate");
    }
}

/// The composition, on **both** sides of the posix bit (task #631): a
/// user-defined function is never special, a non-special intercept converts in
/// both modes, and a special one converts only while the bit is off — under
/// `set -o posix` it keeps the abort scope.
#[test]
fn the_composition_gates_a_special_builtin_on_the_posix_bit() {
    let report = Report::new(CmdError::Redirect);
    let off = new_cell();
    assert!(converts(b"set", true, &report, &off));
    assert!(converts(b"echo", false, &report, &off));
    assert!(
        converts(b"set", false, &report, &off),
        "the default mode converts"
    );
    assert!(!converts(b"echo", false, &Report::new(CmdError::Cd), &off));

    let on = posix_cell();
    assert!(converts(b"set", true, &report, &on));
    assert!(converts(b"echo", false, &report, &on));
    assert!(!converts(b"set", false, &report, &on));
    assert!(!converts(b"unset", false, &Report::new(CmdError::Cd), &on));
}

/// The `unset`/`umask` arms' boundary (task #631): a classifying open converts in
/// the default mode (status 1, the caller continues) and propagates under
/// `set -o posix`; anything non-classifying propagates in both, and `Ok` rides
/// through.
#[test]
fn the_scoped_arms_convert_only_when_the_posix_bit_is_off() {
    let off = new_cell();
    run_special(
        b"unset",
        Err::<(), Report<CmdError>>(Report::new(CmdError::Redirect)),
        &off,
    )
    .unwrap();
    assert_eq!(status(&off), 1);

    let on = posix_cell();
    let aborted = run_special(
        b"umask",
        Err::<(), Report<CmdError>>(Report::new(CmdError::Redirect)),
        &on,
    )
    .unwrap_err();
    assert!(matches!(aborted.current_context(), CmdError::Redirect));
    assert_eq!(status(&on), 0);

    for cell in [new_cell(), posix_cell()] {
        let propagated = run_special(
            b"unset",
            Err::<(), Report<CmdError>>(Report::new(CmdError::Cd)),
            &cell,
        )
        .unwrap_err();
        assert!(matches!(propagated.current_context(), CmdError::Cd));
        assert_eq!(status(&cell), 0);
    }
    run_special(b"umask", Ok::<(), Report<CmdError>>(()), &new_cell()).unwrap();
}

/// The conversion: the status channel carries 1 (not the errno) and the caller
/// is told to continue.
#[test]
fn the_conversion_sets_the_status_to_one() {
    let cell = new_cell();
    fail(&Report::new(CmdError::Redirect), &cell).unwrap();
    assert_eq!(status(&cell), 1);

    let fresh = new_cell();
    fail(&Report::new(LaunchError::Redirect), &fresh).unwrap();
    assert_eq!(status(&fresh), 1);
}

/// `convert`: a classifying report converts to `Ok(())` plus status 1; a
/// non-redirect report propagates unchanged (the abort scope).
#[test]
fn convert_converts_only_classifying_reports() {
    let cell = new_cell();
    convert(Report::new(CmdError::Redirect), &cell).unwrap();
    assert_eq!(status(&cell), 1);

    let fresh = new_cell();
    let propagated = convert(Report::new(CmdError::Cd), &fresh).unwrap_err();
    assert!(matches!(propagated.current_context(), CmdError::Cd));
    assert_eq!(status(&fresh), 0);
}

/// `pass`: `Ok` rides through, a classifying report converts to `Ok(None)` plus
/// status 1, anything else propagates.
#[test]
fn pass_routes_the_three_result_shapes() {
    let cell = new_cell();
    assert_eq!(pass(Ok(7u8), &cell).unwrap(), Some(7));

    let fresh = new_cell();
    let converted: Option<()> = pass(
        Err(Report::new(CmdError::AmbiguousRedirect {
            name: ShortCStr::from(c"{a,b}"),
        })),
        &fresh,
    )
    .unwrap();
    assert_eq!(converted, None);
    assert_eq!(status(&fresh), 1);

    let cell = new_cell();
    let propagated = pass::<()>(Err(Report::new(CmdError::Cd)), &cell).unwrap_err();
    assert!(matches!(propagated.current_context(), CmdError::Cd));
    assert_eq!(status(&cell), 0);
}
