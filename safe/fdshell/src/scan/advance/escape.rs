// mutants: -C --lib -- -E 'test(/^scan::/)'

//! The escape-pair rule of the shared byte scanner (task #765): `\X` is
//! consumed together, and the pair's effect on the word state is the escaped
//! byte's own.

use super::ScanState;
use crate::bytes::LINE_BREAK;

/// Consume the escape pair at `i` and answer the next position to scan.
///
/// A `\<newline>` pair is bash's **line continuation**: bash removed it before
/// tokenizing, so it is no more word content than a space is, and it leaves the
/// word state **unchanged**. At a word start the word stays unstarted — which
/// is what lets a `)` behind it close a subshell, a `{` open a group and a `#`
/// read as a comment — and mid-word the word stays alive (`d\<NL>one` is one
/// word, its fold the recognition table's).
///
/// Every other `\X` shields a real word byte from every byte-level rule, so the
/// word is active either way.
///
/// A trailing `\` at end of line clamps to `line.len()` so the caller's
/// end-of-line boundary still fires and flushes the word.
pub(super) fn advance_escape(state: &mut ScanState, line: &[u8], i: usize) -> usize {
    if line.get(i + 1) == Some(&LINE_BREAK) {
        // Word-neutral: the pair is not word content, so the word state is
        // whatever the byte before it left.
        return i + 2;
    }
    state.word_active = true;
    (i + 2).min(line.len())
}
