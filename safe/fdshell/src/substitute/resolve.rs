// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

use error_stack::{Report, ResultExt};

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::state::shell_arrays::pipestatus;
use crate::substitute::array_fields;
use crate::substitute::origin::Origin;
use sys::ShortCStr;

mod param_name;
mod param_value;

impl ShellState {
    /// Value of `name`: a name the parameter gate claims — a digit run, a special,
    /// `RANDOM` while registered — answers the parameter layer (task #659, bash's
    /// `${#RANDOM}`/`$((RANDOM))` rows), and every other name is the shell's
    /// strings, then the inherited environment, then the array store's element 0
    /// (task #422: `a=(1 2); echo "$a"` → `1`). This is the one place arithmetic,
    /// the length arm, the indirect arm, tilde/`cd`/`HOME`, the prompt readers and
    /// `history` meet, so none of them can drift.
    ///
    /// **Owned**, and nounset-exempt: the braced families keep their own `Result`
    /// path and their own `set -u` policy, and every caller here either is exempt
    /// or carries its own check. A drawn value has no home to borrow from, which
    /// is why the answer is owned (STYLE §6.3: `clone` is cheap). The `TooLarge`
    /// of an overflowing digit run answers `None`, the same as the store did.
    pub(crate) fn var_value(&self, name: &ShortCStr) -> Option<ShortCStr> {
        if self.is_param_name(name) {
            return self.param_name_value(name, false).ok().flatten();
        }
        self.str_element(name, 0)
            .or_else(|| self.scalar_value(name))
            .cloned()
    }

    /// The plain-name read as an **owned** value, for the paths that already own
    /// their answer: the shared lookup this file's `param_value` delegates to, and
    /// the bare-`$` arm that reaches it. The names the store answers itself
    /// (`PIPESTATUS`, task #652) are answered there — bash's bare name is element 0
    /// — and a rendered element has no home to borrow from, which is why this entry
    /// exists next to [`ShellState::var_value`] rather than inside it (LESSONS:
    /// "Special parameters render values, so the shared lookup returns owned
    /// `ShortCStr`s"). Every other name is [`ShellState::var_value`]'s, which is
    /// owned since task #659.
    pub(crate) fn plain_name_value(&self, name: &ShortCStr) -> Option<ShortCStr> {
        if pipestatus::claims(name) {
            return self.elements_of(name).first().cloned();
        }
        self.var_value(name)
    }

    /// The scalar lookup the array bridge reads through: the string store, then
    /// the inherited environment — never the array store (task #422).
    pub(crate) fn scalar_value(&self, name: &ShortCStr) -> Option<&ShortCStr> {
        self.strings
            .get(name)
            .map(|v| &v.value)
            .or_else(|| self.environ.iter().find(|(k, _)| k == name).map(|(_, v)| v))
    }

    /// Indirect reference: expand `name`, then expand its value as a variable
    /// name. `content` is the whole `${…}` body, so the nounset message carries
    /// the `!` and matches bash's `!q: unbound variable`.
    ///
    /// The one shape that is not a name is `${!name[@]}` / `${!name[*]}`, which
    /// answers the array's **indices** in the order the elements are answered
    /// (task #532, bash `[0 1]`) — and `set -u` does not bail there. Only the
    /// `[@]`/`[*]` shapes: `${!name[idx]}` keeps the indirect report.
    pub(super) fn resolve_indirect(
        &self,
        content: &ShortCStr,
        out: &mut ShortCStr,
        origin: &mut Origin,
        quoted: bool,
    ) -> Result<(), Report<ResolveError>> {
        if let Some(target) = content.strip_prefix(b"!")
            && let Some(array_fields::Shape::All { name, star }) = array_fields::shape(&target)
        {
            let indices = self.index_values_of(&name);
            return array_fields::braced_arm::push_elements(
                star,
                quoted,
                &indices,
                self.ifs.first_byte(),
                out,
                origin,
            );
        }
        if let Some(val) = self.param_value(content)? {
            out.push(&val);
        }
        Ok(())
    }

    pub(super) fn resolve_var_name(
        &self,
        name: &ShortCStr,
        out: &mut ShortCStr,
    ) -> Result<(), Report<ResolveError>> {
        if let Some(val) = self.param_value(name)? {
            out.push(&val);
        }
        Ok(())
    }
}

/// Expand `$N` from the digit run starting at `first_digit`: the index map,
/// `$0` and the nounset rule live in `positional_value`, shared with the braced
/// path so the two forms agree. `limit` caps the run at the trigger byte's
/// quote region, exactly as a variable name is capped (`"$1"2` is `$1` plus
/// the literal `2`). `limit >= 1` here: the caller owns the `limit == 0`
/// reading (a region that ends at the `$` expands nothing and leaves the `$`
/// literal, `dollar::region_ends_at_dollar`), so `first_digit` is always
/// inside the region.
pub(super) fn resolve_positional_index(
    first_digit: u8,
    peek: &mut super::mask::Counting<'_>,
    state: &ShellState,
    out: &mut ShortCStr,
    limit: usize,
) -> Result<(), Report<ResolveError>> {
    let mut num = ShortCStr::new();
    num.push_byte(first_digit)
        .change_context(ResolveError::Never)?;
    while num.len() < limit {
        let Some(&nc) = peek.peek() else { break };
        if !nc.is_ascii_digit() {
            break;
        }
        peek.next();
        num.push_byte(nc).change_context(ResolveError::Never)?;
    }
    let nounset = state.option_on(crate::options::NOUNSET);
    if let Some(value) = state.positional_value(&num, nounset)? {
        out.push(&value);
    }
    Ok(())
}
