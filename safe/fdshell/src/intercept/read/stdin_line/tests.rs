//! `read_stdin_line` is the stdin-only half of the `read` line path, and its
//! rows are pinned end-to-end through the `select` loop in
//! `tests/select.rs` (menu, bindings, putback survival across iterations
//! and a following `read`). No unit row can feed it: the line comes from
//! the process's stdin, which a library test cannot seed.
