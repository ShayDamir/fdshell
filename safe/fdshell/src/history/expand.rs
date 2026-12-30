// mutants: --include-test fdshell --include-test history

//! The expansion entry: every physical line of one logical input, assembled from the parts the
//! scanner gives — the bytes between designators copied verbatim, each designator replaced by
//! the entry it names, and the `^old^new` line form handed to [`quick`]. Measured against bash
//! 5.3.9 on this host (2026-11-30).
//!
//! A heredoc **body** line is inert: bash read `cat <<EOF !FOUNDSTART` / `body !FOUNDSTART
//! line` / `EOF` and printed the expanded **command line**, left the body line exactly as typed,
//! and stored the input that way — command line expanded, body verbatim. A here-string word is
//! not a body line and does expand (`echo A!FOUNDSTART <<< z` ran expanded, measured).
//!
//! Bash prints each line it changed, on **stderr**, as it reads it — a line it did not change is
//! not printed at all, and the print comes before the prompt's `PS0` (measured order, and
//! fdshell keeps it). fdshell reads a whole construct first, so a multi-line input prints its
//! changed lines together after the read: the README's divergence, invisible for single-line
//! inputs. What was stored is the **expanded** text (measured in the history file), so a later
//! `!!` recalls the line as it ran.

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};
use sys::ShortCStr;

pub(crate) mod designate;
pub(crate) mod event;
mod lines;
pub(crate) mod modifiers;
pub(crate) mod quick;
pub(crate) mod scan;
pub(crate) mod words;

use crate::error::cmd::CmdError;
use crate::scan::heredoc::body_regions;

/// The bytes a failure message names, as typed (both failure messages quote what was typed).
pub(crate) fn as_typed(bytes: &[u8]) -> Result<ShortCStr, Report<CmdError>> {
    ShortCStr::from_slice(bytes).change_context(CmdError::Never)
}

/// Expand one logical input. `Ok(None)` means nothing expanded — the caller keeps its input and
/// prints nothing; the answer is `Some` only when `printed` is non-empty, which is the change
/// signal (bash prints exactly the lines it changed). `Err` is a designator that found nothing:
/// the report names it, and the caller runs nothing — no record, no counter move, `$?` unmoved.
pub(crate) fn expand(
    input: &[u8],
    list: &[ShortCStr],
    printed: &mut Vec<u8>,
) -> Result<Option<ShortCStr>, Report<CmdError>> {
    let regions = body_regions(input);
    let mut joined = Vec::new();
    for (n, range) in lines::physical_lines(input).into_iter().enumerate() {
        if n > 0 {
            joined.push(b'\n');
        }
        let text = input
            .get(range.clone())
            .ok_or(Report::new(CmdError::Never))?;
        if lines::in_region(&regions, range.start) {
            joined.extend_from_slice(text);
        } else {
            expand_line(text, list, printed, &mut joined)?;
        }
    }
    if printed.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        ShortCStr::from_vec(joined).change_context(CmdError::Never)?,
    ))
}

/// One physical line, appended to `joined`: the verbatim copy when it holds no designator, the
/// assembly when it does, the form's answer when the line opens with `^`. A line that changed is
/// appended to `printed`, newline-terminated — nothing is appended for a line that did not
/// (measured).
fn expand_line(
    line: &[u8],
    list: &[ShortCStr],
    printed: &mut Vec<u8>,
    joined: &mut Vec<u8>,
) -> Result<(), Report<CmdError>> {
    if let Some((old, new)) = quick::form(line) {
        let start = joined.len();
        quick::resolve(old, new, line, list, joined)?;
        printed_line(
            joined.get(start..).ok_or(Report::new(CmdError::Never))?,
            printed,
        );
        return Ok(());
    }
    let found = scan::designators(line);
    if found.is_empty() {
        joined.extend_from_slice(line);
        return Ok(());
    }
    let start = joined.len();
    let mut at = 0;
    for found_here in &found {
        joined.extend_from_slice(
            line.get(at..found_here.span.start)
                .ok_or(Report::new(CmdError::Never))?,
        );
        joined.extend_from_slice(&designate::resolve(found_here, line, list)?);
        at = found_here.span.end;
    }
    joined.extend_from_slice(line.get(at..).ok_or(Report::new(CmdError::Never))?);
    printed_line(
        joined.get(start..).ok_or(Report::new(CmdError::Never))?,
        printed,
    );
    Ok(())
}

/// The print of one changed line, as bash shows it: the expanded text, its own line, on the
/// print stream the caller owns.
fn printed_line(line: &[u8], printed: &mut Vec<u8>) {
    printed.extend_from_slice(line);
    printed.push(b'\n');
}

#[cfg(test)]
mod tests;
