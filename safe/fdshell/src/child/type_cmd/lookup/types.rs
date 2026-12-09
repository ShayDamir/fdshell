//! The name-lookup chain's contract: the arm set a caller owns, in its own
//! order, and the class the chain answers for that name.

use sys::ShortCStr;

/// One arm of the chain; the caller passes the set it owns, in its order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arm {
    Alias,
    Function,
    Keyword,
    Dispatch,
    FdVariable,
    Path,
}

/// The class the chain answers; the payloads serve the full-set renderer
/// (`type`), the subset renderer needs only the class and the `PATH` path.
#[derive(Debug)]
pub(crate) enum Answer {
    Alias(ShortCStr),
    Function,
    Keyword,
    Builtin,
    FdVariable,
    Path(ShortCStr),
}
