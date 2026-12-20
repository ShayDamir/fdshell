// mutants: -C --lib -C --test -C arrays -C --test -C local -C --test -C unset -C --test -C pipestatus -C --test -C envvars -- -E 'binary(arrays) | binary(local) | binary(unset) | binary(pipestatus) | binary(envvars)'

//! The **store** half of `export`: the export table and the three writes the
//! builtin makes into it (list, assign, mark). The name rule that decides whether
//! a write happens at all is [`super`]'s.

use crate::error::exports::ExportError;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};

use sys::{ImportedStr, Origin, ShortCStr, Trace};

impl ShellState {
    /// One line per export: `export NAME=value` for a valued row, and the
    /// attribute form `export NAME` (no `=`) for an attribute-only row — bash's
    /// `export FOO; export` answers `declare -x FOO`, the exported-unset row
    /// carries no value to print (task #768).
    pub(super) fn list_exports(&self) -> Result<(), Report<ExportError>> {
        for (k, v) in &self.exports {
            let line = match v {
                Some(v) => ShortCStr::concat(&[
                    &c"export ".into(),
                    k,
                    &c"=".into(),
                    &v.value,
                    &c"\n".into(),
                ]),
                None => ShortCStr::concat(&[&c"export ".into(), k, &c"\n".into()]),
            };
            sys::OUT.write_str(&line).change_context(ExportError::Io)?;
        }
        Ok(())
    }

    /// Store one accepted `NAME=value` operand: the traced value the intercept's
    /// substitution pass built (task #667), written whole to the export table and
    /// to the shell's strings. Infallible — both writes are table inserts.
    pub(crate) fn set_export(&mut self, name: ShortCStr, value: ImportedStr) -> bool {
        if !self.set_var(name.clone(), value.clone()) {
            return false;
        }
        self.exports.insert(name, Some(value));
        true
    }

    /// Mark a bare `export NAME`: a name the gate claims is a **reference**, so it
    /// draws and exports the draw (bash's `export RANDOM` advances the sequence —
    /// measured, task #659). Every other name keeps its existing traced value if
    /// it is already set (shell string first, then inherited environment); a name
    /// set nowhere stores `None` — bash's **exported, unset** attribute with no
    /// value, no child row and no `=` in the listing (task #768).
    pub(crate) fn mark_exported(&mut self, arg: &ShortCStr) {
        if self.is_param_name(arg) {
            // The render is a number, so `Never` is the only failure it can carry.
            let drawn = crate::random::reference(self).unwrap_or_default();
            self.exports
                .insert(arg.clone(), Some(ImportedStr::shell(drawn)));
            return;
        }
        if let Some(existing) = self.strings.get(arg) {
            self.exports.insert(arg.clone(), Some(existing.clone()));
            return;
        }
        if let Some((_, v)) = self.environ.iter().find(|(k, _)| k == arg) {
            self.exports.insert(
                arg.clone(),
                Some(ImportedStr::new(v.clone(), env_trace(arg))),
            );
            return;
        }
        self.exports.insert(arg.clone(), None);
    }
}

fn env_trace(name: &ShortCStr) -> Trace {
    Trace::boundary(Origin::EnvVar(name.clone()))
}

#[cfg(test)]
mod tests;
