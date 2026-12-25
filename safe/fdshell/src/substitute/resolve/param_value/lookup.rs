//! The shared braced-parameter lookup the family entries delegate to. The
//! `!name` indirection lives in one place so the operator families cannot
//! drift; the `set -u` policy is a parameter of it: the pattern family bails on
//! an unset parameter, the colon family is exempt because its own word supplies
//! the value (bash `set -u; ${undef:-x}` prints `x`). Positional and special
//! parameters are resolved here too, so `${1}` is the positional and `${5}` is
//! unbound in every arm (task #177), and the `!` rules resolve **both** the name
//! and the target through this layer (task #260): `${!#}` is the argc
//! indirection and `v=1; ${!v}` is positional 1. The **empty** indirect target
//! is the name `!` itself — the parameter `$!`, answered by the parameter layer,
//! not an indirection into nothing (task #742). A parameter name is answered by
//! the parameter lookup alone: it never falls through to a variable literally
//! named `4`. Values are owned `ShortCStr`s: the specials render theirs, and
//! `clone` is documented as very cheap (STYLE §6.3).

// mutants: --include-test fdshell --include-test colon --include-test positional --include-test pattern --include-test unset_expand

use error_stack::{Report, bail};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

impl ShellState {
    /// The `!` dispatch, `nounset_check` saying whether this family consults
    /// `set -u` at all: the pattern family does, the colon family does not. An
    /// empty target is the name `!` itself: it is the parameter `$!`, so it goes
    /// to the parameter layer, where the gate claims it as a special (task #742)
    /// — never an indirection into nothing.
    pub(super) fn lookup(
        &self,
        name: &ShortCStr,
        nounset_check: bool,
    ) -> Result<Option<ShortCStr>, Report<ResolveError>> {
        let nounset = nounset_check && self.option_on(crate::options::NOUNSET);
        match name.strip_prefix(b"!") {
            Some(target_name) if !target_name.is_empty() => {
                self.indirect_value(name, &target_name, nounset)
            }
            _ => self.direct_value(name, nounset),
        }
    }

    /// A plain name: a parameter name is answered by the parameter lookup and
    /// nothing else (a variable literally named `4` is not positional 4, so the
    /// bare and the braced form cannot drift), then the shell strings and the
    /// inherited environment; unbound is the nounset bail.
    pub(super) fn direct_value(
        &self,
        name: &ShortCStr,
        nounset: bool,
    ) -> Result<Option<ShortCStr>, Report<ResolveError>> {
        if self.is_param_name(name) {
            return self.param_name_value(name, nounset);
        }
        if let Some(val) = self.plain_name_value(name) {
            return Ok(Some(val));
        }
        if nounset {
            bail!(ResolveError::UnboundVariable { var: name.clone() });
        }
        Ok(None)
    }

    /// `!name`: the value of `name` is the target parameter's name. `name` (the
    /// whole braced body, `!` included) is what nounset reports, as in bash's
    /// `!q: unbound variable`; an unset target is `None` for the colon family.
    /// Both lookups resolve through the parameter layer, with the nounset flag
    /// left false inside them so a positional bail names the index, never the
    /// body — this function owns the body-naming policy (task #260).
    pub(super) fn indirect_value(
        &self,
        name: &ShortCStr,
        target_name: &ShortCStr,
        nounset: bool,
    ) -> Result<Option<ShortCStr>, Report<ResolveError>> {
        let target = self.indirect_target(target_name)?;
        let value = match &target {
            Some(target) => self.direct_value(target, false)?,
            None => None,
        };
        match value {
            Some(val) => Ok(Some(val)),
            None if nounset => bail!(ResolveError::UnboundVariable { var: name.clone() }),
            None => Ok(None),
        }
    }

    /// The name of the parameter a `!name` reference points at: `name` resolves
    /// through the same parameter layer, so `${!#}` names the argc indirection
    /// and `${!v}` with `v=1` names positional 1 (task #260). An unbound
    /// **name** keeps bash's `undefined: invalid indirect expansion`; an
    /// out-of-range positional name is an unset parameter, so `Ok(None)` leaves
    /// the nounset policy to the caller. A target that is neither a parameter
    /// name nor a valid variable name is bash's `{target}: invalid variable
    /// name`, on every face. The attribute rows read it directly (task #718):
    /// `@a`/`@A` resolve `!name` the same way and answer the target's
    /// attributes.
    pub(crate) fn indirect_target(
        &self,
        name: &ShortCStr,
    ) -> Result<Option<ShortCStr>, Report<ResolveError>> {
        // The target `!` is bash's `bad substitution` on every face
        // (`${!!}`, `${!!:-z}`, `${!!:=z}`, `${!!@a}` — measured, task #784):
        // guard it here, the single place the indirect rule lives, so no
        // face reads `!` as an unset parameter (the pid digit-run with a
        // job, an out-of-range positional). The wording is master's
        // `!: invalid indirect expansion`; the rc, 1, agrees with bash.
        if name.eq_bytes(b"!") {
            bail!(ResolveError::InvalidIndirect { var: name.clone() });
        }
        match self.direct_value(name, false)? {
            None if self.is_param_name(name) => Ok(None),
            None => bail!(ResolveError::InvalidIndirect { var: name.clone() }),
            Some(target) if !self.is_param_name(&target) && !is_valid_variable_name(&target) => {
                bail!(ResolveError::InvalidVariableName { var: target })
            }
            Some(target) => Ok(Some(target)),
        }
    }
}

/// Is `name` a variable name — an ASCII identifier, its first byte `[A-Za-z_]`
/// and the rest `[A-Za-z0-9_]`? The shape of `run_origin.rs`'s identifier
/// check; an indirect target must be one or a parameter name (task #260).
fn is_valid_variable_name(name: &ShortCStr) -> bool {
    name.as_bytes().is_ok_and(|bytes| {
        let mut chars = bytes.iter();
        matches!(chars.next(), Some(&c) if c.is_ascii_alphabetic() || c == b'_')
            && chars.all(|c| c.is_ascii_alphanumeric() || *c == b'_')
    })
}
