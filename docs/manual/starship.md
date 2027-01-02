# Starship integration

Path 1, as delivered: a hand-written init script in fdshell syntax,
`safe/fdshell/init/starship.fdshell` (task #635) — because `starship init
fdshell` refuses today, "fdshell is not yet supported by starship" (task
#634's measurement, re-confirmed 2026-11-29 by
[STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §6). That file holds the upstream
ask — `Shell::Fdshell`, the embedded `src/init/starship.fdshell`, the
width-wrapping rule, `--dirfd=N`, the two documented shell lists — and it is a
change list in starship's tree, not work in this repo. This section is the
index and the user-facing summary: every mechanism claim has an owning
paragraph, linked below, and every measurement is task #634's record, consumed
rather than re-run.

## Loading the init script

`source safe/fdshell/init/starship.fdshell` from the startup configuration
([Startup configuration](interactive.md#startup-configuration)) — or, from
an installed package, `source ${pkgs.fdshell}/share/fdshell/starship.fdshell`,
which the home-manager module's `programs.fdshell.enableStarship` (on by
default) emits for you: an
interactive fdshell runs that script before the first prompt, so the
sourcing line installs the hook on every launch. `eval` is the framed
builtin beside `source`, and it is the shape
starship's own init stub prints,
`eval "$(starship init fdshell --print-full-init)"`
([STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.2): today `source` the file,
and that line is what the `eval` bootstrap prints once the upstream arm lands.

With no `starship` to resolve, sourcing changes nothing
(`tests/starship_init.rs::the_guard_leaves_the_shell_alone_without_starship`);
sourcing twice installs the hook once
(`::sourcing_twice_installs_the_hook_once`); a pre-existing `PROMPT_COMMAND`
is preserved, moved to `STARSHIP_PROMPT_COMMAND`
(`::a_pre_existing_hook_is_preserved`). The session key arrives in the one
statement upstream uses — `export STARSHIP_SESSION_KEY="$(starship session)"` —
because an `export NAME="$( … )"` declaration runs the substitution and stores
its output, exactly like a plain assignment (task #667;
`tests/starship_init.rs::the_session_key_comes_from_starship_session`;
LESSONS: "`export` expands the declaration's value through the assignment
substitution pass").

The starship version and config assumptions the user is buying, from task
#634's record on 1.25.1: `starship.toml` is read on **every** `prompt` call,
and `scan_timeout` and `command_timeout` bound starship's own directory scans
and its external-command path; `add_newline` is pure config, with no shell
input. Config reaches starship by `$HOME` discovery or `STARSHIP_CONFIG`, both
names the shell ships to a child — a real decorator answers through host
channels, so every pty row states the ones it depends on (LESSONS: "A real
decorator answers through host channels, so a pty row states every one it
depends on"). The cost, stated once: **one fork per prompt draw**, plus the
per-call config read — measured median 16 ms / p95 18 ms on the measuring host
— which is why the answer to the resident-daemon question is "per-prompt fork
first". The script's own bound is `timeout 2` on both prompt lines: policy,
~100× the measured p95
(pins `tests/starship_pty.rs::a_decorator_killed_by_the_scripts_bound_draws_what_it_printed`
and `::a_silent_decorator_draws_nothing_and_the_shell_keeps_prompting`).

## The environment fdshell exports

`STARSHIP_SHELL=fdshell` — exported so the decorator knows whose answer it is
rendering, and the script's value overrides an inherited one
(`tests/starship_init.rs::the_shell_name_reaches_the_child_as_fdshell`).
Upstream still collapses the name to `Shell::Unknown`, and the only behaviour
fdshell needs the variant for is the delimiter rule
([STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.1).

`STARSHIP_SESSION_KEY` — from `starship session`, set once per session, and
only when unset, so nested shells keep sharing one key
(`tests/starship_init.rs::the_session_key_comes_from_starship_session`,
`::an_inherited_session_key_is_kept`).

`PWD` — kept current by the shell, and the value is the printed path from
`getcwd`; the prompt's `\w` stays the fd's provenance, never a lookup, and the
two agree on every path `cd` can reach. [Variables](language.md#variables) owns the whole
seed rule, and the delivery through a real decorator is pinned by
`tests/starship_pty.rs::the_printed_path_reaches_the_child`.

`SHLVL` — the startup rule owns it: the inherited value parsed as a strict
base-10 decimal, plus one, and nothing else moves it, so a `$( … )` child
answers the same number and a nested shell adds one
([Variables](language.md#variables); `tests/envvars.rs::the_startup_seed_answers_getcwd_and_one`).

The `envfilter` rule — with no rules, `PWD`, `TERM`, `HOME`,
`STARSHIP_SHELL` and `STARSHIP_SESSION_KEY` reach the decorator; the filter is
per **name**, never per value, which is exactly what keeps `TERM=dumb` the
decorator's own rule ([Variables](language.md#variables)).

`TERM=dumb` does **not** silence the prompt, as measured: starship prints its
own placeholder `Starship disabled due to TERM=dumb > ` at exit 0, and the
check is case-sensitive — `TERM=DUMB` renders full ANSI (task #634's record,
corrected by [STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §6). Pinned by
`tests/starship_pty.rs::term_dumb_leaves_the_decorators_own_answer` beside the
delivery pins `tests/envvars.rs::the_filter_is_per_name_so_term_dumb_arrives_untouched`
and `tests/starship_pty.rs::the_names_a_decorator_reads_reach_the_child` /
`::the_printed_path_reaches_the_child`.

## Supported features

The measured mapping (task #634's), written as it stands today; each row names
its owner rather than re-arguing.

| starship feature | status | owner / pin |
|---|---|---|
| `directory` | works through the documented path chain (`$PWD` beats the real cwd, then canonicalize); the fd form is the upstream `--dirfd=N` ask, the `/proc/self/fd/N` form is the fallback **with the caveat** | [The fd hand-off contract for prompt decorators](file-descriptors.md#the-fd-hand-off-contract-for-prompt-decorators) (#200), [STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.4 |
| `git_branch` / `git_status` | works, path-based end to end (`command_timeout` bounds the external command) | [STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.4, #200 |
| `cmd_duration` | works — fdshell computes the span in-process and the script passes `--cmd-duration` through `$CMD_DURATION`; the divergences belong to the owning subsection | [Command duration: `$CMD_DURATION`](interactive.md#command-duration-cmd_duration) (#199) |
| `status` / pipestatus | works — the hook saves `$?` and `${PIPESTATUS[*}]` first, because fdshell lets the hook keep what it changed | `tests/starship_pty.rs::the_status_and_pipestatus_survive_the_pre_prompt_hook`, [The pre-prompt hook: `PROMPT_COMMAND`](interactive.md#the-pre-prompt-hook-prompt_command) |
| `jobs` | works — fdshell reports its recorded background-job count as `$JOBS` and the script passes `--jobs=$JOBS`; the count is the recorded tables, so with `set +m` a finished-but-unreported job still counts until reported | [Jobs: `$JOBS`](interactive.md#jobs-jobs) (#774) |
| `shell` | **divergent** — the name is exported, upstream collapses it to `Shell::Unknown`, and the module renders nothing | [STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.1, #634 |
| `character` | works (`--status` green/red) | #199, #634 |
| `shlvl` | works (module disabled by default; `SHLVL` maintained by the startup rule) | [Variables](language.md#variables), #199 |
| `fill` (needs `--terminal-width`) | works, and fdshell's own width math zeroes **every** CSI — the #7435 class | [Prompt-time expansion](interactive.md#prompt-time-expansion), #640; `tests/starship_pty.rs::the_drawn_prompt_carries_the_decorators_raw_ansi` and `::a_non_sgr_csi_in_the_drawn_prompt_costs_no_width` |
| `add_newline` | works (pure config) | — |
| right prompt | **partial / not targeted today** — the flag works standalone, the redraw exists (#642), the init script installs no `RPROMPT`; the documented shell list is a sign-off item | [STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.5, task #634's decision item 3 |
| continuation prompt | **works** — `PS2` from `starship prompt --continuation` | `tests/starship_pty.rs::the_continuation_prompt_renders_for_a_wrapped_line`, #197, #635 |
| `--keymap` | works — fdshell reports its editing mode as `$KEYMAP` (`viins` insert, `vicmd` normal; a lone `ESC` selects normal, `i`/`a`/`A`/`I` select insert) and the script passes `--keymap=$KEYMAP`; the value is invisible in today's render (upstream collapses the shell name to `Shell::Unknown`) | [Keymap: `$KEYMAP`](interactive.md#keymap-keymap) (#673, #775), [STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.5 |

The module breadth behind the table — the ~104-106 callable modules, both
counts, that [STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §3 quotes — is the
reason the fork option is not the recommendation.

## Accepted divergences from bash

Only the divergences this integration inherits, each pointing at its owner.

- The right prompt and the continuation prompt are documented upstream for a
  **fixed shell list** — seven shells for the right prompt plus the
  ble.sh/Flyline note, four for the continuation, as
  [STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.5 re-read them — and bash's
  own right prompt needs ble.sh.
- `Shell::Unknown` gives raw ANSI, so **fdshell owns the width math**: every
  CSI zero, per-codepoint tables, recorded `\[…\]` regions — starship issue
  **#7435** is the same defect class upstream. [Prompt-time
  expansion](interactive.md#prompt-time-expansion) owns the rule;
  [STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.3 owns the argument.
- The **per-prompt fork plus config read** — the cost stated in
  [Loading the init script](#loading-the-init-script).

Language-level bash divergences this section merely leans on — `COLUMNS`/`LINES`
reaching a child, `PS0` displayed-not-executed, quoted keywords — stay where
they are, in [POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md) and the LESSONS
headings, linked and not copied; that is why this section edits no
compatibility document.

## The recorded decision

Summarised, not re-decided, and the source is named: task #634's `decision.md`,
whose recommendations were answered at its review round and built through epics
#197-#200. **Path 1** — the hand-written init script — was chosen; the script
doubles as Path 2's `src/init/starship.fdshell` content. **Fork or patch:**
ship the **path hand-off** (it works today) with the security caveat attached,
pursue upstream **`--dirfd=N`** as the way to regain the guarantee, and **do
not fork**. **Per-prompt fork first**, resident daemon as the upgrade path
(protocol home #199/#200). The **non-printing delimiter** recommendation is
bash's `\[…\]`, carried by task #634's decision and
[STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.3 — the sign-off list belongs
to the user, and fdshell is served by all three shapes it can be handed: raw,
SGR-wrapped, all-CSI-wrapped.

The caveat in one sentence, with its owner: a hand-off through a **pathname**
gives up the guarantee — *if a tool requires a pathname, understand that the
security boundary has changed* (the guidance is this project's, not the
`openat2(2)` manual page's; [The fd hand-off contract for prompt
decorators](file-descriptors.md#the-fd-hand-off-contract-for-prompt-decorators) owns the full
statement) — and the magic-link proof stands: a decorator resolving with
`RESOLVE_NO_MAGICLINKS` cannot consume the `/proc/self/fd/N` fallback at all.
