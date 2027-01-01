// mutants: --include-test fdshell --include-test trap

//! The `trap` grammar: which form the words spell. No state, no syscalls — the
//! store is `state/traps.rs`, the dispositions are `apply`'s, one condition operand
//! is `cond`'s; the split is what lets the grammar be tested alone.

use alloc::vec::Vec;
use builtins::error::Suggestion;
use error_stack::Report;
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::state::TrapDisposition;

use super::options;

/// What one call does: list the table, display the named conditions, or store
/// one disposition per condition (the registration form).
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Form {
    List,
    Signals,
    Print { specs: Vec<ShortCStr>, plain: bool },
    Register(Request),
}

/// What one registration stores per condition, and the condition operands it applies it
/// to. The operands stay words: each is resolved one at a time, because an invalid
/// one is reported without undoing the ones before it.
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Request {
    pub(crate) disposition: TrapDisposition,
    pub(crate) conditions: Vec<ShortCStr>,
}

/// The form the words spell. The option checks come before any action
/// (bash 5.3.20 measured): `-p` and `-P` together, and `-P` with no spec,
/// are usage errors at rc 2; `-l` then wins and the remaining words are
/// ignored.
pub(crate) fn form(fields: &[ShortCStr]) -> Result<Form, Report<CmdError>> {
    let opts = options::scan(fields)?;
    if opts.print && opts.plain {
        return Err(usage("cannot specify both -p and -P"));
    }
    if opts.plain && opts.rest.is_empty() {
        return Err(usage("-P requires at least one signal name"));
    }
    if opts.list {
        return Ok(Form::Signals);
    }
    if opts.print || opts.plain {
        return Ok(Form::Print {
            specs: opts.rest.to_vec(),
            plain: opts.plain,
        });
    }
    register(opts.rest)
}

/// The registration form on the words after any options: no action operand
/// at all is the list form.
fn register(fields: &[ShortCStr]) -> Result<Form, Report<CmdError>> {
    let Some(action) = fields.first() else {
        return Ok(Form::List);
    };
    // POSIX XCU 2.15: a first operand that is a decimal integer makes **every**
    // operand a condition, and the action is the default — `trap 0` resets `EXIT`.
    if action.parse::<i32>().is_ok() {
        return Ok(Form::Register(request(TrapDisposition::Default, fields)));
    }
    let operands = fields.get(1..).unwrap_or(&[]);
    if operands.is_empty() {
        return Err(usage(
            "give an action and at least one condition, or run `trap` alone to list",
        ));
    }
    let disposition = if action.eq_bytes(b"-") {
        TrapDisposition::Default
    } else if action.is_empty() {
        TrapDisposition::Ignore
    } else {
        TrapDisposition::Action(action.clone())
    };
    Ok(Form::Register(request(disposition, operands)))
}

/// One request, from the disposition the form spells and the operands it named.
fn request(disposition: TrapDisposition, conditions: &[ShortCStr]) -> Request {
    Request {
        disposition,
        conditions: conditions.to_vec(),
    }
}

/// The usage report: an action with nothing to apply it to (POSIX's `-` and null
/// action both need at least one condition; bash answers 2), or a display form
/// whose option combination bash rejects.
fn usage(suggestion: &'static str) -> Report<CmdError> {
    let report = Report::new(CmdError::TrapUsage);
    report.attach_opaque(Suggestion(suggestion))
}
