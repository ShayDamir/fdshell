// mutants: -C --lib -C --test -C block_redirect -C --test -C loops -- -E 'test(/^parse::/) | binary(block_redirect) | binary(loops)'

mod ansi_c;
mod escape;
mod mask;
mod regex_word;
mod single;
mod state;
mod statement;
mod step;

pub(super) use state::State;
pub(crate) use statement::HeredocMask;
pub(crate) use statement::tokenize_statement;

use super::Token;
use crate::error::parse::ParseError;
use alloc::vec::Vec;
use error_stack::Report;

pub fn tokenize(line: &[u8]) -> Result<Vec<Token>, Report<ParseError>> {
    run(line, false, None)
}

/// Tokenize one `[[ … ]]` body: the statement tokenizer with the conditional
/// mode on, so a `=~` right-hand side is read as one ERE word
/// ([`regex_word`], task #756). The statement surface is untouched —
/// `echo x =~ (a|b)` tokenizes exactly as it does without it.
pub fn tokenize_conditional(line: &[u8]) -> Result<Vec<Token>, Report<ParseError>> {
    run(line, true, None)
}

/// [`tokenize_statement`]'s heredoc path: the same byte machine over
/// the masked iterator, with the mask threaded to the helpers that
/// re-read `line` behind the iterator's back.
pub(super) fn run_masked(
    line: &[u8],
    mask: &HeredocMask,
) -> Result<Vec<Token>, Report<ParseError>> {
    run(line, false, Some(mask))
}

/// The byte machine both entries share: the word under construction, its quote
/// mask and spans, and the per-byte dispatch of the unquoted path. With a
/// mask, each iterator byte is the masked byte at its index, so heredoc
/// bodies never reach the dispatch as data.
fn run(
    line: &[u8],
    cond: bool,
    mask: Option<&HeredocMask>,
) -> Result<Vec<Token>, Report<ParseError>> {
    let mut st = if cond {
        State::conditional()
    } else {
        State::new()
    };
    let mut bytes = line
        .iter()
        .copied()
        .enumerate()
        .map(|(idx, b)| mask.and_then(|m| m.byte(line, idx)).unwrap_or(b))
        .peekable();
    while let Some(b) = bytes.next() {
        st.pos += 1;
        if st.in_single {
            if !st.single_char(b)? {
                st.in_single = false;
                st.single_start = None;
                st.ansi_span = false;
                st.close_span();
            }
        } else if st.in_quotes {
            if !st.quoted_char(b, &mut bytes, line, mask)? {
                st.in_quotes = false;
                st.quote_start = None;
                st.close_span();
            }
        } else {
            st.dispatch(b, line, &mut bytes, mask)?;
        }
    }
    st.finish(line)
}

#[cfg(test)]
mod tests;
