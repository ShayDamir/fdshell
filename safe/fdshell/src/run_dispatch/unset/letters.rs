// mutants: --include-test fdshell --include-test declare --include-test unset --include-test last_arg

//! The letters' meaning and the status the statement leaves (task #732 split, to
//! keep [`super`] under the 90-LoC cap).

use crate::error::cmd::CmdError;
use crate::optparse::{self, Outcome};
use crate::parse::UnsetTarget;
use crate::parse::detect_keyword::unset::SPEC;
use crate::state::ShellState;
use crate::state::functions::UnsetNamespace;
use error_stack::Report;

use super::unset_one;

/// bash's conflict line, which is not the shared grammar's (it renders only the
/// invalid-option pair), so the literal lives here.
const CONFLICT: &[u8] = b"unset: cannot simultaneously unset a function and a variable\n";

/// The letters' meaning, and the status the statement leaves: a rejected letter
/// and the `-f`+`-v` conflict each report and remove nothing, and an accepted
/// scan reaches the namespace its letters select.
pub(super) fn apply(
    options: &Outcome,
    targets: &[UnsetTarget],
    state: &mut ShellState,
) -> Result<i32, Report<CmdError>> {
    match options {
        Outcome::Rejected { letter } => {
            sys::ERR
                .write_all(&optparse::rejected_message(&SPEC, *letter))
                .ok();
            Ok(2)
        }
        Outcome::Help => {
            if let Some(message) = optparse::help_message(&SPEC) {
                crate::help_scan::print(&message);
            }
            Ok(2)
        }
        Outcome::Accepted { letters, .. } => {
            if letters.contains(&b'f') && letters.contains(&b'v') {
                sys::ERR.write_all(CONFLICT).ok();
                return Ok(1);
            }
            let namespace = UnsetNamespace::of(letters);
            let mut refused = false;
            for target in targets {
                refused |= unset_one(state, target, namespace)?;
            }
            Ok(i32::from(refused))
        }
    }
}
