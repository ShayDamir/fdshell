//! The group-opener count of [`super::verdict`]: how many groups a word
//! opens inside a `case` arm, counted over the word's bytes with its
//! quote mask.

use crate::mask::{MaskBit, quoted_at};

/// How many groups this word opens **inside the arm**, counted over the word's
/// bytes with its quote mask, so the test sees a paren anywhere in the word and
/// ignores a paren that is word text. Only asked in command position
/// ([`opens_groups_at`] — the place gate):
///
/// - a definer's parameter list ends with the paren (`f(`, whose `)` ends `f()`
///   and whose body is the arm's command), a subshell word opens one (`(cat`,
///   `(echo`, a bare `(`: `a) (cat) ;; esac`, `a) g() ( : ) ;; esac`,
///   `a) echo hi | (cat) ;; esac` are bash rc 0);
/// - an **array-literal assignment** carries the paren mid-word: the tokenizer's
///   word is `m=(1` (mask: every byte unquoted) and the array's `)` is a token of
///   its own, so a test on the word's two edges misses the group and the array's
///   `)` reads as the next clause's pattern paren. `case x in a) m=(1) ;; esac`,
///   `a) x=(1) y=2 ;;`, `a) echo hi; x=(1) ;;`, `a) arr=("$@") ;;`,
///   `a) arr=("a") ;;`, `a) m=() ;;` are bash rc 0, and so are the array
///   literals an arm's `if`/`while`/`{ …; }` bodies write behind a `;`;
/// - `(` **quoted** is word text: `echo "x(" b) ;;` opens nothing, and the
///   `)` written behind them is the arm's stray paren (task #419, bash rc 2);
///   a quoted `(` at the arm's own start opens nothing either, so the `)`
///   written behind that word is the pattern paren (`a) "(x") ;;` is bash rc 2);
/// - an **escape pair** `\X` is one literal word byte — the token's mask marks
///   both bytes `Unquoted`, so the backslash is the only marker — and its second
///   byte never opens a group: `a) echo x\() b) ;; esac` is bash rc 2, and the
///   `x\(` word must not absorb the clause paren that follows it. Only an
///   **unquoted** backslash consumes the byte after it: in `"\\"(x)` the `(`
///   behind the quoted pair opens its group;
/// - `((` is **not** a group opener, wherever it sits — the arithmetic region's
///   own rule owns those parens, and counting them would blind the scan to the
///   clause paren that follows (`a) ((1)); b) ;; esac` is bash rc 2).
///   `<`/`>` are never operator tokens on their own
///   (`parse/token/step.rs`). A `(` at a **word start** is the operator token
///   since task #750, so its own token's word is `(` and this counter's `b'('`
///   arm reads it; a `(` glued inside a word stays a word byte here.
pub(super) fn opens_groups(b: &[u8], mask: &[MaskBit]) -> usize {
    let mut opened = 0usize;
    let mut i = 0;
    while let Some(&byte) = b.get(i) {
        match byte {
            // An escape pair is one literal word byte: skip the escaped byte too.
            b'\\' if !quoted_at(mask, i) => i += 2,
            // A quoted paren is word text.
            b'(' if quoted_at(mask, i) => i += 1,
            // `((` is the arithmetic region's own pair: that rule owns the parens.
            b'(' if b.get(i + 1) == Some(&b'(') => i += 2,
            b'(' => {
                opened += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    opened
}
