// mutants: --include-test fdshell --include-test alias --include-test cd_expand --include-test colon --include-test group --include-test hash --include-test help --include-test heredoc --include-test last_arg --include-test loops --include-test pipeline --include-test positional --include-test read --include-test recvmsg --include-test redirect_scope --include-test sendmsg --include-test set_cmd --include-test set_opts --include-test shopt --include-test signalfd --include-test source --include-test strict --include-test test --include-test timeout --include-test times --include-test trap --include-test ulimit --include-test unset --include-test wait --include-test wordsplit --include-test xtrace

#[cfg(test)]
use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
#[cfg(test)]
use crate::state::ShellState;
use alloc::vec::Vec;
use sys::ShortCStr;
#[cfg(test)]
use sys::fork_cell::ForkCell;

pub(crate) use entry::try_intercept;
pub(crate) use expansion::expanded_words;

/// The control a handler propagates, and the **expanded** field list it consumed
/// (`None` when no substitution pipeline ran).
type Handled = (Option<LoopControl>, Option<Vec<ShortCStr>>);

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

mod alias_cmd;
mod become_cmd;
mod bg_cmd;
mod cd;
mod colon;
pub(crate) mod commands;
mod declare;
mod dispatch;
mod entry;
mod envfilter;
mod envfilter_display;
mod eval_cmd;
mod exit;
mod expansion;
mod export_fd;
pub(crate) mod exports;
mod fc_cmd;
mod fg_cmd;
mod fields;
pub(crate) mod getopts;
mod hash_cmd;
mod history_cmd;
pub(crate) mod jobs_cmd;
mod landlock_cmd;
mod last_arg_frame;
mod let_cmd;
mod local;
mod quoting;
pub(crate) mod read;
mod recvmsg;
mod send_fd;
mod sendmsg;
mod set_cmd;
mod set_limit;
mod set_list;
mod set_positional;
mod set_scan;
mod set_short;
mod shift;
mod shopt;
mod signalfd_cmd;
mod source;
mod timeout_cmd;
mod times;
mod trap_cmd;
mod ulimit_cmd;
mod validation;
mod wait_cmd;
mod waitpid;
