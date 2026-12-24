// mutants: -C --lib -C --test -C command -- -E 'test(/^child::command_cmd::/) | binary(command)'

//! `command [-pVv] NAME…` — the POSIX name-lookup answer (XCU `command`, task
//! #692; its option grammar, task #694). The option words in front are read by
//! the shared grammar ([`optparse`]) on the words **as written** — this surface's
//! spelling layer — and what each letter means is this file's: `-v` and `-V` send
//! the names behind them through the shared lookup chain with the name-lookup arm
//! set (function, keyword, the dispatch table, `PATH` — no alias arm, no
//! fd-variable arm), and `-p` runs the operand through the **system default path**
//! ([`stdpath`], task #704): builtins still run as builtins, and a name no table
//! holds is searched in `confstr(_CS_PATH)` and exec'd. A letter outside the
//! set is bash's pair of lines at status 2 and the script continues. `-v` prints
//! the name per class (the resolved path for a `PATH` name) and is silent on
//! not-found; `-V` prints `type`'s lines, with the function answered by the single
//! line and no body (the accepted divergence — no body printer exists). One line
//! per name; the status is 0 if at least one name was found, 1 if none, 0 with no
//! operand. The option-less shape is reached by `builtin command NAME…`: the name
//! goes through the builtins table as the prefix mechanism has always done. The
//! wording lives in [`render`].

pub(crate) mod render;
mod stdpath;

use crate::optparse::{self, Outcome, Spec};
use builtins::error::BuiltinError;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use alloc::vec::Vec;

use super::Ctx;

/// What this surface accepts: bash's optstring `pvV`, the name its message
/// carries, and the usage line bash renders from that same optstring — so the
/// table and the message cannot drift.
/// The long-documentation body after the first line, verbatim from bash
/// 5.3.20 (`command --help`, measured 2026-12-24); the first line is the
/// spec's own name and usage, so it cannot drift.
static HELP: &[u8] = b"    Execute a simple command or display information about commands.
    
    Runs COMMAND with ARGS suppressing  shell function lookup, or display
    information about the specified COMMANDs.  Can be used to invoke commands
    on disk when a function with the same name exists.
    
    Options:
      -p    use a default value for PATH that is guaranteed to find all of
            the standard utilities
      -v    print a single word indicating the command or filename that
            invokes COMMAND
      -V    print a more verbose description of each COMMAND
    
    Exit Status:
    Returns exit status of COMMAND, or failure if COMMAND is not found.
";

static SPEC: Spec = Spec {
    letters: b"pvV",
    name: b"command",
    usage: b"command [-pVv] command [arg ...]",
    help: Some(HELP),
};

pub(super) fn handle_command(ctx: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    match optparse::scan(&written(ctx.args), &SPEC) {
        Outcome::Rejected { letter } => reject(letter),
        Outcome::Help => help(),
        Outcome::Accepted {
            letters,
            operands_from,
        } => answer(ctx, &letters, operands_from),
    }
}

/// The list this surface reads — the words as written, which is why `command "-v"
/// echo` is the option (bash parses options after quote removal) while
/// `n=-v; command $n echo` is a name (the documented divergence).
fn written(args: &[ShortCStr]) -> Vec<&[u8]> {
    args.iter()
        .map(|word| word.as_bytes().unwrap_or(&[]))
        .collect()
}

/// What the letters mean here: `-v` and `-V` are the report, `-p` is the
/// default-path run, and no option word at all is the option-less run.
fn answer(ctx: &mut Ctx, letters: &[u8], from: usize) -> Result<i32, Report<BuiltinError>> {
    let names = ctx.refs.get(from..).unwrap_or(&[]);
    if letters.contains(&b'v') {
        return render::report(names, false, ctx.state);
    }
    if letters.contains(&b'V') {
        return render::report(names, true, ctx.state);
    }
    if letters.contains(&b'p') {
        return stdpath::run(ctx, from);
    }
    run(ctx, from)
}

/// bash's long documentation for `--help`, written best-effort to stdout
/// (a full destination keeps bash's status 2, measured) and the script
/// continues.
fn help() -> Result<i32, Report<BuiltinError>> {
    if let Some(message) = optparse::help_message(&SPEC) {
        sys::OUT.write_all(&message).ok();
    }
    Ok(2)
}

/// bash's pair of lines for a rejected letter and bash's status 2; the script
/// continues (the house rule for runtime reports).
fn reject(letter: u8) -> Result<i32, Report<BuiltinError>> {
    sys::ERR
        .write_all(&optparse::rejected_message(&SPEC, letter))
        .change_context(BuiltinError::Io)?;
    Ok(2)
}

/// The name goes to the builtins table: the first operand is the name and the
/// rest are its arguments, in both spellings as the prefix mechanism has always
/// taken them.
fn run(ctx: &mut Ctx, from: usize) -> Result<i32, Report<BuiltinError>> {
    let Some(first) = ctx.refs.get(from) else {
        return Ok(0);
    };
    let name = ShortCStr::from_slice(first.to_bytes()).change_context(BuiltinError::Never)?;
    super::dispatch::dispatch_builtin(
        name,
        ctx.refs.get(from + 1..).unwrap_or(&[]),
        ctx.args.get(from + 1..).unwrap_or(&[]),
        ctx.state,
    )
}

#[cfg(test)]
mod tests;
