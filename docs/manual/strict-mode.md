# Strict mode

The `strict` shell option (off by default) turns fdshell into a capability
shell in the Capsicum spirit: the `*at` file builtins ban absolute path
resolution and require every operation to be relative to an **explicit
`--dirfd`**:

```shell
shopt -s strict
builtin mkdirat --dirfd %CWD --mode 0755 sub %>%sub
builtin openat2 --dirfd %sub --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 f %>%f
shopt -u strict
```

While `strict` is on, `openat2`, `mkdirat`, `mkfifoat`, `renameat2`,
`linkat`, `unlinkat`, `symlinkat` and `utimensat` reject an omitted
`--dirfd` (or `--dirfd AT_FDCWD`) and an absolute path. The create
builtins go further: `mkdirat`, `mkfifoat`, `openat2 --flags O_CREAT` and
`openat2 --flags O_TMPFILE` reject an implicit permission — an omitted
`--mode` — so strict bans implicit permissions as well as implicit path
resolution, and a strict create must name its mode (the example above
does: `--mode 0755`, `--mode 0644`).
Redirect targets and program words
have no per-command `--dirfd`, so strict resolves them through the shell's
resolution base — the pinned `%CWD` descriptor by default, or a user pin
(below) — and bans filesystem-root paths: a redirect target, a
program word containing `/`, a `hash` pin, and every absolute `PATH` entry
must stay relative — the check runs on the **expanded** word, so a target
expanding to `/etc/x` is refused as well, and so is a `hash` pin whose path
only the expansion makes absolute (`hash fdprobe $PWD/target`). `exec`/`become` inherit the
ban. `cd ..` remains the user's own escape hatch: the base follows the shell,
exactly as a relative path does. `cd`'s operand is not covered by the ban, on
the raw word or on the expanded value (`shopt -s strict; d=/tmp; cd $d` moves
the base): the ban list names redirects, program words and `hash` pins, and
moving the base is what `cd` is for.

The resolution base can also be pinned explicitly:

```shell
shopt -s strict --dirfd %X
```

looks `%X` up in the fd table and stores a frozen clone of its directory fd,
so relative redirect targets and `PATH`-relative programs resolve against the
directory `%X` names regardless of `cd` — the clone refers to the directory
inode, so `cd`, a later re-bind of `%X` and `unset X` cannot move it. The
base is decided by the command that turns strict **on**: `shopt -s strict`
without `--dirfd` resets the base to `%CWD`, and `shopt -s strict --dirfd %X`
pins `%X`; `shopt -u strict` leaves the stored pin alone. The `*at` builtins
are unaffected — they still take the user's explicit `--dirfd`, never the
pin. Two residuals: argument-word and command-name globs stay CWD-rooted (the
pin does not follow them), and a child's working directory is the shell's cwd
(`cd`'s `fchdir`), not the pin.

Every `openat2` the shell performs through the strict base — a redirect
target, the program/`PATH` search and the base-rooted glob walk — carries
`RESOLVE_NO_SYMLINKS`, so a symlink component is rejected instead of followed
across the base: a redirect target that resolves through a symlink is refused
as a strict violation, a symlinked program is reported rather than silently
skipped, and the glob walk drops a symlinked branch silently (bash's shape).
`RESOLVE_BENEATH` is deliberately **not** applied, so `..` stays CWD semantics
and `cd ..` remains the escape hatch above. The `*at` builtins keep their own
`--resolve` flag; strict mode adds no resolve flags to them.

Strict `cd` opens carry `RESOLVE_NO_SYMLINKS` too — the bare form, `~`,
`$HOME` and path operands alike — so a symlinked component of the target,
including one inside `$HOME`, is refused instead of followed. Absolute
operands and `cd ..` remain allowed: `cd` is not covered by the ban above,
only the symlink policy extends to it, and `~` stays textual expansion.

`strict` is inherited by the forked command-substitution child, so the program
word and `PATH` bans apply inside `$( … )` and `` ` … ` `` as well: with an
ambient absolute `PATH`, fdshell's own builtins (`builtin …`) are the only
programs a substitution can run, and an external program runs only through a
**relative** `PATH` entry resolved at the pinned `%CWD` base. A program the
child cannot run is reported by the **child**, on stderr — its stdout *is* the
capture pipe — and contributes no bytes, so the expansion is empty: an argument
word then carries no field (the command runs without it, rc 0 — bash's shape),
and a redirect target lands on 0 fields, which is bash's `ambiguous redirect`:
the message names the word, not the cause, because the parent can only see
empty output. Pinned by
`tests/strict.rs::strict_substitution_needs_a_relative_path_for_an_external_program`
and `tests/cmd_subst.rs::strict_external_in_a_substitution_yields_an_empty_field`.
