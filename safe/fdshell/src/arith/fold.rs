// mutants: --include-test fdshell --include-test arith --include-test set_opts
//! The raw-text `\<newline>` fold for arithmetic bodies.

use alloc::borrow::Cow;
use alloc::vec::Vec;

/// Drop every unquoted `\<newline>` pair from the body: bash removes pairs
/// before tokenizing, so a pair in a raw arithmetic body joins the text
/// (`1\<NL>2` is the number 12, `x\<NL>y` the name `xy`) instead of reaching
/// the lexer as a stray backslash. Pairs inside quotes are left untouched —
/// a single-quoted pair is literal source for the `$(…)` it sits in, and a
/// double-quoted pair belongs to the inner shell / upstream quoting. A `\`
/// not followed by a newline stays word bytes and errors as before. Bodies
/// without a `\` are borrowed untouched.
pub(super) fn fold_pairs<'a>(body: &'a [u8]) -> Cow<'a, [u8]> {
    if !body.contains(&b'\\') {
        return Cow::Borrowed(body);
    }
    let mut out = Vec::with_capacity(body.len());
    let mut i = 0usize;
    let mut single = false;
    let mut double = false;
    while let Some(&c) = body.get(i) {
        if single {
            single = c != b'\'';
            out.push(c);
            i += 1;
        } else if double {
            if c == b'\\' && body.get(i + 1).is_some() {
                out.extend(body.get(i..i + 2).unwrap_or(&[]));
                i += 2;
            } else {
                double = c != b'"';
                out.push(c);
                i += 1;
            }
        } else if c == b'\'' {
            single = true;
            out.push(c);
            i += 1;
        } else if c == b'"' {
            double = true;
            out.push(c);
            i += 1;
        } else if let Some(next) = body.get(i + 1).copied() {
            if c == b'\\' && next == b'\n' {
                i += 2;
            } else if c == b'\\' {
                out.push(c);
                out.push(next);
                i += 2;
            } else {
                out.push(c);
                i += 1;
            }
        } else {
            // No next byte: this is the last byte; push it and stop.
            out.push(c);
            break;
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests;
