// mutants: --include-test fdshell --include-test shopt --include-test xtrace

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ScriptText;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::substitute::PercentArm;

mod dirfd;
mod help;
use dirfd::{apply_base, extract_dirfd};

/// `shopt -s/-u name…`, `shopt -q name`, or bare `shopt` (list); plus the
/// strict-base pin `--dirfd %name` / `--dirfd=%name` (README "Strict mode"):
/// the pin is orthogonal to the option words — extracted and resolved first,
/// so a bad `--dirfd` leaves the state untouched — and a strict-enable
/// without it resets the base to `%CWD` (the reset rule).
///
/// Every word goes through the argument pipeline and the option grammar is
/// parsed on the **expanded fields** (task #632 R1). The `%` arm is **off** for
/// this family: `--dirfd %name` is an fd-variable word and keeps its `%` for
/// [`dirfd`] to strip (R2).
pub(crate) fn run_shopt(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    _text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "shopt", cmdline, cell)?;
    // The expansion re-borrows the `ForkCell` (`IFS`, a `$( … )` forks), so it
    // runs before the state borrow, never across one.
    let fields = crate::substitute::substitute_args_percent(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        PercentArm::Off,
        cell,
    )
    .change_context(CmdError::Resolve)?;
    if crate::help_scan::short(&fields, b"pqsuo", b"", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok(fields);
    }
    crate::xtrace::trace(b"shopt", &fields, cell);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let (args, pin) = extract_dirfd(&fields, &state)?;
    let pinned = pin.is_some();
    apply_base(&mut state, &args, pin);
    match args.first() {
        None => {
            // A bare `shopt --dirfd %X` pins without listing the options.
            if !pinned {
                sys::OUT
                    .write_all(&crate::options::list(state.options))
                    .change_context(CmdError::ListingWriteFailed("shopt"))?;
            }
            state.set_last_exit(0);
        }
        Some(flag) if flag.eq_bytes(b"-q") => {
            let Some(name) = args.get(1) else {
                bail!(CmdError::InvalidArgument { arg: "-q" });
            };
            let bit = lookup_error(name, "shopt")?;
            let code = i32::from(!state.option_on(bit));
            state.set_last_exit(code);
        }
        Some(flag) if flag.eq_bytes(b"-s") || flag.eq_bytes(b"-u") => {
            let enable = flag.eq_bytes(b"-s");
            for name in args.get(1..).unwrap_or(&[]) {
                let bit = lookup_error(name, "shopt")?;
                state.set_option(bit, enable);
            }
            state.set_last_exit(0);
        }
        Some(flag) => bail!(CmdError::ShellOptionUnknown("shopt", flag.clone())),
    }
    Ok(fields)
}

fn lookup_error(name: &ShortCStr, command: &'static str) -> Result<u32, Report<CmdError>> {
    Ok(crate::options::lookup(name).ok_or(CmdError::ShellOptionUnknown(command, name.clone()))?)
}
