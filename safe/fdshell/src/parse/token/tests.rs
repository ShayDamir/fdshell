#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{tokenize, tokenize_conditional};
use crate::mask::MaskBit;
use crate::mask::MaskBit::Unquoted;
use crate::mask::tests::runs;
use crate::parse::Token;
use alloc::{vec, vec::Vec};
use sys::ShortCStr;

/// The word text plus its quote mask of every token of `line`.
fn words(line: &[u8]) -> Vec<(ShortCStr, Vec<MaskBit>)> {
    tokenize(line)
        .unwrap()
        .into_iter()
        .map(|Token { word: t, mask, .. }| (t, mask))
        .collect()
}

/// The word text of every token of `line`.
fn text(line: &[u8]) -> Vec<ShortCStr> {
    words(line).into_iter().map(|(t, _)| t).collect()
}

// POSIX #4.1: the escape pair stays in the token text, so the byte offsets and
// the token-text syntax prefixes (`\if`, `\)`, `\<<`) keep working.
#[test]
fn escape_pair_stays_in_the_word_text() {
    let w = words(b"echo a\\*");
    assert_eq!(w[1].0, ShortCStr::from(c"a\\*"));
    assert_eq!(
        w[1].1,
        vec![Unquoted, Unquoted, Unquoted],
        "the pair bytes are unquoted"
    );
}

// A trailing `\` at end of line is a lone word byte (bash prints a literal `\`).
#[test]
fn trailing_backslash_at_eof_is_kept() {
    assert_eq!(
        text(b"echo a\\"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"a\\")]
    );
}

// An escaped `;` is a word byte: one token, no separator token.
#[test]
fn escaped_semicolon_is_one_word() {
    assert_eq!(
        text(b"echo a\\;b"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"a\\;b")]
    );
}

// An escaped `|` never splits a pipeline.
#[test]
fn escaped_pipe_is_one_word() {
    assert_eq!(
        text(b"echo a\\|b"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"a\\|b")]
    );
}

// An escaped `)` does not emit the separator token the bare `)` arm pushes.
#[test]
fn escaped_paren_emits_no_separator() {
    assert_eq!(
        text(b"echo a\\)b"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"a\\)b")]
    );
}

// `\<newline>` is a word byte pair (the line continuation), not a line end.
#[test]
fn escaped_newline_stays_in_the_word() {
    assert_eq!(
        text(b"echo x\\\ny"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"x\\\ny")]
    );
}

// Task #570: the pair is dropped only at a **word start**, where bash's
// pre-tokenization join puts it. Both bytes go, and the word's raw range starts
// after the pair.
#[test]
fn a_pair_at_a_word_start_is_joined() {
    let w = full(b"\\\necho a");
    assert_eq!(w.len(), 2);
    assert_eq!(w[0].word, ShortCStr::from(c"echo"));
    assert_eq!(
        (w[0].start, w[0].end),
        (2, 6),
        "the word starts on the byte after the joined pair"
    );
    assert_eq!(w[1].word, ShortCStr::from(c"a"));
}

// A word whose `""` pair contributed no byte has still *started* a word, so the
// escape pair is inside it and stays in the word text for the folding surfaces.
#[test]
fn a_pair_after_an_empty_quoted_word_stays_in_the_word_text() {
    let w = words(b"\"\"\\\nx");
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].0, ShortCStr::from(c"\\\nx"));
    assert_eq!(w[0].1, vec![Unquoted, Unquoted, Unquoted]);
}

// The join gate is the newline, not the word start: a word-start pair whose
// second byte is any other byte is an ordinary word byte pair, and a word-start
// backslash at end of line keeps only the backslash.
#[test]
fn a_word_start_pair_joins_only_before_a_newline() {
    assert_eq!(
        text(b"echo \\x"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"\\x")]
    );
    assert_eq!(
        text(b"echo a \\"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"a"),
            ShortCStr::from(c"\\")
        ]
    );
}

// A `;` and a joined pair and a keyword are the plain one-`;` spelling: the
// separator token survives, so the block builders see the tokens the spaced
// spelling produced.
#[test]
fn a_joined_pair_after_a_separator_keeps_the_separator_token() {
    assert_eq!(
        text(b";\\\ndo"),
        vec![ShortCStr::from(c";"), ShortCStr::from(c"do")]
    );
}

// An escaped `#` is a word byte, so it never starts a comment.
#[test]
fn escaped_hash_is_a_word_byte() {
    assert_eq!(
        text(b"echo \\#hi"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"\\#hi")]
    );
}

// A leading escape pair makes the word un-prefixable: `\if` is one word, not a
// keyword, and `a\>b` is one word, not a redirect.
#[test]
fn escape_pair_breaks_token_text_prefixes() {
    assert_eq!(
        text(b"\\if a"),
        [ShortCStr::from(c"\\if"), ShortCStr::from(c"a")]
    );
    assert_eq!(
        text(b"echo a\\>b"),
        [ShortCStr::from(c"echo"), ShortCStr::from(c"a\\>b")]
    );
}

// Inside double quotes the POSIX #4.2 rules are unchanged: `\$`/`\\` keep both
// bytes for substitution, `\"` yields a literal `"`, any other pair keeps the
// backslash, and every byte is mask-protected.
#[test]
fn quoted_escape_rules_are_unchanged() {
    let w = words(b"echo \"a\\\\b\" \"a\\$X\" \"a\\\"b\" \"a\\nc\"");
    assert_eq!(w[1].0, ShortCStr::from(c"a\\\\b"));
    assert_eq!(w[2].0, ShortCStr::from(c"a\\$X"));
    assert_eq!(w[3].0, ShortCStr::from(c"a\"b"));
    assert_eq!(w[4].0, ShortCStr::from(c"a\\nc"));
    assert!(
        w[1].1.iter().copied().all(MaskBit::quoted),
        "quoted bytes stay mask-protected"
    );
}

// POSIX #2.2 `>|`: a `|` right after a `>` operator byte is absorbed into the
// operator word, so `>|file`, `2>|file` and the bare `>|` are one token each.
#[test]
fn clobber_pipe_absorbed_into_operator() {
    assert_eq!(
        text(b"echo a >|b"),
        [
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"a"),
            ShortCStr::from(c">|b")
        ]
    );
    assert_eq!(
        text(b"echo a >| b"),
        [
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"a"),
            ShortCStr::from(c">|"),
            ShortCStr::from(c"b"),
        ]
    );
    assert_eq!(
        text(b"echo hi 2>|f"),
        [
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"hi"),
            ShortCStr::from(c"2>|f"),
        ]
    );
}

// A `|` separated by whitespace from a bare `>` is a pipeline pipe: only a `|`
// whose word ends *at* the `>` byte is absorbed (`> | f` stays three tokens).
#[test]
fn spaced_pipe_after_bare_gt_stays_a_pipe() {
    assert_eq!(
        text(b"echo a > | b"),
        [
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"a"),
            ShortCStr::from(c">"),
            ShortCStr::from(c"|"),
            ShortCStr::from(c"b"),
        ]
    );
}

// `&>|f` is absorbed as one token, so `&>|` reaches `parse_bg_redirect` as a
// `|` tail and is rejected there; the `&>|&pid` pidvar form stays one token.
#[test]
fn amp_clobber_is_one_token() {
    assert_eq!(
        text(b"cmd &>|f"),
        [ShortCStr::from(c"cmd"), ShortCStr::from(c"&>|f")]
    );
    assert_eq!(
        text(b"cmd &>|&pid"),
        [ShortCStr::from(c"cmd"), ShortCStr::from(c"&>|&pid")]
    );
}

// A word that *carries* the operator keeps the absorbed `|` as a word byte:
// accepted deviation (fdshell never breaks a word at operator bytes, as for
// `a>b`), pinned so the deviation is measured, not assumed.
#[test]
fn prefix_word_absorbs_pipe_is_one_word() {
    assert_eq!(
        text(b"echo x a>|b"),
        [
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"x"),
            ShortCStr::from(c"a>|b")
        ]
    );
    // The shared rule skips escape pairs, so `x\>a>` is `>`-terminated (the
    // pair's `>` is not the operator byte) and keeps the absorbed `|`; bash
    // 5.3.9 breaks the word at `>` (rc 0, empty stdout), fdshell prints the
    // word `x>a>|b` at rc 0.
    assert_eq!(
        text(b"echo x\\>a>|b"),
        [ShortCStr::from(c"echo"), ShortCStr::from(c"x\\>a>|b")]
    );
    // `x\>` is not: its last byte is the escape pair's second byte, so the `|`
    // stays a pipeline pipe, exactly as on master (rc 1, `"b" not found`; bash
    // rc 127).
    assert_eq!(
        text(b"echo x\\>|b"),
        [
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"x\\>"),
            ShortCStr::from(c"|"),
            ShortCStr::from(c"b"),
        ]
    );
}

// A quoted word is not `>`-terminated: its last byte is inside double quotes,
// so the `|` right after it is the pipeline pipe. `echo "a>"|b` is a pipeline
// on master and on bash 5.3.9 (fdshell rc 1 `"b" not found`, bash rc 127).
#[test]
fn quoted_word_is_not_terminated_by_the_operator_byte() {
    assert_eq!(
        text(b"echo \"a>\"|b"),
        [
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"a>"),
            ShortCStr::from(c"|"),
            ShortCStr::from(c"b"),
        ]
    );
}

// The absorbed `|` byte is unquoted (mask `false`), so the target's mask stays
// `true` over exactly the quoted path bytes.
#[test]
fn clobber_absorbed_pipe_is_unquoted_in_the_mask() {
    let w = words(b"echo hi >|\"my file\"");
    assert_eq!(w[2].0, ShortCStr::from(c">|my file"));
    assert!(!w[2].1[0].quoted(), "the `>` byte is unquoted");
    assert!(!w[2].1[1].quoted(), "the absorbed `|` byte is unquoted");
    assert_eq!(
        w[2].1[2..],
        runs(&[(true, 7)]),
        "the quoted path is mask-protected"
    );
}

// --- Single quotes (task #141). Every expectation below is bash's word text.

/// The full token view of a line: word text, span, `fq`, mask, spans.
fn full(line: &[u8]) -> Vec<Token> {
    tokenize(line).unwrap()
}

// A `'…'` span is stripped and masked exactly like a double-quoted span: the
// space is word content and the bytes are protected from splitting (`x y`).
#[test]
fn single_quoted_span_is_one_masked_word() {
    let w = full(b"echo 'x y'");
    assert_eq!(
        w[1].word,
        ShortCStr::from(c"x y"),
        "both quote bytes are stripped"
    );
    assert_eq!(w[1].start, 5, "the span is the quoted word");
    assert!(w[1].fully_quoted, "the word starts quoted (fq)");
    assert_eq!(w[1].mask, runs(&[(true, 3)]), "every span byte is masked");
}

// `'a'b'c'` is one word (`abc`): adjacent spans concatenate, as bash does.
#[test]
fn adjacent_single_quotes_make_one_word() {
    let w = full(b"echo 'a'b'c'");
    assert_eq!(w[1].word, ShortCStr::from(c"abc"));
    assert_eq!(w.len(), 2, "one word, no split");
    assert!(
        !w[1].fully_quoted,
        "the bare `b` byte clears `fq`, exactly as in `\"a\"b`"
    );
}

// `''` is one empty word: `fq` set, empty text and mask, span 2 bytes
// (`ShortCStr::is_shorter_than_span` is what makes the empty word count).
#[test]
fn empty_single_quotes_are_one_empty_word() {
    let w = full(b"echo ''");
    assert_eq!(w[1].word, ShortCStr::from(c""));
    assert!(w[1].mask.is_empty(), "no bytes, so no mask bits");
    assert!(w[1].fully_quoted, "fq");
    assert_eq!(w[1].end - w[1].start, 2, "the span is the two quote bytes");
    assert!(
        w[1].word.is_shorter_than_span(w[1].start, w[1].end),
        "the span is longer than the word: a word that counts"
    );
}

// A single quote inside double quotes is a literal byte (`a'b'c`).
#[test]
fn single_quotes_inside_double_quotes_are_literal() {
    assert_eq!(
        text(b"echo \"a'b'c\""),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"a'b'c")]
    );
}

// The encoding at its origin: a single-quoted backslash is stored as the
// double-quote escape pair `\\`, which every reader of word text folds back to
// one literal `\` (`echo 'a\bc'` prints `a\bc` in bash).
#[test]
fn single_quoted_backslash_is_encoded_as_an_escape_pair() {
    let w = full(b"echo 'a\\bc'");
    assert_eq!(w[1].word, ShortCStr::from(c"a\\\\bc"));
    assert_eq!(
        w[1].mask,
        runs(&[(true, 5)]),
        "every encoded byte is masked"
    );
}

// The `$` of a single-quoted span goes in as `\$` so the substitution pass
// yields a literal `$` and never expands a variable (`echo 'a$b'` → `a$b`).
#[test]
fn single_quoted_dollar_is_encoded_as_an_escaped_dollar() {
    let w = full(b"echo 'a$b'");
    assert_eq!(w[1].word, ShortCStr::from(c"a\\$b"));
    assert_eq!(w[1].mask, runs(&[(true, 4)]));
    assert_eq!(
        super::super::super::bytes::fold::fold_mask(w[1].word.as_bytes().unwrap(), &w[1].mask).0,
        b"a$b".to_vec(),
        "the quoted fold yields bash's literal text"
    );
}

// `$'x'` is bash's ANSI-C quoting: the `$'` pair opens the span and its bytes
// are decoded (task #156); `$"…"` keeps the POSIX-sh reading (README family).
#[test]
fn dollar_single_quote_opens_the_ansi_c_span() {
    let w = full(b"echo $'x'");
    assert_eq!(w[1].word, ShortCStr::from(c"x"));
    assert_eq!(w[1].mask, runs(&[(true, 1)]));
    assert!(w[1].fully_quoted, "the `$'` pair opens the word");
}

// No separator, operator or redirection byte inside a span is special.
#[test]
fn span_bytes_are_never_separators() {
    for (line, want) in [
        (b"echo 'a|b'".as_slice(), "a|b"),
        (b"echo 'a;b'", "a;b"),
        (b"echo 'a>b'", "a>b"),
        (b"echo 'a&&b'", "a&&b"),
        (b"echo 'a b'", "a b"),
        (b"echo 'a#b'", "a#b"),
    ] {
        assert_eq!(
            text(line).get(1),
            Some(&ShortCStr::from_vec(want.as_bytes().to_vec()).unwrap()),
            "{line:?}: the span is one word"
        );
    }
}

// A `"` written inside a `'…'` span does not toggle the double-quote state,
// and the span's text stays literal (`echo "a'b\"" ` is unaffected).
#[test]
fn double_quote_inside_span_does_not_toggle() {
    let w = full(b"echo 'a\"b'");
    assert_eq!(
        w[1].word,
        ShortCStr::from(c"a\"b"),
        "the span is one literal word: the inner quote is a data byte, not a toggle"
    );
    assert_eq!(w[1].mask, runs(&[(true, 3)]));
}

// An unbalanced `'` is an `UnbalancedQuote` reported at the opening byte: the
// `ParsePosition` carried on the report is the index of the `'` that opened the
// span (the same byte the caret line points at), not a neighbouring byte.
#[test]
fn unbalanced_single_quote_reports_the_opening_byte() {
    for line in [
        b"echo 'abc".as_slice(),
        b"echo 'a' 'b".as_slice(),
        b"echo x 'y".as_slice(),
    ] {
        let err = tokenize(line).expect_err("unbalanced quote");
        assert!(alloc::format!("{err:?}").contains("unmatched quote"));
        let pos = err
            .downcast_ref::<crate::error::parse::ParsePosition>()
            .expect("the report carries a position")
            .pos;
        let open = line.iter().rposition(|&b| b == b'\'').unwrap();
        assert_eq!(pos, open, "{line:?}: the report must point at the open `'`");
        assert_eq!(line[pos], b'\'');
    }
}

// A trailing `''` empty span still ends the word (`echo x ''` is two words).
#[test]
fn empty_span_after_a_word_is_a_word_of_its_own() {
    assert_eq!(
        text(b"echo x ''"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"x"),
            ShortCStr::from(c""),
        ]
    );
}

// Task #321: a quote pair that contributes **no bytes** leaves no mask bit, so
// the tokenizer records its opening index in the token's `spans` (field 5) —
// the only place the zero-byte span survives for the tilde gate. The index is
// the pair's position in the word text, i.e. the text length when the pair
// opened: `~""/x` records `1` (the `/` follows at index 1), and a pair at the
// word's end records the word's length (`a~""` → `2`).
fn spans(line: &[u8]) -> Vec<Vec<usize>> {
    tokenize(line)
        .unwrap()
        .into_iter()
        .map(|Token { spans, .. }| spans)
        .collect()
}

#[test]
fn empty_quote_pairs_record_their_closing_index() {
    for (line, want) in [
        // `~""/x`: the pair sits between the `~` and the `/`.
        (b"~\"\"/x".as_slice(), vec![vec![1]]),
        // `~''`: the same shape with single quotes.
        (b"~''".as_slice(), vec![vec![1]]),
        // `""~/x`: the pair is at word-text index 0 — before the `~`.
        (b"\"\"~/x".as_slice(), vec![vec![0]]),
        // `~/""`: the pair is *after* the `/`, at index 2.
        (b"~/\"\"".as_slice(), vec![vec![2]]),
        // `~""''/x`: adjacent pairs each record their own index.
        (b"~\"\"''/x".as_slice(), vec![vec![1, 1]]),
        // `~"a"/x`: the pair contributes `a`, so nothing is recorded.
        (b"~\"a\"/x".as_slice(), vec![vec![]]),
        // A bare word has no spans at all.
        (b"echo".as_slice(), vec![vec![]]),
    ] {
        assert_eq!(spans(line), want, "{line:?}");
    }
}

#[test]
fn spans_are_per_word_and_reset_between_words() {
    // `a~"" b~""`: two words, each carrying its own single index — a span
    // recorded for the first word must not leak into the second (`word_reset`).
    assert_eq!(spans(b"a~\"\" b~\"\""), vec![vec![2], vec![2]]);
    // The pair ends the first word: `x "" ~""` is three words.
    assert_eq!(spans(b"x \"\" ~\"\""), vec![vec![], vec![0], vec![1]]);
    // The assignment word keeps the pair in its own spans, indexed in the
    // whole word text (`x=~""` is the text `x=~`, so the index is 3; the
    // assignment slices it to the value's own index 1 — `envassign::value_spans`).
    assert_eq!(spans(b"x=~\"\""), vec![vec![3]]);
}

// --- Task #266: a delimiter (terminator) line is heredoc structure, never
// command bytes. `tokenize_statement` blanks its **syntax** bytes (the set
// `is_structural` defines) and keeps its **words** and its newline: a terminator
// shaped like a command line yields no operator, no pipe, no substitution and
// no `unmatched quote`, while the words the block machinery measures its text
// slices by stay, and the `;` token of the newline keeps the following statement
// separate.
// ---

/// The word texts of `tokenize_statement` (bodies blanked, terminator syntax
/// blanked, offsets preserved).
fn statement_text(line: &[u8]) -> Vec<ShortCStr> {
    super::statement::tokenize_statement(line)
        .unwrap()
        .into_iter()
        .map(|Token { word: t, .. }| t)
        .collect()
}

/// The terminator's own `<<`, `|`, `$(`, backtick and quote bytes are gone from
/// the token stream; its words and the separator newline stay. Every row is a
/// shape that `master` tokenized as command bytes (rc 1: an operator count that
/// shifts the body allocation, a pipeline split, or `unmatched quote`).
#[test]
fn a_terminator_line_keeps_its_words_and_loses_its_syntax() {
    // A plain delimiter: the terminator word and the statement behind it.
    assert_eq!(
        statement_text(b"cat <<T\nbody\nT\na <<b"),
        vec![
            ShortCStr::from(c"cat"),
            ShortCStr::from(c"<<T"),
            ShortCStr::from(c";"),
            ShortCStr::from(c"T"),
            ShortCStr::from(c";"),
            ShortCStr::from(c"a"),
            ShortCStr::from(c"<<b"),
        ],
        "the statement **behind** a terminator keeps its own operators"
    );
    for (line, want) in [
        (
            b"cat <<'a <<b'\nbody\na <<b".as_slice(),
            vec![
                ShortCStr::from(c"cat"),
                ShortCStr::from(c"<<a <<b"),
                ShortCStr::from(c";"),
                ShortCStr::from(c"a"),
                ShortCStr::from(c"b"),
            ],
        ),
        (
            b"cat <<a\\\"b\nbody\na\"b".as_slice(),
            vec![
                ShortCStr::from(c"cat"),
                ShortCStr::from(c"<<a\\\"b"),
                ShortCStr::from(c";"),
                ShortCStr::from(c"a"),
                ShortCStr::from(c"b"),
            ],
        ),
        (
            b"cat <<'a|b'\nbody\na|b".as_slice(),
            vec![
                ShortCStr::from(c"cat"),
                ShortCStr::from(c"<<a|b"),
                ShortCStr::from(c";"),
                ShortCStr::from(c"a"),
                ShortCStr::from(c"b"),
            ],
        ),
    ] {
        assert_eq!(statement_text(line), want, "{line:?}");
    }
    // A terminator plus a trailing statement: the `;` of the terminator's
    // newline keeps `echo after` a separate statement.
    assert_eq!(
        statement_text(b"cat <<'a <<b'\nbody\na <<b\necho after"),
        vec![
            ShortCStr::from(c"cat"),
            ShortCStr::from(c"<<a <<b"),
            ShortCStr::from(c";"),
            ShortCStr::from(c"a"),
            ShortCStr::from(c"b"),
            ShortCStr::from(c";"),
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"after"),
        ]
    );
}

/// A terminator line carrying an unbalanced quote is opaque data, exactly like a
/// body line: tokenizing must not fail (the quote check never sees its bytes).
#[test]
fn a_terminator_line_with_an_unbalanced_quote_tokenizes() {
    for line in [
        b"cat <<a\\\"b\nbody\na\"b".as_slice(),
        b"cat <<'a\"b'\nbody\na\"b".as_slice(),
        b"cat <<'a$('b'\nbody\na$('b".as_slice(),
        b"cat <<'a`b'\nbody\na`b".as_slice(),
    ] {
        assert!(
            super::statement::tokenize_statement(line).is_ok(),
            "{line:?}: an unbalanced terminator quote is terminator data"
        );
    }
}

/// The mask decision keys on the **body** regions, never on the terminator list
/// alone: an empty delimiter line yields no terminator span (its bytes are
/// empty), and its body is opaque data just like any other — the unbalanced `'`
/// of `cat <<''` + `'` + the blank line must never reach the quote check.
#[test]
fn the_body_of_an_empty_delimiter_line_is_blank_too() {
    for line in [
        b"cat <<''\n'\n\n".as_slice(),
        b"cat <<''\n\"x\" | cat\n\n".as_slice(),
        b"cat <<''\n$(\n\n".as_slice(),
    ] {
        assert!(
            super::statement::tokenize_statement(line).is_ok(),
            "{line:?}: the body of an empty delimiter is blanked"
        );
        assert_eq!(
            statement_text(line),
            vec![
                ShortCStr::from(c"cat"),
                ShortCStr::from(c"<<"),
                ShortCStr::from(c";"),
                ShortCStr::from(c";"),
            ],
            "{line:?}: the body is not tokenized into command words"
        );
    }
}

/// The byte set the tokenizer reads as syntax (POSIX metacharacters, quote
/// operators, expansion/escape triggers, fdshell's `%` capture marker, and the
/// blanks that keep a terminator's words apart). `{`/`}` are **not** in the set
/// (brace expansion is a pre-parse pass on the original text, with its own
/// terminator protection), and neither are the word bytes, the digits or the
/// newline: the words and the newline stay.
#[test]
fn is_structural_is_the_tokenizer_syntax_byte_set() {
    for b in b";&()<>\x7c$ \x60\"'\\#~%\t".iter() {
        assert!(super::statement::is_structural(*b), "{b:?} is syntax");
    }
    for b in b"{}abcXY079_*[].,:!?/-=+@^\n".iter() {
        assert!(!super::statement::is_structural(*b), "{b:?} is a word byte");
    }
}

/// The **discriminator pair** of the substitution-word family (task #372): the
/// quoted and the unquoted delimiter word differ only in their quote bytes, so
/// every byte-level rule must answer identically for both (the byte pins are in
/// `scan/heredoc/tests.rs`), and this list is where the two *do* differ — in the
/// delimiter word's own text, stored in the escape form on the quoted side. The
/// word is a quote-removal surface, never a substitution surface (task #278), so
/// no part is recorded on it; the terminator line contributes only its surviving
/// word `x` on both sides, and the statement behind it survives on both — the
/// byte scan owns the terminator match, this pin is the family's detector.
#[test]
fn the_substitution_delimiter_word_pair_differs_only_in_its_quotes() {
    assert_eq!(
        statement_text(b"cat <<$(x)\nbody\n$(x)\necho after"),
        vec![
            ShortCStr::from(c"cat"),
            ShortCStr::from(c"<<$(x)"),
            ShortCStr::from(c";"),
            ShortCStr::from(c"x"),
            ShortCStr::from(c";"),
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"after"),
        ]
    );
    assert_eq!(
        statement_text(b"cat <<'$(x)'\nbody\n$(x)\necho after"),
        vec![
            ShortCStr::from(c"cat"),
            ShortCStr::from(c"<<\\$(x)"),
            ShortCStr::from(c";"),
            ShortCStr::from(c"x"),
            ShortCStr::from(c";"),
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"after"),
        ]
    );
    // A region opened by an unquoted `$(` keeps its closer **inside** the word:
    // the tokenizer's `$(` arm consumes the region whole, so the operator token
    // owns the entire `<<$(x)` and nothing splits the word at the `)`. The byte
    // walk has to agree — its pin is the delimiter-word pair in
    // `scan/heredoc/tests.rs`.
    assert_eq!(
        text(b"cat <<$(x)"),
        vec![ShortCStr::from(c"cat"), ShortCStr::from(c"<<$(x)")]
    );
}

// --- keyword boundary split (task #396) --------------------------------------

// A reserved keyword word ends at an unquoted metacharacter, at token
// granularity exactly like the byte-level word rule (`bytes::word_break`): the
// `for((i=0` spelling becomes the two tokens the spaced form would give.
#[test]
fn reserved_keyword_word_splits_at_the_boundary() {
    assert_eq!(
        text(b"for((i=0"),
        vec![ShortCStr::from(c"for"), ShortCStr::from(c"((i=0")]
    );
    assert_eq!(
        text(b"echo in(a*)"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"in"),
            ShortCStr::from(c"(a*"),
            ShortCStr::from(c")"),
        ]
    );
}

// The gates of the rule: the split is on the word's **raw span**, so a quoted
// or escaped keyword keeps its word whole (POSIX §2.9.1), and a non-reserved
// name is never split — the general break behind any word is task #316's.
#[test]
fn gated_and_unreserved_words_stay_whole() {
    assert_eq!(text(b"'for'((i=0"), vec![ShortCStr::from(c"for((i=0")]);
    assert_eq!(text(b"\\for((i=0"), vec![ShortCStr::from(c"\\for((i=0")]);
    assert_eq!(text(b"foo((i=0"), vec![ShortCStr::from(c"foo((i=0")]);
    assert_eq!(text(b"wait((i=0"), vec![ShortCStr::from(c"wait((i=0")]);
}

// --- The unquoted `${ … }` region (task #707). Every expectation below is the
// bash word shape measured on 5.3.20: the region is one word, so the bytes that
// end a word outside it are word bytes inside it, and only its `}` ends it.

// An unquoted space inside the region is word content: one token, every byte
// unquoted (the mask keeps the bit it gets on the unquoted path today).
#[test]
fn unquoted_space_inside_a_braced_region_is_one_word() {
    assert_eq!(
        text(b"echo ${a b}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${a b}")]
    );
    let w = full(b"echo ${a b}");
    assert_eq!(
        w[1].mask,
        vec![Unquoted; 6],
        "every region byte keeps its unquoted bit"
    );
}

// `)` inside the region is a word byte; outside it the separator token it emits
// today is unchanged.
#[test]
fn a_paren_inside_a_braced_region_is_a_word_byte() {
    assert_eq!(
        text(b"echo ${a)b}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${a)b}")]
    );
    assert_eq!(
        text(b"echo a)b"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"a"),
            ShortCStr::from(c")"),
            ShortCStr::from(c"b"),
        ],
        "the control keeps its separator token"
    );
}

// The depth is a counter, not a flag: a nested `${` opens a second level, so the
// inner `}` closes only that one and the region's space stays word content.
#[test]
fn a_nested_brace_opens_a_second_level() {
    assert_eq!(
        text(b"echo ${${a} b}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${${a} b}")]
    );
}

// The closing `}` lowers the level by one and the word ends there: a `}` after
// it is an ordinary word byte of the next word, and the space after it splits.
// A `wrapping_sub` mutant would leave the depth non-zero and glue `c` on.
#[test]
fn a_brace_closes_exactly_one_level() {
    assert_eq!(
        text(b"echo ${a b}} c"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"${a b}}"),
            ShortCStr::from(c"c"),
        ]
    );
}

// The control that kills a "count every brace" shortcut: a **plain** `{` opens
// no level, so the region ends at its own `}` and the space after it splits —
// the rule `substitute/brace/scan.rs` documents for the body.
#[test]
fn a_plain_brace_opens_no_level() {
    assert_eq!(
        text(b"echo ${a{b} c}"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"${a{b}"),
            ShortCStr::from(c"c}"),
        ]
    );
}

// The mask and the raw span move with the word: one bit per byte and the span is
// the region's raw range (LESSONS: "`pos` counts raw bytes, `cur`/`mask` count
// token bytes").
#[test]
fn a_braced_region_keeps_the_mask_and_span_invariant() {
    let w = full(b"echo ${a b}");
    assert_eq!(w[1].mask.len(), w[1].word.len());
    assert_eq!(
        (w[1].start, w[1].end),
        (5, 11),
        "the region is the token's span"
    );
    assert!(!w[1].fully_quoted, "the region is unquoted");
}

// The `#` comment arm cannot fire inside a region: `${` already started the
// word, so the `#` is a word byte and the region stays whole.
#[test]
fn a_hash_inside_a_braced_region_is_a_word_byte() {
    assert_eq!(
        text(b"echo ${#a b}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${#a b}")]
    );
}

// The controls: a quoted `${ … }` and a `$( … )` inside an unquoted word keep
// the tokens they get today — the region rule only touches the unquoted path.
#[test]
fn quoted_and_command_regions_keep_their_tokens() {
    assert_eq!(
        text(b"echo \"${a b}\""),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${a b}")],
        "the quoted region keeps its text; the expansion runs later"
    );
    assert_eq!(
        text(b"echo ${v#$(printf x)}"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"${v#$(printf x)}"),
        ],
        "the `$( … )` region is already one unit"
    );
    assert_eq!(
        text(b"echo ${v#\"a}b\"}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${v#a}b}")],
        "the quote bytes are stripped and the region stays one word"
    );
}

// --- The `|` and procsub arms defer to the region too (task #777). Bash
// rejects these shapes at expansion (`bad substitution`), not at the
// word boundary, so the region stays one word; a `|` outside it still
// emits the pipeline separator.

// A `|` inside the region is a word byte, every byte unquoted.
#[test]
fn a_pipe_inside_a_braced_region_is_a_word_byte() {
    assert_eq!(
        text(b"echo ${a|b}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${a|b}")]
    );
    let w = full(b"echo ${a|b}");
    assert_eq!(
        w[1].mask,
        vec![Unquoted; 6],
        "every region byte keeps its unquoted bit"
    );
}

// A `<(`/`>(` pair inside the region is word bytes, not a process
// substitution; outside the region the pair still opens one.
#[test]
fn a_procsub_pair_inside_a_braced_region_is_word_bytes() {
    assert_eq!(
        text(b"echo ${a<(x)}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${a<(x)}")]
    );
    assert_eq!(
        text(b"echo ${a>(x)}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${a>(x)}")]
    );
    assert_eq!(
        text(b"echo <(x)"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"<(x)")],
        "the outside-region procsub control is unchanged"
    );
}

// The closing `}` drops the depth before the next byte, so a `|` after
// the region is the pipeline separator again.
#[test]
fn a_brace_closes_before_a_pipe() {
    assert_eq!(
        text(b"echo ${a}|b"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"${a}"),
            ShortCStr::from(c"|"),
            ShortCStr::from(c"b"),
        ]
    );
}

// Audit pins (task #777): the `&`, bare `<`, bare `>` and `(` arms need
// no `brace_depth` guard — the word is already started, so each is a
// word byte inside a region. Locked here so the audit is visible.
#[test]
fn metacharacters_inside_a_braced_region_are_word_bytes() {
    for (line, want) in [
        (b"echo ${a&b}".as_slice(), c"${a&b}"),
        (b"echo ${a<b}".as_slice(), c"${a<b}"),
        (b"echo ${a>b}".as_slice(), c"${a>b}"),
        (b"echo ${a(b}".as_slice(), c"${a(b}"),
    ] {
        assert_eq!(
            text(line),
            vec![ShortCStr::from(c"echo"), ShortCStr::from(want)],
            "{line:?}"
        );
    }
}

// --- The `(` operator token (task #750). A `(` at a **word start** that is not
// the `((` pair ends the word and emits `(` as a separator token — the `)`
// twin — so the glued `(echo hi)` is the token stream the spaced spelling
// already gave. A `(` **inside** a word stays a word byte: fdshell's word model
// keeps `f(`, `m=(1`, `a(1` and the arithmetic `((` whole.

#[test]
fn a_word_start_paren_is_the_operator_token() {
    assert_eq!(
        text(b"(echo hi)"),
        vec![
            ShortCStr::from(c"("),
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"hi"),
            ShortCStr::from(c")"),
        ]
    );
    assert_eq!(
        text(b"a && (echo b)"),
        vec![
            ShortCStr::from(c"a"),
            ShortCStr::from(c"&&"),
            ShortCStr::from(c"("),
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"b"),
            ShortCStr::from(c")"),
        ]
    );
    assert_eq!(
        text(b"time (echo t)"),
        vec![
            ShortCStr::from(c"time"),
            ShortCStr::from(c"("),
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"t"),
            ShortCStr::from(c")"),
        ]
    );
}

#[test]
fn a_word_internal_paren_stays_a_word_byte() {
    // The definer's parameter list: the `(` is glued behind the name.
    assert_eq!(
        text(b"f() { :; }"),
        vec![
            ShortCStr::from(c"f("),
            ShortCStr::from(c")"),
            ShortCStr::from(c"{"),
            ShortCStr::from(c":"),
            ShortCStr::from(c";"),
            ShortCStr::from(c"}"),
        ]
    );
    // The array literal keeps `name=(…)` one assignment word.
    assert_eq!(
        text(b"m=(1 2)"),
        vec![
            ShortCStr::from(c"m=(1"),
            ShortCStr::from(c"2"),
            ShortCStr::from(c")"),
        ]
    );
    // The argument-position `(` glued into a word, and the arithmetic pair.
    assert_eq!(
        text(b"echo a(1)"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"a(1"),
            ShortCStr::from(c")"),
        ]
    );
    assert_eq!(
        text(b"((echo hi))"),
        vec![
            ShortCStr::from(c"((echo"),
            ShortCStr::from(c"hi"),
            ShortCStr::from(c")"),
            ShortCStr::from(c")"),
        ]
    );
}

#[test]
fn a_quoted_or_escaped_paren_is_never_the_operator() {
    assert_eq!(
        text(b"echo \"(echo\""),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"(echo")]
    );
    assert_eq!(
        text(b"echo '(echo'"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"(echo")]
    );
    assert_eq!(
        text(b"echo \\(echo"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"\\(echo")]
    );
}

// A `(` joined to the word **only** by a folded `\<newline>` pair is a
// metacharacter position in bash's pre-tokenization fold (task #871): the
// pair keeps the `(` in the word text here, but the folded `(` is a syntax
// error. The definer and array-literal shapes stay word bytes — the direct
// spellings' shapes — and a pair inside quotes or at a word start never
// reaches the guard.

#[test]
fn a_fold_created_paren_is_a_parse_error() {
    for line in [
        &b"echo $+\\\n(1+2)"[..],
        &b"echo a\\\n(1)"[..],
        &b"echo $x\\\n(1+2)"[..],
        &b"echo $+\\\n((1+2))"[..],
        // A definer-shaped prefix without the `)` is no definer.
        &b"echo f\\\n(1)"[..],
    ] {
        assert!(tokenize(line).is_err(), "{line:?}");
    }
}

#[test]
fn a_fold_created_definer_or_array_paren_stays_a_word_byte() {
    assert_eq!(
        text(b"f\\\n()"),
        vec![ShortCStr::from(c"f\\\n("), ShortCStr::from(c")")]
    );
    assert_eq!(
        text(b"f\\\n\\\n()"),
        vec![ShortCStr::from(c"f\\\n\\\n("), ShortCStr::from(c")")]
    );
    assert_eq!(
        text(b"m=\\\n(1 2)"),
        vec![
            ShortCStr::from(c"m=\\\n(1"),
            ShortCStr::from(c"2"),
            ShortCStr::from(c")"),
        ]
    );
    // A quoted pair is dropped inside the quotes and never reaches the
    // guard; a word-start pair joins before the word begins.
    assert_eq!(
        text(b"echo \"x\\\n(1)\""),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"x(1)")]
    );
    assert!(tokenize(b"\\\nif true; then echo a; fi").is_ok());
}

// A folded pair before a `(` inside `[[ … ]]` keeps its conditional `(` rule
// even in statement mode (task #871 re-work): `tokenize_statement` — the
// pre-parse pass `alias_expand` runs before `bracket_cmd` extracts the body —
// tracks the bare `[[`/`]]` words, so the guard never fires there, whether
// the `[[` is the first word, an `if` condition, or a cond part. The depth
// clears at `]]`, and a quoted or glued `[[` opens nothing.
#[test]
fn a_fold_created_paren_inside_brackets_stays_a_word_byte() {
    assert_eq!(
        text(b"[[ ab =~ a\\\n(b) ]]"),
        vec![
            ShortCStr::from(c"[["),
            ShortCStr::from(c"ab"),
            ShortCStr::from(c"=~"),
            ShortCStr::from(c"a\\\n(b"),
            ShortCStr::from(c")"),
            ShortCStr::from(c"]]"),
        ]
    );
    for line in [
        &b"[[ x =~ a\\\n(b) ]]"[..],
        &b"[[ a\\\n(b) == x ]]"[..],
        &b"if [[ ab =~ a\\\n(b) ]]; then echo a; fi"[..],
        &b"[[ ab =~ a\\\n(b) ]] && echo yes"[..],
    ] {
        assert!(tokenize(line).is_ok(), "{line:?}");
        assert!(
            super::statement::tokenize_statement(line).is_ok(),
            "{line:?}: statement mode (the pre-parse pass)"
        );
    }
    // The depth clears at `]]`: the guard fires again behind it, and a
    // quoted or glued `[[` never sets it.
    assert!(tokenize(b"echo $+\\\n(1+2) && [[ ab =~ a\\\n(b) ]]").is_err());
    assert!(tokenize(b"[[ ab =~ a\\\n(b) ]]; echo $+\\\n(1+2)").is_err());
    assert!(tokenize(b"echo \"[[\" $+\\\n(1+2)").is_err());
    assert!(tokenize(b"echo [[a\\\n(1)").is_err());
}

// The `${ … }` exemption, pinned directly (task #871 re-work): a folded
// pair before a `(` inside a braced region is a region byte, not a
// metacharacter — the guard's `brace_depth` arm, not only its effect on
// the whole-suite rows.
#[test]
fn a_fold_created_paren_inside_a_braced_region_stays_a_word_byte() {
    assert_eq!(
        text(b"echo ${x\\\n(1)}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${x\\\n(1)}"),]
    );
    assert_eq!(
        text(b"echo ${x(1)}"),
        vec![ShortCStr::from(c"echo"), ShortCStr::from(c"${x(1)}")]
    );
}

// The conditional mode (task #756): the statement surface is untouched, and a
// `=~` right-hand side arrives as **one** word with its metacharacters intact.

/// The word text of every token of a `[[ … ]]` body, in conditional mode.
fn cond(line: &[u8]) -> Vec<ShortCStr> {
    tokenize_conditional(line)
        .unwrap()
        .into_iter()
        .map(|Token { word: t, .. }| t)
        .collect()
}

#[test]
fn the_statement_surface_is_unchanged_by_the_conditional_mode() {
    assert_eq!(
        text(b"echo x =~ (a|b)"),
        vec![
            ShortCStr::from(c"echo"),
            ShortCStr::from(c"x"),
            ShortCStr::from(c"=~"),
            ShortCStr::from(c"("),
            ShortCStr::from(c"a"),
            ShortCStr::from(c"|"),
            ShortCStr::from(c"b"),
            ShortCStr::from(c")"),
        ]
    );
}

#[test]
fn the_operator_trigger_is_the_raw_span() {
    // `=~a`, `= ~` and a quoted `"=~"` never arm the sub-mode: the trigger is
    // the raw span, so `=~a` stays one word and `= ~` two.
    assert_eq!(cond(b" x =~a "), vec![c"x".into(), c"=~a".into()]);
    assert_eq!(
        cond(b" x = ~ a "),
        vec![c"x".into(), c"=".into(), c"~".into(), c"a".into()]
    );
    assert_eq!(
        cond(b" x \"=~\" a "),
        vec![c"x".into(), c"=~".into(), c"a".into()]
    );
}

#[test]
fn the_right_hand_side_is_one_word() {
    assert_eq!(
        cond(b" x =~ a|b "),
        vec![c"x".into(), c"=~".into(), c"a|b".into()]
    );
    assert_eq!(
        cond(b" x =~ a{2,3} "),
        vec![c"x".into(), c"=~".into(), c"a{2,3}".into()]
    );
    assert_eq!(
        cond(b" x =~ [a-z] "),
        vec![c"x".into(), c"=~".into(), c"[a-z]".into()]
    );
    // Two spaces still deliver the word: the clear rides the emitted word.
    assert_eq!(
        cond(b" x =~  a "),
        vec![c"x".into(), c"=~".into(), c"a".into()]
    );
    // An empty quoted word is a word, so it consumes the arm — and it is the
    // right-hand side the grammar reads (`[[ x =~ "" ]]` matches empty).
    assert_eq!(
        cond(b" x =~ \"\" "),
        vec![c"x".into(), c"=~".into(), ShortCStr::new()]
    );
}

/// A `${ … }` region owns the right-hand side's bytes ahead of every rule of the
/// sub-mode (`region.rs`'s rule), so a word byte written **inside** the region
/// stays the region's own: `${v%)}` is one word whose `)` is data, not the
/// separator that ends a word at pair depth 0.
#[test]
fn a_region_owns_its_bytes_on_the_right_hand_side() {
    assert_eq!(
        cond(b" x =~ ${v%)} "),
        vec![c"x".into(), c"=~".into(), c"${v%)}".into()]
    );
    assert_eq!(
        cond(b" x =~ ${v;} "),
        vec![c"x".into(), c"=~".into(), c"${v;}".into()]
    );
    // A bare `&` inside a `${ … }` region is a word byte, not a stray
    // separator: the region owns its bytes ahead of the stray rule.
    assert_eq!(
        cond(b" x =~ ${v&a} "),
        vec![c"x".into(), c"=~".into(), c"${v&a}".into()]
    );
    assert_eq!(
        cond(b" x =~ ${v} "),
        vec![c"x".into(), c"=~".into(), c"${v}".into()]
    );
}

#[test]
fn a_matched_pair_is_swallowed_wholesale() {
    assert_eq!(
        cond(b" x =~ (a b) "),
        vec![c"x".into(), c"=~".into(), c"(a b)".into()]
    );
    assert_eq!(
        cond(b" x =~ (a;b) "),
        vec![c"x".into(), c"=~".into(), c"(a;b)".into()]
    );
    assert_eq!(
        cond(b" x =~ (a&&b) "),
        vec![c"x".into(), c"=~".into(), c"(a&&b)".into()]
    );
    assert_eq!(
        cond(b" x =~ ((a)) "),
        vec![c"x".into(), c"=~".into(), c"((a))".into()]
    );
    // A quoted `(` opens no pair, and an escaped one keeps its pair.
    assert_eq!(
        cond(b" x =~ \"a(b\" "),
        vec![c"x".into(), c"=~".into(), c"a(b".into()]
    );
    assert_eq!(
        cond(b" x =~ a\\(b "),
        vec![c"x".into(), c"=~".into(), c"a\\(b".into()]
    );
}

#[test]
fn the_bytes_that_end_the_right_hand_side() {
    // A `)` at pair depth 0, a bare `&`, `<` and `>` hand the grammar a token
    // it refuses; `;`, a newline and whitespace end the word as always.
    assert_eq!(
        cond(b" x =~ a)b "),
        vec![
            c"x".into(),
            c"=~".into(),
            c"a".into(),
            c")".into(),
            c"b".into()
        ]
    );
    assert_eq!(
        cond(b" x =~ a&b "),
        vec![
            c"x".into(),
            c"=~".into(),
            c"a".into(),
            c"&".into(),
            c"b".into()
        ]
    );
    assert_eq!(
        cond(b" x =~ a<b "),
        vec![
            c"x".into(),
            c"=~".into(),
            c"a".into(),
            c"<".into(),
            c"b".into()
        ]
    );
    assert_eq!(
        cond(b" x =~ a;b "),
        vec![
            c"x".into(),
            c"=~".into(),
            c"a".into(),
            c";".into(),
            c"b".into()
        ]
    );
    // The connectives with spaces around them stay outside the word.
    assert_eq!(
        cond(b" x =~ a && b "),
        vec![
            c"x".into(),
            c"=~".into(),
            c"a".into(),
            c"&&".into(),
            c"b".into()
        ]
    );
}

#[test]
fn a_comment_still_wins_at_the_word_start() {
    assert_eq!(cond(b" x =~ #a "), vec![c"x".into(), c"=~".into()]);
    // Mid-word `#` is a word byte.
    assert_eq!(
        cond(b" x =~ a#b "),
        vec![c"x".into(), c"=~".into(), c"a#b".into()]
    );
}
