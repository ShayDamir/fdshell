## Interactive shell

Run with no arguments, fdshell prompts with `fdshell> ` and reads one logical
input at a time; a construct that is not complete — an open block, an
unbalanced quote, a dangling `&&`/`||`, or a here-document whose body has not
arrived — continues under the `> ` prompt until it closes. A here-document's
body lines are read as continuation lines, **including inside a closed
single-line keyword block**: `for x in a; do cat <<T; done` + `{a,b}` + `T`
buffers the two body lines and prints `{a,b}`, like bash. A group body's
here-document (`{ cat <<T; }`) buffers its body lines the same way and the
buffer runs with the body attached, printing `{a,b}` — the prompt trail and the
output are byte-ident to the keyword-block rows.

A construct opened **mid-run** — `true && { …`, `true && while :; do …`,
`echo a | while :; do …`, `true && f() {` — is incomplete the same way and
buffers under `> ` until its closer arrives: the scan skips such a span inside
its run, so it is the scan's record of the missing closer, never an open block,
that keeps the prompt reading. `true && while :; do` + `echo hi` + `break` +
`done` buffers the three continuation lines and runs as **one** statement,
printing `hi`. A run-start group whose **own** brace closed but whose tail group
did not buffers too — `{ echo a; } && { echo b` (task #401) — because what the
prompt reads is the **statement's** closedness, not the construct's own. The
divergence is what happens at end of input: fdshell executes the buffer it has,
so `echo a; true && { echo g` and `{ echo a; } && { echo b` print `a` and report
`group is missing a closing brace` (rc 1 in a script), where bash parses the
whole line first, runs nothing, and exits 2 — the REPL's rc-1-vs-2 family. A
brace at the very end of input **in command position** joins this family since
task #402 — the byte rule counts the missing byte as an opener boundary, so the
run-start `{`, the mid-run `true && {` and the arithmetic `for`'s
`for ((…)) {` buffer, and the EOF answer is the family's own report (the scan
level's missing-closer for the run-start shapes, the parse layer's for the
 mid-run one, bash naming `{` at rc 2). What stays answered at once is the
 glued/brace-expansion set (`{echo`, `{;`, `{a,b}`, `{}`) and an
 **argument-position** brace (`echo {` prints `{`) — the callers'
 command-position rule keeps those words, in bash and here. A final line with
 **no terminating newline** joins the family too (task #807):
 `printf 'echo x' | fdshell` runs `x`, because bash's readline hands the
 EOF-terminated line to the parser, and only an EOF over an **empty** buffer
 ends the shell — so an incomplete tail (`printf 'if true; then' | fdshell`)
 reports its parse error at rc 0 like every other EOF buffer.

End of input is the `ignoreeof` policy (`set -o ignoreeof`, `set -i`, on by
default when stdin is a terminal): on a **terminal** an EOF prints
``use `exit' to leave`` and the shell keeps reading, so a stray Ctrl+D is
harmless; on a **pipe or file** — script input — the same EOF prints the hint
once per read and the shell exits 0, because a pipe's EOF repeats and
ignoring it would print the hint forever. bash exits 0 silently on that same
pipe (its non-interactive `set -i` is a `set: -i: invalid option` error, so a
bash script never reaches the policy); fdshell keeps the hint, the only
observable that shows the option took effect.

Tab is the completion key (task #647): the editor asks a **provider** — an object-safe
seam whose signature is exactly the buffer, the cursor and the word under the cursor —
and runs the policy on its answer. The three answers are measured against bash 5.3.9 on a
real pty (2026-11-24): **one** candidate is inserted verbatim over the word region, the
trailing space bash adds being the *provider's* append character; **several** add nothing
on the first Tab and print as a list on the **repeat** Tab on the same word, each entry
padded to the longest + 2 columns; **none** adds no byte at all, because bash's default
`bell-style` is `none` — the bell is not a byte the editor emits. The word is the run
**ending at the cursor**, broken by readline's default break set kept whole, so `f a=b` +
Tab completes `b` and the line becomes `f a=beta ` (measured). The engine — matching a word
against a source, the longest common prefix, `menu-complete`, epics #199/#200's daemon
answer — plugs in as another provider under `src/completion/`, **without touching the
editor**; `src/repl/complete.rs` is the input-**completeness** check (is the construct
closed?), a different feature the two never merge with. The rows
(`src/repl/line/editor/tests.rs::one_candidate_replaces_the_word_region`,
`several_candidates_list_on_the_repeat_tab`, `no_candidate_adds_no_byte_at_all`,
`a_word_after_a_break_byte_is_the_word_measured`,
`the_word_ends_at_the_cursor_and_the_tail_stays_measured`) pin fdshell's stream; the seam's
own shape is pinned by `src/completion/tests.rs`. On a **prompt** pty a typed Tab *is* the
completion key (task #643 put the session on the read path): the provider is consulted, and
the null one answers no candidates with bash's measured no-op — no byte, no bell — so
`echo a<tab>b` runs as `echo ab`
(`tests/repl.rs::a_typed_tab_on_a_prompt_pty_is_the_completion_key`), exactly as bash's
readline runs the same typing. The canonical shape — the kernel expanding the Tab so the
printed line reads `a b` — is what the path looks like with no editor on it at all, off a
terminal.

## Startup configuration

An interactive fdshell reads one configuration script before the first
prompt and runs it in the current shell, in fdshell syntax — no separate
configuration language. The file is
`$XDG_CONFIG_HOME/fdshell/config.fdshell` when `XDG_CONFIG_HOME` is set,
non-empty and absolute; a relative value is ignored, per the XDG spec.
Otherwise it is `$HOME/.config/fdshell/config.fdshell`, and with no
`HOME` there is no configuration. The path is resolved once, at startup,
so a configuration that reassigns `HOME` does not re-resolve it.

The load is interactive-only: a run whose stdin is not a terminal, a
`-c` run and a script-file run read no configuration. It runs after the
interactive seed and **before** the history load, so a configuration that
sets `HISTFILE`, `HISTSIZE` or `HISTCONTROL` is honoured by the startup
read. Anything the shell can set from a typed line can be set here:
`PS1`/`PS2`, `shopt` defaults, aliases, functions, `PROMPT_COMMAND`,
exports, and `source` of other files — including the starship init
script ([Starship integration](starship.md)):

```shell
PS1='[config] '
shopt -s histappend
PROMPT_COMMAND='echo ready'
source safe/fdshell/init/starship.fdshell
```

The home-manager module (`homeManagerModules.default`) can generate
this file from `programs.fdshell.extraConfig`, sourcing the installed
starship init when `enableStarship` is on.

A missing file is the common case and stays silent. Any other failure —
an unreadable file, a file over the script cap, NUL bytes, a failing
command, bad syntax — is reported on stderr and the shell prompts
anyway; a prompt can never be ended by startup. An `exit` in the
configuration ends the shell, as it does from a typed line.

A configuration file is code: it runs with the shell's full privileges,
exactly like `source`. There is no sandboxing and symlinks are followed.

## Prompt-time expansion

A prompt is expanded **after** its escape decoding — bash's PROMPTING order — by
**parameter expansion**, **command substitution**, **arithmetic expansion** and
**quote removal**, and the whole stage is gated by the `promptvars` shell option,
which is **on** by default:

```shell
v=V
PS1='[$v|${v}|$(echo hi)|`echo bt`|$((1+1))] '
shopt -s promptvars   # default — draws [V|V|hi|bt|2]
shopt -u promptvars   # draws [$v|${v}|$(echo hi)|`echo bt`|$((1+1))]
```

`PS1` and `PS2` both go through it. Only the run's own bytes are scanned, and
only the **decoder's** products among them: a `\044` or an fdshell-only `\x24`
decodes to a live `$` and expands, while a value provider's answer — `\a`'s bell,
`\d`'s date, `\u`'s username — is pasted verbatim and never re-scanned, and the
decoder's own escape `\$` is not a trigger (`\$v ` draws `$v `). `\` before
`` $ ` " ' \ `` is a quote operator and loses its own byte; before anything else
it keeps it.

`PS4` — the xtrace prefix — goes through the same pipeline **at every trace line**
(bash re-expands it per use), and the `promptvars` shopt gates it exactly as it
gates `PS1`/`PS2`. Two rules are `PS4`'s own, both measured against bash 5.3.9: the
off-terminal rule belongs to `PS1`/`PS2`, so `PS4` expands and draws in `bash -c`;
and a non-toggling `\[…\]` marker escape contributes **nothing** to `PS4`, where
the two prompts draw readline's `\001`/`\002` byte (`a\]b` draws `ab`, while
`a\001b` keeps its byte in both).

Two `PS4` answers differ from bash, deliberately. `${BASH_SOURCE}`,
`${BASH_LINENO}` and `${BASH_COMMAND}` are bash-maintained per trace line there and
ordinary variables here, so an unset one expands empty — `PS4='[${BASH_COMMAND}] '`
traces `[] echo hi` where bash traces `[echo hi] echo hi`
(`tests/xtrace.rs::bash_command_in_ps4_expands_empty_here`). And a `$( … )` inside
`PS4` runs in a forked child that traces its own command, so such a `PS4` prints a
line per nested level where bash prints one
(`tests/xtrace.rs::a_command_substitution_in_ps4_runs_per_line`).

`PS0` (bash ≥ 5.1) is the third variable through the same pipeline and the only one of
the four that is not a prompt: after reading a complete input line and before its
command runs, its value is **expanded** — through this stage, under the same
`promptvars` shopt — and **displayed**, not executed. bash's `NEWS` entry says
"executed"; `man bash`, bash's `eval.c` and the measured behavior all say displayed, and
the difference is observable: `PS0='echo FROMPS0'` prints the text `echo FROMPS0`, and
`$?` survives the display (`tests/repl.rs::the_exit_status_survives_ps0`). It goes to
**stderr** as bash writes it, with **no trailing newline**, and there is **no default
string** — unset and set-empty both answer nothing, so the default `PS0` is a no-op. Its
display runs **before** the command counter moves, so its `\#` shows the number of the
command it accompanies
(`tests/repl.rs::ps0_shows_the_number_of_the_command_it_accompanies`), and blank lines
are not commands: they get neither a display nor a count. The interactive-only gate is
`PS1`/`PS2`'s — nothing off a terminal — and so is the marker policy: a stray `\[…\]`
keeps its readline byte exactly as bash's display does, while a **toggling** pair is
consumed as a record split here, where bash's raw display prints its two bytes
(`tests/repl.rs::a_toggling_marker_contributes_no_bytes_in_ps0`).

Three `PS0` answers differ from bash, and the pins record fdshell's: a **parse error**
is reported **after** the display (bash shows no display for a line it cannot parse —
`tests/repl.rs::ps0_shows_before_a_parse_error_is_reported`), the verbose echo follows the
display because fdshell echoes at execution time (bash echoes at read time, so its echo
comes first — `tests/repl.rs::ps0_shows_before_the_verbose_echo`), and `$?` after a
`$( … )` inside `PS0` is the substitution's status — the expansion stage's rule, shared
with `PS1`/`PS2`, where bash keeps the command's own status
(`tests/repl.rs::a_command_substitution_in_ps0_runs_per_use`).

Nothing else expands here: **no tilde expansion**, **no pathname expansion**, **no
field splitting** — `~ `, `* `, `a  b `, `a;b `, `a|b ` draw verbatim — and quote
characters are **data**: they survive and they do not protect, so `"$v" ` draws
`"V" `. `$*` joins with the first `IFS` byte and `$@` **space**-joins (`IFS=,`, two
positionals, `[${*}|${@}] ` draws `[a,b|a b] `), and fdshell's own `%name` fires
here too: `[a%CWD] ` draws the fd variable's number, where bash draws `%CWD`.

A **failing** expansion — `set -u` and an unbound `[a$nope] `, an unclosed `$( `
or `$(( ` — is reported on stderr, the prompt is drawn as its **unexpanded** text,
and the shell keeps reading: a prompt can never end a session. The capture limit
applies to a prompt's `$( … )` exactly as it does anywhere else (`MAX_CAPTURED`,
`set --stdout-capture-limit`); in the prompt path an over-cap substitution follows
the same rule, report and keep prompting.

The cost is one **fork per prompt drawn** for every `$( … )` or backtick in a
prompt — arithmetic and parameters stay in-process — so a prompt with a command
substitution forks each time it is drawn. Measured on this host 2026-11-27 (32
cores, load 8–18 during the session): an in-process expansion — a parameter plus
arithmetic — is **on the floor**, a prompt that forks costs **≈0.85 ms per
prompt** and **≈1.8 ms** once a run is long enough for the harness to stop
dominating it (1000–2000 prompts), and that is the fork **with the capture
path**; execing a real program on top of the fork adds nothing measurable. A
pre-prompt hook that runs a **builtin** is on the floor, the same hook running an
external command — a fork and an exec with no capture — costs **≈0.3 ms** at 201
prompts (**≈1.2 ms** at 2000), and the duration name's two clock reads are on the
floor, exactly as its section says. Only the delta between two harness runs is
pinnable — medians over 13 runs of 201 prompts through a pty harness, spreads in
task #657's attachments, and the harness's own fixed cost is ~99% of a 201-prompt
absolute; see LESSONS: "A test that measures wall-clock under load cannot pin the number"
Keeping those resident is epic #199's question; epic #198's width math reads the
**expanded** record, since the bytes drawn are the expanded ones.

That question is answered **defer**, on criteria fixed before measuring: implement
now only if the fork dominates what a real decorator pays per prompt, and it does
not. A decorator that reads its config and scans the path on every call costs
**≈22 ms per prompt** on this host, of which the fork-and-capture number above
(~1.8 ms) is ~8% and its per-call config read ~3% — the sensitivity of the
single-call floor to a default-sized config — so the resident shape saves the
small part and pays only for a decorator that **caches state**, a different claim,
one epic #200's fd contract would have to carry. The protocol itself is cheap: one
`sendmsg` + `recvmsg` round trip measured **≈55 µs**, ~30× under the fork, and the
`SCM_RIGHTS` fd attached to it is free within the spread. What the numbers add is
the caveat: the readiness convention runs every ready arm in a **forked child**
(≈330 µs per round trip, 6× the syscall pair), so only a server that blocks in
`recvmsg` keeps the win. A daemon's costs are not per-prompt ones — lifecycle (a
dead daemon answers *nothing*, where a killed fork keeps the bytes it printed), a
protocol spec that does not exist yet while the primitives do, and the
EOF-completion rule below, since a resident server is by definition a holder that
never closes and prompt completion then leans on the task that owns making that
stall cheap. The init script (epic #201 / #635) runs either way, and what would
flip this record is a decorator that caches.

fdshell's accepted divergences from bash for this layer, all owned by task #623,
each pinned by the row named after it: the identity escapes `\s`, `\v`, `\V` and the
default `PS1` draw **fdshell's own program name and version** (`fdshell-0.1.0$ `
where bash draws `bash-5.3$ ` — `tests/repl.rs::default_prompt_is_drawn_on_a_terminal`,
`src/repl/prompt/value/shell/tests.rs::s_follows_the_program_name_and_its_setter`,
`src/repl/prompt/value/shell/tests.rs::v_and_full_version_draw_the_crates_own_version`);
off a terminal `\l` draws its **escape text** where bash prints `tty`
(`src/repl/prompt/value/shell/tests.rs::a_pipe_stdin_has_no_tty_name_so_the_escape_stays_literal`);
`\!` counts the **history list** plus one and `\#` counts the commands this session ran,
so the two answer the same number only while the list is empty — which is what the row
pins, since it sets no `HISTFILE`; once the list is not empty they split, exactly as bash's
numbers do (`tests/repl.rs::the_command_counter_counts_commands_and_no_blank_line`,
`tests/history.rs::the_two_counters_split_once_the_list_is_not_empty`); `\xHH` is
**fdshell's extension**, bash measuring `\x41` literal (task #616's decision D1,
`tests/repl.rs::a_hex_escape_in_the_prompt_is_drawn_as_its_byte`); `\D{…}` is
**unrecognised** here, so its escape text is drawn where bash renders its strftime
value (`tests/repl.rs::an_unrecognised_brace_escape_is_drawn_as_its_text`); `\w` and
`\W` answer the **provenance `cd` recorded** and draw their escape text when it names
no path, where bash draws its logical `$PWD`
(`tests/repl.rs::an_origin_without_a_path_draws_the_escape_text`,
`src/repl/prompt/value/cwd/tests.rs::the_home_prefix_becomes_a_tilde`); a **decoded NUL
reaches the prompt**, where bash's prompt writer drops the byte
(`tests/repl.rs::a_decoded_nul_is_drawn_as_a_nul`,
`src/repl/prompt/render/expand/tests.rs::a_nul_splits_the_run_and_is_pasted`); and a
failing expansion is reported in **fdshell's report style** — the shape above is
bash's, the words are not (`tests/repl.rs::nounset_in_a_prompt_reports_and_keeps_the_shell`).
Nothing here decodes escapes for a prompt it did not draw: the decoder serves the four
drawers `PS1`, `PS2`, `PS4`, `PS0`, and `PS3` is read by the `select` loop
instead (task #870: bash's `select` reads `PS3` and defaults it to its `#? `
menu prompt, printed verbatim on stderr, fresh each iteration).

The **display width** of a prompt adds its own accepted divergences, owned by task
#640 (epic #198), each pinned by the row named after it: an escape sequence inside a
counted run contributes **0 columns** where bash counts its bytes — the starship
#7435 defect class (`src/repl/prompt/width/tests.rs::an_sgr_sequence_is_zero`,
`src/repl/prompt/width/tests.rs::a_non_sgr_csi_is_zero`,
`src/repl/prompt/width/tests.rs::an_incomplete_csi_cut_short_by_an_esc_is_measured_first`,
measured against bash 5.3.9 on 2026-11-23); the width tables are exactly the ranges
the boundary rows pin (ASCII/Latin-1 one column, combining marks zero, East Asian
Wide/Fullwidth two, invalid bytes one per byte), and codepoints off the lists — the
whole supplementary plane — answer one column where bash answers two
(`src/repl/prompt/width/tests.rs::a_supplementary_codepoint_counts_as_one`); there is
no UAX #29 grapheme clustering and no new dependency; and a decoded NUL inside a
counted run counts **one** column
(`src/repl/prompt/width/tests.rs::a_decoded_nul_in_a_visible_run_is_one`). Byte values
the width math owns; the cursor unit and the redraw are #642's.

The input side of epic #198 decodes the bytes a terminal sends, and a well-formed
UTF-8 sequence is **one** key — the same unit the width math counts, so the two
layers never disagree about where a character ends — while a byte that is not part
of one is **its own** key, the byte-fallback rule above. The C0 band and DEL are
reported **by byte value**: Tab is `Ctrl+I`, Enter is `Ctrl+M`, Backspace is `DEL`
on most terminals and `Ctrl+H` on others, and `ESC` is `Ctrl+[`, so the bytes cannot
tell which key was pressed and the policy layer binds byte values, exactly as
readline builds its keymap
(`src/repl/line/keys/tests.rs::tab_and_carriage_return_keep_their_byte_values`,
`src/repl/line/keys/tests.rs::del_is_byte_named_and_the_byte_below_it_is_not`,
`src/repl/line/keys/tests.rs::a_decoded_surrogate_is_not_a_character`). Named keys
are only the exact spellings the decoder lists — the four arrows, `ESC [ H` and
`ESC [ 1~` for Home, `ESC [ F` and `ESC [ 4~` for End, `ESC [ 3~`, `ESC [ 5~`,
`ESC [ 6~`, and a lone `ESC`, decided when the source says nothing more is coming
(`src/repl/line/keys/tests.rs::the_four_arrows_are_named`,
`src/repl/line/keys/tests.rs::a_lone_escape_is_decided_at_the_end`,
`src/repl/line/keys/tests.rs::an_escape_split_across_two_reads_completes_the_key`).
**Everything else the escape grammar recognizes is unknown** and passes through as
literal bytes, one key per byte — readline's documented default, since
`skip-csi-sequence` is unbound by default and an unbound CSI inserts its stray
characters into the editing buffer. Measured against bash 5.3.9 on 2026-11-24,
bash *drops* an unknown `\e[E` because its own keymap binds the CSI prefix, inserts
a mouse report's payload characters (`echo a\e[MABb` runs as `echo aABb`), and
consumes a bracketed-paste marker to draw the paste in reverse video — those are
bash's *bindings*, not its decoder's answer, and fdshell binds nothing yet, so
`ESC [ 1;5D`, `ESC [ 2~`, `ESC [ 200~` and a mouse report each answer their own
bytes (`src/repl/line/keys/tests.rs::a_modified_csi_is_unknown_to_the_named_table`,
`src/repl/line/keys/tests.rs::a_bracketed_paste_marker_is_an_unknown_sequence`,
`src/repl/line/keys/tests.rs::a_mouse_report_ends_at_the_final_byte`). Bracketed
paste, mouse reporting and the string sequences (OSC/DCS/SOS/PM/APC) stay out of
v1 for one reason: they need a payload or terminator state the v1 grammar does not
have, and the pass-through rule already gives them an honest answer. A second `ESC`
always starts a new sequence, so an incomplete run answers its own bytes first
(`src/repl/line/keys/tests.rs::a_second_escape_starts_a_new_sequence`), and the
decoder keeps nothing to itself across a read: the bytes it did not take go back to
the stdin buffer the line reader and the `read` builtin share
(`src/repl/line/keys/tests.rs::the_shared_buffer_answers_before_any_syscall`,
`src/repl/line/keys/tests.rs::what_the_decoder_did_not_take_goes_back_to_the_buffer`,
`src/repl/line/keys/tests.rs::nothing_rests_in_the_decoder_at_a_yield_point`).

The prompt session (task #643) is what the REPL's read path is on a terminal. It enters raw
mode at the **start of one prompt** — `VMIN=1`/`VTIME=0`, no `ISIG`/`ICANON`/`IXON`,
no `ECHO`, `OPOST`/`ONLCR`/`IEXTEN` left alone (`IEXTEN` keeps Ctrl+`V` working as the
driver's `VLNEXT` quote) — and restores the terminal **before the line is handed
on**, on every exit: the accept, the end of input, a degraded termios read, a failed restore,
and the `exec` line that replaces the shell
(`tests/repl.rs::termios_is_the_baseline_after_a_line_that_runs_a_child`,
`tests/repl.rs::termios_is_the_baseline_when_the_session_execs`,
`src/repl/line/session/tests.rs::the_restore_happens_on_every_exit`). Everything the prompt
layer forks — a command substitution in `PS1`, and `PROMPT_COMMAND` at the seam this
section's last part binds — run before raw mode is entered, so no forked child inherits it;
if a hook ever moves inside the session it must restore first. From the first key the
**editor owns the echo** — the kernel's is off — and the accept's newline is the session's own
byte, rendered as CRLF by the terminal's `ONLCR`
(`src/repl/line/session/tests.rs::the_accept_newline_is_the_sessions`,
`tests/repl.rs::the_echo_is_the_editors_on_a_tty`). Bytes are fed to the decoder **one at a
time** so the putback stays bytes; the poll is asked only when the decoder still holds
undecided ones, and what it answers decides whether the feed continues or `finish()` speaks
(`src/repl/line/session/tests.rs::a_lone_escape_is_decided_when_the_poll_says_nothing_is_ready`,
`src/repl/line/session/tests.rs::an_unterminated_escape_waits_for_the_next_read`). The signal
and flow-control keys are ordinary keys now that the driver no longer consumes them, and three
of them are bound on their byte value, because bash binds them there too — its `bind -p` does not
list `C-c` at all, readline answers that key itself. Ctrl+`D` is `delete-char-or-eof`: the
**empty** line's EOF half came with #643 and has not moved (the editor decides the emptiness, the
session decides the EOF), and the other half deletes the unit under the cursor — while at the end
of a line with text there is nothing under it, so the key is silent, the editor's bell being off,
and the line runs
(`src/repl/line/editor/tests.rs::ctrl_d_on_an_empty_line_is_the_callers_eof`,
`src/repl/line/session/tests.rs::ctrl_d_on_a_line_with_text_is_still_a_noop`,
`src/repl/line/editor/tests.rs::ctrl_d_deletes_the_unit_under_the_cursor`,
`tests/repl.rs::ctrl_d_deletes_the_unit_under_the_cursor_and_nothing_at_the_end`). Ctrl+`L` clears
with this box's terminfo `clear` — `\E[H\E[2J`, both ANSI-standard, so members of the hardcoded
set — and repaints the prompt, the buffer and the cursor
(`src/repl/line/editor/tests.rs::ctrl_l_clears_and_repaints_the_line`,
`src/repl/line/editor/tests.rs::ctrl_l_with_the_cursor_mid_line_repaints_and_returns_to_it`,
`tests/repl.rs::ctrl_l_clears_and_repaints_the_prompt_and_buffer`). Ctrl+`C` is the one key whose
answer the editor does not own: it answers a **flag**
(`src/repl/line/editor/tests.rs::ctrl_c_is_the_sessions_answer_not_the_editors`) and the **trap
table** decides — the ignore form is silence and the line continues, the default and an action are
the caret, the newline, the action and `$?` 130, with the buffer abandoned — measured against bash
5.3.9 on this host 2026-11-25. The decision is pinned in-process
(`src/interrupt/tests.rs::the_table_answers_for_int_and_the_answer_is_the_decision`,
`src/interrupt/tests.rs::the_struck_answer_sets_the_number_bash_measures`,
`src/interrupt/tests.rs::the_raise_goes_through_the_handler`), the order at the session
(`src/repl/line/session/tests.rs::ctrl_c_ends_the_prompt_when_the_policy_answers_struck`,
`src/repl/line/session/tests.rs::ctrl_c_is_silent_when_the_policy_answers_silence`,
`src/repl/line/session/tests.rs::ctrl_l_bytes_reach_the_wire_through_the_write_seam`), and the
whole shape on a real pty
(`tests/repl.rs::ctrl_c_at_an_empty_prompt_is_the_shells_answer`,
`tests/trap.rs::a_trapped_ctrl_c_echoes_the_caret_then_runs_its_action`,
`tests/trap.rs::an_ignored_ctrl_c_adds_nothing_and_the_line_continues`). The caret and the newline
are the session's own bytes, written while raw mode still owns the screen, and the trap runs
**after** the restore: no forked child may inherit raw mode. Ctrl+`S` and Ctrl+`Q` stay at the
map's insert default — flow control is off in raw mode, so those two bytes are only ever keys —
and the binding table is pinned as a set
(`src/repl/line/editor/tests.rs::the_map_names_the_keys_its_owners_bind`).

What this layer does is keep the terminal: it hands the terminal to the job it puts in
the foreground and takes it back when the job stops or finishes, and it gives every job its
own process group — task #18, "Job control: the terminal, the groups, `fg` and `bg`" above —
so a Ctrl+`C` during a foreground job's run is the kernel's to route: it goes to the job's
group, and the shell sees its own `SIGINT` only when it holds the terminal itself. Off job
control a child stays in the shell's group, which is what bash does there too, and the
prompt session's rules above are the whole story. A `SIGINT` **delivered** while the shell
waits at the prompt is where fdshell
and bash part ways: the blocked read is not interrupted (measured 2026-11-25), the handler only
flags, and the action runs at the next command boundary while the typed line survives — recorded in
`POSIX_COMPATIBILITY.md`, and no row here asserts child-side signal delivery.

No session runs at a `read -p` prompt — nothing there takes raw mode — so the terminal `read -p`
hands back is the terminal it found (`tests/read.rs::a_read_p_prompt_leaves_the_tty_cooked`).

The editor core (task #642) is a **pure state machine — keys in, bytes out**: the
buffer is the decoder's own key-units and the cursor is a **unit index**, so a
movement never re-derives the UTF-8 rule and the geometry and the prompt width ask
the width module the same question per unit — a wide codepoint moves the cursor two
columns (`src/repl/line/editor/tests.rs::a_wide_char_moves_the_cursor_two_columns`),
a byte-fallback byte one (`src/repl/line/editor/tests.rs::a_byte_fallback_unit_counts_one_column`).
The primitives it emits are **hardcoded** — `\x08`, `\x1b[C`, `\x1b[A`/`\x1b[B`,
`\r`, `\x1b[K` — because the crate is `no_std` and has no terminfo: those five are
what bash emits on this host and every ANSI terminal understands them, `TERM=dumb`
and the Linux console included. **Insert-char and delete-char are not** among them,
being the pair a dumb terminal may lack, so every edit is one algorithm: move to the
first changed column, reprint the tail, erase what the tail left, move to the cursor.
bash's byte stream is therefore the *layout* oracle — where the cursor lands, where
the line wraps — and never the byte oracle: where the streams differ it is bash's
insert-char or its own cost optimizer. Two layout facts are measured, not inferred:
a terminal that answers `0` columns lays out at **80**
(`src/repl/line/editor/tests.rs::a_zero_size_terminal_is_the_measured_eighty_columns`),
and the last column of a row is the **pending wrap** — the cursor is already on the
next row
(`src/repl/line/editor/tests.rs::the_row_boundary_at_exactly_the_screen_width_is_the_pending_wrap_measured`).
The kill ring holds **ten** slots, measured on this box on 2026-11-24
(`src/repl/line/editor/tests.rs::the_ring_holds_the_measured_ten_slots_and_drops_the_oldest`);
consecutive kills accumulate into one slot, newest text first, and typing between
kills does not end that — a cursor movement does
(`src/repl/line/editor/tests.rs::consecutive_kills_accumulate_newest_first_measured`).
Raw mode, the read loop and the poll policy are the session's (task #643); Tab is bound
here, to the completion seam (task #647, the paragraph above); Ctrl+D, Ctrl+C, Ctrl+L and
the history are their owners' bindings, and a key nothing is bound to here does nothing
(`src/repl/line/editor/tests.rs::a_key_the_owner_binds_does_nothing_here`).

The size the shell **reports** is data as well: one `TIOCGWINSZ` answer, cached in
the shell state as bash's own last-answer pair (`src/winsize.rs`), and written into
the stores that already own visible names so the existing child-environment path
ships it — `COLUMNS` and `LINES` are **exported**, which bash does not do
(`POSIX_COMPATIBILITY.md`). The cache is invalidated at exactly two points: the
session's seed, where the shell already asks whether stdin is a terminal, and the
command boundary the trap table uses, and only while `checkwinsize` is on — on by
default in both modes, measured on this box on 2026-11-24
(`src/options/tests.rs::checkwinsize_is_on_by_default_and_has_no_short_flag`).
A `0 x 0` answer never overwrites a real size: the layout default is a seed-time
rule
(`src/winsize/tests.rs::a_zero_answer_after_a_real_size_keeps_the_previous_numbers`),
and a user's own assignment survives a boundary that saw no change
(`src/winsize/tests.rs::an_answer_that_matches_the_cache_leaves_a_user_assignment_alone`).
No draw runs a syscall: the editor's width arrives as data, a width that moved
repaints through the redraw path
(`src/repl/line/editor/tests.rs::a_narrower_screen_repaints_the_whole_line`), and a
width that did not move is the pair that keeps it quiet
(`src/repl/line/editor/tests.rs::a_screen_width_that_does_not_change_adds_nothing`).
SIGWINCH is **recorded**, not handled — the handler only flags, and the same consumed
mask serves a `trap … WINCH` action and the shell's own re-read
(`tests/winsize.rs::a_trap_on_sigwinch_and_the_shell_both_get_the_mask`).

The **history list** (task #644) is the structure epic #198's prompt escape already
reads. Every submitted logical input becomes **one entry**, kept as it ran —
verbatim, except a line that history expansion changed, which is stored **expanded**
(measured; that layer is the section below) — in submission order, oldest first,
bounded by `HISTSIZE` — unset answers the
compiled **500**, `0` records nothing at all, and a negative or unparseable value bounds
nothing (`src/history/tests.rs::the_default_bound_keeps_the_newest_end`,
`src/history/tests.rs::zero_records_nothing_and_a_bad_number_bounds_nothing`); an
assignment made mid-session trims the list that is already there, keeping the newest end
(`src/history/tests.rs::an_assignment_trims_the_list_that_is_already_there`). A blank
input is recorded in neither the list nor the command counter, and a run whose stdin is
not a terminal records nothing, as bash's does
(`src/history/tests.rs::a_non_interactive_run_records_nothing`). `HISTCONTROL` is read
live from the variable and its words are separated by **colons** only, unknown words
inert: duplicates are recorded by default, `ignoredups` skips a line equal to the one
**before** it, `ignorespace` skips a line starting with a space, and `ignoreboth` is the
two together (`src/history/policy/tests.rs::duplicates_are_recorded_by_default`,
`src/history/policy/tests.rs::the_table_reads_words_separated_by_colons_and_ignores_the_rest`,
`src/history/policy/tests.rs::ignorespace_skips_a_line_that_starts_with_a_space`).
`ignorespace` cannot fire on a single-line input here, because the REPL trims what it
reads — the only accepted divergence the policy layer owns.

`↑` is the newest entry and `↓` walks back down one entry per key, back to the **bottom
slot**: the line that was there before the first movement, an empty one included, and
Enter runs whatever the buffer holds then (both measured). The cursor lands at the end of
a recalled line, so Enter submits the whole thing; at either edge the key does nothing
(`src/history/policy/tests.rs::up_from_the_bottom_is_the_newest_entry`,
`src/history/policy/tests.rs::down_walks_back_to_the_bottom_slot_and_past_it_does_nothing`,
`tests/history.rs::recall_walks_the_list_and_the_run_is_recorded`).

`HISTFILE` is read **once, at startup**, and written **once, at exit** — after the `EXIT`
trap, whose own output saw the old file (measured) — and never per command. With
`histappend` off, which is bash's default in both the interactive and the `bash -c` shape
measured, the file is rewritten **from the list**, the startup read's own lines included;
with it on the file keeps its content and gains only the entries added during the session
(`src/history/file/tests.rs::the_default_replaces_the_content`,
`src/history/file/tests.rs::histappend_appends_only_this_sessions_entries`). A file whose
name was not `HISTFILE` at startup is left alone by the default and written by
`histappend` (`src/history/file/tests.rs::a_file_it_did_not_know_at_startup_stays_and_nothing_to_write_stays_untouched`).
`HISTFILESIZE` unset means no cap, `0` answers an empty file, and a number keeps its
newest lines; the four names are never seeded, so `set` prints none of them until they are
set — bash's bare startup `set` does print `HISTSIZE=500` (measured on bash 5.3.9 on this
host 2026-11-25, and the divergence) — while the values themselves answer as measured
(`src/history/vars/tests.rs::the_four_names_are_not_seeded`,
`src/history/vars/tests.rs::histsize_answers_the_default_when_unset_and_the_number_otherwise`).
A file fdshell creates gets mode `0600`, an existing file keeps its own mode, every entry
line ends with a newline, and the cap counts **entries** where bash counts file **lines** —
the two differ only for an entry holding a newline, since a multi-line input is stored
**verbatim** where bash rewrites its newlines to `"; "` (measured; the other accepted
divergence of this layer) — pinned by
`src/history/file/tests.rs::every_entry_line_ends_with_a_newline_and_the_cap_keeps_the_newest`
and `tests/history.rs::the_file_cap_keeps_the_newest_lines`. Bash is silent about every
file failure — an unwritable file, a directory, a missing path — so fdshell is too: the
write is best-effort and reports nothing
(`src/history/file/tests.rs::the_policy_answers_through_the_file_layer_too`,
`tests/history.rs::end_of_input_writes_the_list_at_the_end`).

Two things epic #198 decided to leave out of this layer: `Ctrl+R` incremental search
(decision 4) and the `history` builtin and `fc`, which consume the list and are task
#649's — the next section.

## The list's commands: `history` and `fc` (task #649)

`history` reads the list in **its own numbering** — one line per entry, the number
right-aligned in five columns, two spaces, then the entry's bytes, oldest first
(`src/intercept/history_cmd/display.rs`,
`tests/history.rs::history_lists_the_list_in_the_numbers_the_arms_draw`), and
`history n` prints the **last** `n` entries with their own numbers
(`…::history_with_a_count_prints_the_newest_end`). The mutators are the list's own, and
none of them restates the entry policy — recording, `HISTSIZE` and `HISTCONTROL` stay in
`src/history/`, and `-s` and both read paths append through the same door the REPL uses
(`src/history/commands.rs`):

* `history -c` clears the list **and resets the session's append boundary to 0**, so a
  write after it carries only what comes later
  (`src/history/commands/tests.rs::clear_clears_the_list_and_resets_the_boundary`,
  `tests/history.rs::history_clear_resets_the_append_boundary`);
* `history -d N` removes the entry with that displayed number and renumbers the rest,
  leaving the boundary alone and clamped to the new length; `-d N-M` is a range and
  `-d -N` counts back from the end
  (`…::delete_removes_one_entry_and_clamps_the_boundary`,
  `tests/history.rs::history_d_deletes_one_entry_and_renumbers`);
* `history -s WORDS` drops the command's own entry and appends the operands joined with
  one space, through `HISTCONTROL`, and leaves the boundary where it was (measured: an
  append after it never re-appends a startup line); with **no operands** it leaves the list
  alone, which is bash's own answer
  (`…::push_replaces_the_command_entry_with_the_joined_operands`,
  `…::push_leaves_the_boundary_alone_so_the_append_set_is_the_sessions`,
  `…::push_without_operands_leaves_the_list_alone`,
  `tests/history.rs::history_s_appends_one_joined_entry_through_the_policy`);
* `history -w`/`-a` write the whole list / append the entries from the boundary on — and
  `-a` **advances** the boundary, so a repeat appends nothing twice, while `-w` over an
  empty list still truncates the file to 0 bytes and `-a` with nothing to append creates
  nothing, both as bash does
  (`…::write_to_writes_the_list_and_append_writes_the_session`,
  `…::append_advances_the_boundary_so_a_repeat_appends_nothing_twice`,
  `…::write_over_an_empty_list_truncates_and_append_creates_nothing`);
* `-r`/`-n` read the file in as new entries, `-n` skipping the lines the startup read
  already brought — bash skips the file's first `history_read` **lines**, so an entry
  holding a newline diverges from it the way the exit write's own count does
  (`…::read_from_reads_the_file_and_n_skips_the_read_lines`,
  `tests/history.rs::history_w_and_a_write_the_list_and_the_session`,
  `tests/history.rs::history_r_reads_and_n_skips_the_read_lines`). A failed write or read
  is the command's (rc 1, where bash is silent), and an unset or empty `HISTFILE` answers
  `history: HISTFILE: parameter null or not set`
  (`…::read_from_reports_a_missing_file`,
  `…::histfile_name_reads_the_name_and_answers_none_for_an_empty_one`).

`fc` is the edit-then-run loop: it takes the entries the operands name (the newest one
other than its own by default), writes them to a `$TMPDIR` file at mode 0600, runs the
editor as a **foreground child**, and runs what the editor left — each line echoed to
**stderr** as it is read, then history-expanded, recorded as **one entry per line** and
run, with the last one's status as the command's (`src/intercept/fc_cmd.rs` and its
submodules; `tests/history.rs::fc_edits_the_newest_entry_and_records_one_entry_per_line`
pins the file byte-for-byte against bash). An editor that exits nonzero leaves `fc` at rc 1
and runs nothing, and with `FCEDIT` and `EDITOR` both unset the editor is `vi`
(`…::fc_answers_the_editor_rows`). An **empty edit** answers rc 0 and an **empty list**
still gets an editor and an empty file, both as bash answers
(`tests/history.rs::an_empty_edit_answers_zero_and_runs_nothing`,
`tests/history.rs::fc_on_an_empty_list_still_runs_the_editor`,
`src/intercept/fc_cmd/tests.rs::an_empty_edit_runs_no_line_and_answers_false`). Out-of-range
operands **clamp** the way bash clamps them (POSIX: a first operand past the end becomes the
oldest entry, a last one the newest), and a specification that finds nothing answers
`fc: no command found` (`src/intercept/fc_cmd/tests.rs::an_out_of_range_specification_clamps`,
`the_defaults_take_the_newest_end`, `a_reversed_pair_walks_from_the_newest_end`); an edited
line whose designator finds nothing prints its message and the loop goes on
(`…::a_line_whose_designator_finds_nothing_reports_and_the_loop_goes_on`). The edit file
is named with a random suffix (not a pid and counter) and, after the editor runs, the
re-read is fd-validated — the re-opened file must be the created file itself or a regular
file owned by the effective uid, opened without following symlinks — with the content read
from that fd (`src/intercept/fc_cmd/edit/validate.rs`,
`tests/history.rs::fc_symlink_swap_refuses_and_runs_nothing`).

The accepted divergences, all of them subsets: `history -p` (expansion print) is #21's
surface and `--help` is the invalid-option row; a count word after a flag word is bash's
`too many arguments` while a count after `-c` is ignored, and the mixed rows
(`history -s foo -c`) follow fdshell's precedence (a file flag, then `-s`, then `-c`,
then `-d`) rather than bash's own order; `fc` reads **numbers only** — no `-s`, no
`old=new`, no string specification — and answers `no command found` for anything else;
`fc -l` numbers entries `1...len` where bash carries a `history_base` that grows with the
trimmed entries (the list's own numbering is #644's); `fc`'s re-read refuses a swapped-in
symlink, directory, or foreign-owned file at rc 1 and runs nothing where bash follows the
name and runs whatever it finds (`tests/history.rs::fc_symlink_swap_refuses_and_runs_nothing`,
`src/intercept/fc_cmd/edit/validate/tests.rs::a_foreign_owned_regular_file_is_refused`); and bash's `history` listing prints
the `history` command's own entry too, which fdshell does as well because its record point
is the same one bash's is. The **status** of the usage class differs too: bash answers rc
**2** for `history -x` and `history abc` (and rc 1 for `-an` and `-d 9`, which fdshell
matches), while fdshell answers **1** for both through the same `parse error` frame the
`sendmsg`/`timeout` intercepts use (`src/intercept/dispatch.rs`) — the frame's headline is
part of that precedent, and matching bash's 2 would need a variant per command.

## History expansion on the interactive line (task #21)

`!!`, `!n`, `!-n`, `!string`, `!?string[?]`, `!#`, `!$`, `!^`, `!*` and `^old^new` expand on the
interactive path (`src/history/expand.rs` and its submodules), each carrying the word designators
`:n`, `:$`, `:^`, `:*`, `n-m`, `n-$` and the modifier chain `:h`, `:t`, `:r`, `:e`, `:q`, `:x`, `:s`,
`:gs`; every rule in the layer is one measurement of bash 5.3.9 on this host (2026-11-30) and of bash
5.3.20 (2026-12-05, a seeded list and one designator per session for everything the word grammar
owns), from the event numbers the startup read brings
(`src/history/expand/tests.rs`) through the masks — single quotes, escape pairs, a word-start `#`, a
`!` before whitespace, `=` or `(` — to the quick substitution's own rules
(`src/history/expand/quick/tests.rs`). The two grammars meet once: a name run stops at the
punctuation they own (`- : $ * % ^ # @` and `. = , ! ? / ~ [ }`) and the tail parses from there
(`src/history/expand/scan/tail/tests.rs`). Words are whitespace runs with their source bytes kept —
a quoted span, an escape pair, a `""` span, a backtick run or a `$( … )` stays one word — and the
break set is the tokenizer's, so a lone `;` is a word of its own (`src/history/expand/words/tests.rs`);
a pick that lands past the end, a reversed range or one running past the end names the designator as
typed, colon included (`src/history/expand/words/select/tests.rs`). The chain runs left to right on
the **whole selection as one string**, with one exception: the quoting steps quote the final text, so
only the last quoting shape in the chain survives (`src/history/expand/modifiers/tests.rs`,
`src/history/expand/modifiers/geometry/tests.rs`), and a substitution takes any single-byte
delimiter, whose last one may be left off — then its new part runs to the end of the line. `!#` is
the arm that names no entry: the line being typed, as far as the designator has reached, its bytes
kept as typed (`src/history/expand/designate/tests.rs`,
`tests/history.rs::the_current_line_designator_answers_the_line_so_far`). An arm whose run is empty
opens the grammar to the end of the word and names no event, so bash's answer stands: `echo !-x`,
`echo !?%` and `echo !-` each answer `event not found`, the message naming the whole word
(`src/history/expand/scan/tests.rs::an_empty_run_opens_the_grammar_to_the_word_end`), and an empty
`old` — bash's `^^` form, or an empty `:s//x/` — answers `no previous substitution`
(`src/history/expand/quick/tests.rs::the_two_answers_when_nothing_matches`,
`src/history/expand/modifiers/tests.rs::the_substitution_steps`). The gate is the `histexpand` option
(`set -H`, `set +H`, `set -o histexpand`), seeded **on a terminal only** like `ignoreeof`, so a pipe
and a `-c` run stay inert (`src/options/tests.rs`,
`tests/history.rs::the_piped_and_c_runs_are_inert`). A designator that finds nothing runs nothing,
records nothing and leaves `$?` alone
(`tests/history.rs::a_failed_designator_runs_nothing_and_moves_nothing`), and a **bad word
specifier** is the same nothing at the word layer
(`tests/history.rs::a_bad_word_specifier_runs_nothing_and_moves_nothing`); a changed line is printed
before it runs, and the list stores the expanded text
(`tests/history.rs::the_arms_expand_and_the_list_stores_the_expanded_text`).

Five measured divergences are accepted. A **multi-line** input — a block, a here-doc — is read whole,
so the print of a changed line lands after the read, where bash prints each line as it reads it
(`tests/history.rs::a_block_line_expands_before_the_block_runs`); the storage side of the same fact,
bash's `"; "` rewrite, is the divergence above. A heredoc's **delimiter line** is not body data here —
the region the scan hands over ends at its start — so a designator on it expands, and `cat
<<!FOUNDSTART` with `!FOUNDSTART` under it prints and stores both lines rewritten, where bash prints
and stores only the command line and keeps its delimiter line verbatim
(`src/history/expand/tests.rs::the_line_at_a_regions_end_is_the_delimiter_line`); the run's effect is
the same on both shells, since the rewritten delimiter no longer matches the word and both report the
unclosed here-doc. A **failing middle line** drops the whole input here: bash reads a line whose
designator finds nothing, reports it and runs the rest of the construct without it, while fdshell runs
nothing and records nothing — but a line it had already changed keeps its print, and that print lands
before the message (`tests/history.rs::a_failing_line_keeps_the_print_of_the_line_before`). A **byte
the modifier chain does not know** stops the designator here, and its bytes are copied verbatim:
`echo !1:1:2` answers word 1 with the `:2` kept and runs it, where bash reports its own
`2: unrecognized history modifier` and runs nothing
(`src/history/expand/tests.rs::a_byte_the_chain_does_not_know_is_copied_verbatim`), and
`echo !1:gx/a/x/` answers the event whole with the rest kept, where bash reads a lone `g` as a
modifier of its own and applies the `x` that follows
(`src/history/expand/scan/tail/tests.rs::a_letter_the_chain_does_not_know_stops_it`).
`HISTSIZE=0` bounds what
the list *records*, so the list expansion reaches still holds the previous row and `!!` answers it,
where bash empties the list and answers `event not found`
(`tests/history.rs::histsize_zero_answers_the_previous_event`). And the names stay names: the option
table has no `no`-prefix rule and `histexpand` is not a `shopt` name, so both answers are the options
layer's existing messages, worded as fdshell words them (`tests/history.rs::the_names_stay_names`).

## The pre-prompt hook: `PROMPT_COMMAND`

bash ≥ 5.1 runs the value of `PROMPT_COMMAND` as a **command list** just before it draws the
primary prompt, and fdshell runs it the same way — the only name in the prompt-time namespace
that is *executed*; `PS0` and the prompts are displayed (`PS0` is expanded and printed, never
run, and LESSONS: "`PS0` is displayed, not executed, and its drawer answers are measured per
stream"). The runner is the one a typed line uses, once per value, in bash's order: the array
form's elements by numeric index, and the scalar as element 0 of the same variable
(task #422's one namespace) — `PROMPT_COMMAND='echo scalar0'` then
`PROMPT_COMMAND[1]='echo e1'` prints `scalar0` first
(`tests/repl.rs::the_array_form_runs_its_elements_in_index_order`). A sparse store runs only
the elements it has, and an empty element runs nothing
(`src/repl/prompt/command/tests.rs::a_sparse_store_answers_only_its_elements`,
`src/repl/prompt/command/tests.rs::an_empty_element_runs_nothing`). Unset answers nothing, and
a value set to the empty string answers nothing and leaves `$?` alone — bash requires a
non-null value — so no fork happens for it either
(`src/repl/prompt/command/tests.rs::unset_answers_nothing`,
`src/repl/prompt/command/tests.rs::a_set_empty_value_answers_nothing`).

The gate is the prompt layer's own: the hook runs **only in an interactive shell**, in both
shapes — off a terminal nothing runs, and an inherited value in a `bash -c` run answers
silence on either stream, measured on both sides
(`tests/repl.rs::the_hook_runs_only_in_an_interactive_shell`,
`src/repl/prompt/command/tests.rs::the_gate_is_the_cached_interactive_flag`). The
`promptvars` shopt gates the *expansion*, not the hook: with it off the hook still runs while
`PS1` draws its stored text (`tests/repl.rs::promptvars_off_does_not_gate_the_hook`,
`src/repl/prompt/command/tests.rs::promptvars_does_not_gate_the_hook`).

The hook sits **ahead of** the byte pipeline, so nothing about the record changes. Everything
the hook prints is on the stream, on a line of its own, after the previous command's output
and immediately before the prompt it precedes — bash's layout measured identical — and those
bytes are never counted in the prompt's width, while a `$( … )` inside `PS1` is
(`tests/repl.rs::the_hooks_printed_line_lands_before_the_prompt_it_precedes`,
`tests/repl.rs::the_hooks_printed_bytes_never_join_the_prompt_record`). A blank line is
skipped and the shell prompts again, and that prompt runs the hook too; nothing runs before
`PS2` (`tests/repl.rs::a_blank_line_gets_its_own_hook_run`,
`tests/repl.rs::the_hook_does_not_run_before_the_continuation_prompt`). The hook runs in the
expansion stage, before the prompt session enters raw mode, so no forked child inherits it: a
hook that prints `stty -g` answers the termios snapshot the prompt draws
(`tests/repl.rs::a_hook_child_answers_the_termios_snapshot_the_session_found`).

What the hook is given is the previous command's status: at its first line `$?` and
`${PIPESTATUS[*]}` answer the command and the pipeline that came before it — the save-first
idiom the reference decorators use (`_status=$?` as the hook's first line) works on both
shells (measured 2026-11-26; `tests/repl.rs::the_hook_is_given_the_previous_command_s_status`).
Where the two part is what happens **after** the run: bash puts both values back, so its
prompt's own expansion still reports the previous command, while fdshell lets the hook keep
what it changed and `PS1`'s `$?` answers the hook's last command — the divergence, and the
reason a decorator that needs the status must save it inside the hook instead of relying on
the prompt.

A failing element is reported and the shell keeps prompting — a prompt can never end a
session — and the next element still runs; a failing command is reported by the runner and a
failed parse by the hook's own report-and-continue, and bash tells the same story in its own
words (it names the token and echoes the failing text) and runs on too
(`tests/repl.rs::a_failing_hook_is_reported_and_the_shell_keeps_prompting`,
`tests/repl.rs::a_failing_hook_command_under_errexit_keeps_prompting`). The hook is a run, so
an `exit` inside it ends the shell, on both sides.

`set -e` decides through the existing layer and this adds nothing to it: bash ends the shell at
a failing hook command, while an interactive fdshell prompts on, exactly as it prompts on after
a failing typed line (`tests/repl.rs::a_failing_hook_command_under_errexit_keeps_prompting`).

## The decorator's bounds: failure modes, the capture budget, the bound

A prompt decorator — what a `$( … )` inside `PS1` runs — has five ways to end, and fdshell states
what each one draws. The rules are the prompt layer's because the prompt layer is the layer that
detects them; the pty rows in `tests/repl.rs` are the end-to-end pins and the layer-level facts they
rest on are in `src/cmd_subst/tests.rs` and `src/repl/prompt/render/expand/tests.rs`.

**A decorator that exits non-zero draws exactly what it printed**, empty output included, with no
fallback to the default prompt and no keeping of the previous prompt, and nothing is reported: an
exit code is the shell's convention, not an error (`dispatch_builtin`'s rule). The status lands in
`$?` through the existing expansion-stage rule — `tests/repl.rs::a_decorator_that_exits_nonzero_draws_what_it_printed`
pins the drawing and the silence, and the `$?`/`PIPESTATUS` ordering belongs to the hook section
above (task #653). **An empty prompt is legal**: a decorator that prints nothing draws no bytes at
all and the shell keeps prompting
(`tests/repl.rs::a_decorator_that_prints_nothing_draws_an_empty_prompt`). bash agrees on both.

**The budget is bytes** — the configured capture limit (`set --stdout-capture-limit`, default
`MAX_CAPTURED` = 64 MiB) — not display columns: an ANSI-heavy decorator is long in bytes and short
on screen, because the width math counts display while the cap counts bytes
(`src/cmd_subst/tests.rs::max_captured_is_64_mib`). A decorator must stay inside the configured
limit, and the over-cap rule stands as the prompt-time-expansion section states it — report, draw
the prompt as the unexpanded text, keep prompting — on the `$( … )` in `PS1`
(`tests/repl.rs::an_over_cap_command_substitution_keeps_the_shell`); on the same shape inside
`PROMPT_COMMAND` the report converts instead (task #771): the hook runs on past the failing
command and the element completes on its last command
(`tests/repl.rs::an_over_cap_capture_in_the_hook_is_reported_and_the_prompt_keeps_drawing`).

**A decorator killed by a signal keeps the bytes it printed before it died, and its status carries
the signal half** — `128 + n`, the rendering `$?` shows too
(`src/state/shell_arrays/pipestatus/tests.rs::a_signal_death_renders_as_128_plus_n`). Here fdshell
parts from bash, which is silent: the prompt layer **reports** the killed run, draws what the
decorator printed and keeps prompting, because the detecting layer owns the message — the same shape
as the set-`u`, unclosed and over-cap rows, and the report rides one error variant
(`tests/repl.rs::a_decorator_killed_by_a_signal_is_reported_and_draws_what_it_printed`,
`src/repl/prompt/render/expand/tests.rs::a_run_whose_substitution_was_killed_reports_the_variant`).
The report is keyed on the *rendering*, so a decorator that exits with a number in the band is
reported too — the layer cannot tell them apart and neither can `$?`
(`src/repl/prompt/render/expand/tests.rs::only_the_band_and_the_bound_report`).

**Completion waits for EOF from every holder of the capture pipe.** A decorator that leaves a holder
open — its own background child, a forked probe — holds the prompt until that holder exits, and the
straggler's own bytes join the answer: the order pins the gate, no wall clock
(`tests/cmd_subst.rs::completion_waits_for_every_holder_of_the_capture_pipe`,
`tests/repl.rs::a_decorator_that_leaves_a_holder_open_answers_after_it_exits`). So: **bound the
decorator call.** `timeout` bounds the decorator *process*, and it kills only its direct child — a
grandchild holder is not bounded by it — so a runtime that may leave holders open must not be
captured synchronously: background it (`cmd &>&x;`) and bound the rounds with the `wait … after N`
arm, the shape the event-case recipe above already prescribes
(`tests/wait.rs::an_answered_decorator_that_wont_close_is_answered_by_the_after_arm`, with the arms
in `src/wait/tests.rs::after_arm_fires_when_nothing_ready` and
`src/wait/tests.rs::ready_fd_arm_suppresses_after`). The shell must not sit forever on a decorator
that answered everything but will not close; task #28 owns making that stall cheap.

**The bound itself:** a hung decorator bounded by `timeout` returns at the deadline and the shell
keeps prompting (`tests/repl.rs::a_hung_decorator_bounded_by_timeout_keeps_prompting`), and a
timeout-killed decorator is **reported**, like the signal death — the `timeout` builtin keeps
coreutils silence (its contract; `tests/timeout.rs` pins rc only), so the report is the prompt
layer's and covers the signal half and the bound's status together
(`tests/repl.rs::the_timeout_bound_reports_the_decorator_it_killed`). Plain, non-prompt runs stay
bash-silent on every one of these shapes, and the split is pinned by the `-c` rows
`tests/cmd_subst.rs::a_signal_death_keeps_the_printed_bytes_and_the_signal_half` and
`tests/cmd_subst.rs::the_timeout_bound_answers_124_through_the_capture`.

One grammar trap shared by rows and decorators: inside a prompt `$( … )` quote characters are data
and do not protect, so `$$` and `$PPID` there answer the **main shell's** values, not the
substitution child's — a decorator that addresses a pid that way can kill the shell that is drawing
it (`src/repl/prompt/render/expand.rs`'s module doc, the #620 grammar).

## Command duration: `$CMD_DURATION`

fdshell records, in-process, the span of the input the REPL just ran: a start stamp
taken when the run begins (after `PS0`'s display, where bash's `DEBUG` stamp lands too)
and an end stamp when it finishes, whatever the run returned. That span is the number
the decorator protocol consumes as `--cmd-duration=<ms>`, and it is answered as
`$CMD_DURATION` — whole milliseconds, plain decimal, no sign. bash gets the same number
from a `DEBUG` trap — or `PS0` plus `starship time` on ≥ 4.4 — because neither half can
compute a span inside the shell, so the reference shape pays **two forks per prompt**
plus an epoch start stamp in the environment (`STARSHIP_START_TIME`). fdshell pays two
`clock_gettime` reads, and the init script that consumes this reads a variable.

The name is fdshell's own — it spells the protocol flag, and fish already has this exact
semantic — so no bash-compat claim is made for it. Both stamps come from the **monotonic**
clock, which never runs backwards: a wall-clock jump cannot distort the number, and
bash's realtime epoch-stamp shape has no second name here (the consumer reads a duration,
not a stamp). The value reaches the prompt layer through the stores, so the existing
expansion pipeline answers `$CMD_DURATION` in `PS1`/`PS2`/`PS4`/`PS0` for free, exactly
as `COLUMNS`/`LINES` reach prompts.

Where the mechanism parts with the trap shape is measured, not argued (2026-11-26):
a **multi-command line is one span** (`sleep 0.1; sleep 0.1` answers the sum; bash's
per-command trap re-stamps, so its number is the last command alone); **a blank line
runs nothing**, so nothing is written and the name keeps the value the last real command
left (bash's number grows by the idle time — its stamp is still the last command's
start); and **the value is complete before `PROMPT_COMMAND` runs** — that is what makes
it readable *by* the hook — while bash's number at hook time is time since the hook's
own first command, because its `DEBUG` trap fires per command including the hook's.

The empty cases, pinned: the **first prompt of a session** has nothing to show, so the
name is unset and expands empty; under `nounset` the name is reported when a run
references it as unset (the existing prompt rule — and once any run has happened, the
window closes before the next prompt, so prompts draw the number that run left). A user
assignment lands in the store like any other assignment and stays visible until the
next run overwrites it; `unset CMD_DURATION` takes it away and the next run repopulates.
The write is the store row only: `export -p` lists nothing for it and a child's
environment has no row (the `PIPESTATUS` precedent — a consumer script passes the value
as an argument). Non-interactive runs (`-c`, script files) never write it.

The duration is the span **the shell waited**, and nothing about how the run ended moves
it: a Ctrl+`C` during a command answers the window from stamp to the moment the shell
noticed, exactly like a clean exit (bash reports `130` for the death; fdshell's status
bookkeeping on that path is its own and the number does not care). A `&` job is the same
rule at the other end: the shell did not wait, so the number is the fork, not the
child's runtime. No row here asserts an exact millisecond — sub-millisecond runs answer
`0` — and every window row blocks in a syscall, never a CPU burn.

Pins: `src/cmd_duration/tests.rs` (`both_stamps_or_nothing`, `the_span_is_end_minus_start`,
`the_answer_is_a_plain_decimal`, `the_write_lands_in_the_store_not_the_export`,
`the_answer_does_not_care_how_the_run_ended`) and `tests/cmd_duration.rs`
(`the_first_prompt_of_a_session_has_no_number`,
`the_prompt_draws_the_number_the_last_command_left`,
`a_blocked_syscall_lands_in_the_window`, `a_multi_command_line_is_one_span`,
`a_blank_line_writes_nothing`, `the_hook_reads_the_span_of_the_command_before_it`,
`a_signal_death_is_the_span_the_shell_waited`,
`a_backgrounded_command_is_the_time_the_shell_waited`,
`a_piped_repl_run_writes_and_a_c_run_never_does`,
`nounset_reports_the_unset_name_and_the_prompt_keeps_drawing`). The init script that
consumes the number is a separate story; this section is the mechanism.

## Keymap: `$KEYMAP`

The editing mode the decorator's `--keymap` flag reports (task #673) is the line layer's
state, written at the prompt boundary as the store row `$KEYMAP` and handed to
`starship prompt` as `--keymap=$KEYMAP` (`safe/fdshell/init/starship.fdshell:50`). The
mechanism is the [`$CMD_DURATION`](#command-duration-cmd_duration) one exactly — a
per-boundary write that is complete before `PS1` expands and before `PROMPT_COMMAND`
runs, the store row only (no `export -p` row, no child row), a user assignment winning
until the next boundary and `unset` repopulated the same way — and unlike
`$CMD_DURATION` there is **no first-prompt gap**: the write precedes the first
expansion, so `set -u` never sees the name unset. Non-interactive runs (`-c`, script
files) never enter the read loop and never write it.

The vocabulary is bash's and zsh's `$KEYMAP` spelling — `viins` for the insert mode,
`vicmd` for the normal one — because that is the pair starship's `character` module
matches. **The value is invisible in today's render**, measured on this host 2026-12-16
against starship 1.28.0: upstream collapses `STARSHIP_SHELL=fdshell` to `Shell::Unknown`,
so every keymap value draws the insert symbol, and only `STARSHIP_SHELL=zsh` with
`--keymap=vicmd` draws the normal one. The supplier is therefore honest and becomes
render-visible only when upstream adds `Shell::Fdshell`
([STARSHIP_UPSTREAM.md](../../STARSHIP_UPSTREAM.md) §2.1); the proof of delivery is the
**argument** reaching the decorator, not a difference on the wire.

The mode is live (#775): a lone `ESC` selects the normal mode and the insert-entry
keys `i`/`a`/`A`/`I` select insert (with `a`/`A`/`I`'s cursor placement), so the
write reports the **current** mode — `vicmd` when normal. The mode persists across
prompts (bash's `set -o vi` rule): its home is the shell state, read into each
prompt's editor and written back on every transition, while the write site and the
reported vocabulary stay where they were. The mode keys are live unconditionally —
there is no `set -o vi` gate. In normal mode other printable keys insert nothing;
the full vi command set is a follow-up.

Pins: `src/repl/line/keymap/tests.rs` (`the_reported_values_are_the_keymap_spellings`,
`the_write_lands_in_the_store_not_the_export`,
`a_user_assignment_is_repopulated_by_the_next_boundary`,
`unset_then_a_boundary_restores_the_row`, `the_write_reports_the_current_mode`),
`src/repl/line/editor/tests.rs` (the mode-key rows: `escape_switches_to_normal…`,
`i_enters_insert_at_the_cursor…`, `a_enters_insert_past_the_unit…`,
`capital_a_enters_insert_at_the_end…`, `capital_i_enters_insert_at_the_start…`),
`src/repl/line/session/tests.rs` (`a_lone_escape_is_decided…`,
`a_prompt_started_in_normal_keeps_letters_noop_until_i`,
`escape_in_normal_writes_no_second_mode`), `tests/starship_init.rs`
(`the_prompt_holds_the_decorator_call`) and `tests/starship_pty.rs`
(`the_keymap_reaches_the_decorator_as_an_argument`, and — the paced row, whose `ESC`
is its own read — `a_lone_escape_reaches_the_decorator_as_vicmd`).

## Jobs: `$JOBS`

The background-job count the decorator's `--jobs` flag reports (task #774)
is the number of jobs the shell still **records**, written at the prompt
boundary as the store row `$JOBS` and handed to `starship prompt` as
`--jobs=$JOBS` (`safe/fdshell/init/starship.fdshell:50`). The mechanism is
the [`$KEYMAP`](#keymap-keymap) one exactly — a per-boundary write that is
complete before `PS1` expands and before `PROMPT_COMMAND` runs, the store
row only (no `export -p` row, no child row), a user assignment winning
until the next boundary and `unset` repopulated the same way — and unlike
`$CMD_DURATION` there is **no first-prompt gap**: the write precedes the
first expansion, so `set -u` never sees the name unset. Non-interactive
runs (`-c`, script files) never enter the read loop and never write it.
The value is a plain decimal count — no sign, no unit.

The count is the number of jobs **recorded** in the two tables, named plus
anonymous (`named_len() + anon_len()`): a pure length computation, no
syscall and no pidfd probe. The write sits after the prompt-boundary
job-status reap, so in monitor mode — the interactive default — a prompt
counts live jobs, stopped jobs included. With `set +m` the reap does not
happen, so a finished-but-unreported job still counts until `jobs` or
`wait` reports it — exactly what the `jobs` listing shows, so the supplier
is consistent with the shell's own model of "recorded". Bash has no
`$JOBS`; fish's `STARSHIP_JOBS` is hook-local, computed by the init script,
because neither shell maintains the count — fdshell does, so this is a
shell-maintained supplier like `$CMD_DURATION` and `$KEYMAP`.

Pins: `src/job_count/tests.rs` (`an_empty_shell_writes_zero_in_the_store_only`,
`both_tables_count_and_a_removal_moves_the_next_boundary`,
`a_user_assignment_is_repopulated_by_the_next_boundary`,
`unset_then_a_boundary_restores_the_row`), `tests/starship_init.rs`
(`the_prompt_holds_the_decorator_call`) and `tests/starship_pty.rs`
(`the_jobs_count_reaches_the_decorator_as_an_argument`).
