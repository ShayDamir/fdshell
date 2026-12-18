//! The `(` branch of the segment scan: what a `(` written at a word start does
//! to the scan (mirror of `segment/group/opener.rs`, task #316).

// mutants: -C --lib -C --test -C subshell -- -E 'test(/^segment::/) | binary(subshell)'

use crate::segment::book::Book;

/// Take the subshell branch of the segment scan at the `(` the scanner found at
/// a word start: a subshell at a **run start** is a block (the run's statements
/// are flushed, the subshell's span is pushed, the cursor is rewound past it with
/// the line's resume floor); a subshell at a **cond-part start mid-run or a
/// pipeline stage** is skipped whole so the body's `;` is not a top-level
/// separator (the run keeps the subshell's text and the cond/pipeline layer
/// splits the operator, task #749); a `(` in an **argument position** is word
/// data (advance one byte).
pub(crate) fn scan<'a>(line: &'a [u8], book: &mut Book<'a>) {
    let (start, i) = (book.start, book.i);
    match super::at_run(line, start, i) {
        Some(true) => super::open(line, book),
        Some(false) => {
            // A cond-part or stage subshell mid-run: skip its span, and an
            // unclosed one opens the book's mid-run flag, the REPL's
            // continuation signal (task #294).
            let (resume, closed) = super::skip_paren(line, i, &mut book.state);
            book.midrun_open |= !closed;
            book.i = resume;
        }
        None => book.i = book.state.advance(line, i),
    }
}
