#![allow(clippy::unwrap_used)]

use crate::scan::Quotes;

/// Brace-scan a `name() { … }` line and return its `(sep, resume, tail_closed, closed)` span.
fn scan(line: &[u8]) -> Option<(usize, usize, bool, bool)> {
    let mut quotes = Quotes::new();
    crate::brace::scan_function_block(line, line, 0, &mut quotes)
}

#[test]
fn closes_at_matching_brace() {
    let line = b"f() { x=1; }";
    assert_eq!(scan(line), Some((line.len(), line.len() + 1, true, true)));
}

#[test]
fn nested_brace_in_param_expansion_balances() {
    // `${a:-b}` adds a balanced inner brace pair; the final `}` still closes.
    let line = b"f() { x=${a:-b}; }";
    assert_eq!(scan(line), Some((line.len(), line.len() + 1, true, true)));
}

#[test]
fn quoted_braces_are_not_counted() {
    let close = b"f() { v=\"}\"; }";
    assert_eq!(
        scan(close),
        Some((close.len(), close.len() + 1, true, true))
    );
    let open = b"f() { v=\"{\"; }";
    assert_eq!(scan(open), Some((open.len(), open.len() + 1, true, true)));
}

#[test]
fn brace_inside_command_subst_is_not_counted() {
    let line = b"f() { v=$(echo {); }";
    assert_eq!(scan(line), Some((line.len(), line.len() + 1, true, true)));
}

#[test]
fn brace_inside_backticks_is_not_counted() {
    let line = b"f() { v=`echo {`; }";
    assert_eq!(scan(line), Some((line.len(), line.len() + 1, true, true)));
}

#[test]
fn comment_runs_to_end_and_leaves_block_unclosed() {
    // A `#` comment runs to end of line, so a `}` after it is unreachable.
    let r = scan(b"f() { x=1 # c");
    assert!(r.is_some_and(|(_, _, _, closed)| !closed));
}

/// A comment row **in front of** the body's `{` is opaque to the opener search (task
/// **#518**): a brace written inside comment text is not the body's opener, so the
/// opener is the real group behind it and the block closes — bash runs
/// `f()` + `# c {` + `{ echo a; }` + `f` as `a` at rc 0 (measured). The two rows below
/// differ only in whether the comment's text carries a brace, and that pair is the
/// detector: the plain comment row already closed here on the naive byte search, the
/// one with a brace in its text came back open. The arithmetic-`for` twin
/// `)) ;` + `# c {` + `{ echo a; }` reaches this same helper (pinned at
/// `tests/loops.rs::c_style_for_every_spelling_of_a_gap_comment_matches_bash`).
#[test]
fn a_comment_row_hides_a_brace_written_in_its_text() {
    let plain = b"f()\n# c\n{ echo a; }";
    assert_eq!(
        scan(plain),
        Some((plain.len(), plain.len() + 1, true, true))
    );
    let brace_in_comment = b"f()\n# c {\n{ echo a; }";
    assert_eq!(
        scan(brace_in_comment),
        Some((
            brace_in_comment.len(),
            brace_in_comment.len() + 1,
            true,
            true
        ))
    );
}

#[test]
fn non_function_is_rejected() {
    assert_eq!(scan(b"plain command"), None);
}

// A `}`-shaped heredoc body line must not close the block; only the real
// `}` does.
#[test]
fn heredoc_body_brace_does_not_close() {
    let line = b"f() { cat <<EOF\n}\nEOF\n}";
    assert_eq!(scan(line), Some((line.len(), line.len() + 1, true, true)));
}

/// Task #861: a `time [-p]` prefix behind the definer keeps the span —
/// the gate is prefix-transparent and the body seed lands past the
/// prefix, so the span closes at the body's `}` exactly as unprefixed.
#[test]
fn time_prefixed_definers_span_to_the_closing_brace() {
    for line in [
        &b"time f() { echo hi; }"[..],
        &b"time -p f() { echo hi; }"[..],
        &b"time time -p function f { echo hi; }"[..],
        &b"time function f() { echo hi; }"[..],
        &b"time function f ( ) { echo hi; }"[..],
    ] {
        assert_eq!(
            scan(line),
            Some((line.len(), line.len() + 1, true, true)),
            "{line:?}"
        );
    }
    // An unclosed prefixed definer keeps the unclosed claim (the
    // `script/unclosed.rs` report names `f()` behind the prefix).
    assert_eq!(scan(&b"time f()"[..]), Some((8, 9, true, false)));
    assert_eq!(
        scan(&b"time -p function f"[..]),
        Some((18, 19, true, false))
    );
    // The paren body follows the same gate.
    assert_eq!(
        scan(&b"time f() ( echo hi )"[..]),
        Some((20, 21, true, true))
    );
}

/// The `function name [()] {` keyword forms: the span is the definer text to the
/// closing `}`, exactly as the POSIX form's.
#[test]
fn keyword_form_spans_close_at_brace() {
    for line in [
        &b"function f { echo hi; }"[..],
        &b"function f() { echo hi; }"[..],
        &b"function f () { echo hi; }"[..],
        &b"function f ( ) { echo hi; }"[..],
    ] {
        assert_eq!(
            scan(line),
            Some((line.len(), line.len() + 1, true, true)),
            "{line:?}"
        );
    }
}

/// `function f` with no `{` on the line: the span search finds no brace, so the
/// block is claimed open (`false`), as the POSIX `f()` form does.
#[test]
fn keyword_form_without_a_brace_is_open() {
    assert_eq!(scan(&b"function f"[..]), Some((10, 11, true, false)));
    let next_line = &b"function f\n{ echo hi; }"[..];
    assert_eq!(
        scan(next_line),
        Some((next_line.len(), next_line.len() + 1, true, true))
    );
}

#[test]
fn keyword_form_without_a_definer_name_is_rejected() {
    assert_eq!(scan(&b"function f(x) { echo hi; }"[..]), None);
    assert_eq!(scan(&b"function { echo hi; }"[..]), None);
    assert_eq!(scan(&b"function"[..]), None);
    assert_eq!(scan(&b"function ) f { echo hi; }"[..]), None);
}

/// A `)` glued to `function` is its own word (the tokenizer's separator token),
/// so the definer pair is `function` + `)`, which is not a name: no span is
/// claimed, and the text is not claimed by a def the token layer rejects.
#[test]
fn glued_close_paren_after_the_keyword_is_not_a_block() {
    assert_eq!(scan(&b"function)f g { echo hi; }"[..]), None);
    assert_eq!(scan(&b"function)f { echo hi; }"[..]), None);
    // A `)` after the name word ends the definer pair; the span is unchanged.
    let glued_name = &b"function f)g { echo hi; }"[..];
    assert_eq!(
        scan(glued_name),
        Some((glued_name.len(), glued_name.len() + 1, true, true))
    );
}

// A nested `{`-shaped body line must not open a brace depth level.
#[test]
fn heredoc_body_open_brace_does_not_open_depth() {
    let line = b"f() { cat <<EOF\n{\nEOF\n}";
    assert_eq!(scan(line), Some((line.len(), line.len() + 1, true, true)));
}

/// A here-doc **operator word is one unit** — its bytes *and* its operand word —
/// so a brace-shaped operand moves no depth: a `}` operand does not close the
/// block (the row that used to end it at the `}` inside `<<}`) and a `{` operand
/// does not open one (the pair that differs only in the operand's shape is the
/// detector). Glued spellings here, the bare spellings one test below.
#[test]
fn a_glued_operator_word_moves_no_brace_depth() {
    let close = b"f() { cat <<}; echo x; }";
    assert_eq!(
        scan(close),
        Some((close.len(), close.len() + 1, true, true))
    );
    let open = b"f() { cat <<{; echo x; }";
    assert_eq!(scan(open), Some((open.len(), open.len() + 1, true, true)));
}

/// The same rule at the bare spelling (`<< }`, `<< {`): the operand word behind the
/// operator word is inside the same unit.
#[test]
fn a_bare_operator_word_moves_no_brace_depth() {
    let close = b"f() { cat << }; echo x; }";
    assert_eq!(
        scan(close),
        Some((close.len(), close.len() + 1, true, true))
    );
    let open = b"f() { cat << {; echo x; }";
    assert_eq!(scan(open), Some((open.len(), open.len() + 1, true, true)));
}

/// A **quoted** operand is word data, so the helper hands it back to the scan's own
/// quote state: the `}` inside a closed quote span is inert, and an operand that
/// opens a quote runs it to the end of the line — the brace behind it is inert too,
/// which is what keeps the accepted divergence
/// `tests/group.rs::literal_brace_argument_in_a_block_body` alive at this
/// granularity (the walk's twin of the same control is
/// `parse/semi/closing/tests.rs::a_heredoc_structure_word_never_scores`).
#[test]
fn a_quoted_operand_stays_with_the_quote_state() {
    let closed = b"f() { cat <<\"}\"; echo x; }";
    assert_eq!(
        scan(closed),
        Some((closed.len(), closed.len() + 1, true, true))
    );
    let open = b"f() { cat <<{\"; echo }; }";
    assert_eq!(scan(open), Some((open.len(), open.len() + 1, true, false)));
}

/// The definer's span extends over the redirect words behind its brace (task
/// #180): the tail travels inside the span, so the parse layer's collectors see
/// the words the byte rule claimed (`keywords/function/tail`). A plain word behind
/// the brace stays outside it, so the span ends at the brace plus the claimed
/// redirections.
#[test]
fn the_span_covers_the_redirect_tail() {
    assert_eq!(scan(b"f() { :; } > a"), Some((14, 15, true, true)));
    assert_eq!(scan(b"f() { :; } >a"), Some((13, 14, true, true)));
    assert_eq!(scan(b"f() { :; } 2>&1"), Some((15, 16, true, true)));
    assert_eq!(scan(b"f() { :; } > a > b"), Some((18, 19, true, true)));
    assert_eq!(scan(b"f() { :; } echo hi"), Some((10, 11, true, true)));
    assert_eq!(scan(b"f() { :; } > a echo hi"), Some((14, 15, true, true)));
}

/// The mid-run entry's contract (task #802): a bodyless definer word claims **no**
/// span there — the run keeps its `;` split and the REPL's continuation flag stays
/// off — while the run-start arm's unclosed claim stays `scan_function_block`'s.
#[test]
fn the_midrun_entry_claims_no_span_without_a_body_opener() {
    let bodyless = &b"f() > a"[..];
    let mut quotes = Quotes::new();
    assert_eq!(
        crate::brace::scan_definer_body(bodyless, bodyless, 0, &mut quotes),
        None
    );
    let mut quotes = Quotes::new();
    assert_eq!(
        crate::brace::scan_function_block(bodyless, bodyless, 0, &mut quotes),
        Some((bodyless.len(), bodyless.len() + 1, true, false))
    );
    let mut quotes = Quotes::new();
    let line = &b"f() ( echo x )"[..];
    assert_eq!(
        crate::brace::scan_definer_body(line, line, 0, &mut quotes),
        Some((line.len(), true))
    );
}
