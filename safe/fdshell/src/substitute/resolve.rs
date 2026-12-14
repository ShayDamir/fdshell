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
    /// Value of `name` in the shell's strings, then the inherited environment.
    /// `crate::arith` resolves arithmetic variables through the same lookup.
    /// A name the array store holds at index 0 answers with that element
    /// (task #422: `a=(1 2); echo "$a"` → `1`) — the one place every plain-name
    /// read (arithmetic, tilde, `cd`/`HOME`, the bare-`$` path, the indirect
    /// arms) meets the array store, so none of them can drift.
    pub(crate) fn var_value(&self, name: &ShortCStr) -> Option<&ShortCStr> {
        self.str_element(name, 0)
            .or_else(|| self.scalar_value(name))
    }

    /// The plain-name read as an **owned** value, for the paths that already own
    /// their answer: the shared lookup this file's `param_value` delegates to, and
    /// the bare-`$` arm that reaches it. The names the store answers itself
    /// (`PIPESTATUS`, task #652) are answered there — bash's bare name is element 0
    /// — and a rendered element has no home to borrow from, which is why this entry
    /// exists next to [`ShellState::var_value`] rather than inside it (LESSONS:
    /// "Special parameters render values, so the shared lookup returns owned
    /// `ShortCStr`s"). Every other name is [`ShellState::var_value`]'s, cloned
    /// (STYLE §6.3: `clone` is documented as very cheap).
    pub(crate) fn plain_name_value(&self, name: &ShortCStr) -> Option<ShortCStr> {
        if pipestatus::claims(name) {
            let elements = self.elements_of(name);
            return elements.first().cloned();
        }
        self.var_value(name).cloned()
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
