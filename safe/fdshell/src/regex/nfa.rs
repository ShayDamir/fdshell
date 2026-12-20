// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! Thompson construction: the AST becomes a flat instruction list, and the list
//! is then **ranked** by a preorder DFS from the start that follows the
//! preferred edge first, so a lower rank is a higher priority. The rank is what
//! makes the VM's visit-once rule answer POSIX leftmost-longest: the first
//! thread to reach an instruction is the one the pattern prefers.

mod build;
mod rank;
mod shapes;

use alloc::vec::Vec;
use error_stack::Report;

use super::ast::{Class, Node};
use crate::error::cmd::CmdError;

pub(crate) use build::Inst;

/// A compiled pattern: the instructions, the bracket expressions they index,
/// the number of capture groups, and each instruction's priority rank.
pub(crate) struct Prog {
    pub insts: Vec<Inst>,
    pub classes: Vec<Class>,
    pub groups: u32,
    pub rank: Vec<usize>,
}

/// Compile `node` into a ranked program.
pub(crate) fn compile(node: &Node, groups: u32) -> Result<Prog, Report<CmdError>> {
    let (insts, classes) = build::build(node)?;
    let rank = rank::rank(&insts);
    Ok(Prog {
        insts,
        classes,
        groups,
        rank,
    })
}
