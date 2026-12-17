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
//! as its bare spelling — the pattern matrix (task #452) and the text join
//! (task #743) both go through [`braced_arm`], and the two cannot drift.
//!
//! The **non-splitting text surfaces** (`Join::Text`, task #288) are a third
//! matrix: the stored text keeps bash's join — `$@` space-joins whatever the
//! `IFS` is and however the trigger byte is quoted, `$*` joins with the first
//! `IFS` byte and concatenates on an empty one. No boundary is recorded: no
//! splitter consumes the text (task #744 — `let` runs the splitting pipeline,
//! whose `Join::Args` boundaries are its word list).
//! LESSONS: "`$@` has two join rules".

use error_stack::Report;
use sys::{ImportedStr, ShortCStr, fork_cell::ForkCell};

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::{Join, borrow_state, mask::Counting, origin::Origin, positional::join};
mod modes;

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
        // The `:=` word becomes the parameter's one scalar text: `$@`
        // space-joins, `$*` joins on the first `IFS` byte (both measured).
        Join::Assign => {
            let sep = if is_star {
                state.ifs.first_byte()
            } else {
                Some(b' ')
            };
            joined(&state.positional, sep, out, origin)
        }
        // The `:?` message is one text: both spellings space-join, whatever
        // the `IFS` is (measured `IFS=,` keeps the space).
        Join::Message => joined(&state.positional, Some(b' '), out, origin),
        Join::Pattern => pattern_arm(is_star, quoted, &state, out, origin),
        Join::Args => modes::args_arm(is_star, quoted, &state, out, origin),
        // The text surfaces store one joined text: the quote bit is irrelevant
        // (measured `IFS=:; v=x$@` → `[xa b]`, `IFS=; v="$@"` → `[a b]`).
        Join::Text => modes::text_arm(is_star, &state, out, origin),
    }
}

/// The braced `${@}`/`${*}` routing of `substitute/brace.rs`: the exact
/// `@`/`*` content reaches the surface's own arm — the pattern matrix
/// (task #452) on `Join::Pattern`, the text join (task #743) on `Join::Text` —
/// while every other content, and every other surface, keeps the resolve path
/// (task #177's D1). The variants are enumerated so a future `Join` addition
/// cannot drift silently.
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
        Join::Args | Join::Assign | Join::Message => None,
    }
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

/// Push every positional adjacent to the text built so far, recording a
/// quoted word boundary at the start of each one after the first: the word
/// list is the **caller's** to cut — the splitting path splits it, the pattern
/// path cuts on the boundaries and keeps the first piece.
pub(super) fn adjacent<'a>(
    positional: impl IntoIterator<Item = &'a ImportedStr>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) {
    for (j, p) in positional.into_iter().enumerate() {
        if j > 0 {
            origin.boundary(out.len(), true);
        }
        let before = out.len();
        out.push(p);
        origin.record(before, out.len());
    }
}

/// Push the positionals joined by `sep` (`None` concatenates) as one
/// expansion span.
fn joined<'a>(
    positional: impl IntoIterator<Item = &'a ImportedStr>,
    sep: Option<u8>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    let before = out.len();
    out.push(&join(positional, sep)?);
    origin.record(before, out.len());
    Ok(())
}
