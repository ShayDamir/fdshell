use super::{is_digit_run, special_byte};
use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use error_stack::Report;
use sys::ShortCStr;

impl ShellState {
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
}
