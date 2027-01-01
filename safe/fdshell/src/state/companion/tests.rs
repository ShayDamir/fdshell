#![allow(clippy::unwrap_used)]

use sys::ShortCStr;

use super::super::ShellState;

#[test]
fn unset_or_empty_disables_the_companion() {
    let state = ShellState::new();
    assert!(state.companion_command().is_none());
    let mut state = ShellState::new();
    state.strings.insert(
        c"FDSHELL_COMPANION".into(),
        sys::ImportedStr::shell(ShortCStr::new()),
    );
    assert!(state.companion_command().is_none());
}

#[test]
fn a_set_command_is_returned_verbatim() {
    let mut state = ShellState::new();
    state.strings.insert(
        c"FDSHELL_COMPANION".into(),
        sys::ImportedStr::shell(ShortCStr::from(c"/opt/fdshell-companion")),
    );
    assert!(
        state
            .companion_command()
            .unwrap()
            .eq_bytes(b"/opt/fdshell-companion")
    );
}
