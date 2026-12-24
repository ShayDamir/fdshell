// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The construction itself: one instruction per atom and the dispatch over the
//! AST. The shapes the dispatch builds — the alternation's two retargeted jumps,
//! the repetition's copies and its star/optional tails — live in [`shapes`].
//!
//! Every append goes through [`Cx::push`], whose cap is what turns a
//! pathological pattern (`(a{9999}){9999}`) into a malformed-pattern report
//! instead of an exhausted address space; the parser caps an interval count at
//! the same end. The descent is recursive on the **pattern's** nesting, which
//! the parser already guarded with `depth::guarded` — the same cap the `test`
//! expression and brace expansion use.

use alloc::vec::Vec;
use error_stack::{Report, bail};

use super::super::ast::{Class, Node};
use crate::error::cmd::CmdError;

/// The instruction cap.
const MAX_INSTS: usize = 100_000;

/// One NFA instruction. `Split`/`Jump`/`Save`/`Start`/`End` consume no input:
/// the VM resolves them while adding a thread.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Inst {
    /// Match one byte.
    Char(u8),
    /// `.`: match any byte.
    Any,
    /// `[…]`: match through `crate::regex::class::contains`, indexed by
    /// [`super::super::Prog::classes`].
    Class(u32),
    /// Epsilon: take the first target, or the second.
    Split(usize, usize),
    /// Epsilon: take the target.
    Jump(usize),
    /// Record a capture slot's start (or end) at the current position.
    Save(usize),
    /// The strict start of the subject (`^`).
    Start,
    /// The strict end of the subject (`$`).
    End,
    /// The whole match ends here.
    Match,
}

/// The compiler's accumulator: the instruction list and the class table.
pub(super) struct Cx {
    pub(super) insts: Vec<Inst>,
    pub(super) classes: Vec<Class>,
}

impl Cx {
    /// One instruction, under the cap.
    pub(super) fn push(&mut self, inst: Inst) -> Result<(), Report<CmdError>> {
        if self.insts.len() >= MAX_INSTS {
            bail!(CmdError::BracketRegexSyntax);
        }
        self.insts.push(inst);
        Ok(())
    }

    /// One node's instructions.
    pub(super) fn one(&mut self, node: &Node) -> Result<(), Report<CmdError>> {
        match node {
            Node::Lit(b) => self.push(Inst::Char(*b)),
            Node::Any => self.push(Inst::Any),
            Node::Class(class) => {
                let id = u32::try_from(self.classes.len())
                    .map_err(|_overflow| Report::new(CmdError::Never))?;
                self.classes.push(class.clone());
                self.push(Inst::Class(id))
            }
            Node::Start => self.push(Inst::Start),
            Node::End => self.push(Inst::End),
            Node::Seq(nodes) => nodes.iter().try_for_each(|n| self.one(n)),
            Node::Alt(arms) => self.alt(arms),
            Node::Rep { node, min, max } => self.rep(node, *min, *max),
            Node::Group { index, node } => {
                let slot = 2 * (*index as usize);
                self.push(Inst::Save(slot))?;
                self.one(node)?;
                self.push(Inst::Save(slot + 1))
            }
        }
    }
}

/// Build the whole pattern's instructions and its class table.
pub(super) fn build(node: &Node) -> Result<(Vec<Inst>, Vec<Class>), Report<CmdError>> {
    let mut cx = Cx {
        insts: Vec::new(),
        classes: Vec::new(),
    };
    cx.one(node)?;
    cx.push(Inst::Match)?;
    Ok((cx.insts, cx.classes))
}
