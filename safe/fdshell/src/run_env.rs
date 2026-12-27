// mutants: --test-lib
//! Scoped `NAME=value` command prefixes (POSIX 2.9.1): the values are
//! expanded against the current state, applied to the command's environment
//! (exported to external children), and never persisted in the shell.

mod apply;
mod shell_local;

pub use apply::{EnvSave, apply, apply_child, restore};
pub use shell_local::drop_new_exports;

use crate::error::cmd::CmdError;
use crate::parse::{Assign, CommandLine, ExpandedStage};
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ScriptText, ShortCStr, Trace};

/// One expanded assignment word; application is then a plain map write.
#[derive(Clone)]
pub struct EnvAssign {
    name: ShortCStr,
    value: ImportedStr,
}

pub type EnvAssigns = Vec<EnvAssign>;

/// Expand the command's prefix assignment words against the current state.
/// No cell borrow is held across a value (`$(…)` in a value forks).
pub fn expand(
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<EnvAssigns, Report<CmdError>> {
    let mut out = Vec::new();
    for assign in &cmdline.env_assigns {
        out.push(expand_one(assign, text, cell)?);
    }
    Ok(out)
}

/// Expand every pipeline stage's prefix, in stage order. The list is one entry
/// per stage — `pipeline::child::run_child` reads it by index — so a keyword
/// block stage contributes an empty one: a keyword word has no `NAME=value`
/// prefix in bash's grammar, and the block's own commands carry their own.
pub fn expand_pipeline(
    stages: &[ExpandedStage<'_>],
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<EnvAssigns>, Report<CmdError>> {
    let mut out = Vec::new();
    for stage in stages {
        match stage {
            ExpandedStage::Command(cmd, _) => out.push(expand(cmd, text, cell)?),
            ExpandedStage::Block(_) => out.push(Vec::new()),
        }
    }
    Ok(out)
}

/// Expand one raw value word and trace its origin like a shell assignment.
/// The value is expanded with **its own quote mask** (task #217); the mask
/// `substitute_arg` returns is discarded — the value is applied whole, never
/// field-split and never globbed.
fn expand_one(
    assign: &Assign,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<EnvAssign, Report<CmdError>> {
    let (expanded, _) = crate::substitute::substitute_arg(
        &assign.value,
        &assign.mask,
        &assign.spans,
        &mut HashMap::new(),
        cell,
    )
    .change_context(CmdError::Resolve)?;
    let origin = crate::run_origin::assign_origin(&assign.value, text.origin.clone(), cell)?;
    Ok(EnvAssign {
        name: assign.name.clone(),
        value: ImportedStr::new(expanded, Trace::at(text.start, origin)),
    })
}

#[cfg(test)]
mod tests;
