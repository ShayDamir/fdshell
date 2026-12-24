// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The repetition and alternation shapes: the two retargeted jumps an
//! alternation needs, and the `*` / `?` tails a repetition's `min` copies are
//! followed by.

use error_stack::Report;

use super::super::ast::Node;
use super::build::{Cx, Inst};
use crate::error::cmd::CmdError;

impl Cx {
    /// `a|b|c` is `Split(<a>, <b|c>)`, `<a>`, `Jump(end)`, `<b|c>`: the split's
    /// second target and the jump's target are only known once the rest is built,
    /// so both are retargeted at the end. A **single** arm needs neither — its
    /// `Split`'s second target would be the alternation's end, a path that skips the
    /// arm's own code and seeds the visit-once rule with a bogus empty match.
    pub(super) fn alt(&mut self, arms: &[Node]) -> Result<(), Report<CmdError>> {
        let Some((first, rest)) = arms.split_first() else {
            return Ok(());
        };
        if rest.is_empty() {
            return self.one(first);
        }
        let split = self.insts.len();
        self.push(Inst::Split(0, 0))?;
        self.one(first)?;
        let jump = self.insts.len();
        self.push(Inst::Jump(0))?;
        let rest_start = self.insts.len();
        self.retarget(split, Inst::Split(split + 1, rest_start));
        self.alt(rest)?;
        self.retarget(jump, Inst::Jump(self.insts.len()));
        Ok(())
    }

    /// A repetition: `min` copies, then the unbounded or the bounded tail.
    pub(super) fn rep(
        &mut self,
        node: &Node,
        min: u32,
        max: Option<u32>,
    ) -> Result<(), Report<CmdError>> {
        for _ in 0..min {
            self.one(node)?;
        }
        match max {
            // `node*` and `node+` are the same shape: the `min` copies above already
            // emitted the leading iteration, so the star is the whole tail.
            None => self.star(node),
            Some(max) => (min..max).try_for_each(|_| self.optional(node)),
        }
    }

    /// `node*`: prefer another iteration, or leave.
    fn star(&mut self, node: &Node) -> Result<(), Report<CmdError>> {
        let split = self.insts.len();
        self.push(Inst::Split(0, 0))?;
        let body = self.insts.len();
        self.one(node)?;
        let jump = self.insts.len();
        self.push(Inst::Jump(0))?;
        self.retarget(split, Inst::Split(body, self.insts.len()));
        self.retarget(jump, Inst::Jump(split));
        Ok(())
    }

    /// `node?`: take it, or skip it.
    fn optional(&mut self, node: &Node) -> Result<(), Report<CmdError>> {
        let split = self.insts.len();
        self.push(Inst::Split(0, 0))?;
        let body = self.insts.len();
        self.one(node)?;
        self.retarget(split, Inst::Split(body, self.insts.len()));
        Ok(())
    }

    /// Point the instruction at `at` at `inst` (a slice write, so no indexing).
    fn retarget(&mut self, at: usize, inst: Inst) {
        if let Some(slot) = self.insts.get_mut(at) {
            *slot = inst;
        }
    }
}
