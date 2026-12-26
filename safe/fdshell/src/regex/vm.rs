// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The matcher: a Pike VM over the ranked program. One pass over the subject
//! seeds a start thread at every position as the simulation advances and
//! keeps the **longest** end the leftmost matching start reaches; the first
//! start that matches at all is the answer — the leftmost-longest rule bash
//! delegates to the host libc.
//!
//! Two rules do the work, and they live in [`steps`] and [`threads`]: the
//! **visit-once** rule seats a thread at an instruction only when no
//! higher-ranked thread has, and the marks are **per position** (generation
//! marks, bumped each step, with the advanced threads and the new seed
//! sharing one batch) so a lower-ranked thread arriving one byte later still
//! runs — that is what makes `(a|ab)` answer `ab` and not `a`. Seeding last
//! gives earlier starts priority at a shared instruction.
//!
//! The loop is iterative (LESSONS: "Recursive glob_match caused stack overflow")
//! and a thread carries its capture slots by value, so no borrow outlives the
//! step that produced it.

mod steps;
mod threads;

use alloc::vec;
use alloc::vec::Vec;

use super::nfa::{Inst, Prog};

/// A capture slot no thread has written: a group that did not participate, which
/// the reader answers as an empty string.
const UNSET: usize = usize::MAX;

/// One simulated thread: the instruction it is at and its capture slots.
#[derive(Clone)]
struct Thread {
    pc: usize,
    caps: Vec<usize>,
}

/// The run's state: the program, the subject, the two thread lists and the
/// visited marks the visit-once rule reads.
struct Run<'a> {
    prog: &'a Prog,
    pat: &'a [u8],
    text: &'a [u8],
    clist: Vec<Thread>,
    nlist: Vec<Thread>,
    seen: Vec<u32>,
    generation: u32,
}

/// Match `text` against the compiled `prog`: the whole match and every group's
/// span, a group that did not participate as `None`. `None` is no match.
pub(crate) fn run(prog: &Prog, pat: &[u8], text: &[u8]) -> Option<Vec<Option<(usize, usize)>>> {
    let mut run = Run {
        prog,
        pat,
        text,
        clist: Vec::new(),
        nlist: Vec::new(),
        seen: vec![0; prog.insts.len()],
        generation: 0,
    };
    run.bump();
    run.add(0);
    core::mem::swap(&mut run.clist, &mut run.nlist);
    let mut best: Option<(usize, usize, Vec<usize>)> = None;
    let mut pos = 0;
    loop {
        run.harvest(pos, &mut best);
        if pos == run.text.len() {
            break;
        }
        run.step(pos);
        pos += 1;
    }
    run.answer(best)
}

impl Run<'_> {
    /// A thread at `Match` ends a match here. A smaller start replaces the
    /// incumbent, and the same start at a later `pos` is a longer end; a
    /// later start never displaces an earlier one. Caps are cloned only on
    /// replacement.
    fn harvest(&self, pos: usize, best: &mut Option<(usize, usize, Vec<usize>)>) {
        for thread in &self.clist {
            if self.prog.insts.get(thread.pc) != Some(&Inst::Match) {
                continue;
            }
            let start = thread
                .caps
                .first()
                .copied()
                .filter(|&s| s != UNSET)
                .unwrap_or(0);
            let improves = best
                .as_ref()
                .is_none_or(|(best_start, _, _)| start <= *best_start);
            if improves {
                *best = Some((start, pos, thread.caps.clone()));
            }
        }
    }

    /// The captured slots into the spans `BASH_REMATCH` reads. Slot 0 is the
    /// whole match's start, carried in the harvested `start`; its end is
    /// the position the `Match` was reached at.
    fn answer(
        &self,
        best: Option<(usize, usize, Vec<usize>)>,
    ) -> Option<Vec<Option<(usize, usize)>>> {
        let (start, end, caps) = best?;
        let mut out = Vec::with_capacity((self.prog.groups as usize) + 1);
        out.push(Some((start, end)));
        for index in 1..=self.prog.groups {
            let slot = 2 * (index as usize);
            let pair = (caps.get(slot).copied(), caps.get(slot + 1).copied());
            out.push(match pair {
                (Some(from), Some(to)) if from != UNSET && to != UNSET => Some((from, to)),
                _ => None,
            });
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests;
