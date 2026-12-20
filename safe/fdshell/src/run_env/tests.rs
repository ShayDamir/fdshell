#![allow(clippy::unwrap_used)]
use alloc::vec;
use alloc::vec::Vec;

use sys::fork_cell::ForkCell;
use sys::{ImportedStr, Origin, Position, ScriptText, ShortCStr, Trace};

use crate::intercept::getopts::DEFAULT_OPTIND;
use crate::mask::MaskBit;
use crate::mask::MaskBit::{Quoted, Unquoted};
use crate::parse::{Assign, BuiltinPrefix, CommandLine};
use crate::state::ShellState;

use super::{EnvAssign, apply, apply_child, drop_new_exports, expand, restore};

fn cell_with(pairs: &[(&str, &str)]) -> ForkCell<ShellState> {
    let mut state = ShellState::new();
    for (name, value) in pairs {
        let n = ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap();
        let v = ShortCStr::from_vec(value.as_bytes().to_vec()).unwrap();
        state.set_var(n, ImportedStr::new(v, Trace::boundary(Origin::Shell)));
    }
    ForkCell::new(state)
}

fn assign(name: &str, value: &str) -> EnvAssign {
    EnvAssign {
        name: ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap(),
        value: ImportedStr::new(
            ShortCStr::from_vec(value.as_bytes().to_vec()).unwrap(),
            Trace::boundary(Origin::Shell),
        ),
    }
}

fn get(cell: &ForkCell<ShellState>, name: &str, map: &str) -> Option<ShortCStr> {
    let state = cell.borrow().unwrap();
    let key = ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap();
    let entry = if map == "strings" {
        state.strings.get(&key).cloned()
    } else {
        // An attribute-only row (task #768) carries no value, so it reads as
        // nothing here — the same answer as a name the table does not hold.
        state.exports.get(&key).cloned().flatten()
    };
    entry.map(|i| i.value)
}

#[test]
fn apply_sets_strings_and_exports() {
    let cell = cell_with(&[]);
    let save = apply(&[assign("FOO", "bar")], &cell).unwrap();
    assert!(save.is_some());
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"bar".into()));
    assert_eq!(get(&cell, "FOO", "exports"), Some(c"bar".into()));
}

#[test]
fn restore_puts_original_value_back() {
    let cell = cell_with(&[("FOO", "old")]);
    let save = apply(&[assign("FOO", "new")], &cell).unwrap();
    restore(save, &cell).unwrap();
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"old".into()));
    assert!(get(&cell, "FOO", "exports").is_none());
}

#[test]
fn restore_puts_back_previous_export() {
    let cell = cell_with(&[("FOO", "old")]);
    {
        let v = cell
            .borrow()
            .unwrap()
            .strings
            .get::<ShortCStr>(&c"FOO".into())
            .unwrap()
            .clone();
        cell.borrow_mut()
            .unwrap()
            .exports
            .insert(c"FOO".into(), Some(v));
    }
    let save = apply(&[assign("FOO", "new")], &cell).unwrap();
    restore(save, &cell).unwrap();
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"old".into()));
    assert_eq!(get(&cell, "FOO", "exports"), Some(c"old".into()));
}

/// A scoped prefix over an **attribute-only** name (`None`, task #768) restores
/// the attribute with no value: bash measures `export FOO; FOO=bar true; env`
/// as **no** `FOO` row after the call returns — the attribute survives the
/// scoped write, the value does not, because the saved row **is** the store's
/// optional row.
#[test]
fn restore_returns_an_attribute_only_name_to_attribute_only() {
    let cell = cell_with(&[]);
    cell.borrow_mut()
        .unwrap()
        .exports
        .insert(c"FOO".into(), None);
    let save = apply(&[assign("FOO", "new")], &cell).unwrap();
    restore(save, &cell).unwrap();
    let state = cell.borrow().unwrap();
    assert_eq!(
        state.exports.get::<ShortCStr>(&c"FOO".into()),
        Some(&None),
        "the attribute is back, with no value"
    );
    assert_eq!(get(&cell, "FOO", "exports"), None, "no value to ship");
}

#[test]
fn restore_removes_var_that_was_not_set() {
    let cell = cell_with(&[]);
    let save = apply(&[assign("NEW", "1")], &cell).unwrap();
    restore(save, &cell).unwrap();
    assert!(get(&cell, "NEW", "strings").is_none());
    assert!(get(&cell, "NEW", "exports").is_none());
}

#[test]
fn restore_saves_first_touch_only() {
    let cell = cell_with(&[("FOO", "orig")]);
    let save = apply(&[assign("FOO", "1"), assign("FOO", "2")], &cell).unwrap();
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"2".into()));
    restore(save, &cell).unwrap();
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"orig".into()));
}

#[test]
fn apply_syncs_ifs_and_restore_reverts_it() {
    let cell = cell_with(&[]);
    let save = apply(&[assign("IFS", ":")], &cell).unwrap();
    assert_eq!(cell.borrow().unwrap().ifs.as_bytes().unwrap_or(&[]), b":");
    restore(save, &cell).unwrap();
    assert_eq!(
        cell.borrow().unwrap().ifs.as_bytes().unwrap_or(&[]),
        b" \t\n"
    );
    // The entry restore reaches `IFS` too: the name is seeded in `strings` at
    // the default split set, so the scoped `:` is undone (bash measures the same
    // through `$IFS`). The split-set field above needs `old_ifs` for the same
    // undo — a field is not a per-name entry.
    assert_eq!(get(&cell, "IFS", "strings"), Some(c" \t\n".into()));
}

/// Mirrors `apply_syncs_ifs_and_restore_reverts_it` for the `OPTIND` counter
/// field (task #593). The cursor extension is task #590 §3.2: the apply goes
/// through `set_var`, which resets the cursor (bash measures `OPTIND=1 f` as a
/// re-read from the word's start), and the restore reverts the counter **only**
/// — it never carried the cursor.
#[test]
fn apply_syncs_optind_and_restore_reverts_it() {
    let cell = cell_with(&[]);
    cell.borrow_mut().unwrap().optchar = 2;
    let save = apply(&[assign("OPTIND", "3")], &cell).unwrap();
    assert_eq!(cell.borrow().unwrap().optind, 3, "set_var synced it");
    assert_eq!(
        cell.borrow().unwrap().optchar,
        0,
        "and the setter reset the cursor"
    );
    restore(save, &cell).unwrap();
    assert_eq!(get(&cell, "OPTIND", "strings"), Some(c"1".into()));
    assert_eq!(cell.borrow().unwrap().optind, DEFAULT_OPTIND);
    assert_eq!(
        cell.borrow().unwrap().optchar,
        0,
        "the restore did not put the mid-cluster cursor back"
    );
}

/// The driving pin: the entry loop restores through `set_var` and so syncs the
/// field **only when an entry existed**; the `None` branch removes the name
/// without the setter, and bash reaches exactly that branch after
/// `unset OPTIND` (bash measures `[]` for the name, task #593).
#[test]
fn restore_reverts_the_counter_when_the_name_was_unbound() {
    let cell = cell_with(&[]);
    cell.borrow_mut().unwrap().unset_var(&c"OPTIND".into());
    // Mid-cluster when the scoped assignment arrives (task #590 §3.2): the
    // apply's setter resets the cursor and no frame carries it back.
    cell.borrow_mut().unwrap().optchar = 2;
    let save = apply(&[assign("OPTIND", "3")], &cell).unwrap();
    assert_eq!(cell.borrow().unwrap().optind, 3, "set_var synced it");
    assert_eq!(cell.borrow().unwrap().optchar, 0, "and reset the cursor");
    restore(save, &cell).unwrap();
    assert!(get(&cell, "OPTIND", "strings").is_none(), "bash answers []");
    assert_eq!(cell.borrow().unwrap().optind, DEFAULT_OPTIND);
    assert_eq!(
        cell.borrow().unwrap().optchar,
        0,
        "the cursor was never carried"
    );
}

#[test]
fn empty_env_applies_nothing_and_restore_is_a_noop() {
    let cell = cell_with(&[("FOO", "old")]);
    let save = apply(&Vec::new(), &cell).unwrap();
    assert!(save.is_none());
    restore(None, &cell).unwrap();
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"old".into()));
}

#[test]
fn apply_child_sets_strings_and_exports() {
    let cell = cell_with(&[]);
    apply_child(&[assign("FOO", "bar")], &cell).unwrap();
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"bar".into()));
    assert_eq!(get(&cell, "FOO", "exports"), Some(c"bar".into()));
}

/// A `CommandLine` carrying exactly one scoped prefix word `name=value` with
/// the given per-byte value mask; everything else is inert.
fn cmd_with_assign(name: &str, value: &str, mask: Vec<MaskBit>) -> CommandLine {
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: ShortCStr::from_vec(b"cmd".to_vec()).unwrap(),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![Assign {
            name: ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap(),
            value: ShortCStr::from_vec(value.as_bytes().to_vec()).unwrap(),
            mask,
            spans: vec![],
        }],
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

/// The value a scoped prefix stores in the shell's environment: expand, apply,
/// read back.
fn expanded_value(name: &str, value: &str, mask: Vec<MaskBit>) -> ShortCStr {
    let cell = cell_with(&[]);
    let cl = cmd_with_assign(name, value, mask);
    let text = ScriptText::new(
        ShortCStr::from_vec(b"cmd".to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    );
    let env = expand(&cl, &text, &cell).unwrap();
    apply(&env, &cell).unwrap();
    get(&cell, name, "strings").unwrap()
}

#[test]
fn expand_expands_value_words_against_state() {
    let cell = cell_with(&[("A", "1")]);
    let cl = CommandLine {
        prefix: BuiltinPrefix::None,
        command: ShortCStr::from_vec(b"cmd".to_vec()).unwrap(),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![Assign {
            name: ShortCStr::from_vec(b"FOO".to_vec()).unwrap(),
            value: ShortCStr::from_vec(b"$A".to_vec()).unwrap(),
            mask: vec![Unquoted; 2],
            spans: vec![],
        }],
        args: vec![],
        args_mask: vec![],
        args_span: vec![],
        args_quoted: vec![],
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    };
    let text = ScriptText::new(
        ShortCStr::from_vec(b"FOO=$A cmd".to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    );
    let env = expand(&cl, &text, &cell).unwrap();
    assert_eq!(env.len(), 1);
    let applied = apply(&env, &cell).unwrap();
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"1".into()));
    restore(applied, &cell).unwrap();
}

/// Task #217: the value word is expanded with **its own** quote mask. The two
/// assertions are each other's mutant kill — a `&[]` literal (the old bug)
/// folds the quoted pair and fails the first, and an all-`true` mask folds
/// nothing and fails the second.
#[test]
fn expand_uses_the_value_words_own_quote_mask() {
    assert_eq!(
        expanded_value("x", "a\\ b", vec![Quoted; 4]),
        c"a\\ b".into()
    );
    assert_eq!(
        expanded_value("x", "a\\ b", vec![Unquoted; 4]),
        c"a b".into()
    );
}

/// The mask changes folding only: a quoted value word is stored whole, with no
/// field splitting and no pathname expansion (`x="a b"` keeps its space,
/// `x="*"` stays the literal star).
#[test]
fn expand_stores_the_quoted_value_whole() {
    assert_eq!(expanded_value("x", "a b", vec![Quoted; 3]), c"a b".into());
    assert_eq!(expanded_value("x", "*", vec![Quoted]), c"*".into());
}

/// The store split of the omitted-command-name arm (POSIX 2.9.1: "the shell
/// variables but not the execution environment shall be adjusted", task #428):
/// the apply's `strings` half — and the `ifs` field it syncs — persists, and
/// every export the apply **added** is put back. A name already visible to a
/// child (an `exports` entry, or an allowed row of the inherited `environ`)
/// keeps its new value. Each pin asserts both stores, so neither half is
/// equivalent-mutant food.
#[test]
fn drop_new_exports_keeps_the_shell_store_and_undoes_a_fresh_export() {
    let cell = cell_with(&[]);
    let save = apply(&[assign("VAR", "x")], &cell).unwrap();
    drop_new_exports(save, &cell).unwrap();
    assert_eq!(get(&cell, "VAR", "strings"), Some(c"x".into()));
    assert_eq!(get(&cell, "VAR", "exports"), None);
}

#[test]
fn drop_new_exports_keeps_a_name_the_shell_already_exported() {
    let cell = cell_with(&[("VAR", "y")]);
    {
        let v = cell
            .borrow()
            .unwrap()
            .strings
            .get::<ShortCStr>(&c"VAR".into())
            .unwrap()
            .clone();
        cell.borrow_mut()
            .unwrap()
            .exports
            .insert(c"VAR".into(), Some(v));
    }
    let save = apply(&[assign("VAR", "x")], &cell).unwrap();
    drop_new_exports(save, &cell).unwrap();
    assert_eq!(get(&cell, "VAR", "strings"), Some(c"x".into()));
    assert_eq!(get(&cell, "VAR", "exports"), Some(c"x".into()));
}

#[test]
fn drop_new_exports_keeps_a_name_the_inherited_environment_carried() {
    let cell = cell_with(&[]);
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((c"HOME".into(), c"/home".into()));
    let save = apply(&[assign("HOME", "y")], &cell).unwrap();
    drop_new_exports(save, &cell).unwrap();
    assert_eq!(get(&cell, "HOME", "strings"), Some(c"y".into()));
    assert_eq!(get(&cell, "HOME", "exports"), Some(c"y".into()));
}

#[test]
fn drop_new_exports_undoes_an_inherited_name_the_env_filter_denies() {
    let cell = cell_with(&[]);
    {
        let mut state = cell.borrow_mut().unwrap();
        state.environ.push((c"FOO".into(), c"old".into()));
        state.env_filter.deny.push(c"FOO".into());
    }
    let save = apply(&[assign("FOO", "x")], &cell).unwrap();
    drop_new_exports(save, &cell).unwrap();
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"x".into()));
    assert_eq!(get(&cell, "FOO", "exports"), None);
}

#[test]
fn drop_new_exports_persists_the_ifs_entry_and_the_split_field() {
    let cell = cell_with(&[]);
    let save = apply(&[assign("IFS", ":")], &cell).unwrap();
    drop_new_exports(save, &cell).unwrap();
    assert_eq!(get(&cell, "IFS", "strings"), Some(c":".into()));
    assert_eq!(cell.borrow().unwrap().ifs.as_bytes().unwrap_or(&[]), b":");
    assert_eq!(get(&cell, "IFS", "exports"), None);
}

/// The same arm for the `OPTIND` mirror: the omitted-command-name path **keeps**
/// what the apply moved — entry and counter — and only drops the fresh export
/// (POSIX 2.9.1, task #428); the asymmetry with `restore` stays written down
/// (task #593).
#[test]
fn drop_new_exports_keeps_the_optind_entry_and_the_counter() {
    let cell = cell_with(&[]);
    cell.borrow_mut().unwrap().optchar = 2; // mid-cluster (task #590 §3.2)
    let save = apply(&[assign("OPTIND", "3")], &cell).unwrap();
    assert_eq!(
        cell.borrow().unwrap().optchar,
        0,
        "the apply's setter reset the cursor"
    );
    drop_new_exports(save, &cell).unwrap();
    assert_eq!(get(&cell, "OPTIND", "strings"), Some(c"3".into()));
    assert_eq!(
        cell.borrow().unwrap().optind,
        3,
        "the arm keeps the counter it moved"
    );
    assert_eq!(get(&cell, "OPTIND", "exports"), None);
    assert_eq!(
        cell.borrow().unwrap().optchar,
        0,
        "and keeps the cursor it reset"
    );
}

#[test]
fn drop_new_exports_of_nothing_leaves_both_stores() {
    let cell = cell_with(&[("FOO", "old")]);
    let save = apply(&Vec::new(), &cell).unwrap();
    assert!(save.is_none());
    drop_new_exports(None, &cell).unwrap();
    drop_new_exports(save, &cell).unwrap();
    assert_eq!(get(&cell, "FOO", "strings"), Some(c"old".into()));
    assert_eq!(get(&cell, "FOO", "exports"), None);
}
