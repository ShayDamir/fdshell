#![allow(clippy::unwrap_used)]

//! The store half of `export` (task #768): the optional-row states and the two
//! listing forms. The child-row half is pinned end-to-end in `tests/envvars.rs`
//! and in-process in `exec/environ/tests.rs`.

use super::*;
use crate::state::ShellState;
use crate::tests::run::capture_stdout;
use sys::{ImportedStr, ShortCStr};

fn s(bytes: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(bytes.to_vec()).unwrap()
}

/// A bare `export NAME` on a name set nowhere stores the attribute **only**:
/// `None`, bash's exported-unset — no value, no child row (task #768).
#[test]
fn mark_exported_on_an_unset_name_stores_the_attribute_only() {
    let mut state = ShellState::new();
    state.mark_exported(&s(b"FOO"));
    assert!(state.exports.contains_key(&s(b"FOO")));
    assert_eq!(state.exports.get(&s(b"FOO")), Some(&None));
}

/// The snapshot arms keep a value: the shell string is cloned into the row, and
/// an inherited environment row is traced into one (the pre-#768 semantics).
#[test]
fn mark_exported_snapshots_strings_and_environ() {
    let mut state = ShellState::new();
    state.set_var(s(b"FOO"), ImportedStr::shell(s(b"bar")));
    state.mark_exported(&s(b"FOO"));
    assert_eq!(
        state.exports.get(&s(b"FOO")).and_then(Option::as_ref),
        Some(&ImportedStr::shell(s(b"bar")))
    );

    let mut state = ShellState::new();
    state.environ.push((s(b"INHERITED"), s(b"row")));
    state.mark_exported(&s(b"INHERITED"));
    assert_eq!(
        state.exports.get(&s(b"INHERITED")).and_then(Option::as_ref),
        Some(&ImportedStr::new(s(b"row"), env_trace(&s(b"INHERITED"))))
    );
}

/// The assignment form always stores a value: `Some`, never the attribute-only.
#[test]
fn set_export_stores_a_valued_row() {
    let mut state = ShellState::new();
    assert!(state.set_export(s(b"FOO"), ImportedStr::shell(s(b"bar"))));
    assert_eq!(
        state.exports.get(&s(b"FOO")).and_then(Option::as_ref),
        Some(&ImportedStr::shell(s(b"bar")))
    );
}

/// An inherited `environ` row carries the export attribute (XCU 2.5.3), so
/// the listing shows it with its inherited value (task #769).
#[test]
fn list_exports_shows_an_inherited_name() {
    let mut state = ShellState::new();
    state.environ.push((s(b"INHERITED"), s(b"row")));
    let out = capture_stdout(|| {
        state.list_exports().unwrap();
    });
    let text = std::str::from_utf8(&out).unwrap();
    assert!(
        text.lines().any(|l| l == "export INHERITED=row"),
        "{text:?}"
    );
}

/// An `exports` entry wins over an `environ` row of the same name — the
/// current value after an assignment, not the inherited one (task #594,
/// task #769).
#[test]
fn list_exports_prefers_the_exports_value() {
    let mut state = ShellState::new();
    state.environ.push((s(b"INHERITED"), s(b"stale")));
    state.set_export(s(b"INHERITED"), ImportedStr::shell(s(b"current")));
    let out = capture_stdout(|| {
        state.list_exports().unwrap();
    });
    let text = std::str::from_utf8(&out).unwrap();
    assert!(
        text.lines().any(|l| l == "export INHERITED=current"),
        "{text:?}"
    );
    assert!(
        !text.lines().any(|l| l == "export INHERITED=stale"),
        "{text:?}"
    );
}

/// Rows come out sorted by name, and a repeated `environ` name appears once,
/// with its first row (task #769).
#[test]
fn list_exports_is_sorted_and_deduped() {
    let mut state = ShellState::new();
    state.environ.push((s(b"ZEBRA"), s(b"z")));
    state.environ.push((s(b"ALPHA"), s(b"first")));
    state.environ.push((s(b"ALPHA"), s(b"second")));
    state.environ.push((s(b"MIDDLE"), s(b"m")));
    let out = capture_stdout(|| {
        state.list_exports().unwrap();
    });
    let text = std::str::from_utf8(&out).unwrap();
    let positions = ["export ALPHA=first", "export MIDDLE=m", "export ZEBRA=z"].map(|want| {
        text.lines()
            .position(|l| l == want)
            .unwrap_or_else(|| panic!("{want} missing in {text:?}"))
    });
    assert!(
        positions[0] < positions[1] && positions[1] < positions[2],
        "rows sorted by name: {text:?}"
    );
    assert_eq!(
        text.lines().filter(|l| *l == "export ALPHA=first").count(),
        1,
        "a repeated environ name appears once, first row: {text:?}"
    );
    assert!(
        !text.lines().any(|l| l == "export ALPHA=second"),
        "{text:?}"
    );
}

/// The two listing forms: a valued row keeps `export NAME=value`, the
/// attribute-only row prints `export NAME` with no `=` (task #768; bash's
/// `export FOO; export` answers `declare -x FOO`, the format is #769's subject).
#[test]
fn list_exports_renders_both_forms() {
    let mut state = ShellState::new();
    state.set_export(s(b"VALUED"), ImportedStr::shell(s(b"bar")));
    state.mark_exported(&s(b"ATTRIBUTE"));
    let out = capture_stdout(|| {
        state.list_exports().unwrap();
    });
    let text = std::str::from_utf8(&out).unwrap();
    assert!(text.lines().any(|l| l == "export VALUED=bar"), "{text:?}");
    assert!(text.lines().any(|l| l == "export ATTRIBUTE"), "{text:?}");
    assert!(
        !text.lines().any(|l| l == "export ATTRIBUTE="),
        "the attribute-only row carries no `=`: {text:?}"
    );
}
