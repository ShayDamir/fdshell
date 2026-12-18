// mutants: -C --lib -C --test -C builtin_first -- -E 'test(/^child::/) | binary(builtin_first)'

mod accept;
mod bind;
mod command_cmd;
mod connect;
mod copy_file_range;
mod delegated;
pub(crate) mod dispatch;
mod error;
pub(crate) mod exec_fd;
mod explain;
pub(crate) mod external;
mod fdexplain;
mod fdops;
pub(crate) mod fdpass;
mod flags;
mod flock;
mod help;
mod intercepted;
mod listen;
mod ls;
mod netaddr;
mod printf;
mod readlink;
mod resolve;
mod run;
mod setup_shellfd;
mod simple;
mod statx;
pub(crate) mod test;
mod type_cmd;
mod user_function;
mod verity;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::state::ShellState;
use core::ffi::CStr;
use sys::ShortCStr;

pub(crate) use error::handle_builtin_error;
pub(crate) use run::apply_redirects;
pub use run::child_main;

pub struct Command {
    pub prefix: BuiltinPrefix,
    pub name: ShortCStr,
}

/// Everything a builtin handler may need: the command name, the substituted
/// argument references, the raw args, and the shell state. The state is a
/// **mutable** borrow (task #721): a write door like `printf -v`'s assignment
/// needs `&mut ShellState`, and a `&mut` inside a shared `Ctx` is writable
/// through it, so no handler signature moves.
pub struct Ctx<'a> {
    pub(crate) name: ShortCStr,
    pub(crate) refs: &'a [&'a CStr],
    pub(crate) args: &'a [ShortCStr],
    pub(crate) state: &'a mut ShellState,
}

impl<'a> Ctx<'a> {
    fn new(
        name: ShortCStr,
        refs: &'a [&'a CStr],
        args: &'a [ShortCStr],
        state: &'a mut ShellState,
    ) -> Self {
        Self {
            name,
            refs,
            args,
            state,
        }
    }
}

impl From<&CommandLine> for Command {
    fn from(cmdline: &CommandLine) -> Self {
        Command {
            prefix: cmdline.prefix,
            name: cmdline.command.clone(),
        }
    }
}
