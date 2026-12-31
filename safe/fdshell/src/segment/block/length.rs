// mutants: --include-test fdshell --include-test loops --include-test case --include-test heredoc

//! The opening-keyword length, shared by the run-start block scan
//! ([`super::keyword::keyword_block`]'s scan seed) and the mid-run cond-part skip
//! ([`super::midrun::skip`]'s span start), so the two spans of the same keyword
//! are seeded at the same byte.

use crate::bytes::word_break;
use crate::keywords::{Closer, Keyword, Place, keyword_kind};

/// The length of the block-opening keyword at the start of `word`:
/// `case`/`wait` (4), `if` (2), `for` (3), `select` (6), `while`/`until` (5),
/// when the keyword ends at a word boundary — the one word-break set
/// ([`crate::bytes::word_break`]) that `keywords::keyword_delta` scores with,
/// so the measured length and the scored keyword cannot drift (task #396).
///
/// `None` for every other word: the group brace (the `{ …; }` group is owned by
/// `segment/group.rs`, whose opener rule the scanner tests first), a closing
/// keyword, a quoted keyword word, and a keyword prefix like `whileish` — the
/// word behind a `time [-p]` prefix run is scored on the stripped text, the
/// same rule [`crate::keywords::keyword_delta`] applies.
///
/// The `case`/`wait` arm keeps the shared `4` behind a `||` (two arms with the
/// same body trip `clippy::if_same_then_else`, and a production `#[allow]` is
/// forbidden). The `||`→`&&` mutant is **not** an accepted equivalent here: it
/// answers `None` for every opener, and
/// `segment/block/midrun/tests.rs::opener_len_agrees_with_the_scored_keyword`
/// asserts each opener word's exact length, so it fails the suite (measured,
/// task #455).
pub(super) fn opener_len(word: &[u8]) -> Option<usize> {
    let len = if word.starts_with(b"case") || word.starts_with(b"wait") {
        4
    } else if word.starts_with(b"if") {
        2
    } else if word.starts_with(b"for") {
        3
    } else if word.starts_with(b"select") {
        6
    } else if word.starts_with(b"while") || word.starts_with(b"until") {
        5
    } else {
        return None;
    };
    word.get(len).is_none_or(|&b| word_break(b)).then_some(len)
}

/// The length of the `for` keyword: `for` is one of the openers that own a
/// **word list** the span scan must read as words (task #306), so a caller
/// that has measured [`opener_len`] picks the scan's seed place from the
/// length it already has — no second keyword table, and no literal for
/// `cargo mutants` to move (`FOR_LEN` is derived from the keyword's own
/// bytes).
pub(super) const FOR_LEN: usize = b"for".len();

/// The length of the `select` keyword, the other word-list owner.
pub(super) const SELECT_LEN: usize = b"select".len();

/// The [`Place`] a block span scan starts its **first run** in: the place the
/// opener's own `after` transition would give the word behind it (tasks #306,
/// #310), which is where the scan's first word sits.
///
/// A `for`/`select` opener owns a word list, whose closer-shaped words must
/// not end the span (`for i in done; do …` iterates over the word `done`),
/// so its run is seeded [`Place::Words`]. A `case` opener owns a **match word** — the word
/// between `case` and `in` — which bash reads as a word too (no reserved word is
/// recognized there), and at [`Place::Data`] nothing scores, so
/// `case esac in x) echo p;; esac` matches `esac` and reaches its real closer;
/// the `in` behind it is place-ungated, so the pattern list is unaffected. The
/// caller tells `case` from `wait` (both `4`) by the closer it already computed:
/// `Esac` is `case`'s alone in the one recognition table, and the event-`wait`
/// block keeps the command seed — its first run is an arm pattern, not a match
/// word. Every other opener starts at a command position, exactly as the scan
/// did before: the closer-shaped word of an `if`/`while`/`until` **condition**
/// is an argument, never a list word.
pub(super) fn list_seed(closer: Closer, kw_len: usize) -> Place {
    if kw_len == FOR_LEN || kw_len == SELECT_LEN {
        Place::Words
    } else if closer == Closer::Esac {
        Place::Data
    } else {
        Place::Command
    }
}

/// The [`Closer`] a block span scan is seeded with for the opener word
/// `keyword` (task #309): the opener's own kind, read from the one recognition
/// table [`keyword_kind`] — glued forms included, both granularities share the
/// one boundary rule (task #396) — so a `while` span pairs with `done` and an
/// `if` span with `fi` and neither closes at a closer of the other kind. For a
/// word the scorer answers *no keyword* — the arithmetic `for` whose region has
/// a group opener behind it (task #394) — the closer follows the opener
/// [`opener_len`] measured: `case` → `esac`, `if` → `fi`,
/// `for`/`while`/`until`/`wait` → `done`.
pub(super) fn opener_closer(keyword: &[u8], line: &[u8], word_end: usize) -> Closer {
    if let Some(Keyword::Opens(closer)) = keyword_kind(keyword, line, word_end) {
        return closer;
    }
    if keyword.starts_with(b"case") {
        Closer::Esac
    } else if keyword.starts_with(b"if") {
        Closer::Fi
    } else {
        Closer::Done
    }
}
