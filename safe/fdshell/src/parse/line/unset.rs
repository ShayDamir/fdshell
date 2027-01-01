use crate::parse::array_ref::Subscript;
use sys::ShortCStr;

/// One `unset` operand (task #290). The `%` prefix selects fdshell's fd
/// namespace, as everywhere else (STYLE.md §5); a plain word is a shell
/// variable name, the spelling bash's `unset name…` takes.
pub enum UnsetTarget {
    /// `%name` with the `%` stripped: the fd variable — the descriptor, an fd
    /// array of that name, and a named background task.
    Fd(ShortCStr),
    /// `%arr[%src]`: one entry of the fd array `arr` — the one whose provenance
    /// is `%src` — leaving the array in place.
    FdArrayEntry { var: ShortCStr, source: ShortCStr },
    /// `name[idx]` / `name[-idx]` (task #532): one element of the shell string
    /// array `name`, leaving the array in place. A variable, so the `-v`/no-letter
    /// namespace reaches it and `-f`/`-n` do not.
    ArrayEntry {
        name: ShortCStr,
        subscript: Subscript,
    },
    /// `name`: a shell variable, taken out of every store that holds it.
    Var(ShortCStr),
}
