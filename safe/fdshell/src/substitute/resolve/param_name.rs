// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

//! The parameter names that are not variables: an ASCII digit run is a
//! positional index (`0` is the program name), and the single bytes `#`, `?`,
//! `$`, `@`, `*`, `-` and `!` are the shell's special parameters — `!` is the
//! last background pid and the **one** special that can be unset: with no job
//! it is `None` for the value arm and `0` for the length arm (task #742).
//! `RANDOM` is the first multi-byte name this gate claims, and only while its
//! registration flag is on (task #651): the draw itself is [`crate::random`]'s.
//! The bare `$` path, the braced value paths and the `${#…}` length arm share
//! the index map and the nounset rule through this file, so no arm drifts
//! (LESSONS: a positional parameter is a parameter, not a variable name).

use core::fmt::Write;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::positional::positional_join;

/// The single-byte special parameters; `!` is the last background pid (task #742).
const SPECIALS: [u8; 7] = *b"#?$@*-!";

impl ShellState {
    /// Value of a parameter name — the gate is `is_param_name`: a digit run is
    /// the positional, a special byte renders its own value. `Ok(None)` is the
    /// out-of-range positional and the job-less `!` (POSIX 2.6.2 expands both
    /// to the empty string). `nounset` is passed in by the lookup: the pattern
    /// family consults `set -u`, the colon family is exempt.
    pub(crate) fn param_name_value(
        &self,
        name: &ShortCStr,
        nounset: bool,
    ) -> Result<Option<ShortCStr>, Report<ResolveError>> {
        if is_digit_run(name) {
            return self.positional_value(name, nounset);
        }
        if self.random_claimed(name) {
            return crate::random::reference(self).map(Some);
        }
        match special_byte(name) {
            Some(b'!') => self.bang_value(nounset),
            Some(byte) => self.special_value(byte).map(Some),
            None => Ok(None),
        }
    }

    /// The `${#name}` **length** of a parameter name (task #259): a digit run
    /// is the length of its positional's value, `*`/`@` are the positional
    /// **count** (bash measures `${#*}` as `$#`, never the join length), and
    /// the other special bytes are the length of their rendered value — `!`
    /// included, and nounset-exempt: a job-less `${#!}` is `0` under `set -u`
    /// too (measured, task #742). `Ok(None)` is "not a name this arm routes" —
    /// plain variables, `RANDOM` and the invalid names keep the store.
    /// `nounset` is the caller's policy (the length arm is nounset-checked), so
    /// an out-of-range index bails under `set -u` exactly as
    /// [`ShellState::positional_value`] does.
    pub(crate) fn param_length(
        &self,
        name: &ShortCStr,
        nounset: bool,
    ) -> Result<Option<usize>, Report<ResolveError>> {
        if is_digit_run(name) {
            return self
                .positional_value(name, nounset)
                .map(|value| Some(value.map_or(0, |v| v.len())));
        }
        match special_byte(name) {
            Some(b'*') | Some(b'@') => Ok(Some(self.positional.len())),
            Some(b'!') => self.bang_len().map(Some),
            Some(byte) => self.special_value(byte).map(|v| Some(v.len())),
            None => Ok(None),
        }
    }

    /// `$0` is the program name and `$N` is `positional.get(N - 1)` (1-based
    /// parameters, 0-based storage). An out-of-range index is unset: empty, and
    /// under `set -u` the bail names the index verbatim as bash does.
    pub(crate) fn positional_value(
        &self,
        num: &ShortCStr,
        nounset: bool,
    ) -> Result<Option<ShortCStr>, Report<ResolveError>> {
        let idx: usize = num.parse().change_context(ResolveError::TooLarge)?;
        if idx == 0 {
            return Ok(Some(self.program_name.value.clone()));
        }
        match self.positional.get(idx - 1) {
            Some(pos) => Ok(Some(pos.value.clone())),
            None if nounset => bail!(ResolveError::UnboundVariable { var: num.clone() }),
            None => Ok(None),
        }
    }

    /// The value of a special parameter: a rendered number, the positional
    /// join, or the active option flags — never a borrow of the state. Only
    /// the `SPECIALS` bytes except `!` reach it — `!` is the one special that
    /// can be unset and [`ShellState::bang_value`] owns that rule at the call
    /// sites (task #742) — so `@`/`*` are the catch-all arm (STYLE §4.10: an
    /// impossible case is not a silent no-op).
    fn special_value(&self, byte: u8) -> Result<ShortCStr, Report<ResolveError>> {
        let mut out = ShortCStr::new();
        match byte {
            b'#' => core::write!(out, "{}", self.positional.len())
                .change_context(ResolveError::Never)?,
            b'?' => core::write!(out, "{}", self.last_status.exit_code())
                .change_context(ResolveError::Never)?,
            b'$' => core::write!(out, "{}", self.shell_pid).change_context(ResolveError::Never)?,
            b'-' => out
                .push_checked(&crate::options::flags(self.options))
                .change_context(ResolveError::NulByte)?,
            _ => return positional_join(&self.positional, &self.ifs),
        }
        Ok(out)
    }

    /// Does `name` name a parameter (a positional index, `0` included, or a
    /// special) rather than a variable? `:=` consults it before writing: a
    /// positional or special has no slot to write into.
    pub(crate) fn is_param_name(&self, name: &ShortCStr) -> bool {
        is_digit_run(name) || special_byte(name).is_some() || self.random_claimed(name)
    }

    /// Does the gate claim `RANDOM`? Only while the registration flag is on —
    /// bash's dynamic-variable registration: present from startup, ended by
    /// `unset RANDOM`, not restored by re-assigning (measured, task #651). The
    /// flag is data, so the gate consults it; the draw is [`crate::random`]'s.
    /// The attribute rows read it too (task #718): bash's `@a` answers `i` for
    /// the registered dynamic variable.
    pub(crate) fn random_claimed(&self, name: &ShortCStr) -> bool {
        self.random_registered.get() && name.eq_bytes(b"RANDOM")
    }
}

/// A non-empty run of ASCII digits: every digit run is a positional index.
/// `is_param_name` is the gate the shared lookup consults, so a digit run is
/// answered by the positional and never falls through to a variable literally
/// named `4`.
fn is_digit_run(name: &ShortCStr) -> bool {
    name.as_bytes()
        .is_ok_and(|b| !b.is_empty() && b.iter().all(u8::is_ascii_digit))
}

/// The special byte of `name`: only a single-byte name is a special parameter.
fn special_byte(name: &ShortCStr) -> Option<u8> {
    let bytes = name.as_bytes().ok()?;
    let byte = bytes.first().copied()?;
    (bytes.len() == 1 && SPECIALS.contains(&byte)).then_some(byte)
}

#[cfg(test)]
mod tests;
