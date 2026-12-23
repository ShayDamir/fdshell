#![allow(clippy::indexing_slicing)]
use super::*;

// `$( )` is consumed together, advancing two positions and raising depth.
#[test]
fn advance_dollar_paren_advances_two() {
    let mut s = ScanState::new();
    let next = s.advance(b"$(x", 0);
    assert_eq!(next, 2, "$ ( must be consumed together");
    assert_eq!(s.paren_depth, 1);
}

// `$var` (no paren) advances one position and does not raise depth.
#[test]
fn advance_dollar_var_advances_one() {
    let mut s = ScanState::new();
    let next = s.advance(b"$x", 0);
    assert_eq!(next, 1);
    assert_eq!(s.paren_depth, 0);
}

// A top-level `((` pair is consumed together, advancing two positions and
// raising the paren depth (the `((…))` arithmetic-command opener).
#[test]
fn advance_double_paren_advances_two() {
    let mut s = ScanState::new();
    let next = s.advance(b"((x", 0);
    assert_eq!(next, 2, "( ( must be consumed together");
    assert_eq!(s.paren_depth, 1);
}

// A single top-level `(` does not raise the paren depth (ordinary paren).
#[test]
fn advance_single_paren_does_not_raise_depth() {
    let mut s = ScanState::new();
    let next = s.advance(b"(x", 0);
    assert_eq!(next, 1);
    assert_eq!(s.paren_depth, 0);
}

// A double quote toggles `in_quote` on and off.
#[test]
fn advance_quote_open_close() {
    let line = b"a\"b\"c";
    let mut s = ScanState::new();
    s.advance(line, 0); // 'a'
    assert!(!s.in_quote);
    s.advance(line, 1); // '"'
    assert!(s.in_quote);
    s.advance(line, 2); // 'b'
    assert!(s.in_quote);
    s.advance(line, 3); // '"'
    assert!(!s.in_quote);
}

// A double quote toggles `in_quote` even inside a backtick span (existing behavior).
#[test]
fn advance_quote_inside_backtick_toggles_quote() {
    let line = b"`\"";
    let mut s = ScanState::new();
    s.advance(line, 0); // '`' opens backtick
    assert!(s.in_backtick);
    assert!(!s.in_quote);
    s.advance(line, 1); // '"' inside backtick
    assert!(
        s.in_quote,
        "a double quote toggles in_quote even inside a backtick span"
    );
}

// Backticks open and close a backtick span.
#[test]
fn advance_backtick_open_close() {
    let line = b"`a`";
    let mut s = ScanState::new();
    s.advance(line, 0); // '`'
    assert!(s.in_backtick);
    s.advance(line, 1); // 'a'
    assert!(s.in_backtick);
    s.advance(line, 2); // '`'
    assert!(!s.in_backtick);
}

// A `#` outside any scope is a comment boundary.
#[test]
fn boundary_hash_is_comment() {
    let s = ScanState::new();
    assert_eq!(boundary(b"#", 0, &s), Boundary::Comment);
}

// A `#` inside quotes is ordinary content.
#[test]
fn boundary_hash_in_quote_is_char() {
    let s = ScanState {
        in_quote: true,
        ..ScanState::new()
    };
    assert_eq!(boundary(b"#", 0, &s), Boundary::Char);
}

// A `#` inside a backtick span is ordinary content.
#[test]
fn boundary_hash_in_backtick_is_char() {
    let s = ScanState {
        in_backtick: true,
        ..ScanState::new()
    };
    assert_eq!(boundary(b"#", 0, &s), Boundary::Char);
}

// A `;` at top level is a separator.
#[test]
fn boundary_semicolon_is_separator() {
    let s = ScanState::new();
    assert_eq!(boundary(b";", 0, &s), Boundary::Separator);
}

// A `;` inside a `$( )` scope is not a separator.
#[test]
fn boundary_semicolon_in_dollar_paren_is_char() {
    let s = ScanState {
        paren_depth: 1,
        ..ScanState::new()
    };
    assert_eq!(boundary(b";", 0, &s), Boundary::Char);
}

// A `;` inside quotes is not a separator.
#[test]
fn boundary_semicolon_in_quote_is_char() {
    let s = ScanState {
        in_quote: true,
        ..ScanState::new()
    };
    assert_eq!(boundary(b";", 0, &s), Boundary::Char);
}

// A `;` inside a backtick span is not a separator.
#[test]
fn boundary_semicolon_in_backtick_is_char() {
    let s = ScanState {
        in_backtick: true,
        ..ScanState::new()
    };
    assert_eq!(boundary(b";", 0, &s), Boundary::Char);
}

// End of line is always a separator (when not scoped).
#[test]
fn boundary_eol_is_separator() {
    let s = ScanState::new();
    assert_eq!(boundary(b"ab", 2, &s), Boundary::Separator);
}

// A `#` mid-word is data once a word char has been consumed.
#[test]
fn boundary_hash_mid_word_is_char() {
    let line = b"a#";
    let mut s = ScanState::new();
    s.advance(line, 0); // 'a' sets word_active
    assert_eq!(boundary(line, 1, &s), Boundary::Char);
}

// A whitespace byte ends the current word.
#[test]
fn advance_space_resets_word_active() {
    let line = b"a ";
    let mut s = ScanState::new();
    s.advance(line, 0);
    assert!(s.word_active);
    s.advance(line, 1);
    assert!(!s.word_active);
}

// A `)` closing a `$( )` substitution keeps the word active (so `#` stays data).
#[test]
fn advance_substitution_close_keeps_word() {
    let line = b"$()";
    let mut s = ScanState::new();
    s.advance(line, 0); // `$( `
    s.advance(line, 2); // `)`
    assert!(s.word_active);
}

// A top-level (non-substitution) paren ends the current word.
#[test]
fn advance_top_level_parens_reset_word() {
    let mut s = ScanState::new();
    s.advance(b")", 0);
    assert!(!s.word_active, "a top-level `)` ends the word");
    let mut s = ScanState::new();
    s.advance(b"(", 0);
    assert!(!s.word_active, "a top-level `(` ends the word");
}

#[test]
fn is_word_break_chars() {
    let breaks = [b' ', b'\t', b'\n', b';', b'|', b'&', b'<', b'>'];
    for &b in &breaks {
        assert!(super::advance::is_word_break(b));
    }
    let words = [b'a', b'0', b'_', b'-', b'.', b'/', b'{', b'"', b'#'];
    for &b in &words {
        assert!(!super::advance::is_word_break(b));
    }
}

#[test]
fn skip_comment_advances_past_all_chars() {
    // Mutants: i += 1 → i -= 1 or i *= 1 would return wrong index
    let result = skip_comment(b"abc#def\nghi", 3);
    assert_eq!(result, 8); // # at index 3, \n at index 7, returns 7+1=8
}

#[test]
fn skip_comment_handles_no_newline() {
    // Mutants would fail to advance correctly
    let result = skip_comment(b"abc#def", 3);
    assert_eq!(result, 7); // returns len (slice end) when no newline found
}

// POSIX #4.1: an unquoted escape pair `\X` is consumed together, so the
// escaped byte never triggers a byte-level rule.
#[test]
fn escape_pair_does_not_break_the_word() {
    let mut s = ScanState::new();
    s.advance(b"a\\;b", 0);
    // The pair at index 1..3 is consumed together, landing on `b`.
    assert_eq!(s.advance(b"a\\;b", 1), 3);
    assert!(s.word_active, "the escaped `;` must not end the word");
}

#[test]
fn escaped_newline_is_a_line_continuation() {
    let mut s = ScanState::new();
    // The word byte first: the pair below is then a **mid-word** pair, and the
    // word stays alive across it (task #765).
    s.advance(b"a\\\nb", 0);
    // The pair `\<newline>` is consumed together, so the newline is data.
    assert_eq!(s.advance(b"a\\\nb", 1), 3);
    assert!(s.word_active, "the escaped newline must not end the line");
}

#[test]
fn escaped_quote_does_not_toggle_quote_state() {
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"a\\\"b", 1), 3);
    assert!(!s.in_quote, "the escaped quote is data, not a quote toggle");
}

#[test]
fn trailing_backslash_clamps_to_the_line_end() {
    let mut s = ScanState::new();
    // The jump clamps to `line.len()` so the caller's end-of-line boundary
    // still fires and flushes the word.
    assert_eq!(s.advance(b"a\\", 1), 2);
    assert_eq!(s.advance(b"\\", 0), 1);
}

#[test]
fn escaped_paren_never_nests_a_substitution() {
    let mut s = ScanState::new();
    let line = b"$(";
    s.advance(line, 0);
    assert_eq!(s.paren_depth, 1);
    // `$(a\)b)` — the escaped `)` is data, so only the real `)` closes.
    let line = b"$(a\\)b)";
    assert_eq!(s.advance(line, 2), 3, "the word byte advances one");
    assert_eq!(s.advance(line, 3), 5, "the pair `\\)` is consumed together");
    assert_eq!(s.paren_depth, 1, "the escaped `)` must not close the body");
    s.advance(line, 5);
    s.advance(line, 6);
    assert_eq!(s.paren_depth, 0, "the unescaped `)` closes the body");
}

// Task #130: inside double quotes a nested region is consumed whole, so its
// `;`, `|`, `&&`, `<`/`>` and `"` are never seen by the byte-level scanners.
#[test]
fn quoted_dollar_paren_region_is_skipped_whole() {
    let line = b"echo \"$(echo \"a; b\")\"";
    let mut s = ScanState::new();
    assert_eq!(s.advance(line, 5), 6, "the opening quote toggles");
    assert!(s.in_quote);
    assert_eq!(s.advance(line, 6), 20, "the `$(` jumps past the `)` at 19");
    assert!(s.in_quote, "the outer quote stays open across the region");
    assert_eq!(s.paren_depth, 0, "the region is not nested, it is consumed");
    assert!(s.word_active, "the region is word content");
    assert_eq!(s.advance(line, 20), 21);
    assert!(!s.in_quote);
}

#[test]
fn quoted_brace_region_is_skipped_whole() {
    let line = b"echo \"${u:-\"a; b\"}\"";
    let mut s = ScanState::new();
    s.advance(line, 5);
    assert_eq!(s.advance(line, 6), 18, "past the closing brace at 17");
    assert!(s.in_quote);
    assert_eq!(s.advance(line, 18), 19);
    assert!(!s.in_quote);
}

#[test]
fn quoted_backtick_region_is_skipped_whole() {
    let line = b"echo \"`printf \"q;\"`\"";
    let mut s = ScanState::new();
    s.advance(line, 5);
    assert_eq!(s.advance(line, 6), 19, "past the closing backtick at 18");
    assert!(s.in_quote);
    assert!(!s.in_backtick, "the region is consumed, not entered");
    assert_eq!(s.advance(line, 19), 20);
    assert!(!s.in_quote);
}

// An unquoted `${ … }` region is consumed whole too (task #777): its `;`,
// `|`, `&` and newline are word content, never separators, and the region
// does not nest — `paren_depth` is untouched.
#[test]
fn unquoted_brace_region_is_skipped_whole() {
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"printf ${v#;}", 7), 13, "past the closing brace");
    assert_eq!(s.paren_depth, 0, "the region is consumed, not nested");
    assert!(s.word_active, "the region is word content");
    // A nested region is one jump, not one level per `${`.
    let mut s = ScanState::new();
    assert_eq!(
        s.advance(b"${${a}#;}", 0),
        9,
        "nested brace region is one unit"
    );
    // A full walk of each evidence line ends balanced, like the quoted rows.
    for line in [
        b"printf \"[%s]\" ${v#;}".as_slice(),
        b"printf \"[%s]\" ${v#*|x}".as_slice(),
        b"printf \"[%s]\" ${v#&x}".as_slice(),
        b"printf \"[%s]\" ${v#a\nb}".as_slice(),
    ] {
        let mut s = ScanState::new();
        let mut i = 0usize;
        while i < line.len() {
            i = s.advance(line, i);
        }
        assert!(!s.in_quote, "{line:?}: the quote closes");
        assert!(!s.in_backtick, "{line:?}: no backtick is left open");
        assert_eq!(s.paren_depth, 0, "{line:?}: no substitution is left open");
    }
}

// A `${ … }` inside an enclosing `$( … )`, `[[ … ]]` or `(( … ))` body is
// also consumed whole, so an inner `)` / `]]` never closes the enclosing
// region through the shared `paren_depth` counter.
#[test]
fn unquoted_brace_region_preserves_enclosing_depth() {
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"$( ${v#)} )", 0), 2);
    assert_eq!(s.paren_depth, 1);
    assert_eq!(s.advance(b"$( ${v#)} )", 3), 9, "past the closing brace");
    assert_eq!(s.paren_depth, 1, "the inner `)` is data, not a closer");
    assert_eq!(s.advance(b"$( ${v#)} )", 10), 11);
    assert_eq!(s.paren_depth, 0, "the enclosing `)` closes as before");

    let mut s = ScanState::new();
    assert_eq!(s.advance(b"[[ ${v#]]} ]]", 0), 2);
    assert_eq!(s.paren_depth, 1);
    assert_eq!(s.advance(b"[[ ${v#]]} ]]", 3), 10, "past the closing brace");
    assert_eq!(s.paren_depth, 1, "the inner `]]` is data, not a closer");
    assert_eq!(s.advance(b"[[ ${v#]]} ]]", 11), 13);
    assert_eq!(s.paren_depth, 0, "the enclosing `]]` closes as before");

    let mut s = ScanState::new();
    assert_eq!(s.advance(b"(( ${v#)} ))", 0), 2);
    assert_eq!(s.paren_depth, 1);
    assert_eq!(s.advance(b"(( ${v#)} ))", 3), 9, "past the closing brace");
    assert_eq!(s.paren_depth, 1, "the inner `)` is data, not a closer");
}

// An unbalanced unquoted region is not a skip: the scanner falls back to the
// byte-at-a-time path, exactly as before task #777.
#[test]
fn unbalanced_unquoted_brace_falls_back_to_byte_scanning() {
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"echo ${x", 5), 6, "unclosed brace expansion");
    assert_eq!(s.paren_depth, 0);
    // A plain `(` / `{` counts as nesting in `scan_brace_at`, so
    // `${v#(}` does not close either: byte-at-a-time, as before.
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"${v#(}", 0), 1);
    assert_eq!(s.paren_depth, 0);
}

// An unbalanced region is not a skip: the scanner falls back to the
// byte-at-a-time path, exactly as before task #130.
#[test]
fn unbalanced_quoted_region_falls_back_to_byte_scanning() {
    let mut s = ScanState::new();
    s.advance(b"echo \"$(echo a\"", 5);
    assert_eq!(s.advance(b"echo \"$(echo a\"", 6), 7, "unclosed `$( … )`");
    let mut s = ScanState::new();
    s.advance(b"echo \"${x", 5);
    assert_eq!(s.advance(b"echo \"${x", 6), 7, "unclosed brace expansion");
    let mut s = ScanState::new();
    s.advance(b"echo \"`a", 5);
    assert_eq!(s.advance(b"echo \"`a", 6), 7, "unclosed backtick region");
}

// The unquoted path is untouched: a `$(` outside quotes still raises the depth.
#[test]
fn unquoted_regions_keep_the_incremental_tracking() {
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"echo $(x)", 5), 7);
    assert_eq!(s.paren_depth, 1);
    assert_eq!(s.advance(b"echo $(x)", 8), 9);
    assert_eq!(s.paren_depth, 0);
}

// A full walk of each evidence line ends balanced: no open quote, no open
// substitution, so statement splitting and `is_bare` see a complete word.
#[test]
fn full_walk_of_quoted_regions_ends_balanced() {
    for line in [
        b"echo \"$(echo \"a; b\")\"".as_slice(),
        b"echo \"${u:-\"a; b\"}\"".as_slice(),
        b"echo \"`printf \"q;\"`\"".as_slice(),
        b"echo \"$(echo \"$(echo deep)\")\"".as_slice(),
        b"echo \"$(printf \"x && y\")\" && echo ok".as_slice(),
        b"echo \"$(printf \"a | b\")\"".as_slice(),
        b"echo \"$(printf \"<<EOF\")\"".as_slice(),
    ] {
        let mut s = ScanState::new();
        let mut i = 0usize;
        while i < line.len() {
            i = s.advance(line, i);
        }
        assert!(!s.in_quote, "{line:?}: the quote closes");
        assert!(!s.in_backtick, "{line:?}: no backtick is left open");
        assert_eq!(s.paren_depth, 0, "{line:?}: no substitution is left open");
    }
}

// --- Single quotes (task #141): a `'…'` span is one opaque byte run.

// A `'` opens the span and its closing `'` ends it; the bytes between are data.
#[test]
fn advance_single_quote_span_open_close() {
    let line = b"a'b'c";
    let mut s = ScanState::new();
    s.advance(line, 0); // 'a'
    assert!(!s.in_single);
    s.advance(line, 1); // '\''
    assert!(s.in_single);
    s.advance(line, 2); // 'b'
    assert!(s.in_single, "the span byte advances one position");
    s.advance(line, 3); // '\''
    assert!(!s.in_single);
}

// Inside a span a backslash is literal (POSIX §2.2.3): it consumes one byte
// and shields nothing, so the `'` behind it closes the span.
#[test]
fn advance_span_has_no_escape_pair() {
    let mut s = ScanState::new();
    s.advance(b"'\\", 0); // opens the span
    assert!(s.in_single);
    let next = s.advance(b"'\\", 1); // the `\` is one data byte
    assert_eq!(next, 2, "no escape pair inside a span: one byte");
    assert!(s.in_single);
}

// A `#` inside a `'…'` span is data, never a comment.
#[test]
fn boundary_hash_in_single_quote_is_char() {
    let s = ScanState {
        in_single: true,
        ..ScanState::new()
    };
    assert_eq!(
        boundary(b"a'#b'", 2, &s),
        Boundary::Char,
        "the span's `#` is not a comment"
    );
}

// A `;` inside a `'…'` span is not a separator (`echo 'a; b'` is one command).
#[test]
fn boundary_semicolon_in_single_quote_is_char() {
    let s = ScanState {
        in_single: true,
        ..ScanState::new()
    };
    assert_eq!(boundary(b"a;b", 1, &s), Boundary::Char);
}

// A `'` is a word byte, and mid-span no new word can start.
#[test]
fn at_word_start_is_false_inside_a_span() {
    let mut s = ScanState::new();
    s.advance(b"'x", 0);
    assert!(s.in_single);
    assert!(!s.at_word_start(), "mid-span is never a word start");
}

// Every operand of `at_word_start` decides on its own, and the fresh state —
// with `paren_depth` back at 0 — answers true: each field is set alone, so each
// `&&` and each `!` carries the rule (scan-level arms are killable only from a
// direct pin; LESSONS).
#[test]
fn at_word_start_answers_each_operand_alone() {
    assert!(
        ScanState::new().at_word_start(),
        "a fresh state is a word start"
    );
    let table = [
        (
            true,
            false,
            false,
            0,
            false,
            "a `\"` region is not a word start",
        ),
        (
            false,
            true,
            false,
            0,
            false,
            "a `'…'` span is not a word start",
        ),
        (
            false,
            false,
            true,
            0,
            false,
            "a backtick body is not a word start",
        ),
        (
            false,
            false,
            false,
            1,
            false,
            "a `$( … )` body is not a word start",
        ),
        (
            false,
            false,
            false,
            0,
            true,
            "a word already being read has no start",
        ),
    ];
    for (in_quote, in_single, in_backtick, paren_depth, word_active, why) in table {
        let s = ScanState {
            in_quote,
            in_single,
            in_backtick,
            paren_depth,
            word_active,
            ..ScanState::new()
        };
        assert!(!s.at_word_start(), "{why}");
    }
}

// A `"` written inside a span does not toggle the double-quote state.
#[test]
fn advance_quote_inside_span_does_not_toggle() {
    let mut s = ScanState::new();
    s.advance(b"'\"", 0);
    assert!(s.in_single);
    s.advance(b"'\"", 1);
    assert!(s.in_single, "the span is still open");
    assert!(!s.in_quote, "the inner quote byte is data");
}

// The `Quotes` carrier hands *both* quote bits across a nested scan, and
// `set_quotes` must restore both: a group/function-block scan that resumed with
// only the `"` half would read the rest of a `'…'` span as bare bytes (task #141).
#[test]
fn set_quotes_restores_both_bits() {
    let mut s = ScanState::new();
    s.set_quotes(Quotes {
        double: true,
        single: true,
        ansi: true,
    });
    assert!(s.in_quote, "the double bit is restored");
    assert!(s.in_single, "the single bit is restored");
    assert!(s.ansi_single, "the ANSI-C flag is restored");
    assert_eq!(
        (s.quotes().double, s.quotes().single, s.quotes().ansi),
        (true, true, true),
        "quotes() round-trips every field"
    );
    // The carrier seeds a fresh state the same way (the asymmetric pair proves
    // neither field is ignored).
    let seeded = Quotes {
        double: false,
        single: true,
        ansi: true,
    }
    .scan_state();
    assert!(
        !seeded.in_quote && seeded.in_single && seeded.ansi_single,
        "only the span bit is set, not the double bit"
    );
    // And the double bit on its own, so `scan_state`'s own field list carries
    // it (a dropped field would fall back to `ScanState::new()`'s `false`).
    let seeded = Quotes {
        double: true,
        single: false,
        ansi: false,
    }
    .scan_state();
    assert!(
        seeded.in_quote && !seeded.in_single && !seeded.ansi_single,
        "only the double bit is set"
    );
}

// The `comment_end` / `skip_comment` pair's documented difference: a comment
// that ends in a newline. `comment_end` lands **on** the newline (the
// cond-boundary scan's region and run-reset arms are keyed on that byte,
// task #296), `skip_comment` lands past it (the callers that resume the next
// line's text).
#[test]
fn comment_end_lands_on_the_newline_skip_comment_past_it() {
    assert_eq!(comment_end(b"abc#def\nghi", 3), 7, "the newline byte");
    assert_eq!(skip_comment(b"abc#def\nghi", 3), 8, "past the newline");
}

// A comment with no newline at all: both helpers stop at the end of input.
#[test]
fn comment_end_without_a_newline_stops_at_the_end() {
    assert_eq!(comment_end(b"abc#def", 3), 7, "line.len()");
    assert_eq!(skip_comment(b"abc#def", 3), 7);
    // An empty comment tail: the byte right behind the `#`.
    assert_eq!(comment_end(b"a#\n", 1), 2);
    assert_eq!(skip_comment(b"a#\n", 1), 3);
}

// --- ANSI-C quoting (task #156): the shared rule, at the scan level.

// The `$'` pair is the span's opener, so it is consumed together like `$(`: the
// scanner stands inside the span two bytes later, exactly where the tokenizer
// stands — the whole point of the shared rule.
#[test]
fn advance_ansi_c_trigger_opens_the_span_on_two_bytes() {
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"$'a'b", 0), 2, "the `$'` pair is one unit");
    assert!(s.in_single, "the span is open");
    assert!(s.ansi_single, "and it is the escape-decoding kind");
    assert!(s.word_active, "the pair is word content");
}

// Only the ANSI-C span has an escape pair: a plain span's `\` is data, so the
// `'` behind it closes; in the ANSI-C span the pair is consumed together and the
// span survives it (POSIX §2.2.3, task #156).
#[test]
fn only_the_ansi_c_span_has_an_escape_pair() {
    let mut s = ScanState::new();
    let mut i = 0;
    while i < 9 {
        i = s.advance(b"echo 'a\\'", i);
    }
    assert!(
        !s.in_single,
        "a plain span closes at the `'` behind its `\\`"
    );

    let mut s = ScanState::new();
    let mut i = 0;
    while i < 9 {
        i = s.advance(b"echo $'a\\'", i);
    }
    assert!(
        s.in_single,
        "the ANSI-C span's `\\'` is a pair, not a close"
    );
    assert!(s.ansi_single, "and the kind is still recorded");
}

// No separator, comment or operator byte inside a `$'…'` span is special — the
// scan walks through each and the span is still open afterwards.
#[test]
fn ansi_c_span_bytes_are_never_separators() {
    for (line, at) in [
        (b"echo $'a;b' && echo ok".as_slice(), 8),
        (b"echo $'a|b' && echo ok", 8),
        (b"echo $'a#b' && echo ok", 8),
    ] {
        let mut s = ScanState::new();
        let mut i = 0;
        while i < at {
            i = s.advance(line, i);
        }
        assert!(s.in_single && s.ansi_single, "{line:?}: inside the span");
        assert_eq!(boundary(line, i, &s), Boundary::Char, "{line:?}");
        assert!(
            s.in_single && s.ansi_single,
            "{line:?}: the byte at hand is span data"
        );
    }
}

// The pair's two-byte step, taken from index 0 of the line and with the line
// longer than the pair, so neither the step's zero case nor the end-of-line
// clamp can hide a mutated one (CATCHING_MUTANTS rule 3).
#[test]
fn ansi_c_escape_pair_at_the_line_start_jumps_two() {
    let mut s = ScanState {
        in_single: true,
        ansi_single: true,
        ..ScanState::new()
    };
    assert_eq!(s.advance(b"\\'x y", 0), 2, "the pair `\\'` is one unit");
    assert!(
        s.in_single && s.ansi_single,
        "the pair spent the `\\`; its `'` is data, not a close"
    );
    assert!(s.word_active, "span bytes are word content");
}

// The `[[ … ]]` region arms (task #457), pinned one guard at a time: the
// opener's pair, the closer's pair, and the bare state each arm reads. A
// scan-level shape cannot see them (the closer in argument position scores
// the same under both builds), so these are the direct `paren_depth` pins.

// A `[[` opens the region: consumed together, advancing two and raising depth.
#[test]
fn advance_double_bracket_advances_two() {
    let mut s = ScanState::new();
    let next = s.advance(b"[[x", 0);
    assert_eq!(next, 2, "[ [ must be consumed together");
    assert_eq!(s.paren_depth, 1);
}

// A `[` opens no region, and a `[` whose **next** byte is not `[` opens none
// either — the pair is adjacent, never merely present in the word.
#[test]
fn advance_single_bracket_does_not_raise_depth() {
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"[a[", 0), 1);
    assert_eq!(s.advance(b"[a[", 1), 2);
    assert_eq!(s.paren_depth, 0);
}

// A quoted `[[` is word data: both arms read the bare state only.
#[test]
fn advance_quoted_double_bracket_opens_no_region() {
    let line = b"\"[[\"";
    let mut s = ScanState::new();
    s.advance(line, 0); // '"'
    s.advance(line, 1); // '[' inside the quotes
    s.advance(line, 2); // '[' inside the quotes
    assert_eq!(s.paren_depth, 0);
}

// A `]]` above zero lowers the depth and is consumed together.
#[test]
fn advance_double_bracket_close_lowers_depth() {
    let line = b"[[a]]";
    let mut s = ScanState::new();
    s.advance(line, 0); // the opener
    s.advance(line, 2); // 'a'
    assert_eq!(s.advance(line, 3), 5, "] ] must be consumed together");
    assert_eq!(s.paren_depth, 0);
}

// A lone `]` closes nothing, and the byte behind it is not swallowed.
#[test]
fn advance_single_bracket_closes_nothing() {
    let line = b"[[a]x";
    let mut s = ScanState::new();
    s.advance(line, 0); // the opener
    assert_eq!(s.advance(line, 3), 4);
    assert_eq!(s.paren_depth, 1);
}

// A `]]` inside a backtick span closes nothing: the closer reads the bare
// state only, as the opener does.
#[test]
fn advance_bracket_close_inside_backtick_keeps_the_region() {
    let line = b"[[ `a]]b`";
    let mut s = ScanState::new();
    s.advance(line, 0); // the opener
    s.advance(line, 3); // the backtick
    s.advance(line, 4); // 'a' inside the span
    assert_eq!(s.advance(line, 5), 6, "a quoted ]] closes nothing");
    assert_eq!(s.paren_depth, 1);
}

// A `]]` at depth zero is two ordinary bytes: one position, no depth change.
#[test]
fn advance_stray_double_bracket_at_depth_zero_advances_one() {
    let mut s = ScanState::new();
    assert_eq!(s.advance(b"a]]b", 1), 2);
    assert_eq!(s.paren_depth, 0);
}
