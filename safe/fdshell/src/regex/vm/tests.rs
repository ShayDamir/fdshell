//! `Run::answer`'s pair guard, pinned at the helper (task #799,
//! CATCHING_MUTANTS rule 33): the program never seats a half-written
//! capture pair, so the guard's second conjunct is unobservable
//! end-to-end — the pin protects the "both slots written" contract.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use super::{Run, UNSET};
use crate::regex::nfa::{Inst, Prog};

fn run() -> Run<'static> {
    let prog = Prog {
        insts: vec![Inst::Match],
        classes: Vec::new(),
        groups: 1,
        rank: Vec::new(),
    };
    Run {
        prog: Box::leak(Box::new(prog)),
        pat: b"",
        text: b"",
        clist: Vec::new(),
        nlist: Vec::new(),
        seen: Vec::new(),
        generation: 0,
    }
}

#[test]
fn answer_keeps_a_group_whose_both_slots_wrote() {
    let run = run();
    assert_eq!(
        run.answer(Some((0, 2, vec![0, 2, 0, 2]))),
        Some(vec![Some((0, 2)), Some((0, 2))])
    );
}

#[test]
fn answer_drops_a_half_written_group() {
    // Start slot written, end slot still `UNSET`: the pair guard's second
    // conjunct is what drops it.
    let run = run();
    assert_eq!(
        run.answer(Some((0, 2, vec![0, UNSET, 1, UNSET]))),
        Some(vec![Some((0, 2)), None])
    );
}

#[test]
fn answer_drops_an_unwritten_group() {
    let run = run();
    assert_eq!(
        run.answer(Some((0, 2, vec![0, UNSET, UNSET, UNSET]))),
        Some(vec![Some((0, 2)), None])
    );
}
