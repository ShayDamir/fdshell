// mutants: -C --lib -C --test -C shopt -- -E 'test(/^intercept::shopt::/) | binary(shopt)'

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::LocalFd;
use sys::ScriptText;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// `shopt -s/-u name…`, `shopt -q name`, or bare `shopt` (list); plus the
/// strict-base pin `--dirfd %name` / `--dirfd=%name` (README "Strict mode"):
/// the pin is orthogonal to the option words — extracted and resolved first,
/// so a bad `--dirfd` leaves the state untouched — and a strict-enable
/// without it resets the base to `%CWD` (the reset rule).
pub(crate) fn run_shopt(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    _text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    super::validation::validate_intercept(line, "shopt", cmdline)?;
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let (args, pin) = extract_dirfd(&cmdline.args, &state)?;
    let pinned = pin.is_some();
    apply_base(&mut state, &args, pin);
    match args.first() {
        None => {
            // A bare `shopt --dirfd %X` pins without listing the options.
            if !pinned {
                sys::OUT
                    .write_all(&crate::options::list(state.options))
                    .ok();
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
                state.options = crate::options::set(state.options, bit, enable);
            }
            state.set_last_exit(0);
        }
        Some(flag) => bail!(CmdError::ShellOptionUnknown("shopt", flag.clone())),
    }
    Ok(true)
}

/// Pull `--dirfd` / `--dirfd=VALUE` out of the word list and resolve the value
/// to a frozen clone of the named directory fd. `shopt` consumes **raw** words
/// (no substitution pipeline), exactly like `cd %dir`, so the value is an
/// fd-variable word read raw: `%` stripped, the bare name looked up in the fd
/// table (the `cd`/`send_fd` lookup), and the fd cloned — the clone refers to
/// the directory inode, so `cd`, a later re-bind and `unset` cannot move it.
/// Both spellings are accepted, mirroring the builtins' argparse split.
fn extract_dirfd(
    args: &[ShortCStr],
    state: &ShellState,
) -> Result<(Vec<ShortCStr>, Option<LocalFd>), Report<CmdError>> {
    let mut rest = Vec::new();
    let mut pin = None;
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        if let Some(value) = arg.strip_prefix(b"--dirfd=") {
            pin = Some(resolve_pin(&value, state)?);
        } else if arg.eq_bytes(b"--dirfd") {
            let value = args.get(i + 1).ok_or(CmdError::ShoptDirfd)?;
            pin = Some(resolve_pin(value, state)?);
            i += 1;
        } else {
            rest.push(arg.clone());
        }
        i += 1;
    }
    Ok((rest, pin))
}

/// `%name` → a frozen clone of the named directory fd. A value without `%` is
/// [`CmdError::ShoptDirfd`]; an unset name is [`CmdError::FdNotSet`].
fn resolve_pin(value: &ShortCStr, state: &ShellState) -> Result<LocalFd, Report<CmdError>> {
    let name = value.strip_prefix(b"%").ok_or(CmdError::ShoptDirfd)?;
    let fdvar = state.fds.get(&name).ok_or(CmdError::FdNotSet)?;
    fdvar.fd.try_clone().change_context(CmdError::Fd)
}

/// The base decision: a given pin pins the base; a strict-enable (`-s` naming
/// `strict`) without a pin resets it to `%CWD` — the reset rule, so after any
/// strict-enable the base is either the default or the one that command named.
/// `-u`, every other toggle and a bare query leave the stored pin alone.
fn apply_base(state: &mut ShellState, args: &[ShortCStr], pin: Option<LocalFd>) {
    if let Some(fd) = pin {
        state.strict_dirfd = Some(fd);
    } else if args.first().is_some_and(|f| f.eq_bytes(b"-s"))
        && args.iter().skip(1).any(|n| n.eq_bytes(b"strict"))
    {
        state.strict_dirfd = None;
    }
}

fn lookup_error(name: &ShortCStr, command: &'static str) -> Result<u32, Report<CmdError>> {
    Ok(crate::options::lookup(name).ok_or(CmdError::ShellOptionUnknown(command, name.clone()))?)
}
