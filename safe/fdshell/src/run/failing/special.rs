// mutants: -C --lib -C --test -C redirect -- -E 'test(/^run::failing::/) | binary(redirect)'

//! The POSIX #2.14 special-builtin gate (task #631): the names a failing
//! redirection of keeps the abort scope **only under `set -o posix`**. bash's
//! default mode converts such a failure like any other command, and posix mode
//! restores the POSIX rule. The intercepted names among them are cross-checked
//! against the `intercept/commands.rs` table.

/// The POSIX #2.14 special builtins plus `umask` as the UNIX extension.
const SPECIAL: &[&[u8]] = &[
    b":",
    b".",
    b"eval",
    b"exec",
    b"export",
    b"readonly",
    b"set",
    b"shift",
    b"times",
    b"trap",
    b"unset",
    b"break",
    b"continue",
    b"return",
    b"umask",
];

pub(crate) fn is_special(name: &[u8]) -> bool {
    SPECIAL.contains(&name)
}
