#![allow(clippy::unwrap_used)]

//! The rule table of [`super`], row by row, in-process — the `cmd_duration/tests.rs`
//! shape. The mode is live (#775), so the rows pin the vocabulary, the default,
//! where the write lands, and that the write reports the current mode. The
//! delivery to a decorator is `safe/fdshell/tests/starship_pty.rs`'s stub row.

use super::*;
use alloc::string::String;

use sys::ShortCStr;

fn name() -> ShortCStr {
    c"KEYMAP".into()
}

fn stored_row(state: &ShellState) -> Option<String> {
    state
        .strings
        .get(&name())
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn exported_row(state: &ShellState) -> Option<String> {
    state
        .exports
        .get(&name())
        .and_then(Option::as_ref)
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// The vocabulary, spelled exactly: the two `$KEYMAP` spellings starship's
/// `character` module matches, and the default the flag reports today.
#[test]
fn the_reported_values_are_the_keymap_spellings() {
    assert_eq!(Keymap::Insert.reported().as_bytes().unwrap(), b"viins");
    assert_eq!(Keymap::Normal.reported().as_bytes().unwrap(), b"vicmd");
    assert_eq!(Keymap::default(), Keymap::Insert);
}

/// The store row and nothing else: `export -p` lists nothing for it and a child's
/// environment has no row (the `CMD_DURATION`/`PIPESTATUS` precedent — the
/// consumer is the prompt layer's expansion, not the environment).
#[test]
fn the_write_lands_in_the_store_not_the_export() {
    let clean = cell();
    write(&clean).unwrap();
    let state = clean.borrow().unwrap();
    assert_eq!(stored_row(&state).as_deref(), Some("viins"));
    assert_eq!(exported_row(&state), None);
}

/// A user assignment wins until the next boundary, and the next write repopulates
/// it (the winsize/`CMD_DURATION` refill rule): the value the flag carries is the
/// mode, never whatever a user last typed into the name.
#[test]
fn a_user_assignment_is_repopulated_by_the_next_boundary() {
    let live = cell();
    {
        let mut state = live.borrow_mut().unwrap();
        state.set_var(name(), ImportedStr::shell(c"foo".into()));
    }
    write(&live).unwrap();
    let state = live.borrow().unwrap();
    assert_eq!(stored_row(&state).as_deref(), Some("viins"));
}

/// The write reports the **current** mode (#775): a state whose mode a mode key
/// moved to normal writes `vicmd`, and repeated boundaries keep reporting it —
/// the mode persists across prompts because its home is the state.
#[test]
fn the_write_reports_the_current_mode() {
    let live = cell();
    live.borrow_mut().unwrap().keymap = Keymap::Normal;
    write(&live).unwrap();
    assert_eq!(
        stored_row(&live.borrow().unwrap()).as_deref(),
        Some("vicmd")
    );
    write(&live).unwrap();
    assert_eq!(
        stored_row(&live.borrow().unwrap()).as_deref(),
        Some("vicmd")
    );
    live.borrow_mut().unwrap().keymap = Keymap::Insert;
    write(&live).unwrap();
    assert_eq!(
        stored_row(&live.borrow().unwrap()).as_deref(),
        Some("viins")
    );
}

/// `unset KEYMAP` takes the name away and the next boundary puts it back, so the
/// prompt never expands an unset name under `set -u`.
#[test]
fn unset_then_a_boundary_restores_the_row() {
    let live = cell();
    write(&live).unwrap();
    live.borrow_mut().unwrap().unset_var(&name());
    let state = live.borrow().unwrap();
    assert_eq!(stored_row(&state), None);
    drop(state);
    write(&live).unwrap();
    let state = live.borrow().unwrap();
    assert_eq!(stored_row(&state).as_deref(), Some("viins"));
}
