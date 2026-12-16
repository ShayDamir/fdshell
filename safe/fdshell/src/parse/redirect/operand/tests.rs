//! The operand-offset table of `operand_offset` (task #324). The offset is the
//! byte index at which a redirect's **operand** starts in the token's **raw
//! span** — an arm's token-text answer decoded through `span_map` — and the
//! agreement pin compares it with the operand the parsers derive for the same
//! spelling: two owners of one rule, one pin (LESSONS: a byte-level and a
//! token-level rule must call ONE predicate).

#![allow(clippy::unwrap_used)]
use super::operand_offset;
use crate::parse::Token;
use crate::parse::bg_redirect::parse_bg_redirect;
use crate::parse::redirect::parse_redirect;
use crate::parse::token::tokenize_statement;
use crate::redirect::RedirectSource;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

fn tokens_of(line: &str) -> Vec<Token> {
    tokenize_statement(line.as_bytes()).unwrap()
}

/// Token `i`'s operand region, sliced out of the token's **raw span** exactly
/// as `brace_expand::rebuild` hands it to the guard; `None` = no operand. The
/// raw span is the text with quotes, which is what bash names in
/// `ambiguous redirect` and what `expand_word` needs to see a quoted `{`.
fn region(line: &str, i: usize) -> Option<String> {
    let tokens = tokens_of(line);
    let off = operand_offset(&tokens, i)?;
    let Token { start, end, .. } = tokens.get(i).unwrap();
    let bytes = line
        .as_bytes()
        .get(*start..*end)
        .unwrap()
        .get(off..)
        .unwrap();
    Some(String::from_utf8(bytes.to_vec()).unwrap())
}

/// The operand text the parser derives for the redirect word at token `op`:
/// the path word, the `%var` name with its `%`, the dup number, the close `-`.
/// A bare operator's operand is the **next** token, so its text is the operand
/// token's whole text.
fn parsed_operand(tokens: &[Token], op: usize) -> Option<String> {
    let source = match parse_redirect(tokens, op).unwrap() {
        Some((def, _n)) => def.source,
        None => {
            let (bg, _n) = parse_bg_redirect(tokens, op).unwrap()?;
            bg.redirects.first().map(|d| d.source.clone())?
        }
    };
    let bytes: Vec<u8> = match source {
        RedirectSource::Path { path, .. } => path.as_bytes().unwrap().to_vec(),
        RedirectSource::Var(name) => [b"%".as_slice(), name.as_bytes().unwrap()].concat(),
        RedirectSource::Dup(n) => format!("{n}").into_bytes(),
        RedirectSource::DupWord { word, .. } => word.as_bytes().unwrap().to_vec(),
        RedirectSource::Close => b"-".to_vec(),
        _ => return None,
    };
    Some(String::from_utf8(bytes).unwrap())
}

/// Every operand spelling and the offset its operand starts at: the attached
/// path arms (with each operator and an io-number prefix), the `%var` arms, the
/// dup arms (including the no-io-number file word the dup arm hands to the path
/// arm, task #461 — the raw span keeps the word's quotes), the `&>` family, and
/// the bare forms, whose offset is 0 of the **next** token. The last rows are the
/// quote shapes, every one measured
/// through the real tokenizer: the arms answer in token text and `span_map`
/// decodes that answer into the raw span — one mask region per stripped
/// non-empty pair, one `spans` anchor per stripped empty pair — so a **quoted**
/// io-number prefix no longer escapes the rule (task #458): `cat "2">{a,b}` and
/// `cat '2'>{a,b}` see the brace and yield **two** words. Delimiters at or
/// after the offset stay inside the region, so the map is the identity there
/// (`>{a,b}"c"`, `>'a'b{c,d}`, `>'{a,b}'` keep their pins); the boundary
/// conventions — a region end strictly before the offset, an empty-pair anchor
/// at or before it, and offset 0 never moving — are pinned on both sides.
/// `tests/redirect.rs::brace_expanded_redirect_operand_parity_rows` pins the
/// end-to-end shape against bash 5.3.9. A quoted here-doc/here-string word
/// stays the parser's operandless arm.
#[test]
fn operand_offset_is_the_operand_region_of_the_token() {
    for (line, i, want) in [
        ("cat >f", 1, Some("f")),
        ("cat >>f", 1, Some("f")),
        ("cat <>f", 1, Some("f")),
        ("cat >|f", 1, Some("f")),
        ("cat 0<f", 1, Some("f")),
        ("cat 2>f", 1, Some("f")),
        ("cat >x{a,b}", 1, Some("x{a,b}")),
        ("cat >{a,b}x", 1, Some("{a,b}x")),
        ("cat >'{a,b}'", 1, Some("'{a,b}'")),
        ("cat >/dev/fd/3", 1, Some("/dev/fd/3")),
        ("cat >%v", 1, Some("%v")),
        ("cat <&3", 1, Some("3")),
        ("cat >&1", 1, Some("1")),
        ("cat 2>&1", 1, Some("1")),
        ("cat >&-", 1, Some("-")),
        ("cat >&%v", 1, Some("%v")),
        ("cat >&x", 1, Some("x")),
        ("cat >&\"x\"", 1, Some("\"x\"")),
        ("cat >&$n", 1, Some("$n")),
        ("cat <&{3,4}", 1, Some("{3,4}")),
        ("cat <&{3,4}x", 1, Some("{3,4}x")),
        ("echo x &>f", 2, Some("f")),
        ("echo x &>>f", 2, Some("f")),
        ("echo x &>{a,b}", 2, Some("{a,b}")),
        ("echo x &>%v", 2, Some("%v")),
        ("cat > f", 2, Some("f")),
        ("cat >> f", 2, Some("f")),
        ("cat <> f", 2, Some("f")),
        ("cat >| f", 2, Some("f")),
        ("cat 2> f", 2, Some("f")),
        ("cat >& f", 2, Some("f")),
        ("cat <& f", 2, Some("f")),
        ("cat 2>& f", 2, Some("f")),
        ("cat < f", 2, Some("f")),
        ("echo x &> f", 3, Some("f")),
        ("echo x &>> f", 3, Some("f")),
        ("cat > >{a,b}", 2, Some("{a,b}")),
        ("cat >'a'b{c,d}", 1, Some("'a'b{c,d}")),
        ("cat \"2\">{a,b}", 1, Some("{a,b}")),
        ("cat '2'>{a,b}", 1, Some("{a,b}")),
        ("cat \"2\"\"\"\"3\">{a,b}", 1, Some("{a,b}")),
        ("cat 2>\"\"{a,b}", 1, Some("{a,b}")),
        ("cat >a\"\"{b,c}", 1, Some("a\"\"{b,c}")),
        ("cat > \"\"{a,b}", 2, Some("\"\"{a,b}")),
        ("cat 2>&'{a,b}'", 1, Some("'{a,b}'")),
        ("cat 2>x{a,b}", 1, Some("x{a,b}")),
        ("cat 2>'&'{a,b}", 1, Some("'&'{a,b}")),
        ("cat 2>'q'{a,b}", 1, Some("'q'{a,b}")),
        ("cat 2\">\" {a,b}", 2, None),
        ("echo x &>x{a,b}", 2, Some("x{a,b}")),
        // A quoted operand whose first byte is an operator-continuation byte:
        // the `redirect_op` quote gate decides the arm, so the mask slice from
        // the operand's first byte is load-bearing. The unquoted neighbours pin
        // the other side of the gate (rules 3/8).
        ("cat >\">x\"", 1, Some("\">x\"")),
        ("cat >\"|x\"", 1, Some("\"|x\"")),
        ("cat <\">x\"", 1, Some("\">x\"")),
        ("cat >>x", 1, Some("x")),
        ("cat >x", 1, Some("x")),
        ("cat <>x", 1, Some("x")),
    ] {
        assert_eq!(region(line, i).as_deref(), want, "{line:?} token {i}");
    }
}

/// The agreement pin: the region from `operand_offset` **is** the operand the
/// parser derives for the same word, byte for byte. The `/dev/fd/N` arm is
/// excluded: its path word is mapped to a `Dup(n)` number, so the word is not
/// recoverable from the def (it is pinned in the table above).
#[test]
fn the_operand_slice_is_the_operand_the_parser_derives() {
    for (line, op, operand) in [
        ("cat >f", 1, 1),
        ("cat >>f", 1, 1),
        ("cat <>f", 1, 1),
        ("cat >|f", 1, 1),
        ("cat 2>f", 1, 1),
        ("cat >%v", 1, 1),
        ("cat <&3", 1, 1),
        ("cat 2>&1", 1, 1),
        ("cat >&-", 1, 1),
        ("cat >&%v", 1, 1),
        ("cat >&x", 1, 1),
        ("echo x &>f", 2, 2),
        ("echo x &>>f", 2, 2),
        ("echo x &>%v", 2, 2),
        ("cat > f", 1, 2),
        ("cat >> f", 1, 2),
        ("cat <> f", 1, 2),
        ("cat >| f", 1, 2),
        ("cat 2> f", 1, 2),
        // The `&`-operator family joins the bare vocabulary (task #370): the
        // spaced operand is the next token, so its offset is 0 of *that* token.
        ("cat >& f", 1, 2),
        ("cat <& f", 1, 2),
        ("cat 2>& $(echo 1)", 1, 2),
        // The gate shapes of the main table's quoted rows, mirrored here so the
        // two owners agree on each spelling's operand.
        ("cat >>x", 1, 1),
        ("cat >x", 1, 1),
        ("cat <>x", 1, 1),
        ("cat < f", 1, 2),
        ("echo x &> f", 2, 3),
        ("echo x &>> f", 2, 3),
    ] {
        let tokens = tokens_of(line);
        let want = parsed_operand(&tokens, op).unwrap_or_else(|| panic!("{line:?} redirects"));
        assert_eq!(
            region(line, operand).as_deref(),
            Some(want.as_str()),
            "{line:?}"
        );
    }
}

/// The arms with no operand of their own: the pidvar forms, the **bare** `&>` /
/// `&>>` operator token (its operand is the next token, never itself), a word
/// that is not a redirect at all (glued operator, non-digit prefix, quoted
/// operator byte), the here-doc/here-string words, an operator with nothing
/// after it, and a word after a `;` separator — a statement's token list ends
/// at the separator, so a bare operator at a segment end never pairs with the
/// next word.
#[test]
fn an_operandless_word_has_no_operand_offset() {
    for (line, i) in [
        ("echo x &>&p", 2),
        ("echo x &>|&p", 2),
        // A pidvar word followed by a word: the pidvar word claims no operand of
        // its own, so the word after it (read here) answers `None` too.
        ("echo x &>&p y", 3),
        ("echo x &>|&p y", 3),
        ("echo x &> f", 2),
        ("echo x &>> f", 2),
        ("echo x \"&>\"{a,b}", 2),
        ("echo x '&>>'{a,b}", 2),
        ("echo x>{a,b}", 1),
        ("exec {a,b}>f", 1),
        ("cat 2'>'f", 1),
        ("cat <<{a,b}", 1),
        ("cat <<< {a,b}", 2),
        ("cat >", 1),
        ("cat >>", 1),
        ("echo x > ; echo {a,b}", 5),
        ("echo {a,b}", 1),
        // The procsub pair is word data, not a redirect (task #687's bare-arm
        // gate): the pair's `operand_offset` is `None`, the honest answer for a
        // word that is not a redirect at all.
        ("echo x >(cat)", 2),
        ("echo x <(cat)", 2),
    ] {
        assert_eq!(region(line, i), None, "{line:?} token {i}");
    }
}
