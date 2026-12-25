// mutants: -C --lib -C --test -C arrays -C --test -C local -C --test -C unset -C --test -C pipestatus -C --test -C envvars -C --test -C random -- -E 'binary(arrays) | binary(local) | binary(unset) | binary(pipestatus) | binary(envvars) | binary(random)'

//! The **store** half of `export`: the export table and the three writes the
//! builtin makes into it (list, assign, mark). The name rule that decides whether
//! a write happens at all is [`super`]'s.

use alloc::vec::Vec;

use crate::error::exports::ExportError;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};

use sys::{ImportedStr, Origin, ShortCStr, Trace};

impl ShellState {
    /// One line per exported name, sorted by name bytes: `export NAME=value`
    /// for a valued row, and the attribute form `export NAME` (no `=`) for an
    /// attribute-only row — bash's `export FOO; export` answers `declare -x
    /// FOO`, the exported-unset row carries no value to print (task #768).
    ///
    /// The export attribute has two carriers — an `exports` entry and an
    /// inherited `environ` row (XCU 2.5.3 marks an environment-initialized
    /// variable for export immediately) — so the listing reads both, the way
    /// [`crate::exec::environ::get_environ`] does: an `exports` entry wins
    /// over an `environ` row of the same name (the current value after an
    /// assignment, task #594), and a repeated `environ` name keeps its first
    /// row. The `envfilter` is deliberately not consulted: this answers
    /// "does the name carry the attribute", not "what does a child get".
    /// The row is XCU 2.14's `-p` format (`"export %s=%s\n"` / `"export
    /// %s\n"`), not bash's `declare -x NAME="value"` (task #769).
    pub(super) fn list_exports(&self) -> Result<(), Report<ExportError>> {
        for (k, v) in self.export_rows() {
            let line = match v {
                Some(v) => {
                    ShortCStr::concat(&[&c"export ".into(), &k, &c"=".into(), &v, &c"\n".into()])
                }
                None => ShortCStr::concat(&[&c"export ".into(), &k, &c"\n".into()]),
            };
            sys::OUT.write_str(&line).change_context(ExportError::Io)?;
        }
        Ok(())
    }

    /// Every exported name with its value, sorted by name bytes. `exports`
    /// rows go first, then the `environ` names the store does not hold, so
    /// the stable sort plus the adjacent dedup keeps the `exports` value
    /// (and the first `environ` row of a repeated name).
    fn export_rows(&self) -> Vec<(ShortCStr, Option<ShortCStr>)> {
        let mut rows: Vec<(ShortCStr, Option<ShortCStr>)> = self
            .exports
            .iter()
            .map(|(k, v)| (k.clone(), v.as_ref().map(|v| v.value.clone())))
            .collect();
        rows.extend(
            self.environ
                .iter()
                .filter(|(k, _)| !self.exports.contains_key(k))
                .map(|(k, v)| (k.clone(), Some(v.clone()))),
        );
        rows.sort_by(|a, b| {
            a.0.as_bytes()
                .unwrap_or(&[])
                .cmp(b.0.as_bytes().unwrap_or(&[]))
        });
        rows.dedup_by(|next, prev| next.0 == prev.0);
        rows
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

    /// The `export` (not `declare -x`) assignment door: `set_export` seeds
    /// and stores the operand, then a gate-claimed name draws and the draw
    /// replaces the export row (bash's assignment-and-read, task #790). The
    /// draw is recorded like any reference, so the `set` listing shows it;
    /// `strings` keeps the operand, as the bare form's `mark_exported` does.
    pub(crate) fn export_assignment(&mut self, name: ShortCStr, value: ImportedStr) -> bool {
        if !self.set_export(name.clone(), value) {
            return false;
        }
        if self.random_claimed(&name) {
            // The render is a number, so `Never` is the only failure it can carry.
            let drawn = crate::random::reference(self).unwrap_or_default();
            self.exports.insert(name, Some(ImportedStr::shell(drawn)));
        }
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
