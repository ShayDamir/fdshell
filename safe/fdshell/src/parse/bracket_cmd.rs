// mutants: -C --lib -- -E 'test(/^parse::/) | test(/^tests::bracket::/)'

//! The `[[expr]]` conditional command: a keyword recognized on the raw
//! statement bytes, before tokenizing, exactly like `((expr))` (LESSONS.md
//! `#351`) — the tokenizer would split the body's `)`, `|` and `;`.

use crate::error::parse::{ParseError, ParsePosition};
use crate::parse::line::ParsedLine;
use error_stack::Report;
use sys::ScriptText;

/// `Some(TestCommand)` when `line` is a `[[expr]]` statement; a parse error
/// when it opens as one but its `]]` is not a separate word; `None` otherwise.
///
/// The opener gate is the **word** test, not the byte pair: `[[a]]` is the
/// command word `[[a]]` (measured: bash answers `command not found`), so only
/// `[[` followed by whitespace opens the region. The closer gets the same test
/// (`[[ a]]`, `[[ a == b]]` are the syntax errors bash reports), and the
/// statement's own tail decides the rest: `[[ a ]] | cat` reaches this arm with
/// the pipeline bytes attached and reports here, as `((` does.
pub(crate) fn detect(
    text: &ScriptText,
    line: &[u8],
) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let trimmed = line.trim_ascii();
    let opener = trimmed
        .strip_prefix(b"[[")
        .filter(|rest| rest.first().is_none_or(|b| b.is_ascii_whitespace()));
    let Some(rest) = opener else {
        return Ok(None);
    };
    closed(rest)?;
    // `lead + 2` is the body's offset in `line`; `rest.len() - 2` drops `]]`.
    let lead = line
        .iter()
        .take_while(|&&b| b.is_ascii_whitespace())
        .count();
    let body_text = text
        .subslice(lead + 2, rest.len() - 2)
        .ok_or(ParseError::Never)?;
    Ok(Some(ParsedLine::TestCommand(body_text)))
}

/// The `]]` closer must be a word of its own, exactly as the `[[` opener is:
/// `None`'s report is the only failure (the `.attach_opaque` needs this `Report`
/// form, STYLE 4.14).
fn closed(rest: &[u8]) -> Result<(), Report<ParseError>> {
    let malformed = || {
        Report::new(ParseError::MalformedTestCommand).attach_opaque(ParsePosition {
            pos: 0,
            input: Some(rest.to_vec()),
        })
    };
    let body = rest.strip_suffix(b"]]").ok_or_else(malformed)?;
    // A `]]` glued to the body (`[[ a]]`) is bash's syntax error, not a closer.
    if !body.ends_with(b" ") && !body.ends_with(b"\t") {
        return Err(malformed());
    }
    Ok(())
}
