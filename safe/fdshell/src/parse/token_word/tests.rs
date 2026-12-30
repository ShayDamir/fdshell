#![allow(clippy::unwrap_used)]

use crate::mask::MaskBit;
use crate::parse::Token;
use crate::parse::token::tokenize;
use alloc::vec;
use sys::ShortCStr;

/// [`Token::span_word`] is the parse layer's separator-recognition gate (task #336), read
/// on the tokenizer's **own** tokens: a real separator byte passes, every quoted
/// spelling of the same text is word data. `"";` is the mask-blindness pin (the
/// empty pair is its own token, the `;` a real one-byte one) and `a";"b` pins
/// that a glued quoted separator is one word whose text is `a;b`. The escape
/// pair stays in the **text** (`parse/token/escape.rs`), so the `\;` row pins
/// that no gate is needed there — and that nobody widens the text test into a
/// quote-removed comparison, which is what would split `echo a \; b`.
#[test]
fn span_word_gates_every_separator_spelling() {
    let at = |line: &[u8], i: usize| tokenize(line).unwrap().get(i).cloned().unwrap();
    // A `;` byte and a newline are the same token, and both pass: #355's
    // disguise survives the gate, because a separator token's span is the one
    // byte it stands for.
    assert!(at(b"a ; b", 1).span_word(b";"));
    assert!(at(b"a\nb", 1).span_word(b";"));
    assert!(at(b"a ) b", 1).span_word(b")"));
    // The quoted spellings of the same text are word data.
    assert!(!at(b"a \";\" b", 1).span_word(b";"));
    assert!(!at(b"a ';' b", 1).span_word(b";"));
    assert!(!at(b"a \")\" b", 1).span_word(b")"));
    assert!(!at(b"a \"|\" b", 1).span_word(b"|"));
    assert!(!at(b"a \"&\" b", 1).span_word(b"&"));
    // `"";`: the empty word token owns no mask bit and no separator text, the
    // `;` behind it is the real separator.
    let toks = tokenize(b"a \"\"; b").unwrap();
    assert!(!toks.get(1).unwrap().span_word(b";"));
    assert!(toks.get(2).unwrap().span_word(b";"));
    // `a";"b` is one word, text `a;b`: no separator-shaped text to gate.
    let glued = tokenize(b"a\";\"b").unwrap();
    assert_eq!(glued.len(), 1);
    assert!(!glued.first().unwrap().span_word(b";"));
    // The escape pair stays in the text, so no arm sees a separator.
    assert_eq!(at(b"a \\; b", 1).word.as_bytes().unwrap(), b"\\;");
    assert!(!at(b"a \\; b", 1).span_word(b";"));
    assert!(!at(b"a \\) b", 1).span_word(b")"));
    assert!(!at(b"a \\| b", 1).span_word(b"|"));
    // The unquoted pair of each quoted row above, so an inverted gate is dead.
    assert!(at(b"a | b", 1).span_word(b"|"));
    assert!(at(b"a & b", 1).span_word(b"&"));
    // The text half: the gate is not a quoting test alone.
    assert!(!at(b"a ; b", 1).span_word(b"|"));
    assert!(!at(b"a ) b", 1).span_word(b";"));
    assert!(!at(b"a & b", 1).span_word(b";"));
}

/// CATCHING_MUTANTS rule 19: the program-level claim that "a pattern token reaches
/// no raw-span reader" does not bind a helper-level call, so the helper's own
/// answer is pinned exactly — text, start, end, `fully_quoted`, mask, spans — on a
/// token with `start > 0` and a quote span behind the `(` (the row the upstream
/// rejection forbids). Values measured on the clean tree.
#[test]
fn take_open_paren_answers_with_the_exact_shifted_tuple() {
    let token: Token = Token {
        word: ShortCStr::from(c"(a*x"),
        start: 5,
        end: 9,
        fully_quoted: false,
        mask: vec![
            MaskBit::Unquoted,
            MaskBit::QuotedStart,
            MaskBit::Unquoted,
            MaskBit::Unquoted,
        ],
        spans: vec![1],
    };
    assert_eq!(
        token.take_open_paren(),
        Some(vec![Token {
            word: ShortCStr::from(c"a*x"),
            start: 6,
            end: 9,
            fully_quoted: false,
            mask: vec![MaskBit::QuotedStart, MaskBit::Unquoted, MaskBit::Unquoted],
            spans: vec![0],
        }]),
    );
    // The token *is* the `(` (POSIX's spaced `( pattern )`): nothing is left of it,
    // so the answer is the empty list, not a shifted row.
    let token: Token = Token {
        word: ShortCStr::from(c"("),
        start: 4,
        end: 5,
        fully_quoted: false,
        mask: vec![MaskBit::Unquoted],
        spans: vec![],
    };
    assert_eq!(token.take_open_paren(), Some(vec![]));
}

/// [`Token::opens_with_open_paren`] is the word-level twin of
/// [`Token::take_open_paren`] (task **#470**): the two signals are the mask bit
/// and the leading byte, read on the tokenizer's **own** tokens. A word that
/// opens with an unquoted `(` is the control operator; the quoted `"(b` keeps
/// its bit, an escaped `\(` keeps the backslash as the leading byte, and a `(`
/// behind the first byte is word data — the rows that kill the method's identity
/// mutants on both signals (CATCHING_MUTANTS rule 8).
#[test]
fn opens_with_open_paren_reads_the_two_signals() {
    let at = |line: &[u8], i: usize| tokenize(line).unwrap().get(i).cloned().unwrap();
    assert!(at(b"a (bc d", 1).opens_with_open_paren());
    assert!(at(b"a ( b", 1).opens_with_open_paren());
    assert!(!at(b"a a(b b", 1).opens_with_open_paren());
    assert!(!at(b"a \"(b\" b", 1).opens_with_open_paren());
    assert!(!at(b"a \\(b b", 1).opens_with_open_paren());
    assert!(!at(b"a x b", 1).opens_with_open_paren());
}

/// [`Token::take_amp_prefix`] takes the terminator's `&` off a glued
/// `;&`/`;;&` pattern word (task #859): only an **unquoted** leading `&`
/// with content behind it is taken. The two guards are the reading of the
/// `&` as word data, not a terminator: a quoted `"&if` keeps its `&` (the
/// mask's first bit is quoted), and a bare `&` token is the terminator's
/// own word, so there is nothing behind the `&` to take. The positive row
/// pins the exact shifted tuple, as [`take_open_paren_answers_with_the_exact_shifted_tuple`]
/// pins its own.
#[test]
fn take_amp_prefix_takes_only_an_unquoted_amp_with_content() {
    let token: Token = Token {
        word: ShortCStr::from(c"&if"),
        start: 5,
        end: 8,
        fully_quoted: false,
        mask: vec![MaskBit::Unquoted, MaskBit::QuotedStart, MaskBit::Unquoted],
        spans: vec![1],
    };
    assert_eq!(
        token.take_amp_prefix(),
        Some(vec![Token {
            word: ShortCStr::from(c"if"),
            start: 6,
            end: 8,
            fully_quoted: false,
            mask: vec![MaskBit::QuotedStart, MaskBit::Unquoted],
            spans: vec![0],
        }]),
    );
    // A quoted leading `&` is word text, never a terminator.
    let token: Token = Token {
        word: ShortCStr::from(c"&if"),
        start: 5,
        end: 8,
        fully_quoted: false,
        mask: vec![MaskBit::Quoted, MaskBit::Quoted, MaskBit::Quoted],
        spans: vec![],
    };
    assert_eq!(token.take_amp_prefix(), None);
    // A bare `&` token has no content behind the `&`.
    let token: Token = Token {
        word: ShortCStr::from(c"&"),
        start: 4,
        end: 5,
        fully_quoted: false,
        mask: vec![MaskBit::Unquoted],
        spans: vec![],
    };
    assert_eq!(token.take_amp_prefix(), None);
}
