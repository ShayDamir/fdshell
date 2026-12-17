//! The parameter-name gate's `RANDOM` rows (task #651): the gate claims the name
//! only while the registration flag is on, and every family that reaches the gate
//! answers a draw — one per reference. Numbers are fdshell's own and are pinned
//! only after a seed (LESSONS: "Only a seeded generator has pinnable numbers");
//! bash's numbers are its LCG's and are never pinned here.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use alloc::vec::Vec;
use core::ffi::CStr;
use hashbrown::HashMap;

use sys::ExportedFd;
use sys::ImportedStr;
use sys::Pid;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::substitute_arg;

/// Seed through the production setter entry (`state/setters/vars.rs`), so the
/// assignment hook that bash measures runs, and put the state in a `ForkCell` the
/// way every substitution path holds it.
fn seeded(seed: &'static CStr) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_var(
        ShortCStr::from(c"RANDOM"),
        ImportedStr::shell(ShortCStr::from(seed)),
    );
    cell
}

fn nounset(cell: ForkCell<ShellState>) -> ForkCell<ShellState> {
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    cell
}

/// One word through the full substitution path — the gate is inside it. `mask` is
/// the word's quote mask, parallel to the text (empty mask: nothing quoted).
fn expand(cell: &ForkCell<ShellState>, arg: &'static CStr, mask: &[MaskBit]) -> Vec<u8> {
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let (res, _) = substitute_arg(&ShortCStr::from(arg), mask, &[], &mut cache, cell).unwrap();
    res.as_bytes().unwrap().to_vec()
}

fn stored(cell: &ForkCell<ShellState>) -> Option<Vec<u8>> {
    cell.borrow()
        .unwrap()
        .strings
        .get(&ShortCStr::from(c"RANDOM"))
        .map(|v| v.value.as_bytes().unwrap().to_vec())
}

/// The gate claims `RANDOM` only while the registration flag is on: seeded, the
/// name answers a draw; after `unset RANDOM` the name is a plain variable and the
/// store answers (the store row is what the setter wrote, never a draw).
#[test]
fn the_gate_claims_the_name_only_while_registered() {
    let cell = seeded(c"5");
    assert!(
        cell.borrow()
            .unwrap()
            .is_param_name(&ShortCStr::from(c"RANDOM")),
        "registered: the gate claims the name"
    );
    assert_eq!(expand(&cell, c"$RANDOM", &[]), b"14187");

    cell.borrow_mut()
        .unwrap()
        .unset_var(&ShortCStr::from(c"RANDOM"));
    assert!(
        !cell
            .borrow()
            .unwrap()
            .is_param_name(&ShortCStr::from(c"RANDOM")),
        "deregistered: the name is an ordinary variable again"
    );
    assert_eq!(expand(&cell, c"$RANDOM", &[]), b"");
    // A plain name never reaches the gate, registered flag or not.
    assert!(
        !cell
            .borrow()
            .unwrap()
            .is_param_name(&ShortCStr::from(c"hello"))
    );
}

/// `$RANDOM` and `${RANDOM}` share the gate, so they share the generator: one
/// reference, one draw, in reference order (the sequence is pinned after a seed).
#[test]
fn dollar_and_braced_reference_answer_the_seeded_draw() {
    let cell = seeded(c"5");
    assert_eq!(expand(&cell, c"$RANDOM", &[]), b"14187");
    assert_eq!(expand(&cell, c"${RANDOM}", &[]), b"32549");
    assert_eq!(expand(&cell, c"$RANDOM$RANDOM", &[]), b"290246841");
}

/// The cap covers `RANDOM` as it covers every other name: a `$` whose own region
/// ends at the `$` starts no reference, so nothing is a reference and the text
/// stays literal — bash prints `$RANDOM` the same way.
#[test]
fn region_cap_leaves_the_reference_literal() {
    let cell = seeded(c"5");
    // `"$"RANDOM`: the trigger byte sits in a region of its own (the quote pair
    // around it), the six name bytes are outside it.
    let mask = [
        MaskBit::Quoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
    ];
    assert_eq!(expand(&cell, c"$RANDOM", &mask), b"$RANDOM");
}

/// `set -u` never bails while the name is registered — the reference is never
/// unbound (bash agrees) — and bails as soon as `unset RANDOM` has ended the
/// registration (the rc of the bail is the integration file's, per mode).
#[test]
fn nounset_never_bails_while_registered_and_bails_after_unset() {
    let cell = nounset(seeded(c"5"));
    assert_eq!(expand(&cell, c"$RANDOM", &[]), b"14187");

    let cell = nounset(seeded(c"5"));
    cell.borrow_mut()
        .unwrap()
        .unset_var(&ShortCStr::from(c"RANDOM"));
    let e = substitute_arg(
        &ShortCStr::from(c"$RANDOM"),
        &[],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(
        matches!(e.current_context(), ResolveError::UnboundVariable { .. }),
        "the name is a plain variable now, and `set -u` reports it"
    );
    // Without `set -u` the same read is the empty string at rc 0 (bash too).
    let cell = seeded(c"5");
    cell.borrow_mut()
        .unwrap()
        .unset_var(&ShortCStr::from(c"RANDOM"));
    assert_eq!(expand(&cell, c"$RANDOM", &[]), b"");
}

/// The assignment seeds: two shells seeded with the same value answer the same
/// sequence, and a different seed answers a different one. The setter is the only
/// seed entry, so every write path lands here (`let`, `(( … ))`, `export NAME=v`).
#[test]
fn an_assignment_seeds_through_the_setter() {
    assert_eq!(expand(&seeded(c"5"), c"$RANDOM", &[]), b"14187");
    assert_eq!(expand(&seeded(c"5"), c"$RANDOM", &[]), b"14187");
    assert_eq!(expand(&seeded(c"7"), c"$RANDOM", &[]), b"31261");
}

/// `unset RANDOM` ends the registration, so the name reads as an ordinary
/// variable — empty here — and a later assignment is a plain value, not a seed:
/// the reference answers the literal `7` (measured in bash).
#[test]
fn unset_random_is_empty_and_a_later_assignment_reads_the_literal() {
    let cell = seeded(c"7");
    cell.borrow_mut()
        .unwrap()
        .unset_var(&ShortCStr::from(c"RANDOM"));
    assert_eq!(expand(&cell, c"$RANDOM", &[]), b"");

    cell.borrow_mut().unwrap().set_var(
        ShortCStr::from(c"RANDOM"),
        ImportedStr::shell(ShortCStr::from(c"7")),
    );
    assert_eq!(expand(&cell, c"$RANDOM", &[]), b"7");
}

/// `:=` consults the gate before writing: a parameter name has no slot to write
/// into, so the arm prints the draw and leaves the store row exactly as the seed
/// assignment left it.
#[test]
fn colon_assign_prints_the_draw_and_writes_nothing() {
    let cell = seeded(c"5");
    assert_eq!(expand(&cell, c"${RANDOM:=q}", &[]), b"14187");
    assert_eq!(stored(&cell).as_deref(), Some(&b"5"[..]));
}

/// The colon and pattern families read the value through the shared lookup, so
/// they see the draw too: `:+` answers its word because the draw is set and
/// non-empty, `:-` and `:?` answer the draw, a pattern that does not match leaves
/// the draw whole. Each row seeds first and pins its own number.
#[test]
fn the_colon_and_pattern_families_see_the_draw() {
    assert_eq!(expand(&seeded(c"5"), c"${RANDOM:+x}", &[]), b"x");
    assert_eq!(expand(&seeded(c"5"), c"${RANDOM:-q}", &[]), b"14187");
    assert_eq!(expand(&seeded(c"5"), c"${RANDOM:?m}", &[]), b"14187");
    assert_eq!(expand(&seeded(c"5"), c"${RANDOM#9}", &[]), b"14187");
    // The second reference of one word is the second draw of the seed.
    let cell = seeded(c"5");
    assert_eq!(expand(&cell, c"${RANDOM:?m} ${RANDOM:+x}", &[]), b"14187 x");
}

/// The gate claims the degenerate name `!` as the parameter `$!` (task #742):
/// the length arm measures the seeded pid, answers `0` with no job, and `set -u`
/// never bails the job-less `${#!}` (bash measures it `0` under `set -u` too).
/// The value arm's rows (pid through `:-`, the word through `:+`) live in
/// `src/substitute/tests.rs` and `tests/unset_expand.rs`.
#[test]
fn the_gate_claims_the_bang_as_the_last_background_pid() {
    let cell = seeded(c"5");
    assert!(
        cell.borrow().unwrap().is_param_name(&ShortCStr::from(c"!")),
        "the gate claims the degenerate name"
    );
    cell.borrow_mut().unwrap().last_bg_pid = Some(Pid::from_raw(4242));
    assert_eq!(expand(&cell, c"${#!}", &[]), b"4");
    cell.borrow_mut().unwrap().last_bg_pid = None;
    assert_eq!(expand(&cell, c"${#!}", &[]), b"0");
    let cell = nounset(seeded(c"5"));
    assert_eq!(expand(&cell, c"${#!}", &[]), b"0");
}
