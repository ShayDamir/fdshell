#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod alias_expand;
mod app;
mod arith;
mod brace;
mod brace_expand;
pub mod busybox;
mod bytes;
mod capture;
mod caret;
mod case_exec;
mod cd;
mod child;
mod cli;
mod cmd_subst;
mod command_word;
mod comment;
mod completion;
mod cond;
mod debug;
mod depth;
mod envfilter;
mod error;
mod exec;
mod expand;
mod exports;
mod fd_read;
mod for_run;
mod function_call;
mod glob;
mod group_exec;
mod history;
mod if_exec;
mod init;
mod intercept;
mod interrupt;
mod io;
mod keywords;
mod last_arg;
mod launch;
mod loop_;
mod loop_control;
pub mod main_cli;
mod mask;
mod nest;
mod numarg;
mod options;
mod paren_scan;
mod parse;
mod pipeline;
mod postlaunch;
mod redirect;
mod region_scan;
mod repl;
mod replacer;
mod run;
mod run_dispatch;
mod run_env;
mod run_origin;
mod scan;
mod script;
pub mod script_loader;
mod segment;
mod state;
mod substitute;
mod task;
mod time_exec;
mod trap_exec;
mod verbose;
mod wait;
mod warn;
mod winsize;
mod xtrace;

#[cfg(test)]
extern crate std;
#[cfg(test)]
mod tests;

pub use app::AppError;
pub use cli::{CliArgs, load_script, parse_cli_args};
pub use debug::install_debug_hooks;
pub use init::{FdShellMode, init_shellfd};
pub use repl::{exec_cmd, run};
pub use state::ShellState;
