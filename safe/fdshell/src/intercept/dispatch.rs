// mutants: -C --lib -C --test -C declare -C --test -C alias -C --test -C bg -C --test -C cd_expand -C --test -C colon -C --test -C fg -C --test -C history -C --test -C group -C --test -C hash -C --test -C help -C --test -C heredoc -C --test -C jobs -C --test -C last_arg -C --test -C loops -C --test -C pipeline -C --test -C positional -C --test -C read -C --test -C recvmsg -C --test -C redirect_scope -C --test -C sendmsg -C --test -C set_cmd -C --test -C set_opts -C --test -C shopt -C --test -C signalfd -C --test -C source -C --test -C strict -C --test -C test -C --test -C timeout -C --test -C times -C --test -C trap -C --test -C ulimit -C --test -C unset -C --test -C wait -C --test -C wordsplit -C --test -C xtrace -- -E 'test(/^intercept::tests::/) | test(/^intercept::dispatch::/) | binary(alias) | binary(bg) | binary(cd_expand) | binary(colon) | binary(declare) | binary(fg) | binary(history) | binary(group) | binary(hash) | binary(help) | binary(heredoc) | binary(jobs) | binary(last_arg) | binary(loops) | binary(pipeline) | binary(positional) | binary(read) | binary(recvmsg) | binary(redirect_scope) | binary(sendmsg) | binary(set_cmd) | binary(set_opts) | binary(shopt) | binary(signalfd) | binary(source) | binary(strict) | binary(test) | binary(timeout) | binary(times) | binary(trap) | binary(ulimit) | binary(unset) | binary(wait) | binary(wordsplit) | binary(xtrace)'

//! The intercepted-command dispatch table.

use super::Handled;
use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The table's adapter for handlers that consume raw words: no field list, so
/// `$_` follows the raw rule. The `false` row is pinned directly
/// (`tests.rs`): no current handler answers it, but the adapter's spec is
/// the `ran` flag itself (CATCHING_MUTANTS rule 33).
fn handled(ran: bool) -> Option<Handled> {
    if ran { Some((None, None)) } else { None }
}

/// The table's adapter for handlers whose words went through the pipeline: they
/// hand their field list back, so `$_` is the last **expanded** field.
fn handled_fields(fields: Option<Vec<ShortCStr>>) -> Option<Handled> {
    Some((None, fields))
}

/// The same adapter for a handler whose field list is not optional.
fn handled_words(fields: Vec<ShortCStr>) -> Option<Handled> {
    Some((None, Some(fields)))
}

/// Route an intercepted command to its handler; `Ok(None)` when `cmd` is not
/// intercepted. The handler's own control and field list travel together (see
/// `super::Handled`).
pub(crate) fn dispatch(
    cmd: &[u8],
    line: &[u8],
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<super::Handled>, Report<CmdError>> {
    // Add new commands here AND to `INTERCEPTED_COMMANDS` (commands.rs).
    match cmd {
        b"alias" => super::alias_cmd::run_alias(line, cmdline, text, cell).map(handled_words),
        b"unalias" => super::alias_cmd::run_unalias(line, cmdline, text, cell).map(handled_words),
        b"cd" => super::cd::run_cd(line, cmdline, text, cell).map(handled_fields),
        b":" => super::colon::run_colon(line, cmdline, cell).map(handled_fields),
        b"exit" | b"quit" => super::exit::run_exit(line, cmdline, cell).map(handled_words),
        b"become" => super::become_cmd::run_become(line, cmdline, cell).map(handled),
        b"declare" | b"readonly" | b"typeset" => {
            super::declare::run(line, cmdline, text, cell).map(handled_fields)
        }
        b"exec" => super::become_cmd::run_exec(line, cmdline, cell).map(handled),
        b"export_fd" => super::export_fd::run_export_fd(line, cmdline, cell).map(handled_words),
        b"waitpid" => super::waitpid::run_waitpid(line, cmdline, cell).map(handled_words),
        b"wait" => super::wait_cmd::run_wait(line, cmdline, cell).map(handled_fields),
        b"jobs" => super::jobs_cmd::run_jobs(line, cmdline, cell).map(handled_words),
        b"bg" => super::bg_cmd::run_bg(line, cmdline, cell).map(handled_words),
        b"fg" => super::fg_cmd::run_fg(line, cmdline, cell).map(handled_words),
        b"fc" => super::fc_cmd::run_fc(line, cmdline, cell)
            .map(handled_words)
            .change_context(CmdError::Parse),
        b"history" => super::history_cmd::run_history(line, cmdline, cell)
            .map(handled_words)
            .change_context(CmdError::Parse),
        b"times" => super::times::run_times(line, cmdline, cell).map(handled),
        b"export" => super::exports::run_export(line, cmdline, text, cell).map(handled_fields),
        b"eval" => super::eval_cmd::run_eval(line, cmdline, text, cell).map(Some),
        b"source" | b"." => super::source::run_source(line, cmdline, text, cell).map(Some),
        b"envfilter" => super::envfilter::run_envfilter(line, cmdline, cell).map(handled_words),
        b"shift" => super::shift::run_shift(line, cmdline, cell).map(handled_words),
        b"hash" => super::hash_cmd::run_hash(line, cmdline, cell).map(handled_fields),
        b"let" => super::let_cmd::run_let(line, cmdline, cell).map(handled_fields),
        b"local" => super::local::run_local(line, cmdline, text, cell).map(handled_fields),
        b"set" => super::set_cmd::run_set(line, cmdline, text, cell).map(handled_fields),
        b"shopt" => super::shopt::run_shopt(line, cmdline, text, cell).map(handled_words),
        b"read" => super::read::run_read(line, cmdline, text, cell).map(handled_words),
        b"ulimit" => super::ulimit_cmd::run_ulimit(line, cmdline, cell).map(handled_words),
        b"signalfd" => super::signalfd_cmd::run_signalfd(line, cmdline, cell).map(handled_words),
        b"timeout" => super::timeout_cmd::run_timeout(line, cmdline, cell)
            .map(handled_words)
            .change_context(CmdError::Parse),
        b"trap" => super::trap_cmd::run_trap(line, cmdline, text, cell).map(handled_fields),
        b"send_fd" => super::send_fd::run_send_fd(line, cmdline, cell).map(handled_words),
        b"sendmsg" => super::sendmsg::run_sendmsg(line, cmdline, cell)
            .map(handled_words)
            .change_context(CmdError::Parse),
        b"recvmsg" => super::recvmsg::run_recvmsg(line, cmdline, text, cell).map(handled_words),
        b"getopts" => super::getopts::run_getopts(line, cmdline, cell).map(handled_words),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests;
