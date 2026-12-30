#![allow(clippy::unwrap_used)]

use crate::scan::Quotes;

/// Scan a `name() { … }` line and return its `(sep, resume, tail_closed, closed)` span.
fn scan(line: &[u8]) -> Option<(usize, usize, bool, bool)> {
    let mut quotes = Quotes::new();
    crate::brace::scan_function_block(line, line, 0, &mut quotes)
}

/// A bare `&&`/`||` behind the closing brace (past the redirect tail) extends
/// the span to the end of its statement, so the cond layer gates on the
/// definer's status (task #856): `sep` is the separator (or end of input),
/// `resume` is past it, and `tail_closed` is the tail's own closedness.
/// A plain word behind the brace stays outside, and the glued `}||` spelling
/// extends the same way.
#[test]
fn the_span_extends_over_a_cond_operator_tail() {
    // `f() { :; } || echo no` (len 21): statement_end ends at end of input.
    assert_eq!(scan(b"f() { :; } || echo no"), Some((21, 21, true, true)));
    assert_eq!(scan(b"f() { :; } && echo yes"), Some((22, 22, true, true)));
    // The redirect tail is claimed first, then the operator rides the span.
    assert_eq!(
        scan(b"f() { :; } > a || echo no"),
        Some((25, 25, true, true))
    );
    // `;` cuts the statement: `sep` is the `;` byte, resume is past it.
    let line = b"f() { :; } || echo no; f";
    assert_eq!(scan(line), Some((21, 22, true, true)));
    // Glued to the closer.
    assert_eq!(scan(b"f() { :; }|| echo no"), Some((20, 20, true, true)));
    // A nested group behind the operator is skipped whole: its `;` does not
    // cut the span, and an unclosed nested group flips `tail_closed`.
    assert_eq!(
        scan(b"f() { :; } || { echo b; }"),
        Some((25, 25, true, true))
    );
    assert_eq!(scan(b"f() { :; } || { echo b"), Some((22, 22, false, true)));
    // A plain word behind the brace stays outside (the idiom's pin).
    assert_eq!(scan(b"f() { :; } echo"), Some((10, 11, true, true)));
    // A bare `&` is not a cond operator: the span stays at the closer.
    assert_eq!(scan(b"f() { :; } & echo no"), Some((10, 11, true, true)));
    // A newline ends the statement: the operator on the next line is not the
    // definer's.
    assert_eq!(scan(b"f() { :; }\n|| echo no"), Some((10, 11, true, true)));
    // A `\<newline>` gap is bash's line continuation: removed before
    // tokenizing, so the operator behind it is the definer's.
    assert_eq!(
        scan(b"f() { :; } \\\n|| echo no"),
        Some((23, 23, true, true))
    );
}
