// mutants: -C --lib -- -E 'test(/^parse::/) | test(/^tests::bracket::/)'

use crate::error::parse::{ParseError, ParsePosition};
use crate::parse::keyword_close::{Detect, Tail, closer_end, suffix_end, tail};
use crate::parse::line::ParsedLine;
use error_stack::Report;
use sys::ScriptText;

/// `Some(TestCommand)` when `line` is a `[[expr]]` statement, `Some` of the
/// pipeline-first outcome when a bare `|` follows its `]]`, a parse error
/// when it opens as one but its `]]` is not a separate word or a non-pipe
/// tail follows; `None` otherwise.
///
/// The opener gate is the **word** test, not the byte pair: `[[a]]` is the
/// command word `[[a]]` (measured: bash answers `command not found`), so only
/// `[[` followed by whitespace opens the region. The closer gets the same
/// test (`[[ a]]`, `[[ a == b]]` are the syntax errors bash reports), found
/// by the shared [`closer_end`] walk (`keyword_close`, task #823): a pipe
/// tail hands the statement to the pipeline parser as its first stage, any
/// other tail reports here as before.
pub(crate) fn detect(text: &ScriptText, line: &[u8]) -> Result<Option<Detect>, Report<ParseError>> {
    let trimmed = line.trim_ascii();
    let Some(rest) = trimmed
        .strip_prefix(b"[[")
        .filter(|rest| rest.first().is_none_or(|b| b.is_ascii_whitespace()))
    else {
        return Ok(None);
    };
    let malformed = || {
        Report::new(ParseError::MalformedTestCommand).attach_opaque(ParsePosition {
            pos: 0,
            input: Some(rest.to_vec()),
        })
    };
    let lead = line
        .iter()
        .take_while(|&&b| b.is_ascii_whitespace())
        .count();
    // The `]]` closer must be a word of its own: the byte before it is
    // whitespace, exactly as the `[[` opener is (`[[ a]]` is bash's syntax
    // error, not a closer). The walk's end is just past the pair, so
    // `end - 2` is its first `]`; when the walk never returns (a `(` inside
    // a `${ … }` region, `keyword_close::suffix_end`), the trailing-pair
    // shape owns the statement instead.
    let end = closer_end(line, lead)
        .filter(|&end| is_closer(line, end))
        .or_else(|| suffix_end(line, b"]]").filter(|&end| is_closer(line, end)));
    let Some(end) = end else {
        return Err(malformed());
    };
    let body_text = text
        .subslice(lead + 2, end.saturating_sub(lead + 4))
        .ok_or(ParseError::Never)?;
    Ok(Some(match tail(line, end) {
        Tail::Plain => Detect::Plain(ParsedLine::TestCommand(body_text)),
        Tail::Pipeline => Detect::PipelineFirst {
            parsed: ParsedLine::TestCommand(body_text),
            tail_start: end,
        },
        Tail::Malformed => return Err(malformed()),
    }))
}

/// `end` is just past a `]]` that is a word of its own: the pair sits at
/// `end - 2..end` and the byte before it is whitespace.
fn is_closer(line: &[u8], end: usize) -> bool {
    line.get(end - 2..end) == Some(b"]]" as &[u8])
        && matches!(line.get(end - 3), Some(b' ') | Some(b'\t'))
}
