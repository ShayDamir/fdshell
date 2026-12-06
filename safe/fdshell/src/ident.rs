// mutants: -C --lib -- -E 'test(/^ident::/)'

//! The identifier rule of the name surfaces (task #166), stated once so the
//! parse-level keywords, the runtime builtins and the function definer cannot
//! drift apart. Two predicates, not one: the plain name rule is the
//! `[A-Za-z_][A-Za-z0-9_]*` set bash measures (ASCII-only, non-empty), while the
//! definer's set is **wider** — bash's definer check rejects only the expansion
//! byte, so `x-y()`, `1abc()` and `f[g]()` define fine where `a$b()` and `$F()`
//! are reported. Each surface keeps its own exemptions (`for %x`, `export -p`,
//! `read $name`): those are the surfaces' facts, not this one's.
//!
//! The message and its writer sit here for the same reason. bash's line is
//! `<prog>: <builtin>: `<name>': not a valid identifier`, printed with `$0` **as
//! given**, and the `line N:` field bash puts before its internal-error lines is
//! dropped — the rule `intercept/getopts/diagnostic.rs` states. Bytes, never
//! lossy text (STYLE §6.7): a non-ASCII name is rejected and echoed verbatim.

use core::ffi::CStr;

use sys::ShortCStr;

/// The plain name rule, applied to the bytes a surface hands it: the parse-level
/// keywords pass the word **as written** (its raw span), the runtime builtins pass
/// the **expanded** operand. Accepted: `xy`, `x_1`, `_x`, and the reserved words
/// that land in a name slot (`if`, `in`, `done` — they are identifiers).
/// Rejected: `1abc`, `x-y`, `x.y`, `x*y`, `x$y`, `x@`, `-x`, `x-`, `"xy"`, `x\y`,
/// the empty name, and non-ASCII (`éx`) — all measured on bash 5.3.20.
pub(crate) fn is_valid_identifier(bytes: &[u8]) -> bool {
    let Some(&first) = bytes.first() else {
        return false;
    };
    if !is_name_start(first) {
        return false;
    }
    bytes.iter().skip(1).all(|&byte| is_name_byte(byte))
}

/// The first byte of a name: a letter or `_`, never a digit (bash measures `1abc`
/// as the error, and the ASCII-only rule is what rejects `éx`).
fn is_name_start(byte: u8) -> bool {
    matches!(byte, b'a'..=b'z' | b'A'..=b'Z' | b'_')
}

/// A byte past the first: the set above plus digits.
fn is_name_byte(byte: u8) -> bool {
    matches!(byte, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')
}

/// The function-definer rule, measured to be **not** the rule above: bash accepts
/// `x-y()`, `1abc()`, `x*y()`, `f[g]()`, `f/g()`, `f~g()`, `.fg()` and `..()`, and
/// refuses a name carrying an expansion — `a$b()`, `$F()`, `${F}()`, `function $F`
/// — or an empty one. The byte-level definer scan keeps claiming such a word
/// (LESSONS: "A byte-level word rule must be stated over the unit the tokenizer
/// emits"); the report is this predicate's.
pub(crate) fn is_valid_definer_name(bytes: &[u8]) -> bool {
    !bytes.is_empty() && !bytes.contains(&b'$')
}

/// `<prog>: <label>: `<name>': not a valid identifier\n`, assembled from static
/// pieces plus the name's own bytes verbatim (`ShortCStr::concat` is infallible,
/// STYLE §6.5). `label` is the builtin that reports — `getopts`, `export`, `read`.
pub(crate) fn diagnostic(prog: &ShortCStr, label: &'static CStr, name: &ShortCStr) -> ShortCStr {
    ShortCStr::concat(&[
        prog,
        &ShortCStr::from(c": "),
        &ShortCStr::from(label),
        &ShortCStr::from(c": `"),
        name,
        &ShortCStr::from(c"': not a valid identifier\n"),
    ])
}

/// Write one message to stderr, best-effort — with stderr on `/dev/full` bash
/// answers the very same statuses (measured), so nothing is earned by failing.
pub(crate) fn print(message: &ShortCStr) {
    let _ = sys::ERR.write_all(message.as_bytes().unwrap_or(&[]));
}

#[cfg(test)]
mod tests;
