// mutants: --include-test fdshell --include-test arrays --include-test local --include-test unset --include-test pipestatus --include-test envvars --include-test random

//! `export`: the operand rule, and the store the accepted operands write
//! ([`store`]). The value the operands carry arrives already expanded by the
//! intercept's substitution pass; the **name** is judged as written.

mod append;
mod store;

use crate::array_operand::{Operand, consumed_word};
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
pub(crate) fn handle_export(
    args: &[Operand],
    state: &mut ShellState,
) -> Result<bool, Report<ExportError>> {
    if args.is_empty() {
        state.list_exports()?;
        return Ok(false);
    }
    let mut rejected = false;
    for operand in args {
        rejected |= apply(operand, state);
    }
    Ok(rejected)
}

/// One operand. The identifier rule runs on the name **as written** —
/// `export "v"` is fine, `export "$n"` with `n=x-y` is the error (task #166's
/// record) — while the message names the **whole** word with its **expanded**
/// value (measured `export x-y=$(echo OUT)` → bash names `x-y=OUT`); a claimed
/// region names its **name** alone (task #800 R8). The answer is "this operand
/// was rejected", so the write is skipped and the call's status moves; every other
/// operand still gets its write, in order.
fn apply(operand: &Operand, state: &mut ShellState) -> bool {
    let name = operand.name();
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
            &consumed_word(operand),
        ));
        return true;
    }
    match operand {
        Operand::Word(_, value, append) => {
            if *append && let Some(value) = value {
                return append::append_scalar(name, value, state);
            }
            scalar(name, value.as_ref(), state)
        }
        Operand::Array { elements, .. } => array(name, elements, state),
        // Only `local` produces fd operands; the shared walk never does.
        Operand::Fd(..) => true,
    }
}

/// The `NAME[=value]` form: the store keeps the value and the export row together,
/// and a refusal still lands the attribute with the value the name already carries
/// — bash measures `readonly x=1; export x=2` handing the child `1` (task #732),
/// which is exactly [`ShellState::mark_exported`].
pub(super) fn scalar(
    name: &ShortCStr,
    value: Option<&ImportedStr>,
    state: &mut ShellState,
) -> bool {
    match value {
        Some(v) => {
            if !state.export_assignment(name.clone(), v.clone()) {
                state.mark_exported(name);
                readonly::report(state, name);
                return true;
            }
        }
        None => state.mark_exported(name),
    }
    false
}

/// The `NAME=(…)` form (task #800): the store door is the **array** store, and the
/// attribute is `mark_exported` — the attribute-only row of task #768 — because an
/// exported array ships **no** child environment row (measured: bash
/// `export m=(1 2); env | grep -c "^m="` → `0`).
fn array(name: &ShortCStr, elements: &[ImportedStr], state: &mut ShellState) -> bool {
    let stored = state.set_str_array(name, elements.to_vec());
    state.mark_exported(name);
    if stored {
        return false;
    }
    readonly::report(state, name);
    true
}

/// The whole word: the name and the value it would have stored, `=`-joined.
/// The name rule's diagnostic names it, and so does `$_` — bash reports the
/// **expanded** word (task #712), which is this same word. A bare operand is the
/// name alone; an append operand keeps its `+` between name and `=`.
pub(crate) fn named(name: &ShortCStr, value: Option<&ImportedStr>, append: bool) -> ShortCStr {
    let eq: ShortCStr = c"=".into();
    let plus: ShortCStr = c"+".into();
    match value {
        Some(v) if append => ShortCStr::concat(&[name, &plus, &eq, &v.value]),
        Some(v) => ShortCStr::concat(&[name, &eq, &v.value]),
        None => name.clone(),
    }
}

/// The operands the name rule leaves alone: fdshell's option words (no option
/// parsing here — `-p`, `-n` and `--` are names, the divergence task #578 records)
/// and the `%` fd namespace (README, "File descriptor variables").
fn exempt(bytes: &[u8]) -> bool {
    bytes.starts_with(b"-") || bytes.starts_with(b"%")
}
