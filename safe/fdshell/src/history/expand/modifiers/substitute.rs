// mutants: -C --lib -- -E 'test(/^history::expand::modifiers::/)'

//! The substitution steps, measured against bash 5.3.20 on this host (2026-12-05).
//!
//! `:s` replaces the first occurrence, `:gs` every one, and the delimiter is any single byte
//! (`!1:s#a#A#` works). Two messages belong to a substitution that finds nothing to do, and
//! they are separate rows: an empty old means "repeat the last substitution", which nothing
//! here has made — `no previous substitution` (measured, and the quick form's answer too); a
//! non-empty old that does not match is the failure #21 pinned (`:s/zzz/yyy/: substitution
//! failed`, naming the substitution as typed).

use alloc::vec::Vec;

use error_stack::{Report, bail};

use crate::error::cmd::CmdError;
use crate::history::expand::as_typed;

/// `:s`/`:gs`: the first occurrence, or every one. An empty old asks for the substitution this
/// session never made, and a non-empty one that finds nothing takes the failure #21 pinned.
pub(super) fn substitute(
    text: &mut Vec<u8>,
    global: bool,
    old: &[u8],
    new: &[u8],
    typed: &[u8],
) -> Result<(), Report<CmdError>> {
    if old.is_empty() {
        bail!(CmdError::NoPreviousSubstitution(as_typed(typed)?));
    }
    let Some(at) = text.windows(old.len()).position(|w| w == old) else {
        bail!(CmdError::SubstitutionFailed(as_typed(typed)?));
    };
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(text.get(..at).unwrap_or(b""));
    out.extend_from_slice(new);
    let mut rest = text.get(at + old.len()..).unwrap_or(b"").to_vec();
    if global {
        while let Some(next) = rest.windows(old.len()).position(|w| w == old) {
            let mut kept: Vec<u8> = Vec::new();
            kept.extend_from_slice(rest.get(..next).unwrap_or(b""));
            kept.extend_from_slice(new);
            kept.extend_from_slice(rest.get(next + old.len()..).unwrap_or(b""));
            rest = kept;
        }
    }
    out.extend_from_slice(&rest);
    *text = out;
    Ok(())
}
