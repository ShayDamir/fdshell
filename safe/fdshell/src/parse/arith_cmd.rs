// mutants: -C --lib -C --test -C arith -- -E 'test(/^parse::/) | binary(arith)'

use crate::error::parse::{ParseError, ParsePosition};
use crate::parse::keyword_close::{Detect, Tail, closer_end, suffix_end, tail};
use crate::parse::line::ParsedLine;
use error_stack::Report;
use sys::ScriptText;

/// `Some(ArithCommand)` when `line` is a `((expr))` statement, `Some` of
/// the pipeline-first outcome when a bare `|` follows its `))`, a parse
/// error when it starts with `((` but is not closed by `))` or a non-pipe
/// tail follows; `None` otherwise.
///
/// The closer is found by the shared [`closer_end`] walk (`keyword_close`,
/// task #823): the depth returns after the closing pair's first `)`, so
/// this arm checks the second `)` at the return index and the tail starts
/// one byte past it. A pipe tail hands the statement to the pipeline
/// parser as its first stage; any other tail reports here as before.
pub(crate) fn detect(text: &ScriptText, line: &[u8]) -> Result<Option<Detect>, Report<ParseError>> {
    let trimmed = line.trim_ascii();
    if !trimmed.starts_with(b"((") {
        return Ok(None);
    }
    // `.attach_opaque` needs the explicit `Report::new` form (STYLE 4.14).
    let malformed = || {
        Report::new(ParseError::MalformedArithCommand).attach_opaque(ParsePosition {
            pos: 0,
            input: Some(line.to_vec()),
        })
    };
    let lead = line
        .iter()
        .take_while(|&&b| b.is_ascii_whitespace())
        .count();
    // The walk's end is after the pair's first `)`: the second `)` sits at
    // the return index. When the walk never returns (a `(` inside a
    // `${ … }` region, `keyword_close::suffix_end`), the trailing-pair
    // shape owns the statement instead. Either way `end` is just past the
    // pair here.
    let end = closer_end(line, lead)
        .filter(|&end| line.get(end - 1) == Some(&b')') && line.get(end) == Some(&b')'))
        .map(|end| end + 1)
        .or_else(|| suffix_end(line, b"))"));
    let Some(end) = end else {
        return Err(malformed());
    };
    let body_text = text
        .subslice(lead + 2, end.saturating_sub(lead + 4))
        .ok_or(ParseError::Never)?;
    Ok(Some(match tail(line, end) {
        Tail::Plain => Detect::Plain(ParsedLine::ArithCommand(body_text)),
        Tail::Pipeline => Detect::PipelineFirst {
            parsed: ParsedLine::ArithCommand(body_text),
            tail_start: end,
        },
        Tail::Malformed => return Err(malformed()),
    }))
}
