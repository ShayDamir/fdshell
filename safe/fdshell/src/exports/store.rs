// mutants: -C --lib -C --test -C arrays -C --test -C local -C --test -C unset -C --test -C pipestatus -C --test -C envvars -- -E 'binary(arrays) | binary(local) | binary(unset) | binary(pipestatus) | binary(envvars)'

//! The **store** half of `export`: the export table and the three writes the
//! builtin makes into it (list, assign, mark). The name rule that decides whether
//! a write happens at all is [`super`]'s.

use crate::error::exports::ExportError;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};

use sys::ShortCStr;
use sys::{ImportedStr, Origin, ScriptText, Trace};

impl ShellState {
    pub(super) fn list_exports(&self) -> Result<(), Report<ExportError>> {
        for (k, v) in &self.exports {
            let line =
                ShortCStr::concat(&[&c"export ".into(), k, &c"=".into(), &v.value, &c"\n".into()]);
            sys::OUT.write_str(&line).change_context(ExportError::Io)?;
        }
        Ok(())
    }

    pub(super) fn set_export(
        &mut self,
        name: ShortCStr,
        value: ShortCStr,
        text: &ScriptText,
    ) -> Result<(), Report<ExportError>> {
        let trace = Trace::at(text.start, text.origin.clone());
        let v = ImportedStr::new(value, trace);
        self.exports.insert(name.clone(), v.clone());
        self.set_var(name, v);
        Ok(())
    }

    /// Mark a bare `export NAME`: keep the existing traced value if the name is
    /// already set (shell string first, then inherited environment); otherwise
    /// export an empty shell value.
    pub(super) fn mark_exported(&mut self, arg: &ShortCStr) {
        if let Some(existing) = self.strings.get(arg) {
            self.exports.insert(arg.clone(), existing.clone());
            return;
        }
        if let Some((_, v)) = self.environ.iter().find(|(k, _)| k == arg) {
            self.exports
                .insert(arg.clone(), ImportedStr::new(v.clone(), env_trace(arg)));
            return;
        }
        self.exports
            .insert(arg.clone(), ImportedStr::shell(ShortCStr::new()));
    }
}

fn env_trace(name: &ShortCStr) -> Trace {
    Trace::boundary(Origin::EnvVar(name.clone()))
}
