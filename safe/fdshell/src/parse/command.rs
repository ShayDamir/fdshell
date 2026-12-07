// mutants: -C --lib -C --test -C command -- -E 'test(/^parse::/) | binary(command)'

pub(crate) mod collect_tail;
mod redirect_first;

use crate::error::parse::ParseError;
use crate::optparse::{Boundary, word_class};
use crate::parse::BuiltinPrefix;
use crate::parse::CommandLine;
use crate::parse::Token;
use crate::parse::builtin::is_builtin;
use crate::parse::envassign;
use crate::parse::heredoc::HeredocBody;
use error_stack::{Report, ensure};
use sys::Position;

/// The option words in front of `command`, judged on the word as written (this
/// surface's rule, task #692): the quotes-stripped text must be an option word, so
/// a quoted spelling still reads as the option (bash agrees) while a word whose
/// text arrives from an expansion does not (bash parses options after expansion,
/// and the divergence is documented). The boundary is the shared grammar's
/// (`crate::optparse`, task #694): a word of accepted letters, a cluster, and the
/// `--` terminator all keep `command` the command word, and so does a word with a
/// letter the surface will reject — the letters, the pair of lines and the status
/// are the runtime surface's to answer.
fn next_is_option(tokens: &[Token], prefix: usize) -> bool {
    tokens
        .get(prefix + 1)
        .is_some_and(|t| word_class(t.word.as_bytes().unwrap_or(&[])) != Boundary::Data)
}

pub fn parse_command(
    tokens: &[Token],
    line: &[u8],
    specs: &[HeredocBody],
    set_at: Position,
) -> Result<CommandLine, Report<ParseError>> {
    ensure!(
        envassign::has_command_word(tokens),
        ParseError::ExpectedCommand
    );
    // Leading `NAME=value` words are scoped to this command (POSIX 2.9.1);
    // the keyword and builtin checks run on the first word after the prefix.
    let prefix = envassign::prefix_len(tokens);
    // POSIX #2.9: a statement whose word 0 is a redirection and whose remaining
    // words are all redirections is a command with an **empty** command word
    // (`>f`, `VAR=x >f`, `>f 2>&1`); the run side runs it in-process at rc 0.
    if redirect_first::leads(tokens, prefix, line, specs)? {
        return redirect_first::build(tokens, prefix, line, specs, set_at);
    }
    // `builtin NAME` dispatches as a builtin only; `command NAME` (bash:
    // bypasses user functions) dispatches as a builtin if the name is one,
    // else falls through to the external (PATH) search.
    let (kw, cmd_prefix) = match tokens.get(prefix) {
        Some(t) if t.word.eq_bytes(b"builtin") => (1usize, BuiltinPrefix::Builtin),
        // A `-v`/`-V` option word directly after `command` (task #692) keeps
        // `command` the command word — the option is judged on the word as
        // written, and the names behind it answer the lookup chain.
        Some(t) if t.word.eq_bytes(b"command") && next_is_option(tokens, prefix) => {
            (0usize, BuiltinPrefix::Command)
        }
        Some(t) if t.word.eq_bytes(b"command") => (1usize, BuiltinPrefix::Command),
        Some(t) if is_builtin(&t.word) => (0usize, BuiltinPrefix::Builtin),
        _ => (0usize, BuiltinPrefix::None),
    };
    let command = tokens
        .get(prefix + kw)
        .ok_or(ParseError::ExpectedCommand)?
        .word
        .clone();
    super::command_args::finish_command(
        cmd_prefix,
        command,
        tokens,
        prefix + kw + 1,
        line,
        specs,
        set_at,
    )
}
