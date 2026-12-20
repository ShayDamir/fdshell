// mutants: -C --lib -C --test -C brace_expand -- -E 'test(/^brace_expand::/) | binary(brace_expand)'

//! The `[[ … ]]` bodies brace expansion must not touch (task #756): bash
//! brace-expands nothing inside a conditional command, so `[[ a{2,3} == a{2,3} ]]`
//! is a literal comparison and `[[ x =~ a{2,3} ]]` keeps its interval for the
//! ERE engine. Both gates are `parse/bracket_cmd.rs::detect`'s own — the opener
//! is the **word** test (`[[a{2}]]` is the command word `[[a{2}]]`, and
//! `echo [[ {a,b} ]]` is data), and the closer is a `]]` word preceded by
//! whitespace, so `[[ a]]` keeps expanding.
//!
//! Several regions on one line are walked: `scan/advance/bracket.rs` keeps a
//! body opaque to the `;`/`&&`/`||` scanners, so `[[ x =~ a;b ]]` reaches the
//! lexer whole and a second `[[ … ]]` behind it is still a region.

use alloc::vec::Vec;

use crate::parse::Token;

/// The token indices between a `[[` opener and its `]]` closer, exclusive of
/// both — the body's tokens, which stay byte-exact through the rebuild.
pub(super) fn bracket(line: &[u8], tokens: &[Token]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    if !opens(line) {
        return out;
    }
    let mut i = 0;
    while let Some(token) = tokens.get(i) {
        if !token.span_word(b"[[") {
            i += 1;
            continue;
        }
        let mut j = i.saturating_add(1);
        while let Some(inner) = tokens.get(j) {
            if closes(line, inner) {
                break;
            }
            out.push(j);
            j += 1;
        }
        i = j.saturating_add(1);
    }
    out
}

/// The statement opens as a conditional command: the trimmed bytes start with
/// `[[` followed by whitespace, the word test and not the byte pair.
fn opens(line: &[u8]) -> bool {
    line.trim_ascii()
        .strip_prefix(b"[[")
        .is_some_and(|rest| rest.first().is_none_or(|b| b.is_ascii_whitespace()))
}

/// The `]]` closer: a word of its own whose preceding byte is whitespace, so a
/// glued `[[ a]]` — `detect`'s malformed shape — is not one.
fn closes(line: &[u8], token: &Token) -> bool {
    token.span_word(b"]]")
        && token
            .start
            .checked_sub(1)
            .is_some_and(|at| line.get(at).is_some_and(u8::is_ascii_whitespace))
}
