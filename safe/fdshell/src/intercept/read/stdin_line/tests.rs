//! `read_stdin_line` is the stdin-only half of the `read` line path, and its
//! rows are pinned end-to-end through the `select` loop in
//! `tests/select.rs` (menu, bindings, putback survival across iterations).
//! The putback hand-off to a following `read` is pinned separately in
//! `tests/select.rs::following_read_consumes_the_putback_tail`. No unit row
//! can feed it: the line comes from the process's stdin, which a library
//! test cannot seed.
