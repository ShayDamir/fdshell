# Lessons Learned

## Conventions for writing entries (read first)

- An entry = the rule + *why the mechanism works* + its pins (test names,
  files, accepted-equivalent records). The *why* is not narrative — it is
  the half that earns the entry its keep.
- Put a new entry in the topic file that owns its mechanism; newest entries
  last **within that file**. A rule that is the same mechanism at another
  granularity **extends the existing entry**; it does not add a section.
  When an entry is added or removed, update its topic's count below.
- Per-task process history (measurement counts, review-round labels,
  mutant-run tallies, who-fixed-what) belongs in git history. Keep the
  reusable reproduction trick; drop the chronology.
- Keep a section under ~4 000 bytes, heading line included; merge first,
  then trim. Line count is not the budget: the long entries are dense, and
  a line ceiling hides bytes rather than removing them.
- Reflow is a first-class trim: wrap at 76–78 columns, and re-wrap a whole
  section in one atomic edit — a 1 000-column paragraph is invisible to every
  line-count tool.
- Cross-references cite the target heading as an exact prefix, in the form
  `LESSONS:` + a quoted heading prefix, and a citation stays on **one
  line** — never wrap it, the checker parses it. A citation may target any
  topic file; update every quotation in the same commit that renames a
  heading.
- Accepted-equivalent records in `docs/lessons/` keep the reusable proof and
  pin; the active registry is in-source `// #[gamma::skip(...)]` directives
  (#888 retired `tools/mutants_allowlist.toml`).
  Condense entries, never drop site + mutation + reason + pin.
- `python3 tools/lessons_check.py` reports the sections over the byte budget
  and the citation/reference health across all topic files; `--check` gates
  dangling citations, unresolved `*.rs` paths in lessons and in code comments
  (task #759) and dangling `<file>.rs::ident` references inside `*.rs`
  comments (task #483), and `nix flake check` enforces all three.
- Trimming is the standing chore. Deleted text is recovered from git history
  (`git log -p -- docs/lessons/`, and `git show <before-split>:LESSONS.md`
  for the pre-split file); there is no archive file on purpose (an archive is
  read by nobody and re-creates the bloat).

## Topics

- [Rust and code design](rust-and-code-design.md): 25 entries
- [Mutation testing](mutation-testing.md): 34 entries
- [Testing harness](testing-harness.md): 42 entries
- [Tokenizer and byte scanners](tokenizer-and-byte-scanners.md): 42 entries
- [Blocks and compound commands](blocks-and-compound-commands.md): 45 entries
- [Heredocs](heredocs.md): 10 entries
- [Redirections and fds](redirections-and-fds.md): 24 entries
- [Expansion and quoting](expansion-and-quoting.md): 41 entries
- [Variables and state](variables-and-state.md): 29 entries
- [Control flow status and errors](control-flow-status-and-errors.md): 21 entries
- [Processes jobs and signals](processes-jobs-and-signals.md): 22 entries
- [Builtins](builtins.md): 30 entries
- [Interactive prompt and editing](interactive-prompt-and-editing.md): 24 entries
- [Linux syscalls and uapi](linux-syscalls-and-uapi.md): 36 entries
- [Pattern matching and regex](pattern-matching-and-regex.md): 4 entries
