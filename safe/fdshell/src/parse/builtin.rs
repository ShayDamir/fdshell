// mutants: --test-lib
use sys::ShortCStr;

/// Whether `t` names one of the parse-time builtins. Deliberately a free
/// function, not a `ShortCStr` method: the name set is fdshell-specific (the
/// generic string type, STYLE §6.3, has no business knowing it) and the only
/// production caller is `parse/command.rs` (task #874's audit).
pub fn is_builtin(t: &ShortCStr) -> bool {
    t.as_bytes().is_ok_and(|b| {
        matches!(
            b,
            b"true"
                | b"false"
                | b"pwd"
                | b"help"
                | b"explain"
                | b"fdexplain"
                | b"printf"
                | b"test"
                | b"type"
                | b"["
        )
    })
}
