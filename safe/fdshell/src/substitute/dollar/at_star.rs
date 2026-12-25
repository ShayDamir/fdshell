// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

//! The `$@` / `$*` arms of `dollar_subst` — the spellings inside a larger
//! word (the whole-word `$@`/`$*` goes through `substitute::positional`
//! instead; the two must agree, pinned side by side in `tests/positional.rs`).
//!
//! `$*` always, and `$@` when the trigger byte is unquoted, join the
//! positionals with the first `IFS` byte into one span: bash splits the joined
//! text back into positionals with the same `IFS`, which the splitter does for
//! free — the separator *is* the field boundary
//! (`IFS=:; set -- a b; printf %s x$@` → `[xa][b]`, `IFS=" "; set -- "a b"
//! "c d"; printf %s x$@y` → `[xa][b][c][dy]`). A quoted `$@` has no separator
//! (bash emits none in a quote region — `IFS=,; x"$@"y` over `a "" b` keeps
//! `[xa][][by]` with no comma from us), so it pushes each positional in turn,
//! recording a span per positional and a quoted word boundary at the start of
//! every positional after the first: each positional is glued to the literal
//! bytes that touch it and keeps the field boundaries between them
//! (`IFS=,; set -- "a b" c; printf %s x"$@"y` → `[xa b][cy]`). A quoted
//! positional that ends the word keeps its field even when empty (`x"$@"`
//! over `a ""` → `[xa][]`); the unquoted empty ones vanish in the separator
//! join the same way bash drops them (`x$@` → `[xa]`).
//!
//! The `case` **pattern** surface (`Join::Pattern`, task #319) is a different
//! matrix: bash keeps only the **first expanded word** of a pattern word
//! (`execute_case_command`, `es->word->word`), never a list of patterns, and
//! splits nothing. Every row of it is measured in bash 5.3.9 and pinned in
//! `substitute/pattern.rs`, `substitute/pattern/tests.rs` and `tests/case.rs`.
//! The braced `${@}`/`${*}` spellings route here too (`substitute/brace.rs`):
//! bash's braced spelling equals the unbraced one, so each reaches the same arm
//! as its bare spelling — the pattern matrix (task #452), the text join
//! (task #743), the argument word list (task #795) and the scalar joins
//! (task #853) all go through [`braced_arm`], and the two spellings cannot drift.
//!
//! The **non-splitting text surfaces** (`Join::Text`, task #288) are a third
//! matrix: the stored text keeps bash's join — `$@` space-joins whatever the
//! `IFS` is and however the trigger byte is quoted, `$*` joins with the first
//! `IFS` byte and concatenates on an empty one. No boundary is recorded: no
//! splitter consumes the text (task #744 — `let` runs the splitting pipeline,
//! whose `Join::Args` boundaries are its word list).
//! LESSONS: "`$@` has two join rules".

use error_stack::Report;
use sys::{ShortCStr, fork_cell::ForkCell};

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::{Join, borrow_state, mask::Counting, origin::Origin};

mod emit;
mod modes;
use emit::{adjacent, joined};

pub(super) fn expand(
    peek: &mut Counting<'_>,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    quoted: bool,
    mode: Join,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    let is_star = peek.next() == Some(b'*');
    let state = borrow_state(cell)?;
    match mode {
        Join::Assign => assign_arm(is_star, &state, out, origin),
        Join::Message => message_arm(&state, out, origin),
        Join::Pattern => pattern_arm(is_star, quoted, &state, out, origin),
        Join::Args => modes::args_arm(is_star, quoted, &state, out, origin),
        // The text surfaces store one joined text: the quote bit is irrelevant
        // (measured `IFS=:; v=x$@` → `[xa b]`, `IFS=; v="$@"` → `[a b]`).
        Join::Text => modes::text_arm(is_star, &state, out, origin),
    }
}

/// The braced `${@}`/`${*}` routing of `substitute/brace.rs`: the exact
/// `@`/`*` content reaches the surface's own arm — the pattern matrix
/// (task #452) on `Join::Pattern`, the text join (task #743) on `Join::Text`,
/// the argument word list (task #795) on `Join::Args`, and the scalar joins
/// (task #853) on `Join::Assign` / `Join::Message` — while every other
/// content keeps the resolve path. The pattern-op face (`${@#pat}`, a
/// `param_op` name mechanism, pinned in `tests/pattern.rs`) never reaches
/// this arm with bare content. The variants are enumerated so a future
/// `Join` addition cannot drift silently.
pub(crate) fn braced_arm(
    content: &ShortCStr,
    quoted: bool,
    join: Join,
    state: &ShellState,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Option<Result<(), Report<ResolveError>>> {
    let is_star = content.eq_bytes(b"*");
    if !is_star && !content.eq_bytes(b"@") {
        return None;
    }
    match join {
        Join::Pattern => Some(pattern_arm(is_star, quoted, state, out, origin)),
        Join::Text => Some(modes::text_arm(is_star, state, out, origin)),
        Join::Args => Some(modes::args_arm(is_star, quoted, state, out, origin)),
        Join::Assign => Some(assign_arm(is_star, state, out, origin)),
        Join::Message => Some(message_arm(state, out, origin)),
    }
}

/// The `:=` word's scalar join (task #853): the parameter's one scalar text
/// is `$@` space-joined, `$*` joined on the first `IFS` byte — concatenating
/// on an empty `IFS` (both measured). Shared by the unbraced `expand` arm and
/// the braced `braced_arm`, so the two spellings cannot drift.
fn assign_arm(
    is_star: bool,
    state: &ShellState,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    let sep = if is_star {
        state.ifs.first_byte()
    } else {
        Some(b' ')
    };
    joined(&state.positional, sep, out, origin)
}

/// The `:?` message's scalar join (task #853): one text, both spellings
/// space-join, whatever the `IFS` is (measured `IFS=,` keeps the space).
/// Shared by the unbraced `expand` arm and the braced `braced_arm`.
fn message_arm(
    state: &ShellState,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    joined(&state.positional, Some(b' '), out, origin)
}

/// The pattern arm's matrix (all rows measured in bash 5.3.9, task #319), shared
/// by both spellings — the unbraced `$@`/`$*` here, and the braced `${@}`/`${*}`
/// through `substitute/brace.rs` (task #452): bash's braced spelling equals the
/// unbraced one on this surface, so one arm serves both and they cannot drift.
///
/// - quoted `"$@"`, **non-empty `IFS`** → the boundary model of the word path:
///   the caller's boundary cut keeps `p1` and drops the rest, and the glue
///   that touches `p1` survives (`set -- a b; case a in "$@")` matches,
///   `case b in "$@")` does not; `IFS=,; set -- "a b" c; case "xa b" in
///   x"$@"y)` matches, so the trailing glue `y` is dropped with `p2`).
/// - quoted `"$@"`, **empty `IFS`** → **space join**, no boundary: nothing is
///   dropped (`IFS=; set -- a b; case "a b" in "$@")`,
///   `IFS=; set -- "a b" c; case "xa b cy" in x"$@"y)` match).
/// - **unquoted `$@`** → **space join** whatever the `IFS` is:
///   `IFS=,; set -- a b; case "pa bq" in p$@q)` matches, and no `IFS=,`-joined
///   text (`pa,bq`) ever does.
/// - `$*`, quoted or not → join with the **first `IFS` byte**, and
///   **concatenate** when the `IFS` is empty: `IFS=,; … case "a,b" in $*)`
///   matches, `IFS=; … case ab in $*)` matches. The word path's
///   space-when-empty separator is the one row the pattern surface must not
///   share.
///
/// The space-join rows emit **no** boundary, so nothing is dropped and the glue
/// survives; a pattern is never IFS-split and never globbed (task #280's mask
/// rule), so "join only where a splitter consumes the text" holds — the
/// pattern's cut is a boundary cut, not an `IFS` split.
pub(crate) fn pattern_arm(
    is_star: bool,
    quoted: bool,
    state: &ShellState,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    if is_star {
        return joined(&state.positional, state.ifs.first_byte(), out, origin);
    }
    if quoted && state.ifs.first_byte().is_some() {
        adjacent(&state.positional, out, origin);
        return Ok(());
    }
    joined(&state.positional, Some(b' '), out, origin)
}
