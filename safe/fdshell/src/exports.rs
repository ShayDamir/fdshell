// mutants: -C --lib -C --test -C arrays -C --test -C local -C --test -C unset -C --test -C pipestatus -C --test -C envvars -- -E 'binary(arrays) | binary(local) | binary(unset) | binary(pipestatus) | binary(envvars)'

//! `export`: the operand rule, and the store the accepted operands write
//! ([`store`]). The value the operands carry arrives already expanded by the
//! intercept's substitution pass; the **name** is judged as written.

mod store;

use crate::error::exports::ExportError;
use crate::ident;
use crate::state::shell_arrays::pipestatus;
use crate::state::{ShellState, readonly};
use error_stack::Report;

use sys::{ImportedStr, ShortCStr};

/// Handle one `export` call. With no operands it lists; otherwise it applies each
/// operand in order and answers **"a name was rejected"**, which is what the call's
/// status reports: bash prints one line per rejected operand, still applies the
/// valid operands, and answers 1 for the call while the script keeps running
/// (measured `export x-y a-b`, `zz=1; export zz x-y`, `zz=1; export x-y zz`).
pub fn handle_export(
    args: &[(ShortCStr, Option<ImportedStr>)],
    state: &mut ShellState,
) -> Result<bool, Report<ExportError>> {
    if args.is_empty() {
        state.list_exports()?;
        return Ok(false);
    }
    let mut rejected = false;
    for (name, value) in args {
        rejected |= apply_operand(name, value.as_ref(), state);
    }
    Ok(rejected)
}

/// One operand. The identifier rule runs on the name **as written** —
/// `export "v"` is fine, `export "$n"` with `n=x-y` is the error (task #166's
/// record) — while the message names the **whole** word with its **expanded**
/// value (measured `export x-y=$(echo OUT)` → bash names `x-y=OUT`). The answer
/// is "this operand was rejected", so the write is skipped and the call's status
/// moves; every other operand still gets its write, in order.
fn apply_operand(name: &ShortCStr, value: Option<&ImportedStr>, state: &mut ShellState) -> bool {
    // bash's `export PIPESTATUS` reports nothing and puts no row in a child
    // environment, and so does the assignment form (measured, task #652): the
    // name is answered by the store, and the store keeps nothing for it.
    if pipestatus::claims(name) {
        return false;
    }
    let bytes = name.as_bytes().unwrap_or(&[]);
    if !exempt(bytes) && !ident::is_valid_identifier(bytes) {
        ident::print(&ident::diagnostic(
            &state.program_name.value,
            c"export",
            &named(name, value),
        ));
        return true;
    }
    match value {
        Some(v) => {
            if !state.set_export(name.clone(), v.clone()) {
                // The attribute still lands, with the value the name already
                // carries: bash measures `readonly x=1; export x=2` handing the
                // child `1` (task #732), which is exactly [`mark_exported`].
                state.mark_exported(name);
                readonly::report(state, name);
                return true;
            }
        }
        None => state.mark_exported(name),
    }
    false
}

/// The whole word: the name and the value it would have stored, `=`-joined.
/// The name rule's diagnostic names it, and so does `$_` — bash reports the
/// **expanded** word (task #712), which is this same word. A bare operand is the
/// name alone.
pub(crate) fn named(name: &ShortCStr, value: Option<&ImportedStr>) -> ShortCStr {
    let eq: ShortCStr = c"=".into();
    match value {
        Some(v) => ShortCStr::concat(&[name, &eq, &v.value]),
        None => name.clone(),
    }
}

/// The operands the name rule leaves alone: fdshell's option words (no option
/// parsing here — `-p`, `-n` and `--` are names, the divergence task #578 records)
/// and the `%`-fd namespace (README, "File descriptor variables").
fn exempt(bytes: &[u8]) -> bool {
    bytes.starts_with(b"-") || bytes.starts_with(b"%")
}
