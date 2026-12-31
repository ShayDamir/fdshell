//! The long documentation `exit --help` prints to stdout (task #875),
//! verbatim from bash 5.3.20, measured 2026-12-31 — first line included,
//! trailing newline included.

pub(crate) static HELP: &[u8] = b"exit: exit [n]
    Exit the shell.
    
    Exits the shell with a status of N.  If N is omitted, the exit status
    is that of the last command executed.
";
