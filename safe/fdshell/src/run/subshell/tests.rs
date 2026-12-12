#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::parse::parse;
use sys::{Origin, Position, ScriptText, ShortCStr};

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn st(b: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(b.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

/// Parse `( … )` and run it, returning the parent's answer and the recorded
/// status: the subshell forks, so the test reads the status the parent's reap
/// recorded — the same channel `postlaunch::finish_cmd`'s convention uses.
fn run_subshell_script(b: &[u8]) -> (Option<LoopControl>, i32) {
    let cell = cell();
    let text = st(b);
    let parsed = parse(&text).unwrap();
    let crate::parse::ParsedLine::Subshell(sub) = &parsed else {
        panic!("{b:?} must parse to a subshell");
    };
    let control = run_subshell(sub, &cell).unwrap();
    let state = cell.borrow().unwrap();
    (control, state.last_status.exit_code())
}

/// The child runs the body in its copy of the state and exits with **its**
/// status; the parent records that status and returns no loop control (the
/// foreground subshell is not a job).
#[test]
fn child_status_is_recorded_and_no_control_escapes() {
    let (control, code) = run_subshell_script(b"( builtin echo hi )");
    assert!(control.is_none(), "no loop control reaches the parent");
    assert_eq!(code, 0);
    let (control, code) = run_subshell_script(b"( builtin false )");
    assert!(control.is_none());
    assert_eq!(code, 1);
    let (control, code) = run_subshell_script(b"( exit 3 )");
    assert!(control.is_none(), "`exit` sys::exits inside the intercept");
    assert_eq!(code, 3);
}

/// The child's assignments die with the child: the parent's state is untouched
/// (the fork is the isolation boundary, bash parity).
#[test]
fn child_state_never_reaches_the_parent() {
    let cell = cell();
    let text = st(b"( x=1 )");
    let parsed = parse(&text).unwrap();
    let crate::parse::ParsedLine::Subshell(sub) = &parsed else {
        panic!("must parse to a subshell");
    };
    run_subshell(sub, &cell).unwrap();
    let state = cell.borrow().unwrap();
    assert!(
        !state.strings.contains_key(&ShortCStr::from(c"x")),
        "the assignment died with the child"
    );
}
