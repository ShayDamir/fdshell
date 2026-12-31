#![allow(clippy::unwrap_used)]
use alloc::{vec, vec::Vec};

use sys::Origin;
use sys::fork_cell::ForkCell;
use sys::signalfd::{SIGPIPE, SIGUSR1};

use crate::command_word::expand;
use crate::intercept::getopts::{DEFAULT_OPTIND, counter};
use crate::mask::MaskBit;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::state::functions::{StoredFunction, UnsetNamespace};

use super::ctor::seeds::{seeded_environ, seeded_strings};
use super::*;

#[test]
fn shift_removes_n_positional() {
    let mut state = ShellState::new();
    state.positional.push_back(ImportedStr::shell(c"a".into()));
    state.positional.push_back(ImportedStr::shell(c"b".into()));
    state.positional.push_back(ImportedStr::shell(c"c".into()));
    state.shift(2);
    assert_eq!(state.positional.len(), 1);
    assert_eq!(
        state.positional.front().unwrap().value.as_bytes().unwrap(),
        b"c"
    );
}

#[test]
fn program_name_defaults_to_fdshell() {
    let state = ShellState::new();
    assert_eq!(
        state.program_name.value.as_bytes().unwrap(),
        b"fdshell".as_slice()
    );
    assert!(matches!(state.program_name.trace.origin, Origin::Shell));
    assert!(state.positional.is_empty());
}

#[test]
fn set_program_name_replaces_it() {
    let mut state = ShellState::new();
    state.set_program_name(ImportedStr::shell(c"s.sh".into()));
    assert_eq!(
        state.program_name.value.as_bytes().unwrap(),
        b"s.sh".as_slice()
    );
}

#[test]
fn set_last_arg_stores_underscore() {
    let mut state = ShellState::new();
    state.set_last_arg(c"w".into());
    let key: ShortCStr = c"_".into();
    let val = state.strings.get(&key).unwrap();
    assert_eq!(val.value.as_bytes().unwrap(), b"w");
}

#[test]
fn clear_last_arg_stores_empty() {
    let mut state = ShellState::new();
    state.set_last_arg(c"w".into());
    state.clear_last_arg();
    let key: ShortCStr = c"_".into();
    let val = state.strings.get(&key).unwrap();
    assert_eq!(val.value.as_bytes().unwrap(), b"");
}

#[test]
fn last_arg_updates_are_gated_inside_eval_frame() {
    let mut state = ShellState::new();
    state.begin_eval();
    assert_eq!(state.eval_depth, 1);
    state.set_last_arg(c"x".into());
    state.clear_last_arg();
    let key: ShortCStr = c"_".into();
    assert!(!state.strings.contains_key(&key));
    state.end_eval();
    assert_eq!(state.eval_depth, 0);
}

#[test]
fn last_arg_updates_resume_after_frame_ends() {
    let mut state = ShellState::new();
    state.begin_eval();
    state.end_eval();
    state.set_last_arg(c"y".into());
    let key: ShortCStr = c"_".into();
    let val = state.strings.get(&key).unwrap();
    assert_eq!(val.value.as_bytes().unwrap(), b"y");
}

#[test]
fn end_eval_saturates_at_zero() {
    let mut state = ShellState::new();
    state.end_eval();
    assert_eq!(state.eval_depth, 0);
}

/// Seeds the function store, which every `unset_name` pin below needs: the
/// namespace choice is only observable from a name that lives there (task #386).
fn with_function(state: &mut ShellState, name: &ShortCStr) {
    let stored = StoredFunction {
        body: ShortCStr::from(c":"),
        redirects: vec![],
    };
    state.functions.insert(name.clone(), stored);
}

/// A name in both stores is a variable first: `unset_name` empties the variable
/// store and leaves the function alone (bash's priority, measured).
#[test]
fn a_name_in_both_stores_loses_the_variable_and_keeps_the_function() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"f");
    state.set_var(name.clone(), ImportedStr::shell(c"V".into()));
    with_function(&mut state, &name);
    state.unset_name(&name);
    assert!(
        !state.strings.contains_key(&name),
        "the variable is what goes"
    );
    assert!(state.functions.contains_key(&name), "the function stays");
}

/// A name no variable store holds is a function, and `unset_name` removes it —
/// the row that made this a bug, and the pin killing an "always variable"
/// predicate.
#[test]
fn a_name_only_the_function_store_has_is_removed() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"f");
    with_function(&mut state, &name);
    state.unset_name(&name);
    assert!(!state.functions.contains_key(&name));
}

/// The export attribute is one of the stores the delete path owns, so a name
/// living there is a variable and its function stays.
#[test]
fn the_export_attribute_is_a_variable_so_the_function_stays() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"f");
    state
        .exports
        .insert(name.clone(), Some(ImportedStr::shell(c"V".into())));
    with_function(&mut state, &name);
    state.unset_name(&name);
    assert!(!state.exports.contains_key(&name), "the export goes");
    assert!(state.functions.contains_key(&name));
}

/// The inherited `environ` row is one of the stores the delete path owns, so a
/// name inherited from the parent is a variable and its function stays.
#[test]
fn the_inherited_environment_is_a_variable_so_the_function_stays() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"f");
    state.environ.push((name.clone(), ShortCStr::from(c"V")));
    with_function(&mut state, &name);
    state.unset_name(&name);
    assert!(
        !state.environ.iter().any(|(k, _)| *k == name),
        "the row goes"
    );
    assert!(state.functions.contains_key(&name));
}

/// `IFS` is a variable for `unset` **while a store holds it** — the startup seed
/// (task #388) puts the name in `strings`, so the store half of the predicate
/// answers here, the variable branch is taken and a function named `IFS` survives
/// `unset IFS` (bash, measured, task #386). The `ifs` field is the branch's
/// evidence: the sync ran, so the predicate did answer through a store. The sibling
/// pin below is the other half — no store holds the name any more.
#[test]
fn ifs_is_a_variable_so_a_function_named_ifs_stays() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"IFS");
    state.ifs = ShortCStr::from(c",");
    with_function(&mut state, &name);
    state.unset_name(&name);
    assert_eq!(
        state.ifs,
        ShellState::default_ifs(),
        "the IFS sync ran, so the variable branch was taken"
    );
    assert!(state.functions.contains_key(&name));
}

/// The state-dependent half of the same rule (task #512, measured in both shells):
/// the first `unset IFS` leaves the function alone, and the **second** — with no
/// store holding the name since the first took the seed away — removes it, because
/// that is where bash's "and if that fails, tries to unset a function" applies.
/// The `ifs` marker is a **branch probe**: `unset_var`'s single-name sync is the
/// only thing that moves the field, so a marker that survives proves the function
/// branch ran (a resurrected unconditional `IFS` clause is caught here). In the real
/// shell the field and the store entry agree, so this exact pairing — a non-default
/// marker with no entry behind it — is synthetic.
#[test]
fn once_no_store_holds_ifs_the_function_goes_too() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"IFS");
    with_function(&mut state, &name);
    state.unset_name(&name);
    assert!(!state.strings.contains_key(&name), "the seed is gone");
    assert!(
        state.functions.contains_key(&name),
        "the seed was the variable, so the function stays"
    );
    state.ifs = ShortCStr::from(c",");
    state.unset_name(&name);
    assert!(
        !state.functions.contains_key(&name),
        "bash removes the function on the second unset"
    );
    assert!(
        state.ifs.eq_bytes(b","),
        "the field keeps the marker: no sync on the function branch"
    );
}

/// A name in neither store is a silent no-op in both directions: no removal, no
/// panic (bash validates no `unset` operand at all). Both stores are named by
/// entry, not by size — the `IFS` seed is in `strings` from startup (task #388),
/// so a size assertion would be about the seed, not about this no-op.
#[test]
fn an_unbound_name_leaves_both_stores_alone() {
    let mut state = ShellState::new();
    let kept = ShortCStr::from(c"f");
    with_function(&mut state, &kept);
    let absent = ShortCStr::from(c"absent");
    state.unset_name(&absent);
    assert!(state.functions.contains_key(&kept), "nothing was removed");
    assert!(!state.strings.contains_key(&absent), "nothing was removed");
    assert!(!state.exports.contains_key(&absent), "nothing was removed");
}

/// The value of a name's `exports` row, `None` when the name carries nothing there.
fn exported(state: &ShellState, name: &ShortCStr) -> Option<Vec<u8>> {
    state
        .exports
        .get(name)
        .and_then(Option::as_ref)
        .map(|value| value.value.as_bytes().unwrap().to_vec())
}

/// An assignment to a name that **carries** the export attribute updates the row
/// the child sees (task #594): bash keeps one variable with the attribute, so
/// `export FOO=one; FOO=bar; env` answers `FOO=bar` — not the export-time value.
/// The `exports` entry is the carrier the sync reads.
#[test]
fn an_assignment_updates_the_exported_row() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"EXPC");
    state.set_var(name.clone(), ImportedStr::shell(c"one".into()));
    state
        .exports
        .insert(name.clone(), Some(ImportedStr::shell(c"one".into())));
    state.set_var(name.clone(), ImportedStr::shell(c"bar".into()));
    assert_eq!(exported(&state, &name), Some(b"bar".to_vec()));
}

/// The promotion door (task #768): an **attribute-only** row (`None`, a bare
/// `export NAME` on an unset name) plus an assignment answers `Some(value)` —
/// bash keeps one variable with the attribute, so the assignment gives the
/// carried attribute its first value and the child row appears with it.
#[test]
fn an_assignment_promotes_an_attribute_only_row() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"ATRB");
    state.environ.retain(|(k, _)| *k != name);
    state.exports.insert(name.clone(), None);
    state.set_var(name.clone(), ImportedStr::shell(c"bar".into()));
    assert_eq!(
        state.exports.get(&name),
        Some(&Some(ImportedStr::shell(c"bar".into()))),
        "the row is promoted to a value"
    );
    assert_eq!(exported(&state, &name), Some(b"bar".to_vec()));
}

/// An **inherited** row carries the attribute too — `state/ctor/seeds.rs` names it
/// as the carrier of "the parent exported this name" — so an assignment to an
/// inherited name reaches the child with its new value (task #594, bash measured).
#[test]
fn an_assignment_updates_an_inherited_row() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"INHC");
    state
        .environ
        .push((name.clone(), ShortCStr::from(c"inherited")));
    state.set_var(name.clone(), ImportedStr::shell(c"bar".into()));
    assert_eq!(exported(&state, &name), Some(b"bar".to_vec()));
}

/// A name that carries **nothing** stays out of the child environment: the
/// assignment writes the string store only (the #589 zero-row mechanism, task #594).
#[test]
fn an_assignment_to_a_name_carrying_nothing_exports_no_row() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"PLAIN");
    state.environ.retain(|(k, _)| *k != name);
    state.set_var(name.clone(), ImportedStr::shell(c"bar".into()));
    assert_eq!(exported(&state, &name), None, "no exports entry");
}

/// The asymmetry the sync closes, seen from the other side: after an assignment to
/// a carried name, `unset` takes it away from **every** store — the #290 pins keep
/// their meaning because `unset_var` is untouched (task #594).
#[test]
fn an_assignment_and_then_an_unset_leaves_no_store_holding_the_name() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"EXPC");
    state.set_var(name.clone(), ImportedStr::shell(c"one".into()));
    state
        .exports
        .insert(name.clone(), Some(ImportedStr::shell(c"one".into())));
    state.environ.push((name.clone(), ShortCStr::from(c"one")));
    state.set_var(name.clone(), ImportedStr::shell(c"two".into()));
    state.unset_var(&name);
    assert!(!state.strings.contains_key(&name), "the string store");
    assert!(!state.exports.contains_key(&name), "the export attribute");
    assert!(!state.str_arrays.contains_key(&name), "the array store");
    assert!(
        !state.environ.iter().any(|(k, _)| *k == name),
        "the environ row"
    );
}

/// Each option namespace reaches **its own store alone** (task #510, bash
/// 5.3.20 measured): `Function` leaves a variable bound, `Variable` leaves a
/// function defined, and `Auto` **is** [`ShellState::unset_name`] — the same
/// variable-first rule the no-option operands take (task #386).
#[test]
fn each_namespace_reaches_its_own_store_alone() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"n");
    state.set_var(name.clone(), ImportedStr::shell(c"V".into()));
    with_function(&mut state, &name);

    state.unset_in(&name, UnsetNamespace::Function);
    assert!(
        !state.functions.contains_key(&name),
        "`-f` takes the function"
    );
    assert!(
        state.strings.contains_key(&name),
        "and leaves the variable bound"
    );

    with_function(&mut state, &name);
    state.unset_in(&name, UnsetNamespace::Variable);
    assert!(
        !state.strings.contains_key(&name),
        "`-v` takes the variable"
    );
    assert!(
        state.functions.contains_key(&name),
        "and leaves the function defined"
    );

    state.unset_in(&name, UnsetNamespace::Auto);
    assert!(
        !state.functions.contains_key(&name),
        "`Auto` is `unset_name`: no variable left, so the function goes"
    );
}

/// The fresh shell **sets `IFS` to its default value** (POSIX XCU 2.5.1, bash
/// 5.3.9), so `$IFS` answers the default split set bytes whether or not the
/// parent exported the name, and the value's provenance is the shell, not the
/// environment. Without this seed `$IFS` answers empty in a clean environment
/// and the parent's bytes in an inheriting one. `OPTIND` is the store's other
/// startup row (task #589): bash 5.3.9 measures `set` answering `OPTIND=1`, so the
/// seed is a real visible variable — and the store alone, which is why no child
/// environment ever sees the row.
#[test]
fn the_string_store_is_seeded_with_ifs_and_optind() {
    let state = ShellState::new();
    let seed = state.strings.get(&ShortCStr::from(c"IFS")).unwrap();
    assert!(
        seed.value.eq_bytes(b" \t\n"),
        "the default split set, byte for byte"
    );
    assert!(matches!(seed.trace.origin, Origin::Shell));
    let optind = state.strings.get(&ShortCStr::from(c"OPTIND")).unwrap();
    assert!(optind.value.eq_bytes(b"1"), "bash prints `OPTIND=1`");
    assert!(matches!(optind.trace.origin, Origin::Shell));
    assert_eq!(
        seeded_strings().len(),
        2,
        "exactly the two startup seeds, no other row"
    );
    assert!(seeded_strings().contains_key(&ShortCStr::from(c"IFS")));
    assert!(seeded_strings().contains_key(&ShortCStr::from(c"OPTIND")));
}

/// The counter starts at **1** — the value bash measures, and the value the store's
/// startup row prints (task #589). The **cursor starts at 0** (word start — the
/// scan's fresh-read marker, task #590).
#[test]
fn the_counter_starts_at_one() {
    assert_eq!(DEFAULT_OPTIND, 1);
    assert_eq!(ShellState::new().optind, DEFAULT_OPTIND);
    assert_eq!(ShellState::new().optchar, 0);
}

/// `OPTIND=3` through the ordinary assignment path moves the **field** and the
/// visible name together, mirroring the `IFS` sync (task #589).
#[test]
fn an_optind_assignment_moves_the_counter() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"OPTIND");
    state.optchar = 2; // mid-cluster (task #590 §3.2: the assignment resets it)
    state.set_var(name.clone(), ImportedStr::shell(c"3".into()));
    assert_eq!(state.optind, 3, "the exact decimal moves the counter");
    assert!(
        state.strings.get(&name).unwrap().value.eq_bytes(b"3"),
        "the name answers the same value"
    );
    assert_eq!(state.optchar, 0, "and the assignment resets the cursor");
}

/// `unset OPTIND` resets the counter to its default and leaves the name **unbound**
/// — bash 5.3.9 measures `unset OPTIND; echo "[$OPTIND]"` as `[]` while its scan
/// still starts at argument 1 (task #589).
#[test]
fn unset_optind_resets_the_counter_and_loses_the_name() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"OPTIND");
    state.set_var(name.clone(), ImportedStr::shell(c"3".into()));
    state.optchar = 2; // mid-cluster — `unset OPTIND` resets it too (task #590)
    state.unset_var(&name);
    assert_eq!(
        state.optind, DEFAULT_OPTIND,
        "the counter is back at its seed"
    );
    assert!(!state.strings.contains_key(&name), "the name is unbound");
    assert_eq!(
        state.optchar, 0,
        "bash re-reads word 1 from its start after `unset OPTIND` mid-cluster"
    );
}

/// An unparseable value **keeps** the counter (bash's integer `OPTIND` lands on `0`
/// there, yet its scan still starts at argument 1 — measured), while the store keeps
/// the assigned bytes, so `$OPTIND` prints them. The two stores are deliberately
/// split (task #589); bash's arithmetic-evaluator forms are #590's decision.
#[test]
fn an_unparseable_optind_keeps_the_counter_and_shows_the_bytes() {
    let mut state = ShellState::new();
    state.optchar = 2; // mid-cluster (task #590: an assignment resets the cursor)
    state.set_var(c"OPTIND".into(), ImportedStr::shell(c"abc".into()));
    assert_eq!(state.optind, DEFAULT_OPTIND, "the counter keeps its seed");
    assert!(
        state
            .strings
            .get(&ShortCStr::from(c"OPTIND"))
            .unwrap()
            .value
            .eq_bytes(b"abc"),
        "the name keeps the assigned bytes"
    );
    assert_eq!(counter(&ShortCStr::from(c"abc"), DEFAULT_OPTIND), 1);
    assert_eq!(
        state.optchar, 0,
        "the cursor resets on any OPTIND assignment"
    );
}

/// The seed of [`ShellState::ignored_on_entry`] (task #584): the signals the
/// process **started** with already ignored. Rust's own runtime ignores `SIGPIPE`
/// — the fact `unsafe/sys/tests/sigpipe.rs` pins at the `sys` layer — so this seed
/// is not empty the way bash's is, and an ordinary signal stays clear. `trap`'s
/// POSIX entry rule reads exactly this field.
#[test]
fn the_seed_records_the_signals_ignored_on_entry() {
    let state = ShellState::new();
    assert_ne!(state.ignored_on_entry & (1u64 << (SIGPIPE - 1)), 0);
    assert_eq!(state.ignored_on_entry & (1u64 << (SIGUSR1 - 1)), 0);
}

/// The snapshot's `IFS` row keeps its place (the parent's export attribute
/// survives, and bash passes it on) but carries the **default** value; every
/// other row is the parent's. A snapshot without an `IFS` row is returned
/// unchanged — no row means no export (bash measures `grep -c` 0), and the seed
/// of `strings` alone answers `$IFS`.
#[test]
fn the_environ_seed_rewrites_only_the_ifs_row() {
    let snapshot = vec![
        (ShortCStr::from(c"IFS"), ShortCStr::from(c",")),
        (ShortCStr::from(c"PATH"), ShortCStr::from(c"/bin")),
    ];
    let seeded = seeded_environ(snapshot);
    assert_eq!(seeded.len(), 2, "the row stays, only its value moves");
    assert!(value_of(&seeded, b"IFS").unwrap().eq_bytes(b" \t\n"));
    assert!(
        value_of(&seeded, b"PATH").unwrap().eq_bytes(b"/bin"),
        "an unrelated inherited row keeps its value"
    );
    let no_row = seeded_environ(vec![(ShortCStr::from(c"PATH"), ShortCStr::from(c"/bin"))]);
    assert_eq!(no_row.len(), 1, "nothing is added");
    assert!(value_of(&no_row, b"PATH").unwrap().eq_bytes(b"/bin"));
}

fn value_of(rows: &[(ShortCStr, ShortCStr)], name: &[u8]) -> Option<ShortCStr> {
    rows.iter()
        .find(|(key, _)| key.eq_bytes(name))
        .map(|(_, value)| value.clone())
}

/// A command line whose word 0 is raw (unquoted) text and which has no other word
/// — the shape whose expansion produces no field (task #426).
fn word0(command: &str) -> CommandLine {
    let word = ShortCStr::from_vec(command.as_bytes().to_vec()).unwrap();
    CommandLine {
        prefix: BuiltinPrefix::None,
        command_mask: vec![MaskBit::Unquoted; command.len()],
        command_span: vec![],
        command_quoted: false,
        command: word,
        env_assigns: vec![],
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

/// The per-command scratch (task #426). The reap site's value survives the
/// expansion of the word that **ran** the substitution — a `$(false)` in word-0
/// position answers 1 — and `expand`'s top clears both fields, so a substitution
/// recorded for one command never answers for the next: bash's rule is the status
/// of the last substitution performed, 0 when none ran (`$(false); $unset;
/// echo rc=$?` → `rc=0`, measured). Both directions are pinned: the marker is the
/// word's own, the status is the word's own.
#[test]
fn the_word_scratch_is_per_command() {
    let cell = ForkCell::new(ShellState::new());
    expand(&word0("$(false)"), &cell).unwrap();
    assert!(cell.borrow().unwrap().word0_vanished, "no field = no name");
    assert_eq!(
        recorded(&cell),
        Some(1),
        "the value recorded at the reap site survives to the arm"
    );

    // A word that vanishes **without** running a substitution of its own: the
    // marker is set, the recorded status from the earlier word is gone.
    expand(&word0("$unset"), &cell).unwrap();
    assert!(cell.borrow().unwrap().word0_vanished);
    assert_eq!(
        recorded(&cell),
        None,
        "the earlier word's substitution leaked"
    );

    // And a word whose own substitution ran is answered by it again (bash 0).
    expand(&word0("$(true)"), &cell).unwrap();
    assert_eq!(recorded(&cell), Some(0));
}

/// The setter's `HISTSIZE` hook (task #644, measured on bash 5.3.9 this host): an
/// assignment trims the list that is **already there** — three entries, then `HISTSIZE=2`,
/// leaves two — which is why the setter has a hook for this name while every other history
/// name is read live and needs none.
#[test]
fn an_assignment_to_histsize_syncs_the_history_list() {
    let mut state = ShellState::new();
    for word in [c"one", c"two", c"three"] {
        state.history.push_back(ShortCStr::from(word));
    }
    state.set_var(
        ShortCStr::from(c"HISTSIZE"),
        ImportedStr::shell(ShortCStr::from(c"2")),
    );
    assert_eq!(state.history.len(), 2, "the assignment trims what is there");
    assert_eq!(
        state.history.front().unwrap().as_bytes().unwrap(),
        b"two",
        "and it drops the oldest end"
    );
}

/// `RANDOM` has a sync of its own in `setters/vars.rs` (task #651, bash's assign
/// hook): the assignment seeds the generator from the value's numeric value. The
/// sync runs on the **name**, so an ordinary assignment leaves the seed alone — the
/// shape of the `IFS`/`OPTIND`/`HISTSIZE` syncs above — and the store keeps the
/// assigned bytes, which is what the listing and the other store-reading arms show.
#[test]
fn only_a_random_assignment_seeds_the_generator() {
    let mut state = ShellState::new();
    assert!(
        state.random_registered.get(),
        "the name is registered from startup, as bash's is"
    );
    state.set_var(
        ShortCStr::from(c"RANDOM"),
        ImportedStr::shell(ShortCStr::from(c"5")),
    );
    assert_eq!(
        state.random_seed.get(),
        5,
        "the value's numeric value becomes the seed"
    );
    state.set_var(
        ShortCStr::from(c"other"),
        ImportedStr::shell(ShortCStr::from(c"99")),
    );
    assert_eq!(
        state.random_seed.get(),
        5,
        "an ordinary assignment never seeds"
    );
    state.set_var(
        ShortCStr::from(c"RANDOM"),
        ImportedStr::shell(ShortCStr::from(c"abc")),
    );
    assert_eq!(
        state.random_seed.get(),
        0,
        "an unparseable value seeds 0, which is what bash measures"
    );
}

/// The `unset RANDOM` sync (task #651): the first `unset RANDOM` ends bash's
/// startup registration — the name stops being special and re-assigning does not
/// restore it (measured) — and the generator is reseeded from entropy, bash's
/// detach callback, whose number is never pinnable. The sync runs on the name, so
/// unsetting an ordinary name leaves the flag alone; the seed's own rows live in
/// `random/tests.rs`.
#[test]
fn only_a_random_unset_ends_the_registration() {
    let mut state = ShellState::new();
    state.unset_var(&ShortCStr::from(c"other"));
    assert!(
        state.random_registered.get(),
        "an ordinary unset never deregisters"
    );
    state.unset_var(&ShortCStr::from(c"RANDOM"));
    assert!(
        !state.random_registered.get(),
        "the name stops being special"
    );
    state.set_var(
        ShortCStr::from(c"RANDOM"),
        ImportedStr::shell(ShortCStr::from(c"7")),
    );
    assert!(
        !state.random_registered.get(),
        "re-assigning does not restore the registration"
    );
    assert!(
        state
            .strings
            .get(&ShortCStr::from(c"RANDOM"))
            .unwrap()
            .value
            .eq_bytes(b"7"),
        "and the name reads as an ordinary variable from then on"
    );
}

/// The **fresh-shell** row of the same sync (task #789): the name is registered and
/// held by **no** store, so a store-only predicate answers "not a variable",
/// `unset_name` takes the function branch and the registration never ends — the
/// name keeps drawing a number forever. The parameter layer's claim is the fifth
/// arm that makes bash's dynamic variable a variable here, and the second `unset`
/// is the silent no-op the row above names.
#[test]
fn a_fresh_shell_unset_name_ends_the_registration() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"RANDOM");
    assert!(
        state.random_registered.get(),
        "the name is registered from startup, as bash's is"
    );
    let held_by_a_store = state.strings.contains_key(&name)
        || state.str_arrays.contains_key(&name)
        || state.exports.contains_key(&name)
        || state.environ.iter().any(|(k, _)| *k == name);
    assert!(
        !held_by_a_store,
        "the fresh shell's premise: no store holds it"
    );
    state.unset_name(&name);
    assert!(
        !state.random_registered.get(),
        "so the Auto door had to see the parameter layer's claim"
    );
    state.unset_name(&name);
    assert!(
        !state.random_registered.get(),
        "and the second unset deregisters nothing"
    );
}

/// The claim does not leak into the option namespaces (task #789): `-f` names the
/// function store alone, so the registration survives — bash measures the name
/// still drawing a number after `unset -f RANDOM` (2026-12-21).
#[test]
fn the_function_namespace_leaves_the_registration_alone() {
    let mut state = ShellState::new();
    state.unset_in(&ShortCStr::from(c"RANDOM"), UnsetNamespace::Function);
    assert!(
        state.random_registered.get(),
        "`-f` never reaches the parameter layer's claim"
    );
}

/// The edge the changed rule moves onto bash's side (task #789): a function named
/// `RANDOM` **and** the registration on, so the Auto unset takes the variable
/// branch — the registration ends and the function store is never consulted. Bash
/// measures `RANDOM(){ builtin echo F; }; unset RANDOM; printf "[%s]" "$RANDOM";
/// RANDOM` as `[]` then `F` (2026-12-21); the store-only predicate removed the
/// function and kept the flag instead.
#[test]
fn a_function_named_random_survives_the_auto_unset() {
    let mut state = ShellState::new();
    let name = ShortCStr::from(c"RANDOM");
    with_function(&mut state, &name);
    state.unset_name(&name);
    assert!(
        !state.random_registered.get(),
        "the variable branch runs, so the registration ends"
    );
    assert!(
        state.functions.contains_key(&name),
        "and the function store is never consulted"
    );
}

fn recorded(cell: &ForkCell<ShellState>) -> Option<i32> {
    cell.borrow()
        .unwrap()
        .last_substitution
        .as_ref()
        .map(|s| s.exit_code())
}

/// A pid + counter temp dir with its guard: the shared allocator's `Drop` removes
/// it (the LESSONS scratch shape: pids are recycled, so a dir that outlives its
/// process is a later run's inherited dir), and the path travels beside it.
fn temp_dir() -> (std::path::PathBuf, testutil::Scratch) {
    let dir = testutil::scratch("state");
    (dir.to_path_buf(), dir)
}

fn open_dir(path: &std::path::Path) -> sys::LocalFd {
    let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    sys::openat2::open(c.as_c_str(), sys::fcntl::O_DIRECTORY).unwrap()
}

/// The strict resolution base answers the pin when set and `%CWD` when not
/// (task #229): the pin is a frozen clone that `cd` cannot move, and with no
/// pin the base is the `%CWD` fd `cd` re-binds. With neither, no base (the
/// defensive case callers fall back from).
#[test]
fn the_strict_base_answers_the_pin_then_the_cwd() {
    let mut state = ShellState::new();
    assert!(state.strict_base_fd().is_none());
    let (cwd_dir, _cwd_guard) = temp_dir();
    let (pin_dir, _pin_guard) = temp_dir();
    state.insert_cwd(open_dir(&cwd_dir));
    let cwd = state.cwd_fd().unwrap().as_raw();
    assert_eq!(state.strict_base_fd().unwrap().as_raw(), cwd);
    state.strict_dirfd = Some(open_dir(&pin_dir));
    assert_eq!(
        state.strict_base_fd().unwrap().as_raw(),
        state.strict_dirfd.as_ref().unwrap().as_raw()
    );
    assert_ne!(state.strict_base_fd().unwrap().as_raw(), cwd);
}

/// `negate_last_status` (task #96): zero becomes one, every other status
/// becomes zero — a signal death is non-zero, so it becomes zero too.
#[test]
fn negate_last_status_inverts_zero_and_every_nonzero() {
    use sys::siginfo::WaitStatus;
    let mut state = ShellState::new();
    state.record_status(WaitStatus::Exited(0));
    state.negate_last_status();
    assert_eq!(state.last_status, WaitStatus::Exited(1));
    state.record_status(WaitStatus::Exited(2));
    state.negate_last_status();
    assert_eq!(state.last_status, WaitStatus::Exited(0));
    state.record_status(WaitStatus::Signaled(15));
    state.negate_last_status();
    assert_eq!(state.last_status, WaitStatus::Exited(0));
    state.record_status(WaitStatus::Stopped(20));
    state.negate_last_status();
    assert_eq!(state.last_status, WaitStatus::Exited(0));
}

/// Negation keeps `PIPESTATUS` raw: the prefix is untouched and the raw
/// last status rides `pipe_status_last`, so the render still answers the
/// un-negated array. A fresh status write through either door clears the
/// snapshot again.
#[test]
fn negate_last_status_leaves_the_pipestatus_raw() {
    use sys::siginfo::WaitStatus;
    let mut state = ShellState::new();
    state.record_pipeline_statuses(vec![WaitStatus::Exited(1), WaitStatus::Exited(0)]);
    state.negate_last_status();
    assert_eq!(state.last_status, WaitStatus::Exited(1));
    assert_eq!(state.pipe_status_prefix, vec![WaitStatus::Exited(1)]);
    assert_eq!(state.pipe_status_last, Some(WaitStatus::Exited(0)));
    assert_eq!(
        crate::state::shell_arrays::pipestatus::elements(&state),
        vec![sys::ShortCStr::from(c"1"), sys::ShortCStr::from(c"0")]
    );
    state.record_status(WaitStatus::Exited(0));
    assert_eq!(state.pipe_status_last, None);
    state.record_pipeline_statuses(vec![WaitStatus::Exited(1), WaitStatus::Exited(0)]);
    state.negate_last_status();
    assert_eq!(state.pipe_status_last, Some(WaitStatus::Exited(0)));
    state.record_pipeline_statuses(vec![WaitStatus::Exited(3)]);
    assert_eq!(state.pipe_status_last, None);
}

/// The `status_negated` marker (task #96): set by negation, cleared by the
/// next status write through either door — the lifetime `should_exit`
/// consults it for.
#[test]
fn status_negated_marks_only_the_just_negated_status() {
    use sys::siginfo::WaitStatus;
    let mut state = ShellState::new();
    assert!(!state.status_negated);
    state.record_status(WaitStatus::Exited(1));
    state.negate_last_status();
    assert!(state.status_negated);
    state.record_status(WaitStatus::Exited(0));
    assert!(!state.status_negated);
    state.record_pipeline_statuses(vec![WaitStatus::Exited(1)]);
    state.negate_last_status();
    assert!(state.status_negated);
    state.record_pipeline_statuses(vec![WaitStatus::Exited(0)]);
    assert!(!state.status_negated);
}
