// mutants: -C --lib -C --test -C redirect -- -E 'test(/^redirect::/) | binary(redirect)'

//! The ONE fd-number reading of a `&`-operator operand (task #370): the parse
//! fast path (`parse/fd_dup.rs`, the plain `2>&1`) and the open pass's
//! classifier (`redirect/open/dupword.rs`, the expanded word) both ask this, so
//! the two arms cannot drift (LESSONS: a byte-level and a token-level rule must
//! call ONE predicate).

use sys::ShortCStr;

/// The fd number a `&`-operand names: a **non-empty** run of ASCII digits that
/// fits `i32`. No sign is a number (bash: `>&+1` files `+1`), and leading zeros
/// are (bash: `>&01` dups fd 1). `None` for every other word.
pub(crate) fn number(word: &ShortCStr) -> Option<i32> {
    let bytes = word.as_bytes().ok()?;
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    word.parse().ok()
}
