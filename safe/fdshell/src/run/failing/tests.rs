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

/// The abort channel's membership is a negative list (task #771): the parse
/// layer's frame and the invariant's stay, every other frame is a runtime
/// report and converts (house rule 19: each arm has a row that fails under its
/// mutation — `delete !` inverts both sides here).
#[test]
fn the_abort_channel_names_the_parse_frame_and_the_invariant() {
    assert!(!classifies(&Report::new(CmdError::Parse)));
    assert!(!classifies(&Report::new(CmdError::Never)));
    assert!(classifies(&Report::new(CmdError::Redirect)));
    let ambiguous = Report::new(CmdError::AmbiguousRedirect {
        name: ShortCStr::from(c"{a,b}"),
    });
    assert!(classifies(&ambiguous));
    // The report as the producers build it: the frame rides on top of the leaf
    // context (`change_context` at the producer), so the predicate reads the
    // outermost frame — a redirect leaf under a parse frame stays fatal.
    let nested = Report::new(OpenRedirectError::Open).change_context(CmdError::Redirect);
    assert!(classifies(&nested));
    let recontexted = Report::new(CmdError::Redirect).change_context(CmdError::Parse);
    assert!(!classifies(&recontexted));
    assert!(classifies(&Report::new(CmdError::Cd)));
    assert!(classifies(&Report::new(CmdError::Read)));
    assert!(classifies(&Report::new(CmdError::HashUsage)));
    assert!(classifies(&Report::new(CmdError::Resolve)));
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
/// `set -o posix` it keeps the abort scope. Task #771 widened the family the
/// gate reads: a runtime frame (here `Cd`) answers it, not only the redirect's.
#[test]
fn the_composition_gates_a_special_builtin_on_the_posix_bit() {
    let report = Report::new(CmdError::Cd);
    let off = new_cell();
    assert!(converts(b"set", true, &report, &off));
    assert!(converts(b"echo", false, &report, &off));
    assert!(
        converts(b"set", false, &report, &off),
        "the default mode converts"
    );
    let fatal = Report::new(CmdError::Parse);
    assert!(!converts(b"set", false, &fatal, &off));
    assert!(!converts(b"echo", false, &fatal, &off));

    let on = posix_cell();
    assert!(converts(b"set", true, &report, &on));
    assert!(converts(b"echo", false, &report, &on));
    assert!(!converts(b"set", false, &report, &on));
    assert!(!converts(b"unset", false, &report, &on));
}

/// The `unset`/`umask` arms' boundary (task #631, widened by #771): a runtime
/// report converts in the default mode (status 1, the caller continues) and
/// propagates under `set -o posix`; the abort channel's frames propagate in
/// both modes, and `Ok` rides through.
#[test]
fn the_scoped_arms_convert_only_when_the_posix_bit_is_off() {
    let off = new_cell();
    run_special(
        b"unset",
        Err::<(), Report<CmdError>>(Report::new(CmdError::Cd)),
        &off,
    )
    .unwrap();
    assert_eq!(status(&off), 1);

    let on = posix_cell();
    let aborted = run_special(
        b"umask",
        Err::<(), Report<CmdError>>(Report::new(CmdError::Cd)),
        &on,
    )
    .unwrap_err();
    assert!(matches!(aborted.current_context(), CmdError::Cd));
    assert_eq!(status(&on), 0);

    for cell in [new_cell(), posix_cell()] {
        let propagated = run_special(
            b"unset",
            Err::<(), Report<CmdError>>(Report::new(CmdError::Parse)),
            &cell,
        )
        .unwrap_err();
        assert!(matches!(propagated.current_context(), CmdError::Parse));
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

/// `convert`: a runtime report converts to `Ok(())` plus status 1 (task #771);
/// the abort channel's frames propagate unchanged.
#[test]
fn convert_converts_only_runtime_reports() {
    let cell = new_cell();
    convert(Report::new(CmdError::Cd), &cell).unwrap();
    assert_eq!(status(&cell), 1);

    let fresh = new_cell();
    let propagated = convert(Report::new(CmdError::Parse), &fresh).unwrap_err();
    assert!(matches!(propagated.current_context(), CmdError::Parse));
    assert_eq!(status(&fresh), 0);
}

/// `pass`: `Ok` rides through, a runtime report converts to `Ok(None)` plus
/// status 1 for a name off `SPECIAL`, the abort channel's frames propagate, and
/// a special name under the bit keeps the abort (task #631/#771).
#[test]
fn pass_routes_the_result_shapes() {
    let cell = new_cell();
    assert_eq!(pass(b"", Ok(7u8), &cell).unwrap(), Some(7));

    let fresh = new_cell();
    let converted: Option<()> = pass(b"", Err(Report::new(CmdError::Cd)), &fresh).unwrap();
    assert_eq!(converted, None);
    assert_eq!(status(&fresh), 1);

    for cell in [new_cell(), posix_cell()] {
        let propagated = pass::<()>(b"", Err(Report::new(CmdError::Parse)), &cell).unwrap_err();
        assert!(matches!(propagated.current_context(), CmdError::Parse));
        assert_eq!(status(&cell), 0);
    }

    let on = posix_cell();
    let aborted = pass::<()>(b"unset", Err(Report::new(CmdError::Cd)), &on).unwrap_err();
    assert!(matches!(aborted.current_context(), CmdError::Cd));
    assert_eq!(status(&on), 0);
}

/// The fatal leaf (task #798): both `ResolveError` leaves read through the
/// frame, every other leaf converts as before.
#[test]
fn the_fatal_leaf_names_unbound_and_param_null_or_not_set_only() {
    use crate::error::resolve::ResolveError;
    let unbound = Report::new(ResolveError::UnboundVariable {
        var: ShortCStr::from(c"nope"),
    })
    .change_context(CmdError::Resolve);
    assert!(is_fatal(&unbound));
    let param = Report::new(ResolveError::ParamNullOrNotSet {
        var: ShortCStr::from(c"v"),
        word: ShortCStr::from(c"m"),
    })
    .change_context(CmdError::Resolve);
    assert!(is_fatal(&param));
    let div_zero = Report::new(ResolveError::ArithDivZero).change_context(CmdError::Resolve);
    assert!(!is_fatal(&div_zero));
    assert!(!is_fatal(&Report::new(CmdError::Resolve)));
    assert!(is_fatal_resolve(&Report::new(
        ResolveError::UnboundVariable {
            var: ShortCStr::from(c"nope"),
        }
    )));
    assert!(!is_fatal_resolve(&Report::new(ResolveError::ArithDivZero)));
    assert!(is_fatal_expansion(&Report::new(CmdError::FatalExpansion)));
    assert!(!is_fatal_expansion(&Report::new(CmdError::Resolve)));
}

/// `convert` and `pass` end the run on a fatal leaf: status 1 and the
/// silent `FatalExpansion` frame, not a conversion to `Ok`.
#[test]
fn fatal_leaves_end_the_run_in_convert_and_pass() {
    use crate::error::resolve::ResolveError;
    let cell = new_cell();
    let report = Report::new(ResolveError::UnboundVariable {
        var: ShortCStr::from(c"nope"),
    })
    .change_context(CmdError::Resolve);
    let err = convert(report, &cell).unwrap_err();
    assert!(matches!(err.current_context(), CmdError::FatalExpansion));
    assert_eq!(status(&cell), 1);

    let fresh = new_cell();
    let report = Report::new(ResolveError::ParamNullOrNotSet {
        var: ShortCStr::from(c"v"),
        word: ShortCStr::from(c"m"),
    })
    .change_context(CmdError::Resolve);
    let err = pass::<()>(b"", Err(report), &fresh).unwrap_err();
    assert!(matches!(err.current_context(), CmdError::FatalExpansion));
    assert_eq!(status(&fresh), 1);
}
