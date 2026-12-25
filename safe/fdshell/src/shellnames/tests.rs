#![allow(clippy::unwrap_used)]

//! The data halves of [`super`], row by row, in-process: the `:`-join over the
//! option table, the version split, and the two writers' rows. Every expected
//! string is a bash 5.3.20 measurement on this box (2026-12-14) or fdshell's own
//! table order; the rows that need a real process — the readonly violations, the
//! child-environment negative, the subshell — are `safe/fdshell/tests/shellnames.rs`.

use super::*;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use crate::options::{DEFAULTS, NOCLOBBER, POSIX};

fn name(text: &str) -> ShortCStr {
    ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap()
}

fn stored(state: &ShellState, name: &ShortCStr) -> Option<String> {
    state
        .strings
        .get(name)
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn elements(state: &ShellState, name: &ShortCStr) -> Vec<String> {
    state
        .elements_of(name)
        .into_iter()
        .map(|v| String::from_utf8_lossy(v.as_bytes().unwrap()).into_owned())
        .collect()
}

// The `:`-joined list: the enabled names, in the table's own order.

#[test]
fn the_defaults_render_in_the_table_order() {
    // bash 5.3.20 measures `braceexpand:hashall:interactive-comments` — its own
    // table's order, not alphabetical. fdshell renders **its** table's order, the
    // same source `$-` and `options::list` read.
    assert_eq!(
        names(DEFAULTS).to_string(),
        "expand_aliases:promptvars:checkwinsize"
    );
}

#[test]
fn a_second_enabled_option_is_appended_in_table_order() {
    // `posix` is the table's last row, so enabling it appends — bash's measured
    // `set -o posix` behaviour, and the #631 bit made observable through the name.
    assert_eq!(
        names(DEFAULTS | POSIX).to_string(),
        "expand_aliases:promptvars:checkwinsize:posix"
    );
    assert_eq!(names(NOCLOBBER).to_string(), "noclobber");
    assert_eq!(names(0).to_string(), "");
}

#[test]
fn both_derived_names_render_the_same_list() {
    // The pinned divergence: fdshell has **one** option table, so the `set` family's
    // name and the `shopt` family's name carry the same list.
    let mut state = ShellState::new();
    seed(&mut state);
    let shell = stored(&state, &name("SHELLOPTS"));
    assert_eq!(shell, stored(&state, &name("BASHOPTS")));
    assert_eq!(
        shell.as_deref(),
        Some("expand_aliases:promptvars:checkwinsize")
    );
}

// The version split: one element per dotted field.

#[test]
fn the_version_split_is_one_field_per_dot() {
    assert_eq!(strings(&version_fields("0.1.0")), vec!["0", "1", "0"]);
    assert_eq!(strings(&version_fields("5.3.20")), vec!["5", "3", "20"]);
}

#[test]
fn a_degenerate_version_answers_the_split_itself() {
    // No dot is one field, and an empty value is one empty field — the split's own
    // answer, not a rule the module adds.
    assert_eq!(strings(&version_fields("5")), vec!["5"]);
    assert_eq!(strings(&version_fields("")), vec![""]);
}

fn strings(fields: &[ShortCStr]) -> Vec<String> {
    fields
        .iter()
        .map(|f| String::from_utf8_lossy(f.as_bytes().unwrap()).into_owned())
        .collect()
}

// The seed and the one-door refresh.

#[test]
fn the_seed_marks_all_three_names_readonly() {
    let mut state = ShellState::new();
    seed(&mut state);
    for row in ["SHELLOPTS", "BASHOPTS", "BASH_VERSINFO"] {
        assert!(state.is_readonly(&name(row)), "row {row}");
    }
    assert_eq!(
        elements(&state, &name("BASH_VERSINFO")),
        vec!["0", "1", "0"]
    );
}

#[test]
fn the_seed_carries_bash_version_writable_and_unexported() {
    // Task #810: bash's `BASH_VERSION` is writable where the other three are
    // readonly, and none of the four is exported at startup.
    let mut state = ShellState::new();
    seed(&mut state);
    assert_eq!(
        stored(&state, &name("BASH_VERSION")).as_deref(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert!(!state.is_readonly(&name("BASH_VERSION")));
    assert!(!state.exports.contains_key(&name("BASH_VERSION")));
}

#[test]
fn a_toggle_does_not_clobber_a_bash_version_assignment() {
    // `refresh` rewrites only the two derived names: a user assignment to the
    // writable `BASH_VERSION` survives a toggle.
    let mut state = ShellState::new();
    seed(&mut state);
    assert!(state.set_var(
        name("BASH_VERSION"),
        ImportedStr::shell(ShortCStr::from(c"x"))
    ));
    state.set_option(POSIX, true);
    assert_eq!(stored(&state, &name("BASH_VERSION")).as_deref(), Some("x"));
}

#[test]
fn an_inherited_bash_version_row_is_rewritten_not_kept() {
    // The `IFS` precedent: the inherited `environ` row keeps its export-ness
    // but its value is the seed's, in both stores.
    let mut state = ShellState::new();
    state.environ.push((name("BASH_VERSION"), name("zzz")));
    seed(&mut state);
    assert_eq!(
        stored(&state, &name("BASH_VERSION")).as_deref(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    let row = state
        .environ
        .iter()
        .find(|(k, _)| k.eq_bytes(b"BASH_VERSION"))
        .map(|(_, v)| v.to_string());
    assert_eq!(row.as_deref(), Some(env!("CARGO_PKG_VERSION")));
}

#[test]
fn a_toggle_refreshes_both_names_at_the_one_door() {
    let mut state = ShellState::new();
    seed(&mut state);
    state.set_option(POSIX, true);
    let want = "expand_aliases:promptvars:checkwinsize:posix";
    assert_eq!(stored(&state, &name("SHELLOPTS")).as_deref(), Some(want));
    assert_eq!(stored(&state, &name("BASHOPTS")).as_deref(), Some(want));
    state.set_option(POSIX, false);
    assert_eq!(
        stored(&state, &name("SHELLOPTS")).as_deref(),
        Some("expand_aliases:promptvars:checkwinsize")
    );
}

#[test]
fn an_exported_name_keeps_its_export_row_current() {
    // bash keeps one variable with the attribute: an explicit `export SHELLOPTS`
    // hands the child the current value, and a later toggle updates that row. The
    // bare form is [`ShellState::mark_exported`] — the value form is refused by the
    // readonly gate and re-marks the name with the value it already carries.
    let mut state = ShellState::new();
    seed(&mut state);
    state.mark_exported(&name("SHELLOPTS"));
    state.set_option(POSIX, true);
    assert_eq!(
        exported(&state).as_deref(),
        Some("expand_aliases:promptvars:checkwinsize:posix")
    );
}

fn exported(state: &ShellState) -> Option<String> {
    state
        .exports
        .get(&name("SHELLOPTS"))
        .and_then(Option::as_ref)
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}
