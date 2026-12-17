//! The braced-parameter families' entry points, one per family: each keeps its
//! own `set -u` policy and hands every name it is given to the shared lookup in
//! [`lookup`], so no family re-implements the `!name` rule and none can drift.

// mutants: -C --lib -C --test -C colon -C --test -C positional -C --test -C pattern -C --test -C unset_expand -- -E 'test(/^substitute::/) | binary(colon) | binary(positional) | binary(pattern) | binary(unset_expand)'

use core::fmt::Write;

use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

mod lookup;

impl ShellState {
    /// The braced parameter's value, nounset-checked: positional and special
    /// parameters resolve first, `!name` is an indirect reference, an unbound
    /// name bails under `set -u`, and an unset parameter is `None` (POSIX 2.6.2
    /// expands it to the empty string).
    pub(crate) fn param_value(
        &self,
        name: &ShortCStr,
    ) -> Result<Option<ShortCStr>, Report<ResolveError>> {
        self.lookup(name, true)
    }

    /// The word-carrying family's value (`:-` `:=` `:+` `:?` and their bare
    /// spellings `-` `+` `=` `?`): the same `!name` rule, nounset-exempt — every
    /// arm carries its own word, so an unbound parameter is `None` and never a
    /// bail. An unresolvable indirect reference still bails: no word rescues a
    /// `!name` whose name is unbound. The degenerate name `!` is the parameter
    /// `$!` itself (task #742): the pid with a job, unset without one — the
    /// empty indirect name is no longer a special case of this family.
    pub(crate) fn colon_value(
        &self,
        name: &ShortCStr,
    ) -> Result<Option<ShortCStr>, Report<ResolveError>> {
        self.lookup(name, false)
    }

    /// The value of the degenerate name `!` — the parameter `$!`, the last
    /// background pid (task #742, bash 5.3.20 measured): the pid with a job,
    /// `None` without one, and the `set -u` bail under nounset. This is the
    /// one special parameter that can be unset, so the value arm answers
    /// `None` and the length arm (`param_name.rs`) answers `0` for it. The
    /// rendered pid is a number, so the `Never` arm of [`ResolveError`] stays
    /// the only failure the write can carry.
    pub(crate) fn bang_value(
        &self,
        nounset: bool,
    ) -> Result<Option<ShortCStr>, Report<ResolveError>> {
        let Some(pid) = self.last_bg_pid else {
            if nounset {
                bail!(ResolveError::UnboundVariable {
                    var: ShortCStr::from(c"!")
                });
            }
            return Ok(None);
        };
        let mut out = ShortCStr::new();
        core::write!(out, "{pid}").change_context(ResolveError::Never)?;
        Ok(Some(out))
    }

    /// The `${#!}` length of the degenerate name `!`: the pid's rendered byte
    /// length, `0` with no job — nounset-exempt by measurement (task #742).
    pub(crate) fn bang_len(&self) -> Result<usize, Report<ResolveError>> {
        Ok(self.bang_value(false)?.map_or(0, |v| v.len()))
    }

    /// The parameter the assignment arm writes (`:=` and its bare spelling `=`):
    /// a plain name writes itself, `!name` writes the target its value names
    /// (bash assigns `${!v:=q}` to `x` when `v=x`) — the target resolves through
    /// the parameter layer like every other face — and an unresolvable reference
    /// bails like the read path, leaving no write.
    pub(crate) fn colon_target(&self, name: &ShortCStr) -> Result<ShortCStr, Report<ResolveError>> {
        match name.strip_prefix(b"!") {
            Some(target_name) if !target_name.is_empty() => {
                match self.indirect_target(&target_name)? {
                    Some(target) => Ok(target),
                    None => bail!(ResolveError::InvalidIndirect { var: name.clone() }),
                }
            }
            _ => Ok(name.clone()),
        }
    }
}
