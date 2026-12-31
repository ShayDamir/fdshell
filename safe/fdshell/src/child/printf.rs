//! `printf FMT [ARG...]` — format-string output.
//!
//! POSIX/XCU conversion table: `%s %c %d %i %u %o %x %X %b %q %a %A %e %E
//! %f %F %g %G %%` with width, precision and flags. Numeric arguments use C
//! `strtol`/`strtod` prefix semantics; a numeric failure (junk after the parsed
//! prefix, or nothing parsed) prints a diagnostic to stderr, sets the exit
//! status, and the value is the parsed prefix (0 when nothing parsed), while an
//! out-of-range value is the clamped bound; a malformed format specifier stops
//! the render with an error.
//!
//! `-v var` assigns the rendered bytes to the variable instead of stdout
//! (task #721): the option words are [`opts`]'s, the name rule and the write
//! door are [`assign`]'s, and the value is the raw rendered bytes.
//!
//! **Documented deviations** (f64-based, C locale):
//! - No positional arguments (`%1$s` is not supported).
//! - Floats are `f64`: out-of-range values render as `inf`/`0` with a range
//!   diagnostic (bash's bignum `%f` for `|x| > 1.8e308` is not reproduced).
//! - `%a`/`%A` mantissa digits are the `f64` value's, zero-extended to 15; for
//!   inputs whose decimal→binary mapping differs between `f64` and glibc's
//!   long double (e.g. `0.1`, `5e-324`) the trailing digits are the `f64`
//!   form, not bash's long-double digits.

// mutants: --include-test fdshell --include-test printf

mod assign;
mod help;
mod opts;
mod render_loop;
mod sink;

use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt};

use super::Ctx;
use opts::Parsed;
use render_loop::render;
pub(super) use sink::Sink;

pub(super) fn handle_printf(ctx: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    match opts::parse(ctx.refs) {
        Parsed::Rejected { letter } => opts::report(&opts::rejected_message(letter)),
        Parsed::MissingOperand { letter } => opts::report(&opts::missing_operand_message(letter)),
        Parsed::Help => {
            if let Some(message) = crate::optparse::help_message(&opts::SPEC) {
                crate::help_scan::print(&message);
            }
            Ok(2)
        }
        Parsed::Accepted { var, operands } => match var {
            None => out_path(ctx, operands),
            Some(name) => assign::run(ctx, name, operands),
        },
    }
}

/// The stdout path: the format renders to the sink and the sink goes out, as it
/// always has. A missing format with words behind it is bash's usage line; the
/// bare `printf` keeps the default-format newline.
fn out_path(ctx: &mut Ctx, operands: &[&CStr]) -> Result<i32, Report<BuiltinError>> {
    let mut sink = Sink::new();
    match operands.split_first() {
        Some((fmt, args)) => render(fmt.to_bytes(), args, &mut sink)?,
        None => {
            if !ctx.refs.is_empty() {
                return opts::usage();
            }
            // Bash `printf` with no arguments prints the default `%s\n` format.
            sink.out.push(b'\n');
        }
    }
    emit(&sink)?;
    Ok(i32::from(sink.failed))
}

fn emit(sink: &Sink) -> Result<(), Report<BuiltinError>> {
    if !sink.err.is_empty() {
        sys::ERR
            .write_all(&sink.err)
            .change_context(BuiltinError::Io)?;
    }
    sys::OUT
        .write_all(&sink.out)
        .change_context(BuiltinError::Io)?;
    Ok(())
}

mod conv;
mod conv_q;
mod conv_str;
mod escapes;
mod fmt_exp;
mod fmt_field;
mod fmt_float;
mod fmt_g;
mod fmt_hexfloat;
mod fmt_hexfloat_prec;
mod fmt_int;
mod spec;
mod spec_helper;

#[cfg(test)]
mod tests;
