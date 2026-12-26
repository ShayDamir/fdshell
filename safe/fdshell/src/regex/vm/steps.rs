// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! One input byte over the thread list: the rank order the visit-once rule is
//! read in, and the three consuming instructions.

use super::super::ast::Class;
use super::super::class::contains;
use super::super::nfa::Inst;
use super::{Run, Thread, UNSET};

impl Run<'_> {
    /// One input byte over every thread, in rank order, into the next list,
    /// then seed the next start into the same list under the same marks, so
    /// an earlier start already seated at a pc keeps priority over the seed.
    pub(super) fn step(&mut self, pos: usize) {
        self.bump();
        self.nlist.clear();
        let mut clist = core::mem::take(&mut self.clist);
        // Earlier starts outrank later ones at a shared instruction, and
        // rank orders the threads of one start: a pc-only sort would let a
        // later start's thread at a low pc steal an earlier start's
        // continuation (`b+` on `aabbb`).
        clist.sort_by_key(|t| {
            (
                t.caps.first().copied().unwrap_or(UNSET),
                self.prog.rank.get(t.pc).copied().unwrap_or(UNSET),
            )
        });
        let byte = self.text.get(pos).copied();
        for thread in clist {
            self.consume(thread, byte, pos + 1);
        }
        self.add(pos + 1);
        core::mem::swap(&mut self.clist, &mut self.nlist);
    }

    /// Step one thread over `byte`: a consuming instruction advances, and the
    /// next instruction's input-free ones are resolved by [`Run::add_from`].
    fn consume(&mut self, thread: Thread, byte: Option<u8>, at: usize) {
        let advances = match self.prog.insts.get(thread.pc).copied() {
            Some(Inst::Char(c)) => byte == Some(c),
            Some(Inst::Any) => byte.is_some(),
            Some(Inst::Class(id)) => self.in_class(id, byte),
            _ => false,
        };
        if advances {
            self.add_from(
                Thread {
                    pc: thread.pc + 1,
                    caps: thread.caps,
                },
                at,
            );
        }
    }

    /// Whether `byte` is a member of the bracket expression `id`.
    fn in_class(&self, id: u32, byte: Option<u8>) -> bool {
        let Some(b) = byte else {
            return false;
        };
        let Ok(index) = usize::try_from(id) else {
            return false;
        };
        self.prog
            .classes
            .get(index)
            .is_some_and(|c: &Class| contains(self.pat, c, b))
    }
}
