//! The variable-store setters of `state/setters.rs` (task #576 split): the
//! writers of `strings`/`exports` with their `ifs`/`optind` field syncs.

// mutants: -C --lib -C --test -C times -- -E 'test(/^state::/) | test(/^exec::search::/) | test(/^substitute::pattern::/) | test(/^tests::/) | test(/^child::bind::/) | test(/^intercept::tests::/) | binary(times)'

use crate::state::shell_arrays::pipestatus;

use super::ShellState;
use sys::ImportedStr;
use sys::Origin;
use sys::ShortCStr;
use sys::Trace;

impl ShellState {
    /// Store a shell string variable, keeping `ifs` in sync when the name is `IFS`
    /// and the `optind` counter in sync when it is `OPTIND` (task #589). An
    /// `OPTIND` assignment also resets the `optchar` cursor (task #590): bash
    /// measures every `OPTIND` assignment — parseable or not — as a re-read from
    /// the word's start. The sync serves a **user** assignment only: `getopts`
    /// writes its own counter and store row directly, and must not be routed
    /// through here (task #591 — `intercept/getopts/vars.rs`, the cursor trap).
    /// `HISTSIZE` has a sync of its own (task #644): measured, an assignment trims the
    /// list that is already there, not just the appends that follow. `RANDOM` has a
    /// sync of its own too (task #651, bash's assign hook): while the name is
    /// registered, an assignment seeds the generator from the value's numeric value —
    /// every write path lands here, and only an assignment does (an array-element
    /// write goes through the array store and does not seed, measured). `PIPESTATUS`
    /// has an **anti**-sync (task #652): every write to the name lands here and
    /// stores nothing, because bash regenerates the array after every command.
    ///
    /// A name that **carries** the export attribute also has its carried row synced
    /// ([`ShellState::sync_exported_row`], task #594).
    ///
    /// The return is whether the write landed. A name carrying the **readonly**
    /// attribute is refused **first** — before the `PIPESTATUS` anti-sync, so
    /// `readonly PIPESTATUS` makes a write report (the promise
    /// [`pipestatus`] already makes) — and before every sync, so a refused write
    /// syncs nothing. The reporting surfaces print their own line and keep bash's
    /// status; the internal writers (cmd_duration, winsize, the envvars seed, `_`,
    /// the report channel) ignore it, because bash's own internal writes are
    /// silent (measured `readonly CMD_DURATION=1`, task #732).
    pub fn set_var(&mut self, name: ShortCStr, value: ImportedStr) -> bool {
        if self.readonly.contains_key(&name) {
            return false;
        }
        // A write to `PIPESTATUS` lands nowhere, silently, at rc 0 (measured, task
        // #652) — including `local`, which bash lets shadow the name (a pinned
        // divergence). The array is rebuilt after every command anyway.
        if pipestatus::claims(&name) {
            return true;
        }
        if name.eq_bytes(b"IFS") {
            self.ifs = value.value.clone();
        }
        if name.eq_bytes(b"OPTIND") {
            self.optind = crate::intercept::getopts::counter(&value.value, self.optind);
            self.optchar = 0;
        }
        if name.eq_bytes(b"RANDOM") && self.random_registered.get() {
            crate::random::assign_seed(self, &value);
        }
        let history = name.eq_bytes(b"HISTSIZE");
        self.sync_exported_row(&name, &value);
        self.strings.insert(name, value);
        if history {
            crate::history::sync_bound(self);
        }
        true
    }

    /// Sync the **carried** row of an assignment: a name that already carries the
    /// export attribute — an `exports` entry, or an inherited `environ` row, the two
    /// carriers `functions.rs::is_variable` and [`ShellState::unset_var`] own — hands
    /// the child its **current** value, because bash keeps one variable with the
    /// attribute (measured, task #594). A name that carries nothing stays out of the
    /// child environment (the #589 pins), and `unset` needs no counterpart:
    /// [`ShellState::unset_var`] already reaches every store. An **attribute-only**
    /// row (`None`, task #768) is promoted here: the assignment gives the carried
    /// attribute its first value, bash's one-variable model.
    ///
    /// The **env filter** is deliberately not consulted: `exec/environ.rs` applies it
    /// downstream to both stores, so the child-visible result is the same either way.
    pub(crate) fn sync_exported_row(&mut self, name: &ShortCStr, value: &ImportedStr) {
        if self.exports.contains_key(name) || self.environ.iter().any(|(k, _)| k == name) {
            self.exports.insert(name.clone(), Some(value.clone()));
        }
    }

    /// The default `IFS`: space, tab, newline (POSIX's default split set). One
    /// owner — the seed of [`ShellState::new`] and the value `unset IFS`
    /// restores (bash, task #290).
    pub(crate) fn default_ifs() -> ShortCStr {
        c" \t\n".into()
    }

    /// Remove a **shell** variable from every store that holds it: the string
    /// table, the array store (task #422), the export attribute, and the
    /// inherited `environ` row. bash 5.3.9
    /// (measured, task #290) takes the name away from `$name`, from `${name:-x}`
    /// and from the child environment at once, so the `environ` half is what
    /// makes `unset HOME` clear the fallback `substitute::resolve::var_value`
    /// reads and `exec::environ::get_environ` exports. `IFS` also goes back to
    /// the default split set, mirroring `set_var`'s sync, and `OPTIND` goes back to
    /// its default counter (task #589) — bash 5.3.9 measures an **unbound** name
    /// there (`unset OPTIND; echo "[$OPTIND]"` answers `[]`) while its scan still
    /// starts at argument 1, so only the counter keeps its seed. `RANDOM` has a sync
    /// of its own (task #651): the first `unset RANDOM` ends bash's startup
    /// registration — the name stops being special, and re-assigning does not restore
    /// it (measured) — and the generator is reseeded from entropy, bash's detach
    /// callback; a second `unset` is the silent no-op above. The **Auto** door reaches
    /// this sync on a fresh shell too, where no store holds the name (task #789):
    /// `functions.rs::is_variable` counts the parameter layer's claim as a variable.
    ///
    /// The unbound name is a silent no-op: bash validates no operand of `unset`
    /// at all (`unset 1abc`, `unset ""` are rc 0 with no effect). A plain
    /// `unset` operand reaches this through `super::functions::unset_name`,
    /// which tries the variable stores first and only then the function store
    /// (bash's rule, task #386).
    pub fn unset_var(&mut self, name: &ShortCStr) {
        if name.eq_bytes(b"IFS") {
            self.ifs = Self::default_ifs();
        }
        if name.eq_bytes(b"OPTIND") {
            self.optind = crate::intercept::getopts::DEFAULT_OPTIND;
            self.optchar = 0;
        }
        if name.eq_bytes(b"RANDOM") && self.random_registered.get() {
            crate::random::deregister(self);
        }
        let _ = self.strings.remove(name);
        self.remove_str_array(name);
        let _ = self.exports.remove(name);
        self.environ.retain(|(k, _)| k != name);
    }

    /// Store the last argument of the previous command as the `_` variable
    /// (bash `$_`), skipping the update while an `eval`/`source` frame runs.
    pub fn set_last_arg(&mut self, arg: ShortCStr) {
        if self.eval_depth == 0 {
            let trace = Trace::boundary(Origin::Shell);
            self.set_var(c"_".into(), ImportedStr::new(arg, trace));
        }
    }

    /// Clear `_` to empty, as bash does after assignments and `for` loops,
    /// skipping the update while an `eval`/`source` frame runs.
    pub fn clear_last_arg(&mut self) {
        if self.eval_depth == 0 {
            let trace = Trace::boundary(Origin::Shell);
            self.set_var(c"_".into(), ImportedStr::new(ShortCStr::new(), trace));
        }
    }
}
