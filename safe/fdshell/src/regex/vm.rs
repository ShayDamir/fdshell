// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The matcher: a Pike VM over the ranked program. For every start position it
//! runs the threads over the subject and keeps the **longest** end the winning
//! start reaches; the first start that matches at all is the answer — the
//! leftmost-longest rule bash delegates to the host libc.
//!
//! Two rules do the work, and they live in [`steps`] and [`threads`]: the
//! **visit-once** rule seats a thread at an instruction only when no
//! higher-ranked thread has, and the marks are **reset per step** so a
//! lower-ranked thread arriving one byte later still runs — that is what makes
//! `(a|ab)` answer `ab` and not `a`.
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
    seen: Vec<bool>,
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
        seen: vec![false; prog.insts.len()],
    };
    let mut start = 0;
    loop {
        if let Some(hit) = run.from(start) {
            return Some(hit);
        }
        start += 1;
        if start > text.len() {
            return None;
        }
    }
}

impl Run<'_> {
    /// One start position: seed the threads, run them to the end of the subject
    /// or to the first empty list, and answer with the longest end reached.
    fn from(&mut self, start: usize) -> Option<Vec<Option<(usize, usize)>>> {
        self.clist.clear();
        self.nlist.clear();
        self.unsee();
        self.add(start);
        core::mem::swap(&mut self.clist, &mut self.nlist);
        let mut best: Option<(usize, Vec<usize>)> = None;
        let mut pos = start;
        loop {
            self.harvest(pos, &mut best);
            if pos == self.text.len() || self.clist.is_empty() {
                return self.answer(best);
            }
            self.step(pos);
            pos += 1;
        }
    }

    /// A thread at the `Match` ends the match here; the longest end of this
    /// start wins, so a later one overwrites an earlier one.
    fn harvest(&self, pos: usize, best: &mut Option<(usize, Vec<usize>)>) {
        for thread in &self.clist {
            if self.prog.insts.get(thread.pc) == Some(&Inst::Match) {
                *best = Some((pos, thread.caps.clone()));
            }
        }
    }

    /// The captured slots into the spans `BASH_REMATCH` reads. Slot 0 is the
    /// whole match: its start is the position the winning thread was seeded
    /// with, its end the position the `Match` was reached at.
    fn answer(&self, best: Option<(usize, Vec<usize>)>) -> Option<Vec<Option<(usize, usize)>>> {
        let (end, caps) = best?;
        let start = caps.first().copied().filter(|&s| s != UNSET).unwrap_or(0);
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
