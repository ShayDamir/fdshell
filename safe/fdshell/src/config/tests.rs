#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;

use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use testutil::Scratch;

use crate::state::ShellState;

use super::load_at_startup;

/// A cell whose state reads `HOME` from a scratch dir, with the interactive
/// flag as the row asks.
fn cell(home: &Scratch, interactive: bool) -> ForkCell<ShellState> {
    let mut state = ShellState::new();
    state.interactive = interactive;
    state.environ = vec![(
        ShortCStr::from(c"HOME"),
        ShortCStr::from_vec(home.to_str().unwrap().as_bytes().to_vec()).unwrap(),
    )];
    ForkCell::new(state)
}

/// Write `body` to `$HOME/.config/fdshell/config.fdshell`.
fn home_config(home: &Scratch, body: &str) {
    let dir = home.join(".config/fdshell");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.fdshell"), body).unwrap();
}

fn cfg(state: &ShellState) -> Option<Vec<u8>> {
    state
        .var_value(&ShortCStr::from(c"CFG"))
        .and_then(|v| v.as_bytes().ok().map(<[u8]>::to_vec))
}

#[test]
fn a_non_interactive_shell_loads_nothing() {
    let home = testutil::scratch("config-gate-off");
    home_config(&home, "CFG=from-config\n");
    let cell = cell(&home, false);
    load_at_startup(&cell);
    let state = cell.borrow().unwrap();
    assert_eq!(cfg(&state), None);
}

#[test]
fn an_interactive_shell_loads_through_var_value() {
    let home = testutil::scratch("config-gate-on");
    home_config(&home, "CFG=from-config\n");
    let cell = cell(&home, true);
    load_at_startup(&cell);
    let state = cell.borrow().unwrap();
    assert_eq!(cfg(&state), Some(b"from-config".to_vec()));
}
