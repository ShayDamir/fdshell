// mutants: --include-test fdshell --include-test alias --include-test bg --include-test cd_expand --include-test colon --include-test fg --include-test group --include-test hash --include-test help --include-test heredoc --include-test last_arg --include-test loops --include-test pipeline --include-test positional --include-test read --include-test recvmsg --include-test redirect_scope --include-test sendmsg --include-test set_cmd --include-test set_opts --include-test shopt --include-test signalfd --include-test source --include-test strict --include-test test --include-test timeout --include-test times --include-test trap --include-test ulimit --include-test unset --include-test wait --include-test wordsplit --include-test xtrace

//! Intercepted command names — the shell-command half of the `help` output.
//!
//! Every command matched in `intercept.rs::try_intercept` (except the
//! `quit`/`.` aliases of `exit`/`source`) must appear here so `help` and its
//! tests can enumerate them.

pub(crate) const INTERCEPTED_COMMANDS: &[&[u8]] = &[
    b":",
    b"alias",
    b"become",
    b"bg",
    b"cd",
    b"declare",
    b"envfilter",
    b"eval",
    b"exec",
    b"exit",
    b"export",
    b"export_fd",
    b"fc",
    b"fg",
    b"getopts",
    b"hash",
    b"history",
    b"jobs",
    b"landlock",
    b"let",
    b"local",
    b"read",
    b"readonly",
    b"recvmsg",
    b"send_fd",
    b"sendmsg",
    b"set",
    b"shift",
    b"shopt",
    b"signalfd",
    b"source",
    b"times",
    b"timeout",
    b"typeset",
    b"trap",
    b"ulimit",
    b"unalias",
    b"wait",
    b"waitpid",
];

/// Every word the dispatch table (`intercept/dispatch.rs`) handles, including
/// the `quit`/`.` aliases of `exit`/`source` (which `help` does not list).
/// Keep this in sync with the dispatch table: a new command there must appear
/// in `INTERCEPTED_COMMANDS` (or be an alias), or `run/parent.rs` sends it to
/// the forked launch path and the builtin never runs in the shell.
pub(crate) fn is_intercepted(cmd: &[u8]) -> bool {
    INTERCEPTED_COMMANDS.contains(&cmd) || cmd == b"quit" || cmd == b"."
}

/// The intercepted commands that run in the shell process, so their
/// redirections are scoped and restored when the command finishes. The
/// process-replacing `exec`/`become` family is excluded: the process image is
/// replaced, so there is nothing to restore.
pub(crate) fn is_in_process(cmd: &[u8]) -> bool {
    is_intercepted(cmd) && cmd != b"exec" && cmd != b"become"
}
