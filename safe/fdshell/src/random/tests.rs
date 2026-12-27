#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use alloc::{string::String, vec::Vec};
use core::ffi::CStr;

use hashbrown::HashMap;

use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::state::ShellState;
use crate::substitute::substitute_arg;

/// Seed a fresh shell through the production setter entry (`state/setters/vars.rs`'s
/// hook), so every seeded row below runs the real assign path, not a test stand-in.
fn seeded(text: &'static CStr) -> ShellState {
    let mut state = ShellState::new();
    state.set_var(
        ShortCStr::from(c"RANDOM"),
        ImportedStr::shell(ShortCStr::from(text)),
    );
    state
}

/// The next draws of `state`, rendered the way a reference renders them.
fn draws(state: &ShellState, n: usize) -> Vec<String> {
    (0..n)
        .map(|_| {
            let drawn = super::reference(state).unwrap();
            String::from_utf8(drawn.as_bytes().unwrap().to_vec()).unwrap()
        })
        .collect()
}

/// Run `f` in a forked child (the shape `substitute/tests.rs` pins): the child exits
/// 0 on success or a sentinel on a panic, and the parent re-panics on any nonzero
/// status — an unwind inside a forked child would otherwise be swallowed.
fn in_child(f: impl FnOnce()) {
    let (_, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok();
            sys::exit(if ok { 0 } else { 100 });
        }
        Some(pidfd) => {
            let status = pidfd.wait_pidfd().unwrap();
            match status {
                sys::siginfo::WaitStatus::Exited(0) => {}
                other => panic!("test child failed: {}", other.exit_code()),
            }
        }
    }
}

/// Seeded determinism, the headline rows: the same seed answers the same sequence,
/// twice and in two shells, and these are the numbers a bash comparison can pin
/// (bash's own numbers are its LCG's — never pin those).
#[test]
fn seeded_determinism_pins_the_sequence() {
    let pins5 = ["14187", "32549", "29024", "6841"];
    assert_eq!(draws(&seeded(c"5"), 4), pins5);
    assert_eq!(draws(&seeded(c"5"), 4), pins5);
    let pins7 = ["31261", "19291", "31120", "11528"];
    assert_eq!(draws(&seeded(c"7"), 4), pins7);
    assert_ne!(draws(&seeded(c"5"), 4), draws(&seeded(c"7"), 4));
}

/// The range over a fixed seed: every draw inside bash's measured `0..=32767`, and
/// the pinned min/max rows of that run — the boundary rows the module doc promises
/// (the min row is also the seed-0 leading-zero-free render check).
#[test]
fn range_over_a_fixed_seed() {
    let state = seeded(c"0");
    let draws: Vec<u32> = (0..200).map(|_| super::draw(&state)).collect();
    assert!(draws.iter().all(|d| *d <= 32767));
    assert_eq!(draws.iter().min().unwrap(), &580);
    assert_eq!(draws.iter().max().unwrap(), &32635);
}

/// The seed domain, through the production setter: a non-numeric value seeds 0 (the
/// bash agreement that carries over), and the numeric mapping is fdshell's own —
/// signed parse, wrap into the u64 state, and a value past `i64` lands on 0 like any
/// unparseable text (bash's own wrap classes are its LCG's; its measurements pin
/// determinism, never these numbers).
#[test]
fn seed_domain_rows() {
    assert_eq!(draws(&seeded(c"abc"), 2), draws(&seeded(c"0"), 2));
    assert_eq!(
        draws(&seeded(c"18446744073709551615"), 2),
        draws(&seeded(c"0"), 2)
    );
    assert_eq!(draws(&seeded(c"12"), 2), draws(&seeded(c"12"), 2));
    assert_ne!(draws(&seeded(c"12"), 2), draws(&seeded(c"0"), 2));
    assert_eq!(draws(&seeded(c"-1"), 2), ["29500", "13182"]);
    assert_eq!(draws(&seeded(c"4294967296"), 2), ["3465", "30727"]);
}

/// Every reference **records** its draw, and the record is what the store-reading
/// readers show: the `set` listing lists it and never draws (measured), and a forked
/// child inherits it (bash's subshell row). Empty before the first draw — the
/// sentinel those readers test (task #659).
#[test]
fn a_draw_records_its_value() {
    let state = seeded(c"5");
    assert_eq!(super::recorded(&state), None, "nothing drawn yet");
    assert_eq!(reference_text(&state), "14187");
    assert_eq!(
        super::recorded(&state),
        Some(ShortCStr::from(c"14187")),
        "the record is the draw"
    );
    assert_eq!(draws(&state, 2), ["32549", "29024"]);
    assert_eq!(
        super::recorded(&state),
        Some(ShortCStr::from(c"29024")),
        "the record is the last draw"
    );
}

/// The registration flag is data, and the gate runs on it: while the name is
/// registered the shared path answers a draw. After `deregister` the gate stops
/// claiming the name and the **store** answers — the value the seed assignment
/// left (LESSONS: "Special parameters render values, so the shared lookup returns
/// owned `ShortCStr`s"). Through the production entry — `unset_var`, which
/// deregisters *and* removes the row — the same read is the empty string, which is
/// what bash measures.
#[test]
fn deregister_stops_the_gate_claiming_the_name() {
    assert_eq!(expand(seeded(c"5"), c"$RANDOM"), b"14187");

    let mut state = seeded(c"5");
    super::deregister(&mut state);
    assert_eq!(expand(state, c"$RANDOM"), b"5");

    let mut state = seeded(c"5");
    state.unset_var(&ShortCStr::from(c"RANDOM"));
    assert_eq!(expand(state, c"$RANDOM"), b"");
}

/// The reference path runs under a shared borrow — the `Cell` fields are the reason —
/// and the deregister reseed is observable from the generator even though no gate row
/// can show it: seed, draw, deregister, and the following three-draw tuple is no
/// longer the seeded continuation (collision odds 1 in 2^45).
#[test]
fn deregister_reseeds_the_generator() {
    let continuation = ["32549", "29024", "6841"];
    assert_eq!(draws(&seeded(c"5"), 4)[1..], continuation);

    let mut state = seeded(c"5");
    assert_eq!(reference_text(&state), "14187");
    super::deregister(&mut state);
    assert_ne!(draws(&state, 3), continuation);
}

/// The startup seed is the entropy pool: two calls answer different numbers
/// (collision odds 1 in 2^64), which is what kills a generator that never saw fresh
/// entropy. The pid fallback itself is unreachable on this box — the pool answers,
/// so a pid-only seed (the same pid on every call) would fail this row outright;
/// the fallback's only observable is the seed, which this row pins through the pool.
#[test]
fn the_entropy_path_is_fresh_each_call() {
    assert_ne!(super::startup_seed(), super::startup_seed());
}

/// The fork rule, measured the way the integration rows measure it: a forked child
/// that runs `reseed_after_fork` draws a different three-tuple than the parent's
/// seeded continuation would give it (1 in 2^45), i.e. it got its own seed.
#[test]
fn reseed_after_fork_gives_the_child_its_own_seed() {
    let cell = ForkCell::new(seeded(c"5"));
    in_child(|| {
        super::reseed_after_fork(&cell);
        let draws = draws(&cell.borrow().unwrap(), 3);
        assert_ne!(draws, ["14187", "32549", "29024"]);
    });
}

/// One reference through the full substitution path — the shared lookup, the gate,
/// the draw — in-process, where these rules carry their coverage.
fn expand(state: ShellState, arg: &'static CStr) -> Vec<u8> {
    let cell = ForkCell::new(state);
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&ShortCStr::from(arg), &[], &[], &mut cache, &cell).unwrap();
    res.as_bytes().unwrap().to_vec()
}

fn reference_text(state: &ShellState) -> String {
    String::from_utf8(
        super::reference(state)
            .unwrap()
            .as_bytes()
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}
