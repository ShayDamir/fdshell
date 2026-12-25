// mutants: -C --lib -C --test -C random -- -E 'test(/^random::/) | binary(random)'

//! `$RANDOM`: the pseudo-random number bash's prompt decorators draw, owned here.
//! The parameter layer's name gate (`substitute/resolve/param_name.rs`) claims the
//! name and answers a draw per reference; this module owns the generator, the seeds
//! and the rules — the `winsize.rs` shape (module doc = the rule list, the syscall
//! only ever through `sys`, the rules as in-process data).
//!
//! Every rule is a bash 5.3.9 measurement on this box (2026-11-25; README owns the
//! user wording), except the generator itself: bash's LCG numbers can never match,
//! only determinism under a given seed is comparable, so **only a seeded generator
//! has pinnable numbers** (LESSONS: "Only a seeded generator has pinnable numbers").
//!
//! The rules, in one list:
//!
//! * One reference, one draw. The range is bash's measured `0..=32767`, decimal, no
//!   leading zeros; `"$RANDOM$RANDOM"` is two draws.
//! * The generator is SplitMix64 (no libc, `no_std`, seed 0 works) over the state
//!   field, output `mod 32768`.
//! * The startup seed is the entropy pool through [`sys::getrandom`] with
//!   `GRND_NONBLOCK` — bash's own startup seed is time+pid and never blocks, and a
//!   shell must not block on an uninitialised pool — and the documented fallback is
//!   the pid (README Randomness).
//! * An **assignment** seeds: every write path lands in `state/setters/vars.rs`'s
//!   one setter entry (`let` and `((RANDOM=…))` included), and it seeds from the
//!   value's numeric value — bash's assign-hook shape, its IFS/OPTIND syncs' shape.
//!   An **array-element** write does not seed (measured), and neither does an
//!   inherited environment row.
//! * After `unset RANDOM` the name **stops being special** — the flag goes, the
//!   generator is reseeded from entropy (bash's detach callback does reseed, and
//!   nothing observes it) — and re-assignment does not restore it: the name reads as
//!   a plain variable from then on (measured).
//! * Every fork that keeps running shell code reseeds its child (`$( … )`, a
//!   pipeline stage, a `&` job, a `wait` arm) — bash reseeds each of these, measured;
//!   the parent's sequence continues unaffected.
//! * Every reference **records** its draw ([`ShellState::random_value`]), and the
//!   readers that reach the store show that record: the `set` listing lists the
//!   drawn value and never draws (measured), and `export NAME` is itself a
//!   reference, so it draws and exports the draw (measured); the assignment
//!   form `export NAME=value` seeds from the operand and then draws, so the
//!   exported and listed value is the draw, not the operand (task #790).
//!   `${#RANDOM}` and
//!   `$((RANDOM))` reach the parameter layer through `resolve.rs::var_value` and
//!   answer the draw too (task #659) — bash agrees on all four rows.

use core::fmt::Write;

use error_stack::{Report, ResultExt};

use sys::ImportedStr;
use sys::ShortCStr;
use sys::env::getpid;
use sys::fork_cell::ForkCell;
use sys::getrandom::{GRND_NONBLOCK, fill};

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

/// SplitMix64's step and avalanche constants, and the modulus that lands the draw
/// in bash's measured range `0..=32767`.
const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;
const MIX_A: u64 = 0xbf50_529d_b4ee_2b47;
const MIX_B: u64 = 0x94d0_49bb_1331_11eb;
const MODULUS: u64 = 32_768;

/// The seed of a fresh shell, spelled out by `state/ctor.rs::build()`: the entropy
/// pool, and the pid when the pool answers — the documented fallback, never taken on
/// a box whose pool is initialised, and pinned by `random/tests.rs`'s
/// `the_entropy_path_is_fresh_each_call` (two calls answer different numbers, which a
/// constant seed fails).
pub(crate) fn startup_seed() -> u64 {
    entropy_seed().unwrap_or_else(|| getpid().as_raw() as u64)
}

/// One reference's answer: the next draw, rendered decimal (the render itself has no
/// leading zeros), and **recorded** in the state so the store-reading readers can
/// show it (task #659). The gate in `resolve/param_name.rs` has claimed the name
/// before this runs, so a draw here is always a number.
pub(crate) fn reference(state: &ShellState) -> Result<ShortCStr, Report<ResolveError>> {
    let mut out = ShortCStr::new();
    core::write!(out, "{}", draw(state)).change_context(ResolveError::Never)?;
    *state.random_value.borrow_mut() = out.clone();
    Ok(out)
}

/// The value the store-reading readers show for a claimed name — the **recorded**
/// draw, or `None` when nothing has been drawn yet (bash's `set` lists the assigned
/// bytes before the first read and the drawn number after it, measured; the listing
/// itself never draws). A forked child inherits the record, which is what bash's
/// subshell row measures.
pub(crate) fn recorded(state: &ShellState) -> Option<ShortCStr> {
    let drawn = state.random_value.borrow();
    (!drawn.is_empty()).then(|| drawn.clone())
}

/// The setter's seed hook (bash's assign hook): the value's numeric value becomes the
/// generator's seed. Only a **seeded** generator has pinnable numbers, so the seeded
/// rows in the tests pin exact bytes and the random-seed rows pin properties.
pub(crate) fn assign_seed(state: &mut ShellState, value: &ImportedStr) {
    state.random_seed.set(numeric_seed(&value.value));
}

/// The `unset RANDOM` hook: the name stops being bash's special name (the flag is
/// data — the gate stops claiming it), and the generator is reseeded from entropy,
/// bash's detach callback. Nothing observes the reseed — by measurement the name is
/// plain afterwards — but the order is the measurement's, not the author's.
pub(crate) fn deregister(state: &mut ShellState) {
    state.random_registered.set(false);
    if let Some(seed) = entropy_seed() {
        state.random_seed.set(seed);
    }
}

/// The fork rule: the four child branches that keep running shell code call this
/// before anything runs (one `getrandom` each, against bash's per-subshell reseed). A
/// failing draw keeps the inherited state — better than blocking, the same reason the
/// startup seed asks for `GRND_NONBLOCK`. The borrow is scoped to this call (LESSONS:
/// "Never hold a ForkCell borrow across a recursive call that re-borrows").
pub(crate) fn reseed_after_fork(cell: &ForkCell<ShellState>) {
    let seed = entropy_seed();
    if let Some(seed) = seed {
        // The `Cell` field is why a shared borrow is enough here.
        if let Ok(state) = cell.borrow() {
            state.random_seed.set(seed);
        }
    }
}

/// The one entropy draw, only ever through the `sys` wrapper (this crate cannot call
/// libc): eight fresh bytes, and a read of at most 256 bytes from an initialised pool
/// is always complete, so the count needs no check. `None` is the fallback's signal.
fn entropy_seed() -> Option<u64> {
    let mut buf = [0u8; 8];
    fill(&mut buf, GRND_NONBLOCK).ok()?;
    Some(u64::from_le_bytes(buf))
}

/// fdshell's own seed mapping — bash's measured agreement is the one class that
/// carries over: a non-numeric value seeds 0. Otherwise the value parses as a signed
/// integer and wraps into the u64 state; bash's own wrap classes (its `2^32 ≡ 0`) are
/// its LCG's, pinned here as fdshell's (unit pins; integration tests run twice).
fn numeric_seed(text: &ShortCStr) -> u64 {
    text.parse::<i64>().map(|v| v as u64).unwrap_or(0)
}

/// The generator step: advance the state, mix, take bash's range. The `Cell` fields
/// are why the reference path can run under a shared borrow of the state.
fn draw(state: &ShellState) -> u32 {
    let next = state.random_seed.get().wrapping_add(GOLDEN);
    state.random_seed.set(next);
    (mix(next) % MODULUS) as u32
}

fn mix(z: u64) -> u64 {
    let a = (z ^ (z >> 30)).wrapping_mul(MIX_A);
    let b = (a ^ (a >> 27)).wrapping_mul(MIX_B);
    b ^ (b >> 31)
}

#[cfg(test)]
mod tests;
