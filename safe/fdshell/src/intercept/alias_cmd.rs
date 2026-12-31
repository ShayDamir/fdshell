// mutants: --include-test fdshell --include-test alias --include-test xtrace

mod args;
mod help;

use crate::error::cmd::CmdError;
use crate::intercept::quoting;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ScriptText;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// `alias [name[=value]…]` — define and/or display aliases.
pub(crate) fn run_alias(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    _text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "alias", cmdline, cell)?;
    // The definition words expand before the grammar reads them (task #632 R1):
    // `alias v=$f$g` defines `echohi`, as bash does. The `%` arm is off — an
    // alias name is never an fd variable (R2).
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)?;
    if crate::help_scan::short(&fields, b"p", b"", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok(fields);
    }
    crate::xtrace::trace(b"alias", &fields, cell);
    // `-p` is grammar, not a name (task #926): bash lists *all* aliases
    // and ignores the operands behind it, definitions included.
    let (print_all, operands) = super::fields::take_flag(&fields, b'p');
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    if print_all || operands.is_empty() {
        state.list_aliases()?;
    } else {
        let mut out = Vec::new();
        for arg in &operands {
            args::apply_alias_arg(&mut state, arg, &mut out)?;
        }
        sys::OUT
            .write_all(&out)
            .change_context(CmdError::ListingWriteFailed("alias"))?;
    }
    state.set_last_exit(0);
    Ok(fields)
}

/// `unalias name…` — remove aliases.
pub(crate) fn run_unalias(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    _text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "unalias", cmdline, cell)?;
    // The names expand before the lookup reads them (task #632 R1).
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)?;
    crate::xtrace::trace(b"unalias", &fields, cell);
    // `-a` is grammar, not a name (task #926): bash clears every alias
    // and ignores the operands behind it, unknown names included.
    let (clear_all, operands) = super::fields::take_flag(&fields, b'a');
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    if clear_all {
        state.aliases.clear();
    } else {
        for name in operands {
            if state.aliases.remove(name).is_none() {
                bail!(CmdError::AliasNotFound { name: name.clone() });
            }
        }
    }
    state.set_last_exit(0);
    Ok(fields)
}

impl ShellState {
    fn list_aliases(&self) -> Result<(), Report<CmdError>> {
        let mut names: Vec<&ShortCStr> = self.aliases.keys().collect();
        names.sort_unstable_by(|a, b| a.as_bytes().unwrap_or(&[]).cmp(b.as_bytes().unwrap_or(&[])));
        let mut out = Vec::new();
        for name in names {
            if let Some(value) = self.aliases.get(name) {
                push_definition(name, value, &mut out);
            }
        }
        sys::OUT
            .write_all(&out)
            .change_context(CmdError::ListingWriteFailed("alias"))?;
        Ok(())
    }
}

pub(super) fn push_definition(name: &ShortCStr, value: &ShortCStr, out: &mut Vec<u8>) {
    out.extend_from_slice(b"alias ");
    out.extend_from_slice(name.as_bytes().unwrap_or(&[]));
    out.extend_from_slice(b"=");
    quoting::push_quoted(value.as_bytes().unwrap_or(&[]), out);
    out.push(b'\n');
}
