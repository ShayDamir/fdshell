// mutants: --test-lib

use super::super::Token;
use super::super::function_block;
use super::super::line::ParsedLine;
use crate::error::parse::ParseError;
use builtins::error::Suggestion;
use error_stack::{Report, ResultExt};
use sys::ScriptText;

/// The definer gate of [`super::dispatch_keyword`]: a `name() { … }` opener,
/// its name and brace reports. Returns `Ok(None)` when no definer production
/// matches, so the block-keyword arms follow unchanged.
pub(super) fn check_definer(
    raw: &[Token],
    text: &ScriptText,
) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let line = text.as_bytes().change_context(ParseError::Never)?;
    if function_block::is_function_def(raw, line) {
        // A name slot carrying an expansion is bash's `` `a$b': not a valid
        // identifier `` at parse time (task #166): the byte scan claims the word,
        // the definer rule refuses it, and nothing runs.
        if let Some(word) = function_block::invalid_name(raw, line) {
            let report = Report::new(ParseError::DefinerNameNotAnIdentifier { word });
            return Err(report.attach_opaque(Suggestion(
                "spell the definer name without a `$`, e.g. f() { … }",
            )));
        }
        // POSIX #2.9 puts the `{` right behind the definer words, so a
        // redirection written in between is bash's syntax error at rc 2 and a
        // report here (task #433). The gate runs **before** the builder, so on
        // `f() <<E { }` the prefix message wins over the empty body's; both rows
        // are pinned, and a plain word in the prefix keeps the documented
        // leniency (task #247).
        if let Some(word) = function_block::redirect_before_the_brace(raw, line)? {
            let report =
                Report::new(ParseError::FunctionRedirectBeforeBrace { word: word.clone() });
            return Err(report.attach_opaque(Suggestion(
                "write the `{` right after the definer; a redirection belongs after the closing brace",
            )));
        }
        return Ok(Some(ParsedLine::Function(
            function_block::tokens_to_function(raw, text)?,
        )));
    }
    // A word the definer production matches but whose name slot carries a
    // `$( … )` region is bash's `` `x': not a valid identifier `` at parse time
    // (task #368), so fdshell reports it here instead of running the words.
    if let Some(word) = function_block::definer_with_region(raw, line) {
        let report = Report::new(ParseError::FunctionNameWithSubstitution { word: word.clone() });
        return Err(report.attach_opaque(Suggestion(
            "spell the definer without a substitution, e.g. f() { … }",
        )));
    }
    Ok(None)
}
