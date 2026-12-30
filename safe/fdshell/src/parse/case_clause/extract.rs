// mutants: --include-test fdshell --include-test case

use super::Token;
use super::stray;
use super::terminator;
use crate::error::parse::{CaseError, ParseError, report_case_arm_close_paren};
use crate::keywords::Closer;
use crate::parse::part_text::part_text;
use crate::parse::semi::{HeredocStructure, List, amp_semi, trim_body, walk_until};
use error_stack::{Report, ResultExt, bail};
use sys::ScriptText;

/// Extract one clause body starting at `body_start`, up to the clause terminator
/// ([`terminator`]: `;;`, `;&` or `;;&`) or `esac_idx`. Returns the body text, the
/// terminator found there, and the position to resume clause scanning from.
///
/// The text is the slice's verbatim span with the heredoc body regions its own
/// `<<` operators claim attached (`part_text`): in a single-line `case` those
/// regions sit past `esac`, in a multi-line clause they are inside the span,
/// where `part_text`'s extension mode returns the slice's verbatim span
/// unchanged.
///
/// Every arm of the window goes through `span_word`, and the pair's **head** must
/// also be a real `;` byte — [`terminator::kind_at`], whose `;&`/`;;&` arms are
/// **glued-only** ([`Token::glued`]), so a quoted `";"` pair is body data and ends
/// no clause (task #336; the glue test `h.2 == t.1` is the pair's own rule, #355). The search accepts a window only **at the arm's
/// own level** ([`walk_until`], task #418): the region is walked with the `case`
/// block's seed and the `case` word-list rule — the shared state machine of
/// LESSONS "One clause rule, three scorers" — so a `;;` written inside a nested
/// `case`/`for`/`while`/`if`/`{ …; }` belongs to that block and ends *its* arm,
/// and the arm the walk stops at is the outer one (`case a in a) case b in b)
/// echo y;; esac;; esac` is bash rc 0, and the arm it takes is the whole nested
/// clause — pins `a_nested_block_in_an_arm_keeps_its_semi_semi` here and
/// `the_window_search_skips_a_nested_block_s_own_window`). Definers, array
/// literals, `((` and subshell parens open no pairing entry, so their `;;`s stay
/// the arm's own.
///
/// The arm region (up to the `;;` window that ends it) is also where a missing
/// clause separator shows up: [`stray`] decides the shape, and this site owns
/// the verdict (task #300). The verdict splits in two: the clause pattern paren
/// keeps `CaseMissingSemiSemi`, and a paren the arm's command list cannot take
/// (task #419) rides to the new variant **with** its `ParsePosition` — the
/// mechanism `report_unbalanced_quote` uses, since the walk holds the span.
/// The resume index past the terminator at `end`: past the terminator's
/// tokens ([`terminator::tokens`]), except that a `&` **glued to a pattern
/// word** (`&if)`) is the terminator's tail *and* the next clause's first
/// pattern word, so the resume lands on that token and the pattern walk
/// takes the `&` off ([`Token::take_amp_prefix`]) — past it would leave
/// the walk at the `)` with no pattern word left.
fn resume(end: usize, kind: terminator::Terminator, tokens: &[Token]) -> usize {
    let amp_word = tokens
        .get(end + terminator::tokens(kind) - 1)
        .is_some_and(|tok| {
            tok.word.as_bytes().is_ok_and(|w| {
                w.len() > 1 && w.first() == Some(&b'&') && !crate::mask::quoted_at(&tok.mask, 0)
            })
        });
    end + terminator::tokens(kind) - usize::from(amp_word)
}

pub(crate) fn body(
    tokens: &[Token],
    text: &ScriptText,
    body_start: usize,
    esac_idx: usize,
    structure: &HeredocStructure,
) -> Result<(ScriptText, terminator::Terminator, usize), Report<ParseError>> {
    let line = text.as_bytes().change_context(ParseError::Never)?;
    let body_slice = tokens.get(body_start..esac_idx).unwrap_or(&[]);
    let end = walk_until(
        body_slice,
        line,
        Some(Closer::Esac),
        List::Case,
        0,
        &|i, depth, seed, _| depth == seed && terminator::kind_at(body_slice, line, i).is_some(),
        structure,
        body_start,
    )
    .map(|i| body_start + i);
    // The bound is the window's index **in the region**, so the next clause's
    // own pattern parens (`a) echo hi;; b) ;; esac`) are never in scope. The
    // seed is the `((` production word the pattern walk consumed, one closer
    // spent (task #419, [`stray::arith_seed`]).
    match stray::verdict(
        body_slice,
        end.map(|e| e - body_start),
        line,
        stray::arith_seed(tokens, body_start),
    ) {
        Some((stray::Stray::ClausePattern, _)) => {
            bail!(ParseError::Case(CaseError::MissingSemiSemi))
        }
        Some((stray::Stray::CloseParen, pos)) => {
            return Err(report_case_arm_close_paren(line, pos));
        }
        None => {}
    }
    match end {
        Some(end) => {
            // The window's own kind ([`terminator`]) decides the resume step, and
            // the body ends where the terminator starts. A `;` glued behind a
            // plain `&` is the statement terminator, not the `;;` clause separator
            // (task #355): keep the pair's head in the body so the arm's own scan
            // reports the `& ;` split (bash rc 2); a glued `;;` pair is the
            // separator itself, and the resume stays past the pair — the leftover
            // tail of a non-glued pair is absorbed by `parse_clauses`' leading-`;`
            // skip.
            // `walk_until` only returns an index its predicate accepted, so
            // the terminator kind is present by construction.
            let Some(kind) = terminator::kind_at(body_slice, line, end - body_start) else {
                bail!(ParseError::Never);
            };
            let head_glued = tokens
                .get(end)
                .zip(tokens.get(end + 1))
                .is_some_and(|(h, t)| h.glued(t));
            let keep = usize::from(!head_glued && amp_semi(body_slice, line, end - body_start));
            let b = part_text(
                text,
                trim_body(tokens.get(body_start..end + keep).unwrap_or(&[]), line),
                structure,
            )?;
            Ok((b, kind, resume(end, kind, tokens)))
        }
        None => {
            let b = part_text(
                text,
                trim_body(tokens.get(body_start..esac_idx).unwrap_or(&[]), line),
                structure,
            )?;
            Ok((b, terminator::Terminator::Stop, esac_idx))
        }
    }
}
