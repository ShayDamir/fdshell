//! The crate's public surface: the names `src/main.rs` and the integration
//! tests reach for. Keeping it in one file leaves the crate root as the plain
//! list of its modules (STYLE §2.9).

pub use crate::app::AppError;
pub use crate::cli::{CliArgs, load_script, parse_cli_args};
pub use crate::completion::companion::is_companion_invocation;
pub use crate::debug::install_debug_hooks;
pub use crate::init::{FdShellMode, init_shellfd};
pub use crate::repl::{exec_cmd, run};
pub use crate::state::ShellState;

/// Run as the reference companion: serve the completion protocol from
/// the dirfd handed over in the environment. Never returns.
pub fn run_companion() -> ! {
    sys::exit(crate::completion::companion::serve::serve(
        &sys::env::getenv,
    ))
}
