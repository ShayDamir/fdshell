// mutants: -C --lib -C --test -C arrays -C --test -C local -C --test -C unset -C --test -C pipestatus -C --test -C envvars -- -E 'binary(arrays) | binary(local) | binary(unset) | binary(pipestatus) | binary(envvars)'

//! `export`: the operand rule, and the store the accepted operands write
//! ([`store`]).

mod store;

use crate::error::exports::ExportError;
use crate::ident;
use crate::state::ShellState;
use crate::state::shell_arrays::pipestatus;
use error_stack::{Report, ResultExt};

use sys::ScriptText;
use sys::ShortCStr;

/// Handle one `export` call. With no operands it lists; otherwise it applies each
/// operand in order and answers **"a name was rejected"**, which is what the call's
/// status reports: bash prints one line per rejected operand, still applies the
/// valid operands, and answers 1 for the call while the script keeps running
/// (measured `export x-y a-b`, `zz=1; export zz x-y`, `zz=1; export x-y zz`).
pub fn handle_export(
    args: &[ShortCStr],
    text: &ScriptText,
    state: &mut ShellState,
) -> Result<bool, Report<ExportError>> {
    if args.is_empty() {
        state.list_exports()?;
        return Ok(false);
    }
    let mut rejected = false;
    for arg in args {
        rejected |= apply_operand(arg, text, state)?;
    }
    Ok(rejected)
}

/// One operand. The identifier rule runs on the operand **as expanded** —
/// `export "v"` is fine, `export "$n"` with `n=x-y` is the error — and it judges
/// the **name** part of a `NAME=value` word while the message names the **whole**
/// word (measured `export x-y=1`). The answer is "this operand was rejected", so
/// the write is skipped and the call's status moves; every other operand still
/// gets its write, in order.
fn apply_operand(
    arg: &ShortCStr,
    text: &ScriptText,
    state: &mut ShellState,
) -> Result<bool, Report<ExportError>> {
    let assignment = arg.split_once_byte(b'=');
    let name = assignment
        .as_ref()
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| arg.clone());
    // bash's `export PIPESTATUS` reports nothing and puts no row in a child
    // environment, and so does the assignment form (measured, task #652): the
    // name is answered by the store, and the store keeps nothing for it.
    if pipestatus::claims(&name) {
        return Ok(false);
    }
    let bytes = name.as_bytes().unwrap_or(&[]);
    if !exempt(bytes) && !ident::is_valid_identifier(bytes) {
        ident::print(&ident::diagnostic(
            &state.program_name.value,
            c"export",
            arg,
        ));
        return Ok(true);
    }
    match assignment {
        Some((name, value)) => {
            state
                .set_export(name, value, text)
                .change_context(ExportError::NulByte)?;
        }
        None => state.mark_exported(arg),
    }
    Ok(false)
}

/// The operands the name rule leaves alone: fdshell's option words (no option
/// parsing here — `-p`, `-n` and `--` are names, the divergence task #578 records)
/// and the `%`-fd namespace (README, "File descriptor variables").
fn exempt(bytes: &[u8]) -> bool {
    bytes.starts_with(b"-") || bytes.starts_with(b"%")
}
