// mutants: -C --lib -C --test -C repl -C --test -C read -- -E 'test(/^repl::/) | binary(repl) | binary(read)'

//! The cap rule of task #630, on its own so the reader that owns it stays inside the line budget
//! (STYLE §2.2): extend the accumulator with the bytes one read took, failing once the line would
//! grow past `limit` — a line of exactly `limit` bytes is allowed, the next one fails (the same
//! off-by-one convention as `cli::load_script`).
//!
//! Three consumers, one rule, which is why it is a `pub(crate)` function and not a method of the
//! reader: the reader's own `read_into` (the `read` builtin's road), the prompt session's accept
//! ([`crate::repl::line::session::deliver`]), and the degrade
//! ([`crate::repl::line::session::canonical`]).

use alloc::vec::Vec;
use error_stack::{Report, bail};

use crate::app::AppError;

/// Extend `buf` with `take`, failing once the line would grow past `limit`.
pub(crate) fn append_capped(
    buf: &mut Vec<u8>,
    take: &[u8],
    limit: usize,
) -> Result<(), Report<AppError>> {
    if buf.len() + take.len() > limit {
        bail!(AppError::LineTooLarge);
    }
    buf.extend_from_slice(take);
    Ok(())
}

#[cfg(test)]
mod tests;
