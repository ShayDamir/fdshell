// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! The `-v` write door (task #721): the name rule, the store the bytes land in,
//! and the report channel that carries the write to the parent.
//!
//! The operand is the **expanded** field — the runtime layer of the two-layer
//! name rule — judged by [`ident::is_valid_identifier`], and the rejection line
//! is the house `<prog>: <label>: `NAME'` shape with `printf` the label (bash's
//! line measured). The write is the door a plain `NAME=value` uses: element 0
//! when the name holds an array (measured `a=(p q); printf -v a x` → `${a[@]}`
//! = `x q`), the scalar store otherwise, and bash's bare violation line when the
//! door refuses a readonly name. The value is the rendered bytes **raw** — bash
//! keeps the format's trailing newline — truncated at the first NUL, because a
//! shell variable value is a C string (measured `printf -v v '%c'` → `${#v}` 0).
//!
//! The launched command runs in a forked child, so the write is **recorded**
//! into the `:=` report channel (task #153's shape) and the parent commits it;
//! unarmed — a stage, a substitution, the parent — the write stays where it is,
//! which is bash's subshell rule.

use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt};

use sys::{ImportedStr, Origin, ShortCStr, Trace};

use super::super::Ctx;
use super::sink::Sink;
use super::{opts, render_loop::render};
use crate::ident;
use crate::state::{ShellState, readonly};

/// The name rule on the expanded operand: bash's line at status 2 when it fails
/// (measured `printf -v 1v x`), and nothing when it passes.
pub(crate) fn check(state: &ShellState, name: &ShortCStr) -> bool {
    if ident::is_valid_identifier(name.as_bytes().unwrap_or(&[])) {
        return true;
    }
    ident::print(&ident::diagnostic(
        &state.program_name.value,
        c"printf",
        name,
    ));
    false
}

/// The write a plain assignment does to the same name: the array's element 0 or
/// the scalar store. The answer is whether the write landed — a readonly name is
/// refused on every spelling, and the caller reports bash's bare line.
pub(crate) fn write(
    state: &mut ShellState,
    name: &ShortCStr,
    value: &[u8],
) -> Result<bool, Report<BuiltinError>> {
    let value = truncate(value)?;
    let imported = ImportedStr::new(value, Trace::boundary(Origin::Shell));
    if state.holds_str_array(name) {
        return Ok(state.set_str_element(name, 0, imported));
    }
    Ok(state.set_var(name.clone(), imported))
}

/// Record the write on the report channel, so the parent commits it the way a
/// plain assignment would (task #153's door). Unarmed, this records nothing.
pub(crate) fn record(
    state: &mut ShellState,
    name: &ShortCStr,
    value: &[u8],
) -> Result<(), Report<BuiltinError>> {
    state.record_report(name.clone(), truncate(value)?);
    Ok(())
}

/// A shell variable value is a C string: the first NUL ends it (measured
/// `printf -v v '%c'` → `${#v}` = 0), so the rendered bytes stop there.
fn truncate(value: &[u8]) -> Result<ShortCStr, Report<BuiltinError>> {
    let end = value.iter().position(|&b| b == 0).unwrap_or(value.len());
    ShortCStr::from_vec(value.get(..end).unwrap_or(&[]).to_vec())
        .change_context(BuiltinError::Never)
}

/// The `-v` path end to end: the name rule at status 2, the missing format at
/// the usage line, the render (its diagnostics precede the write's, measured),
/// and the write door — a readonly name keeps its value at status 1.
pub(crate) fn run(
    ctx: &mut Ctx,
    name: &[u8],
    operands: &[&CStr],
) -> Result<i32, Report<BuiltinError>> {
    let name = ShortCStr::from_vec(name.to_vec()).change_context(BuiltinError::Never)?;
    if !check(ctx.state, &name) {
        return Ok(2);
    }
    let Some(fmt) = operands.first() else {
        return opts::usage();
    };
    let mut sink = Sink::new();
    render(fmt.to_bytes(), operands.get(1..).unwrap_or(&[]), &mut sink)?;
    if !sink.err.is_empty() {
        sys::ERR
            .write_all(&sink.err)
            .change_context(BuiltinError::Io)?;
    }
    if !write(ctx.state, &name, &sink.out)? {
        readonly::report(ctx.state, &name);
        return Ok(1);
    }
    // The launched command's write rides the report channel to the parent
    // (task #153's shape); unarmed contexts keep it here, as bash's subshell does.
    record(ctx.state, &name, &sink.out)?;
    Ok(i32::from(sink.failed))
}
