// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The visit-once walk: seeding a start position and adding one thread,
//! resolving the input-free instructions on the way.

use alloc::vec;
use alloc::vec::Vec;

use super::super::nfa::Inst;
use super::{Run, Thread, UNSET};

impl Run<'_> {
    /// The capture slots a thread starts this start position with: slot 0 is the
    /// whole match's start, and every slot begins unwritten.
    pub(super) fn blank(&self, start: usize) -> Vec<usize> {
        let mut caps = vec![UNSET; 2 * (self.prog.groups as usize) + 2];
        if let Some(slot) = caps.get_mut(0) {
            *slot = start;
        }
        caps
    }

    /// The visit-once walk from the pattern's first instruction.
    pub(super) fn add(&mut self, at: usize) {
        self.add_from(
            Thread {
                pc: 0,
                caps: self.blank(at),
            },
            at,
        );
    }

    /// Add one thread, resolving the input-free instructions on the way: a
    /// thread is dropped when the visit-once rule has already seated a
    /// higher-ranked thread at that instruction, and an anchor that does not
    /// hold kills it.
    pub(super) fn add_from(&mut self, mut thread: Thread, at: usize) {
        let len = self.text.len();
        loop {
            if self.seen.get(thread.pc).copied() == Some(self.generation) {
                return;
            }
            if let Some(slot) = self.seen.get_mut(thread.pc) {
                *slot = self.generation;
            }
            match self.prog.insts.get(thread.pc).copied() {
                Some(Inst::Save(slot)) => {
                    if let Some(cap) = thread.caps.get_mut(slot) {
                        *cap = at;
                    }
                    thread.pc += 1;
                }
                Some(Inst::Split(a, b)) => {
                    self.add_from(
                        Thread {
                            pc: a,
                            caps: thread.caps.clone(),
                        },
                        at,
                    );
                    thread.pc = b;
                }
                Some(Inst::Jump(x)) => thread.pc = x,
                Some(Inst::Start) if at == 0 => thread.pc += 1,
                Some(Inst::End) if at == len => thread.pc += 1,
                Some(Inst::Match) | Some(Inst::Char(_)) | Some(Inst::Any)
                | Some(Inst::Class(_)) => {
                    self.nlist.push(thread);
                    return;
                }
                _ => return,
            }
        }
    }

    /// Start a fresh visit-once batch for one input position: advance the
    /// generation instead of clearing the marks, so the reset is O(1).
    /// On the practically unreachable `u32::MAX` overflow, clear the marks
    /// and restart the generation at 1.
    pub(super) fn bump(&mut self) {
        if self.generation == u32::MAX {
            self.seen.iter_mut().for_each(|slot| *slot = 0);
            self.generation = 1;
        } else {
            self.generation += 1;
        }
    }
}
