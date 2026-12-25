// mutants: --include-test fdshell --include-test pattern --include-test colon --include-test unset_expand --include-test positional --include-test arith --include-test quotes

use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::Join;
use crate::substitute::dollar::at_star::braced_arm;

mod length;
pub(in crate::substitute) mod scan;

// The `join` mode lets the braced `${@}`/`${*}` reach their surface's shared arm
// (task #452/#743); threading it through `substitute/resolve.rs` instead would put
// the argument on every braced surface, arithmetic and nounset included. `spans`
// is the word's zero-byte quote-span list, and an operator word needs it (task
// #561) — the arg pass owns it and hands it down here.
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_brace(
    peek: &mut super::mask::Counting<'_>,
    mask: &[MaskBit],
    start: usize,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    quoted: bool,
    join: Join,
    origin: &mut super::origin::Origin,
    spans: &[usize],
) -> Result<(), Report<ResolveError>> {
    peek.next();
    // `peek` sits on the `{` at `start`, so the count *is* the body start —
    // the index just past the `{` that both arms slice from. A method call
    // carries no operator (CATCHING_MUTANTS rules 22/24), and one read feeds
    // both arms (rule 27).
    let body_start = peek.consumed();
    if peek.peek().copied() == Some(b'#') {
        return length::length(peek, mask, body_start, cell, out);
    }
    let (content, closed) = read_until_close(peek, mask, body_start)?;
    if !closed {
        out.push(c"${");
        out.push(&content);
        return Ok(());
    }
    // Degenerate braced names never reach a param-op dispatch, so a bail never
    // sees an empty name it cannot print (STYLE §4.7). `${}` stays literal —
    // bash rejects it (`bad substitution`, rc 1) — and the operator scan's empty
    // name (`${%x#y}`: a pattern operator at index 0) reads the content as the
    // parameter name, as master does.
    let indirect = content.strip_prefix(b"!");
    if content.is_empty() {
        out.push(c"${");
        out.push(&content);
        out.push(c"}");
        return Ok(());
    }
    // `${!}` is the parameter `$!` (task #742), so it routes through
    // `bang_value` like `$!` and the case family: the pid with a job, empty
    // with none, and the `!: unbound variable` bail under `set -u` with no
    // job — rc 0 → 1 there, a parity retirement (bash rc 127 in `-c`, 1 in
    // script mode). The guard stays: without it the content would fall to
    // `resolve_indirect` and bail naming an empty name (STYLE §4.7), while
    // `${}` keeps its literal (LESSONS: "A new bail must not steal an
    // accepted literal divergence").
    if content.eq_bytes(b"!") {
        let state = super::borrow_state(cell)?;
        if let Some(pid) = state.bang_value(state.option_on(crate::options::NOUNSET))? {
            out.push(&pid);
        }
        return Ok(());
    }
    match super::param_op::split_operator(&content, mask, body_start) {
        // `start` is the word index of the `{` byte, so the braced content
        // begins at `start + 1` and each operator arm can slice the mask, the
        // spans and `origin` under its own bytes.
        Some((name, op, word)) if !name.is_empty() => {
            return super::param_op::apply_param_op(
                &name,
                op,
                &word,
                mask,
                start + 1,
                spans,
                cell,
                out,
                origin,
                quoted,
            );
        }
        _ => {}
    }
    let state = super::borrow_state(cell)?;
    if indirect.is_some() {
        return state.resolve_indirect(&content, out, origin, quoted);
    }
    if super::array_fields::braced(&content, quoted, cell, out, origin)? {
        // `${name[@]}`, `${name[*]}`, `${name[idx]}` — the arm twin of
        // `dollar/at_star.rs`, and it must agree with the whole-word fast path
        // in `substitute/fields.rs` (LESSONS "`$@` has two join rules").
        return Ok(());
    }
    // The braced spellings `${@}` / `${*}` of the `$@`/`$*` arm: bash's braced
    // spelling equals the unbraced one on every surface, so these two exact
    // contents go to the shared arms (`at_star::braced_arm` routes the pattern
    // matrix, task #452, the text join, task #743, the argument word list,
    // task #795, and the scalar `:=`/`:?` joins, task #853). Every other
    // content keeps the resolve path, and `tests/positional.rs` pins the
    // word-surface rows.
    if let Some(arm) = braced_arm(&content, quoted, join, &state, out, origin) {
        return arm;
    }
    state.resolve_var_name(&content, out)
}

// The thin entry `length.rs` already uses; the mask-aware scanner itself lives
// in `brace/scan.rs` (task #174) — the body keeps its nested regions whole, so
// a `}` behind a quote span, an escape pair, a `$( … )` span, a backtick span
// or a nested `${ … }` is data, and only the first remaining `}` closes.
pub(super) fn read_until_close(
    peek: &mut super::mask::Counting<'_>,
    mask: &[MaskBit],
    body_start: usize,
) -> Result<(ShortCStr, bool), Report<ResolveError>> {
    scan::scan_body(peek, mask, body_start)
}
