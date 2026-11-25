#![allow(clippy::unwrap_used)]

use core::ffi::CStr;

use sys::{ImportedStr, ShortCStr};

use super::{Bound, control_of, histfile, histfilesize, histsize, keeps};
use crate::state::ShellState;

/// The plan's no-seeding decision, measured: bash's bare startup `set` does print
/// `HISTSIZE=500`, but fdshell seeds none of the four names into the visible store — `set`
/// output and its pinned rows stay as they are, and every answer comes from a lookup on
/// demand (`var_value`), which is what lets an inherited `HISTFILE` work at all.
#[test]
fn the_four_names_are_not_seeded() {
    let state = ShellState::new();
    for name in [c"HISTFILE", c"HISTSIZE", c"HISTFILESIZE", c"HISTCONTROL"] {
        assert!(
            state.strings.get(&ShortCStr::from(name)).is_none(),
            "{name:?} is read on demand, not seeded"
        );
    }
}

/// `HISTSIZE`: unset is the compiled default measured on a pty (500), and an assignment moves
/// the number for what follows it — measured mid-session, which is why this layer reads the
/// name live instead of caching it.
#[test]
fn histsize_answers_the_default_when_unset_and_the_number_otherwise() {
    let state = ShellState::new();
    assert!(matches!(histsize(&state), Bound::Keep(500)));
    assert!(matches!(histsize_of(c"3"), Bound::Keep(3)));
    assert!(matches!(histsize_of(c"0"), Bound::RecordsNone));
    assert!(matches!(histsize_of(c"-1"), Bound::All));
    assert!(matches!(histsize_of(c"abc"), Bound::All));
}

/// `HISTFILESIZE` — the one name whose unset answer differs (no cap, measured), whose `0`
/// truncates the file to nothing (measured), and whose negative and unparseable values are no
/// cap, like `HISTSIZE`'s.
#[test]
fn histfilesize_answers_no_cap_when_unset() {
    let state = ShellState::new();
    assert!(matches!(histfilesize(&state), Bound::All));
    assert!(matches!(filesize_of(c"4"), Bound::Keep(4)));
    assert!(matches!(filesize_of(c"0"), Bound::Keep(0)));
    assert!(matches!(filesize_of(c"-1"), Bound::All));
    assert!(matches!(filesize_of(c"3abc"), Bound::All));
}

/// `HISTFILE`: an unset name is no file (measured: bash wrote nothing), and so is an **empty**
/// one — the same silence as an unwritable path.
#[test]
fn histfile_answers_no_path_when_unset_or_empty() {
    let state = ShellState::new();
    assert!(histfile(&state).is_none());
    let state = state_with(c"HISTFILE", c"");
    assert!(histfile(&state).is_none());
    let state = state_with(c"HISTFILE", c"/tmp/hist");
    assert_eq!(histfile(&state).unwrap().as_ref(), c"/tmp/hist");
}

/// `HISTCONTROL` is read live through this layer (measured: an assignment mid-session moves
/// the policy for the commands that follow it); the table itself is `policy`'s rows.
#[test]
fn the_control_table_is_read_live() {
    let state = ShellState::new();
    assert!(!control_of(&state).ignore_dups && !control_of(&state).ignore_space);
    let table = control_of(&state_with(c"HISTCONTROL", c"ignoredups:ignorespace"));
    assert!(table.ignore_dups && table.ignore_space);
    let table = control_of(&state_with(c"HISTCONTROL", c"ignoredups bogus"));
    assert!(
        !table.ignore_dups && !table.ignore_space,
        "only `:` separates the words"
    );
}

/// The two bounds, read from a fresh state carrying one assignment of their own name — the
/// setter every user assignment goes down, so the `HISTSIZE` sync runs here too.
fn histsize_of(value: &'static CStr) -> Bound {
    histsize(&state_with(c"HISTSIZE", value))
}

fn filesize_of(value: &'static CStr) -> Bound {
    histfilesize(&state_with(c"HISTFILESIZE", value))
}

fn state_with(name: &'static CStr, value: &'static CStr) -> ShellState {
    let mut state = ShellState::new();
    state.set_var(
        ShortCStr::from(name),
        ImportedStr::shell(ShortCStr::from(value)),
    );
    state
}

/// `keeps` is the number the file's append boundary (`ShellState::history_read`) is moved by,
/// and the only reader of the three answers a bound can give: a `Keep` answers its number, a
/// bound that records nothing keeps nothing (`HISTSIZE=0`, measured), and `All` — the answer
/// of an unset `HISTFILESIZE` — keeps everything, which is `usize::MAX` and the reason the
/// boundary needs a number rather than a bound.
#[test]
fn keeps_answers_the_number_the_boundary_needs() {
    assert_eq!(
        keeps(&histsize(&ShellState::new())),
        500,
        "the compiled default"
    );
    assert_eq!(keeps(&histsize_of(c"3")), 3);
    assert_eq!(
        keeps(&histsize_of(c"0")),
        0,
        "records nothing keeps nothing"
    );
    assert_eq!(keeps(&filesize_of(c"4")), 4);
    assert_eq!(
        keeps(&filesize_of(c"-1")),
        usize::MAX,
        "no cap keeps everything"
    );
}
