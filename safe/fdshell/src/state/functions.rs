// mutants: -C --lib -C --test -C unset -- -E 'test(/^state::/) | test(/^tests::run::/) | binary(unset)'

use alloc::vec::Vec;
use sys::ShortCStr;

use super::ShellState;
use crate::redirect::RedirectDef;

/// What the function store keeps under a name: the body to run at every call, and
/// the redirections written **on the definition** (POSIX #2.4, task #180) — those
/// belong to the definition, so they are stored with it and applied inside every
/// call, never at the moment the definition runs. The list is stored **parsed**, not
/// pre-expanded: bash expands a definition's redirect target at call time, so
/// `v=a; f() { echo f; } > "$v"; v=b; f` writes the file named by `b`.
#[derive(Clone)]
pub(crate) struct StoredFunction {
    pub(crate) body: ShortCStr,
    pub(crate) redirects: Vec<RedirectDef>,
}

/// Which store a plain `unset` operand reaches, chosen by the statement's option
/// letters (task #510): `Auto` is the no-option rule of
/// [`ShellState::unset_name`], and the two option namespaces skip the store the
/// letter does not name — `-f` never touches a variable, `-v` never touches a
/// function (bash 5.3.20, measured). `-n` needs no variant: fdshell has no
/// nameref store, so the run arm removes nothing for it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnsetNamespace {
    Auto,
    Function,
    Variable,
}

impl UnsetNamespace {
    /// bash's measured precedence `-f` > `-n` > `-v`: `-f` names the function
    /// store, `-n` a nameref store fdshell does not have — so it removes nothing,
    /// `None` here — `-v` the variable stores, and no letter at all is #386's
    /// variable-first-then-function rule.
    pub(crate) fn of(letters: &[u8]) -> Option<UnsetNamespace> {
        if letters.contains(&b'f') {
            return Some(UnsetNamespace::Function);
        }
        if letters.contains(&b'n') {
            return None;
        }
        if letters.contains(&b'v') {
            return Some(UnsetNamespace::Variable);
        }
        Some(UnsetNamespace::Auto)
    }
}

impl ShellState {
    /// The option-letter door onto the same stores [`ShellState::unset_name`]
    /// owns: `Auto` **is** that rule, and each named namespace reaches its own
    /// store alone. A name the chosen store does not hold is a silent no-op, as
    /// it is everywhere here (POSIX XCU: unsetting a name that was not set "shall
    /// not be considered an error").
    pub(crate) fn unset_in(&mut self, name: &ShortCStr, namespace: UnsetNamespace) {
        match namespace {
            UnsetNamespace::Auto => self.unset_name(name),
            UnsetNamespace::Function => self.unset_function(name),
            UnsetNamespace::Variable => self.unset_var(name),
        }
    }

    /// The delete path of a plain `unset` operand: **variable first, function
    /// second** — bash 5.3.9 (measured, task #386), and `bash -c 'help unset'`
    /// says it outright: "Without options, unset first tries to unset a
    /// variable, and if that fails, tries to unset a function". A name both a
    /// variable and a function keeps its function, because the variable is what
    /// the priority reaches first; a name in neither store is a silent no-op.
    /// The order is only observable from a name in **one** store alone, so the
    /// pins name one store each (`state/tests.rs`, `tests/unset.rs`).
    ///
    /// The variable side is [`ShellState::is_variable`], which includes the
    /// parameter layer's claim (task #789): `unset RANDOM` on a **fresh** shell
    /// takes the variable branch and reaches `unset_var`'s deregistration, so the
    /// name stops drawing (bash: `[]` after it, and a function named `RANDOM`
    /// survives it).
    pub(crate) fn unset_name(&mut self, name: &ShortCStr) {
        if self.is_variable(name) {
            self.unset_var(name);
        } else {
            self.unset_function(name);
        }
    }

    /// True for the stores [`ShellState::unset_var`] owns — the string table, the
    /// array store (task #422: `a=(1 2); unset a` takes the array away, so a name
    /// that lives **only** there is still a variable), the export attribute and the
    /// inherited `environ` row — **plus the one name the parameter layer claims**
    /// ([`ShellState::random_claimed`]): a registered `RANDOM` (task #789). Bash's
    /// dynamic variable is a variable even while no store holds it, so the Auto
    /// door must see the claim too, or a fresh shell's `unset RANDOM` is a silent
    /// no-op that leaves the name drawing a number forever.
    ///
    /// The single-name `IFS` field is still out: a mirror of an entry, not a claim
    /// — the gate does not answer `IFS` — so `IFS` stays a variable *while a store
    /// holds it*: the startup seed (task #388) is what holds it, so a function named
    /// `IFS` survives the first `unset IFS` (bash measures `F`, task #386), while the
    /// **second** — no store holds the name any more — takes the function with it
    /// (bash: `command not found`, task #512).
    fn is_variable(&self, name: &ShortCStr) -> bool {
        self.strings.contains_key(name)
            || self.str_arrays.contains_key(name)
            || self.exports.contains_key(name)
            || self.environ.iter().any(|(k, _)| k == name)
            || self.random_claimed(name)
    }

    /// Take the name away from the function store; a name that is not a function
    /// is a silent no-op. The removal is **global** — definitions are not
    /// frame-scoped, so the `local` frame that performed it does not undo it at
    /// return (`g(){ unset f; }; g; f` leaves `f` gone, and bash measures that).
    fn unset_function(&mut self, name: &ShortCStr) {
        let _ = self.functions.remove(name);
    }
}
