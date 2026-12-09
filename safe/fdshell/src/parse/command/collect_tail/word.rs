// mutants: -C --lib -C --test -C command -- -E 'test(/^parse::/) | binary(command)'

//! The plain-word placement of the command tail: which slot one plain word
//! fills, as [`super::collect`]'s loop drives it.

use crate::parse::envassign;
use crate::parse::{CommandLine, Token};

/// One plain word: into the open command slot when there is one (word 0 of
/// `>f g` — its mask, spans and quoted flag are word 0's, as `finish_command`
/// builds them), into `args` otherwise.
///
/// An assignment-shaped word never takes the **open** slot: POSIX #2.9 keeps it
/// in the scoped prefix (`x=1 > a y=2` applies **both** assignments, as bash
/// does), and the slot stays open for the next word. The judgement is
/// `envassign`'s own, not a copy of it.
///
/// Stays free: its data is this module's `CommandLine`, not the token's own state
/// (task #550).
pub(super) fn word(cmd: &mut CommandLine, tok: &Token, slot: &mut bool) {
    let Token {
        word: t,
        start: ts,
        end: te,
        mask,
        spans,
        ..
    } = tok;
    let quoted = t.is_shorter_than_span(*ts, *te);
    if *slot {
        if let Some(assign) = envassign::assign_of(t, mask, spans) {
            cmd.env_assigns.push(assign);
            return;
        }
        cmd.command = t.clone();
        cmd.command_mask = mask.to_vec();
        cmd.command_span = spans.to_vec();
        cmd.command_quoted = quoted;
        *slot = false;
        return;
    }
    cmd.args.push(t.clone());
    cmd.args_mask.push(mask.to_vec());
    cmd.args_span.push(spans.to_vec());
    cmd.args_quoted.push(quoted);
}
