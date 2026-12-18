// mutants: -C --lib -C --test -C redirect -- -E 'test(/^run::failing::/) | binary(redirect)'

//! The POSIX #2.14 special-builtin gate (task #631): the names a failing
//! runtime report of keeps the abort scope **only under `set -o posix`**. bash's
//! default mode converts such a failure like any other command, and posix mode
//! restores the POSIX rule. Since task #771 widened the abort channel to the
//! whole runtime family, the gate covers every non-parse frame, not only the
//! redirect's. The intercepted names among them are cross-checked against the
//! `intercept/commands.rs` table: every special name except `unset`, `umask`,
//! `break`, `continue` and `return` is intercepted, so the name gate reaches
//! those through `run/parent.rs`; the other five ride the `run_special`
//! (`unset`/`umask`) and `pass` (the control statements' open) sites in
//! `run_dispatch.rs`.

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
