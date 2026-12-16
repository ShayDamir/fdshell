//! One `<<` operator: its delimiter word, the two flags that select how it is
//! read (`<<-` tab stripping, a quoted (literal) delimiter) and the descriptor
//! its body goes to (`N<<word`).

// mutants: -C --lib -C --test -C heredoc -C --test -C herestring -C --test -C redirect -C --test -C procsub -- -E 'test(/^scan::heredoc::/) | test(/^parse::/) | binary(heredoc) | binary(herestring) | binary(redirect) | binary(procsub)'

use crate::bytes::fold::fold_quotes;
use crate::mask::MaskBit;
use crate::mask::quoted_at;
use alloc::vec::Vec;
use sys::ShortCStr;

mod word;

pub(crate) use word::word_with_operand_end;

/// One `<<` operator: the delimiter word plus the flags and the target
/// descriptor that select how the body is read and where it goes. `Operator`
/// is carried through both levels (the byte scanner and the token parser) so
/// the `<<-` / quoted / escape-folding / io-number decision is made once and
/// cannot diverge between them.
#[derive(Clone)]
pub(crate) struct Operator {
    /// The delimiter word: every quote byte stripped, unquoted escape pairs
    /// folded.
    pub(crate) delim: Vec<u8>,
    /// A quoted delimiter: the body is literal. POSIX XCU 2.3 quotes the word
    /// on any quote operator, so this is set by a `"`/`'` marker byte **or a
    /// folded unquoted escape pair** (`<<E\OF`, `<<\E\O\F`); a trailing lone
    /// `\` is no pair and quotes nothing.
    pub(crate) quoted: bool,
    /// The `<<-` form: strip leading tabs from the body and the terminator.
    pub(crate) strip: bool,
    /// The descriptor the body goes to: the io-number of `N<<word`, `0`
    /// (stdin) for the unprefixed form (`scan::heredoc::io::io_prefix`).
    pub(crate) fd: i32,
}

impl Operator {
    /// The operator of a raw delimiter word, in one pass over the raw bytes:
    /// POSIX #4.1 folds every unquoted `\X` pair to `X` (so `<<E\OF` delimits
    /// `EOF`) and POSIX quote removal drops every `"`/`'` marker byte (so
    /// `<<"Q"` delimits `Q` and `<<a'b'c` delimits `abc`). Folding and
    /// stripping share one pass because an escaped quote (`a\'b`) is data and
    /// must not read as a marker (LESSONS). `quoted` reports a POSIX quote
    /// operator anywhere in the word — a marker byte, **or a folded escape
    /// pair** (`\` is a quote operator, POSIX XCU 2.3, so `<<E\OF` quotes the
    /// body exactly like `<<"EOF"`; task #263). `strip` is the `<<-` marker,
    /// and `fd` is the io-number of the `[N]<<` form (`0` for the unprefixed
    /// form).
    pub(crate) fn new(raw: &[u8], strip: bool, fd: i32) -> Self {
        let (delim, quoted) = fold_quotes(raw);
        Self {
            delim,
            quoted,
            strip,
            fd,
        }
    }

    /// Whether the delimiter line `words` (no newline) ends this operator's
    /// body: byte-exact against the folded delimiter, or leading-tab-stripped
    /// in the `<<-` form.
    pub(crate) fn matches(&self, words: &[u8]) -> bool {
        let words = if self.strip { untab(words) } else { words };
        words == self.delim.as_slice()
    }

    /// The body bytes of `span`: the `<<-` form drops the leading tabs of
    /// every line, the plain form copies the span verbatim.
    pub(crate) fn body_bytes(&self, span: &[u8]) -> Vec<u8> {
        if self.strip {
            untab_body(span)
        } else {
            span.to_vec()
        }
    }
}

/// The operator word at `line[start..end]` (the `<`s at `start`/`start+1`) as
/// the tab-stripping marker flag plus the attached delimiter word. An empty
/// word means the bare form: the delimiter is the next word (`<< WORD`,
/// `<<- WORD`). Exactly one `-` is consumed, so `<<---` is the marker plus
/// the delimiter `--`.
pub(crate) fn operator_delim(line: &[u8], start: usize, end: usize) -> (bool, &[u8]) {
    match line.get(start + 2..end).unwrap_or_default() {
        [b'-', rest @ ..] => (true, rest),
        raw => (false, raw),
    }
}

/// The attached `<<` form: a delimiter byte follows `<<` (after an optional
/// `<<-` marker). `<<` and `<<-` alone are both bare: their delimiter is the
/// next word, read by the same raw-byte rule the parser uses.
pub(crate) fn attached(line: &[u8], start: usize, end: usize) -> bool {
    !operator_delim(line, start, end).1.is_empty()
}

/// The `;`/`|` arms are the operand's **quote-mask** decision (task #530, bug
/// #474 — they used to read the span flag, which left one text-only arm per
/// family): for a word whose text *is* the one-byte separator,
/// `mask::quoted_at(mask, 0)` is exactly the span test
/// `parse::word_quoted::span_word` makes, so a quoted `";"` / `"|"` is a **word**
/// — bash's file name `;` (`echo x > ";"` writes the file `;`, rc 0; `cat < ';'`
/// opens it) and the here-document's delimiter (`cat << ";"` with a body and a `;`
/// line delimits, as bash measures) — never the missing operand. The byte level is
/// in lockstep: `lines::delimiter_span` reads the raw bytes, where a quoted
/// separator's word text is `";"` / `"|"` and no arm can fire. The mask is exact
/// only for a word that **has bytes**: the empty arm keeps the **raw-span** flag as
/// its own input, because POSIX #2.3 removes quotes after tokenization, so a quoted
/// empty pair (`""`, `''`) *is* a word — the empty delimiter a here-document
/// terminates on (task #330) — where an empty span is the missing operand, and the
/// mask has no bit for a zero-byte quoted region. `empty_span_quoted` is that test,
/// computed by the caller owning the token span
/// (`parse::word_quoted::word_quoted`, whose span-vs-text length is the only signal
/// for a zero-byte quoted region); the path families pass `false` and keep the
/// documented `> ""` answer (bash parses `> ""` and fails at the open, so fdshell's
/// rc 1 parse error is its side of that pair, owned by #326/#329/#330 and pinned by
/// `tests/redirect.rs::quoted_empty_target_stays_a_parse_error`). A missing mask bit
/// pads to *unquoted*, so a short/empty mask degrades to the text-only rule.
/// Escape spellings reach **neither** arm: `\;` and `\|` keep the pair in the token
/// text (`parse/token/escape.rs`), so there is no separator text to gate. The four
/// here-doc rows that motivated the check — `cat <<"|"`, `<<'|'`, `<<"|x"`,
/// `<<"|EOF"`, each with its delimiter line — measure rc 0 and empty, bash-equal
/// (task #347), and `> "|z"` is parity today for the same reason (the arm reads a
/// whole-word text). Every bare-operand site calls this one function, so the
/// families cannot drift apart. The `(` arm (task #687) is the same mask rule:
/// an unquoted `(cat)` operand is bash's syntax error for every spaced operator
/// form and the bare here-doc delimiter; a quoted one is the word.
pub(crate) fn invalid_delimiter(
    word: &ShortCStr,
    mask: &[MaskBit],
    empty_span_quoted: bool,
) -> bool {
    (word.is_empty() && !empty_span_quoted)
        || operator_word(word, mask)
        || (word.eq_bytes(b";") && !quoted_at(mask, 0))
        || (word.eq_bytes(b"|") && !quoted_at(mask, 0))
        || (word.starts_with(b"(") && !quoted_at(mask, 0))
}

/// The operator-byte arm of the bare-operand rule, gated on the operand's own
/// quote mask: `<`, `>`, `&`, `%` make a word an operator only when the byte
/// is **unquoted**. POSIX #4.1 removes quotes after tokenization, so `"&f"`
/// is a plain word where `&f` is an operator. Byte-level twin:
/// `lines::delimiter_span` already gates on the raw span's first byte, so the
/// token level must read the mask and not the word text (LESSONS: byte-level
/// and token-level counts agree). A missing mask bit pads to *unquoted*, the
/// house idiom (`substitute/tilde.rs::prefix_quoted`), so a short/empty mask
/// degrades to the text-only rule. `\X`-escaped operands need no arm: the
/// text starts with `\`, so no arm fires.
pub(crate) fn operator_word(word: &ShortCStr, mask: &[MaskBit]) -> bool {
    !quoted_at(mask, 0)
        && !opens_proc_subst(word, mask)
        && (word.starts_with(b"<")
            || word.starts_with(b">")
            || word.starts_with(b"&")
            || word.starts_with(b"%"))
}

/// The process substitution's pair: an unquoted `<`/`>` whose next byte is an
/// unquoted `(`. Such a word is **data** — the substitution pass renders its
/// path — so the operator rule does not reach it, the same exemption
/// `parse/redirect/attached.rs` states for the attached form (task #19). Only
/// the adjacent pair counts: bash refuses `>>(`, `>&(`, `<&(` and `<>(`, and
/// fdshell now refuses them as parse errors (task #687).
fn opens_proc_subst(word: &ShortCStr, mask: &[MaskBit]) -> bool {
    matches!(word.get_byte(0), Some(b'<') | Some(b'>'))
        && word.get_byte(1) == Some(b'(')
        && !quoted_at(mask, 1)
}

/// `span` without its leading tabs — the form a `<<-` delimiter line is
/// compared in. Spaces are never stripped.
fn untab(span: &[u8]) -> &[u8] {
    let n = span.iter().take_while(|&&b| b == b'\t').count();
    span.get(n..).unwrap_or_default()
}

/// `span` with the leading tabs of every line removed — the `<<-` body. A
/// tabs-only line becomes empty, which is what ends a `<<-""` body.
fn untab_body(span: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut first = true;
    for line in span.split(|&b| b == b'\n') {
        if !first {
            out.push(b'\n');
        }
        first = false;
        out.extend_from_slice(untab(line));
    }
    out
}

#[cfg(test)]
mod tests;
