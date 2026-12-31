# The upstream starship plan — what fdshell asks starship to change

Deliverable of epic **#201** / task **#637** (Path 2 of the integration decision).
It is a change list in **starship's** tree, the argument behind it, and the test
plan for it — the code lands upstream, not here. The user-facing setup prose is
task **#638**'s README section, which links this file and `decision.md`; nothing
here restates it (README:193-195 assigns the split).

**Versions and dates, pinned.** Starship coordinates are from starship `main`
(repos default branch is `main`), **re-read 2026-11-29**, and from the release
**1.25.1** that task #634 measured (host profile `/etc/profiles/per-user/damir/bin/starship`,
default config, 2026-11-20) — that same binary is on this host today and today's
re-measurements are marked as such (§6). fdshell coordinates are `master` as of
this commit. `decision.md` (task #634, attachment 1686) and `feature-mapping.md`
(attachment 1685) are the measurement record this document consumes **without
re-measuring**, except where today's re-read says otherwise (§6).

**Nothing here is decided.** The path choice, the fork-or-patch answer, the
right-prompt targeting, the resident-daemon question and the delimiter are the
user's sign-off items (`decision.md` §5, restated in §5 below). Each Path-2
statement names the answer it assumes.

## 1. The five asks, in one table

| # | the change in starship | the starship file it touches | the fdshell-side contract it consumes |
|---|---|---|---|
| 1 | `Shell::from($STARSHIP_SHELL)` gains `Fdshell`, so shell-specific behaviour stops collapsing to `Shell::Unknown` | `src/context/mod.rs:423` (`get_shell`, arms 425-438), `src/context/mod.rs:879` (`pub enum Shell`) | fdshell reports its own name: `STARSHIP_SHELL=fdshell`, set by `safe/fdshell/init/starship.fdshell:16`; #634 fact F1 (raw ANSI on the `Unknown` path) |
| 2 | `src/init/starship.fdshell`, the embedded init script | `src/init/mod.rs` — the `init_stub` match (117, `_` arm 193), the `init_main` match (222), the `include_str!` block (262-280) | `safe/fdshell/init/starship.fdshell` (#635), plus the two deltas its header names |
| 3 | the width-wrapping rule for fdshell in `wrap_colorseq_for_shell` | `src/utils/mod.rs:705` (delimiters 707-711, `_ => return ansi`), tests at `src/utils/mod.rs:1103-1132` | fdshell's own width math (§2.3): every CSI zero, per-codepoint tables, recorded `\[…\]` regions — `safe/fdshell/src/repl/prompt/width.rs` |
| 4 | an fd-aware `--dirfd=N` option | `src/context/mod.rs:905` (`Properties`, the prompt's clap struct), `src/context/mod.rs:104`/`109-116` (`Context::new`'s chain), `src/context/mod.rs:169` (`dunce::canonicalize`) | epic **#200**'s hand-off contract as delivered in README:101-155; the argv form works today, the reference decorator already consumes it |
| 5 | the continuation / right-prompt **shell lists**, and `--keymap` | `docs/advanced-config/README.md:296` (right), `:332-337` (continuation); `src/context/mod.rs:925-927` (`--keymap`, default `viins`) | continuation: yes (fdshell `PS2`, #197); right prompt: after the redraw (#642); `--keymap`: fdshell supplies `$KEYMAP` (#673), upstream still parses it with no consumer on `main` |

## 2. The change list

### 2.1 `Shell::from($STARSHIP_SHELL)` gains `Fdshell`

`src/context/mod.rs:423` `fn get_shell()` is a string match on `STARSHIP_SHELL`
with eleven named arms and `_ => Shell::Unknown` (425-438); `pub enum Shell` is
`src/context/mod.rs:879`. The ask: one arm `"fdshell" => Shell::Fdshell` and one
variant.

Where the collapse bites today is the wrap call, `src/print.rs:204`
(`wrap_colorseq_for_shell(painted.to_string(), context.shell)`) — on `main` that
function has delimiters for Bash and for Tcsh|Zsh and returns the string unchanged
for everything else (`src/utils/mod.rs:705-712`), which is exactly why fdshell's
prompt arrives raw (re-measured today, §6; #634 fact F1 and log item 5). The
`context.shell = Shell::Unknown` at `src/print.rs:142` is inside
`prompt_with_claude_code`, not the ordinary prompt path — the investigation cited
it as the collapse point, and it is worth naming precisely because the fdshell
variant is what removes the need to lean on it. `TERM=dumb` is the exact-match
placeholder branch (`src/print.rs:154-156`); fdshell does not ask for anything
there (the placeholder behaviour is as documented, and the case-sensitive
`TERM=DUMB` difference is #634 fact F3).

What fdshell needs from the variant, in scope: **the wrapping rule (§2.3) and
nothing else.** The shell-keyed module behaviour is starship's own business;
fdshell is served today by `Shell::Unknown` for everything except the delimiter
question, and the init-script arm (§2.2).

### 2.2 `src/init/starship.fdshell`

Three match arms and one file, no clap change:

- `src/init/mod.rs:107` `init_stub` (phase 1, the line the shell `eval`s/`source`s)
  — the match is 117, the `_` arm that prints "… is not yet supported by starship"
  is 193-195 (re-measured today, §6). fdshell's arm prints the `eval`/`source`
  shape: `eval "$(::STARSHIP:: init fdshell --print-full-init)"` — the same
  bootstrap shape as the bash arm (literal at `src/init/mod.rs:165`), valid here
  because fdshell loads a command substitution today (README:1348-1353;
  `safe/fdshell/src/intercept/eval_cmd.rs`, `safe/fdshell/src/intercept/source.rs`).
- `src/init/mod.rs:219` `init_main` (the `--print-full-init` path, match at 222)
  gains `"fdshell" => print_script(FDSHELL_INIT, &starship_path.sprint_posix()?)`.
- the `include_str!` block (262-280) gains
  `const FDSHELL_INIT: &str = include_str!("starship.fdshell");`, and
  `print_script`'s `::STARSHIP::` substitution (`src/init/mod.rs:242-246`) applies
  to it like every other script.
- `src/main.rs:86` `Init { shell: String, print_full_init: bool }` takes the shell
  name as a plain string (dispatch at 217-226), so **no** clap change is needed.

The content of `src/init/starship.fdshell` **is** fdshell's
`safe/fdshell/init/starship.fdshell` (#635, 50 lines) with the two deltas its own
header names (lines 1-5): the wrapping rule and the `--dirfd` hand-off. Two
fdshell constraints travel with it:

- **The `export` word rule — closed by #667.** An `export NAME="$( … )"`
  declaration expands its value like a plain assignment, so the script takes the
  session key in the one statement upstream's `src/init/starship.bash` uses,
  `export STARSHIP_SESSION_KEY=$(starship session)`
  (`safe/fdshell/init/starship.fdshell:18-23`); LESSONS: "`export` expands the
  declaration's value through the assignment substitution pass". What stays
  different is the **name**: `export "$n"` names `$n` here, task #166's record,
  which this script never reaches for.
- **The fork/capture bounds of a `$( … )` inside `PS1`** (#199's): the script's
  own `timeout 2` on both prompt lines
  (`safe/fdshell/init/starship.fdshell:45-49`) is the policy bound, ~100× the
  measured p95 (§3), and it stays a single literal in both places.

### 2.3 The width-wrapping rule, stated precisely

`src/utils/mod.rs:705` `wrap_colorseq_for_shell` wraps bash as `\[…\]` and
zsh/tcsh as `%{…%}` and returns everything else unchanged (`:707-712`). The two
shapes it has, pinned:

- **1.25.1** (the release #634 measured, and the tag): it wraps **SGR only** —
  `ESCAPE_BEGIN = '\x1b'`, `ESCAPE_END = 'm'` (`v1.25.1/src/utils/mod.rs:585-589`).
- **`main`** (re-read 2026-11-29): it wraps **every** control sequence a terminal
  parse can find, through `anstream::adapter::strip_str` (`src/utils/mod.rs:714`),
  with a bash `\x1b\\`-terminator special case (`src/utils/mod.rs:721-727`) — and
  its own test rows already cover a non-SGR case (`("\x1b[J", "%{\x1b[J%}", "\\[\x1b[J\\]")`,
  `src/utils/mod.rs:1118`). So issue **#7435** (open, filed 2026-04-28 against
  1.25.0, linked PR #7436 open) — "wrap_colorseq_for_shell breaks prompt for
  non-SGR escape sequences", root cause named as this function — is addressed in
  shape on `main` for the shells that **have** delimiters, and its mechanism
  reproduces on today's 1.25.1 binary (§6).

**fdshell's width semantics, exactly as implemented** (`safe/fdshell/src/repl/prompt/width.rs`),
which is what the rule must be consistent with:

- A recorded **non-printing region** — a matched `\[…\]` region in the rendered
  prompt record — contributes **0** (`width.rs:7-11`, the `NonPrinting` kind);
  every other run contributes the printed width of its final bytes.
- Inside a counted run, **every CSI contributes 0**, by the ECMA-48 grammar exactly
  as `width.rs` implements it (`escape_len`, :105-117): ESC, one introducer byte
  0x40-0x5F, then parameter/intermediate bytes 0x20-0x3F, then a final byte
  0x40-0x7E. A second ESC always starts a **new** sequence (ESC cancels the
  incomplete sequence it lands in), and an ESC at end of input contributes 0.
  Pins: `safe/fdshell/src/repl/prompt/width/tests.rs::an_sgr_sequence_is_zero`
  (:178), `::a_non_sgr_csi_is_zero` (:185),
  `::an_incomplete_csi_cut_short_by_an_esc_is_measured_first` (:218).
- **String sequences (OSC/DCS/SOS/PM/APC) are not zero as a whole sequence in
  fdshell today**: they need a terminator state that the v1 grammar does not have
  (`width.rs:25-28` — "no row here claims an OSC answer"; README:2537-2539 records
  the same for the input decoder). So this document does not promise one. The rule
  it states is: **every CSI is zero**; OSC-class payloads are counted as what they
  are — text — until the layer that owns them says otherwise.
- Widths are summed **per codepoint** from the two minimal tables (combining → 0,
  East Asian Wide/Fullwidth → 2, everything else 1, including the whole
  supplementary plane); no UAX #29 clustering; a byte that is not part of a
  well-formed sequence counts one. README's display-width paragraph
  (:2492-2506) owns the list of pins and the accepted divergences from bash.

So the arm for `Shell::Fdshell` is consistent with fdshell only if it marks
**exactly** what fdshell already treats as non-printing. On `main`'s shape (wrap
every parseable control sequence) that holds for every CSI and not for
OSC-terminated strings; on the delimiter shape it holds for the whole recorded
region. The recommendation carried from `decision.md` §4.5 (sign-off item 5, the
decision belongs to epic #198, restated not re-taken) is **bash's `\[…\]`** — the
delimiter fdshell already decodes as a recorded non-printing region, which
`width.rs` already implements. Whatever the answer, fdshell is served by all three
shapes it can be handed — raw (today), SGR-wrapped (1.25.1), all-CSI-wrapped
(`main`) — because its width math zeroes CSI itself; that robustness is the point
of stating the semantics rather than a delimiter guess, and it is why #7435's
class is quoted by mechanism, not by vibes.

### 2.4 The fd-aware `--dirfd=N`, implementing #200's contract

**Where it goes.** `src/context/mod.rs:905` `Properties` is the prompt's clap
struct, `#[clap(flatten)]`-ed into `main.rs`'s `Prompt`, `Module` and `Explain`
subcommands (e.g. `src/main.rs:96-99`) — so one new field surfaces on all three
commands at once. Its value must reach `Context::new`
(`src/context/mod.rs:104`), whose resolution chain is `--path` →
`env::current_dir()` → `$PWD` → `--logical-path` (`src/context/mod.rs:109-116`,
`$PWD` beating the real cwd as #634 measured, fact F2), and whose
`dunce::canonicalize` at `src/context/mod.rs:169` is the re-resolution step.

**The contract it consumes** (epic #200, as delivered in README — cited, not
paraphrased):

- the **fd-argv hand-off form `--dirfd=%CWD`** — the unquoted `%var` word becomes
  the number of the descriptor `dup()`ed for the child in the window between
  `fork()` and `exec()`, so the number the child reads is its own
  (README:101-105, and the fork-window mechanics at README:64-87; LESSONS: "An
  export dup is only ever created in a forked child (task #503)"). **This form
  works today**, and it is the canonical one for a decorator that can read argv.
- the **env form `FDSHELL_DIRFD`** (README:107-122) — the name a *third-party*
  decorator is expected to consume (README:183-195), delivered by #670 and pinned
  by #672.
- the **decorator rules** (README:149-155): work *relative to the fd* —
  `fchdir(fd)`, `openat2(dirfd, name, RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS)`,
  `getdents64`, `fstat`/`statx`, `readlinkat`, `..` walked as relative opens
  (openat2(2) answers `EAGAIN` on a racing `..` and `EXDEV` on an escape) — and
  **never** re-resolve a path string taken from `/proc/self/fd/N`. Under
  `shopt -s strict` the contract is expressible precisely because the argv and env
  forms carry a number (README:157-169).
- the **magic-link note** (README:145-147): `/proc/self/fd/N` is a magic link, so a
  decorator resolving with `RESOLVE_NO_MAGICLINKS` cannot consume the fallback at
  all — pinned by `safe/fdshell/tests/fdcontract.rs::a_resolve_that_refuses_magiclinks_cannot_consume_the_fallback`
  (:524).
- the **display path** for `\w`/`\W` — and for starship's `directory` module — is
  the fd's **provenance**, never a filesystem lookup (README:171-181; LESSONS: "The
  prompt's directory display is provenance; the printed one is `getcwd` (task #619)").

**Two facts make this section concrete rather than aspirational.** First, fdshell's
reference decorator **already consumes `--dirfd=<n>` and `FDSHELL_DIRFD`**
(`safe/fdshell/init/prompt-decorator.fdshell:22-32`: argv first, then the env name,
then a relative `openat2 --dirfd … --resolve RESOLVE_NO_SYMLINKS .`, and every
answer after it relative to the fd — inode via `statx`, entries via `ls`,
`readlink`, `fdexplain %CWD`, `..` as a relative `openat2`). It is the executable
proof #200 asked for, pinned by
`safe/fdshell/tests/prompt_decorator_pty.rs::the_argv_word_hand_off_gives_the_same_line`
(:459), `::the_env_name_hand_off_gives_the_same_line` (:479),
`::a_path_that_no_longer_resolves_still_draws_the_line` (:407),
`::the_same_line_under_shopt_s_strict` (:496), and by
`safe/fdshell/tests/fdcontract.rs::the_argv_word_arrives_verbatim_as_a_number_and_work_relative_to_it_lands_on_the_pinned_dir`
(:234) and `::the_glued_dirfd_spelling_arrives_verbatim_and_answers_the_same`
(:302). Second, starship's git work is path-based end to end (#634 mapping rows
2-3): `Context::new` canonicalises before any module sees the directory
(`src/context/mod.rs:169`), the external-command path is `exec_cmd`
(`src/utils/mod.rs:265`), and the WSL branch hands `context.current_dir` to
`wslpath` as a **path argument** (`src/modules/git_status.rs:796-798`).

So the honest scope statement for the option, in the shape the proposal should
carry: `--dirfd=N` takes the number, **`fchdir`s into it once for the process** —
a one-shot `starship prompt` process, so a process-level move is safe — does the
scans with the `*at` family (the rules above), and keeps `--path` / `$PWD` /
`dunce::canonicalize` as the documented **fallback with the caveat attached** (§3).
The fd is consumed *before* any path is derived: everything that stays relative to
the fd keeps the guarantee, and everything that goes back through
`dunce::canonicalize` has already given it up — which is a fact about the fallback,
not a reason to skip the option.

### 2.5 The continuation / right-prompt lists, and `--keymap`

Both documentation lists are on `main` today **longer** than the version the
investigation quoted, so cite them as they are (re-read 2026-11-29):

- **Right prompt** (`docs/advanced-config/README.md:296`): "elvish, fish, zsh,
  xonsh, cmd, nushell, bash", plus the note at `:298` that bash needs Ble.sh (v0.4+)
  or Flyline (v1.7.1+).
- **Continuation prompt** (`docs/advanced-config/README.md:332-337`): `bash`,
  `zsh`, `PowerShell`, `nushell`.

fdshell's supplier status for each:

- **Continuation — yes.** fdshell's `PS2` layer landed with #197 and the init script
  sets it from `starship prompt --continuation`
  (`safe/fdshell/init/starship.fdshell:49`), pinned by
  `safe/fdshell/tests/starship_pty.rs::the_continuation_prompt_renders_for_a_wrapped_line`
  (:516). An `fdshell` row belongs in the list as soon as the shell name resolves
  (§2.1) — the flag already answers standalone (#634 log item 10).
- **Right prompt — after the redraw.** The flag works standalone today (#634 log
  item 10); drawing two columns on one line is the redraw, which landed with
  **#642**. Whether fdshell targets a right prompt at all is sign-off item 3; the
  init script installs no `RPROMPT` today, which is why the pty suite has no
  right-prompt row. `docs/advanced-config/README.md:296` gains `fdshell` only if
  that answer is yes.
- **`--keymap` — delivered fdshell-side, still unconsumed upstream.** Starship parses it
  (`src/context/mod.rs:925-927`, default `viins`, clap doc "The keymap of
  fish/zsh/cmd"), but on `main` re-read today there is no `keymap` module file in
  `src/modules/`, no reference to it in `src/print.rs`, `src/context/mod.rs`,
  `src/main.rs` or `src/modules/mod.rs`, and no Keymap section in
  `docs/config/README.md` — consistent with #634's measurement (log item 9) that
  `starship module keymap` answers "Unknown module" on 1.25.1 (prompt-only). The
  **fdshell-side gap closed with task #673** (2026-12-16): the line layer keeps the
  editing mode, writes it at the prompt boundary as `$KEYMAP` (`viins`, the insert
  default), and `safe/fdshell/init/starship.fdshell` passes `--keymap=$KEYMAP`. The
  mechanism, the measured consumer behaviour and the honest scope live in
  [README's "Keymap: `$KEYMAP`"](docs/manual/interactive.md#keymap-keymap), which this line points at
  rather than restating — and no key changes the mode yet, the mode keys being task
  **#775**. Upstream's half is unchanged: the flag is parsed with no consumer, and
  every value draws the insert symbol until `Shell::Fdshell` lands (§2.1).

## 3. The argument the document carries

The project's premise, in its own words (README:32-34): by passing file
descriptors directly instead of using paths to resolve them, scripts written in
fdshell avoid TOCTOU vulnerabilities when parts of paths are changed in parallel
to script invocation — board task **#70**, "Writing TOCTOU-free scripts" (a board
task, not a README heading, per #634 log item 13). The hand-off is therefore a
security decision, not a convenience one (README:89-99).

The openat2 guidance, quoted verbatim as `decision.md` §3 and README:140-144 carry
it — *pass the descriptor directly, or use an API designed to consume descriptors.
If a tool requires a pathname, understand that the security boundary has changed.*
and *Avoid turning `/proc/self/fd/N` back into a string path for a library that
then resolves it independently.* (Both sentences are the guidance this project
follows, as recorded in README — they are not in the `openat2(2)` manual page;
checked 2026-11-29 against the local copy, which contains neither.)

So `--dirfd` is the only option in this document that keeps the guarantee, because
it is the only one that **consumes the descriptor**. The `/proc/self/fd/N` path
hand-off is the documented fallback **with the caveat attached**, and the
demonstration is #634's (log item 11): the magic link names the **resolved** target,
so `starship module directory --path /proc/self/fd/9` rendered the canonicalised
path and the symlink-ness was lost — everything after the hand-off is
re-resolution. The magic-link note (README:145-147) is the proof the caveat is not
rhetoric, and the breadth count that keeps the answer honest: starship exposes
~104-106 callable modules (#634 log item 9 measured 104 on 2026-11-20; re-counted
**106** today with the same command, §6) — which is what an fdshell-side fork would
have to re-implement, and why the fork is not the recommendation
(`decision.md` §4.2). Per-prompt cost, for the same reason: median 16 ms / p95 18 ms
per `starship prompt` on the measuring host (#634 fact F4), fork-and-startup
dominant — the numbers behind sign-off item 4.

## 4. The test plan

Two halves, separated so each lands in its own repo.

### 4.1 Upstream (starship's own tests — the PR's evidence)

- A unit test for the new `Shell` mapping (§2.1): `STARSHIP_SHELL=fdshell` →
  `Shell::Fdshell`, beside the existing `get_shell` expectations.
- A row beside the bash/zsh/tcsh/Fish expectations in
  `src/utils/mod.rs`'s `test_color_sequence_wrappers` (the block at 1103-1132 —
  its rows already distinguish SGR, non-SGR CSI, OSC hyperlink and BEL cases),
  asserting exactly the rule in §2.3 for the fdshell arm — and, if the sign-off
  answer is "no delimiter", an assertion that fdshell's arm is the identity (the
  `_` arm's behaviour, `src/utils/mod.rs:711`).
- A `Properties`/`Context` test that `--dirfd` reaches the fd-relative path
  (`src/context/mod.rs:104`), and that the existing chain — `--path` →
  `env::current_dir()` → `$PWD` → `--logical-path`, then `dunce::canonicalize` —
  is **unchanged when the option is absent**. There is precedent in
  `src/context/mod.rs`'s own test module (`context_constructor_should_canonicalize_current_dir`,
  :1344).
- An `init fdshell --print-full-init` assertion for the emitted script — the
  `src/init/mod.rs` test module is the precedent — including that the
  `::STARSHIP::` substitution happens in it (`src/init/mod.rs:242-246`).
- The two `docs/advanced-config/README.md` list edits (§2.5), each stating the
  supplier it assumes.

### 4.2 fdshell side (what this repo pins when the change lands — follow-up work, not done here)

Rows that pin *today's* shape and would flip:

- `safe/fdshell/tests/starship_pty.rs::the_drawn_prompt_carries_the_decorators_raw_ansi`
  (:354) — its claim, comment at :351-352 and assertion loop at :373-376, is that
  **no `\[…\]`/`%{…%}` delimiter appears anywhere on the stream**.
- `safe/fdshell/tests/starship_init.rs::the_prompt_holds_the_decorator_call`
  (:282) — the same claim for the **stored** prompt (comment at :277-280, marker
  loop at :295-304).

Rows that must stay green through any upstream change: the session-key shape
(`safe/fdshell/tests/starship_init.rs::the_session_key_comes_from_starship_session`
:180, `::an_inherited_session_key_is_kept` :200), the hook's `$?`/pipestatus
survival (`safe/fdshell/tests/starship_pty.rs::the_status_and_pipestatus_survive_the_pre_prompt_hook`
:559), and the decorator-timeout row
(`safe/fdshell/tests/starship_pty.rs::a_decorator_killed_by_the_scripts_bound_draws_what_it_printed`
:657). The pty harness (#636) is the existing machinery — starship is wired into
the test env (`package.nix:39-40`, gated like the other check tools) — and its rules
bind (LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`"):
**pin facts, not whole renders**, state every channel a row depends on, probe the
third-party tool and skip when it is absent (`starship_pty.rs::have_starship` :217,
`::tool` :206), and let `nix flake check --build-all` be the enforcement point.

## 5. Sign-off list — the user's five decisions

Presented, not picked (`decision.md` §5; each answer is answerable from the evidence
its row cites). This document's Path-2 sections state the answer they assume; if the
answer is Path-1-only, this file is the parked upstream plan.

1. **Path 1 vs Path 2** — `decision.md` §4.1 recommends Path 1 (the hand-written init
   script), because all durable fdshell work is common to both paths. Assumes for
   §2.1-§2.5: **Path 2**.
2. **Fork or patch for fd-awareness** — `decision.md` §4.2 recommends shipping the path
   hand-off first (it works today) and pursuing the upstream `--dirfd=N` as the way to
   regain the guarantee; §2.4 is that option, with the caveat attached either way.
3. **Right prompt / continuation targeting** — `decision.md` §4.3: continuation yes,
   right prompt after the redraw (#642, landed). §2.5 lists both as they stand upstream.
4. **Resident daemon vs per-prompt fork** — `decision.md` §4.4 recommends per-prompt
   fork first (the numbers are in §3); the protocol, if the daemon wins, belongs to
   #199/#200.
5. **Which non-printing delimiter fdshell's width math adopts** — the decision belongs
   to epic #198; `decision.md` §4.5 recommends bash's `\[…\]`, and §2.3 states fdshell's
   semantics exactly enough to check any answer against.

## 6. Re-reads of 2026-11-29, and what moved

Every starship coordinate above was re-read on 2026-11-29 (`main`, plus the
`v1.25.1` tag where the shape differs). The installed binary — reported
`starship 1.25.1`, host profile, default config — is the one #634 measured; the
first four rows reproduce it, the rest correct it.

| coordinate / measurement | today |
|---|---|
| `starship init fdshell` | "fdshell is not yet supported by starship", exit 0 (message on stderr) — reproduces #634 log item 2 |
| `starship prompt --help` | flags `--right --profile --continuation --status --pipestatus --terminal-width[=80] --path --logical-path --cmd-duration --keymap[=viins] --jobs[=0] --shlvl`; **no `--dirfd`** — reproduces log item 4 |
| wrap shape, `STARSHIP_SHELL=fdshell` vs `bash` vs `zsh` | raw ANSI vs `\[^[[1;36m\]…` vs `%{^[[1;36m%}…` (stdout a pipe, `cat -v`) — reproduces fact F1 / log item 5 |
| #7435's mechanism on the 1.25.1 binary | with a `custom` module printing `\033[49m\033[K` (the issue's own workaround), the bash row renders `a\[^[[49m\]\[^[[K b…`: the `\x1b[K` opens a wrapper that never closes (no `m`), so the printable ` b` sits inside it — the issue's root cause, on today's binary |
| `starship module --list \| wc -l` | **106** today, **104** on 2026-11-20 (#634 log item 9) — the count moves; §3 quotes both |
| **fact F5, corrected** | the leading `\x1b[J` on the fdshell path **does not reproduce**: on both the `v1.25.1` tag (`print.rs:108-109`) and `main` (`print.rs:165`) that clear-screen is guarded to **fish only**, and today's pty probe (`script -qec`, `cat -v`) shows `^[[J` for `fish` and none for `fdshell`, `bash`, `zsh`, or unset `STARSHIP_SHELL`. Under `TERM=DUMB` (case-sensitive miss) the prompt is full ANSI **without** a leading clear. F5 stands for the **class** it names — a non-SGR CSI reaching a shell's width math, which is what the pty probe and the #7435 row above demonstrate — not as an observation about fdshell's prompt. |
| `docs/advanced-config/README.md` lists | right prompt 7 shells (elvish, fish, zsh, xonsh, cmd, nushell, bash) at :296 + the ble.sh/Flyline note at :298; continuation 4 at :332-337 — both longer than the investigation's version (#201's description says "documented as bash/zsh/PowerShell"); §2.5 cites them as they are |
| `--keymap` consumers | parsed at `src/context/mod.rs:925-927`; on `main` no `keymap` module file, no consumer in the files re-read, no Keymap section in `docs/config/README.md` — consistent with log item 9's "Unknown module". Unchanged upstream; the **fdshell-side** gap closed with #673 on 2026-12-16 (§2.5) |
| the `Shell::Unknown` assignment | `src/print.rs:142` is inside `prompt_with_claude_code`; the ordinary path reaches `Unknown` through `get_shell` (§2.1) |

fdshell-side citations in this file were checked against `master` at this commit:
the two init scripts, `width.rs` and its pins (`width/tests.rs:178`, `:185`, `:218`),
the pty and init suites' flip rows (`starship_pty.rs:351-376` → `:354`,
`starship_init.rs:277-304` → `:282`), the contract pins in `tests/fdcontract.rs` and
`tests/prompt_decorator_pty.rs`, and the README anchors (:32-34, :64-87, :89-99,
:101-105, :107-122, :145-155, :157-169, :171-181, :183-195, :1348-1353, :2492-2506,
:2532-2539). Board records cited: #70, #196 (investigation, epic #201's
`investigation.md`), #197, #198, #199, #200, #201, #619, #634, #635, #636, #637,
#638, #642, #667, #670, #671, #672, #673.
