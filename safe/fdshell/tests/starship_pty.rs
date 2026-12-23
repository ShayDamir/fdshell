#![allow(clippy::unwrap_used)]

//! The epic #201 end-to-end harness: the starship init script
//! (`init/starship.fdshell`, task #635) driven under a real pty with a **real starship
//! installed**, so the prompt that reaches the wire is the decorator's own answer — the
//! behaviour #197 (PS1/PS2 and the escape/promptvars pipeline), #198 (ANSI width, redraw)
//! and #199 (the pre-prompt hook, the capture and timeout bounds) build on.
//!
//! The shape is LESSONS: "Test tty-gated behavior from safe-crate integration tests via
//! `script`": `script -qec <bin> /dev/null` with piped stdin, the write paced at the first
//! prompt, every row ending with `exit` so the child's exit is the event, and
//! `contains`/count assertions because the pty carries `\r\n` plus the echoed input. A row
//! that pins an **inherited** name states it itself (the `tests/envvars.rs` control set),
//! and `script` runs its command through the *user's* shell — the repo's quoted `env NAME=…
//! <bin>` form — so nothing exotic goes into the command line: values with an `ESC` byte in
//! them are handed to the harness's own environment and reach the decorator as names the
//! shell ships.
//!
//! **The rows pin facts, not the whole render.** Only two rows quote starship's own default
//! strings, and both are rows whose point *is* the real default: `TERM=dumb`'s answer and
//! the built-in continuation render. Everything else is driven through a controlled config,
//! written into the row's own scratch dir and named by the row, because `STARSHIP_CONFIG`
//! *is* one of the names the shell ships to a child (measured 2026-11-28, README "The names
//! a decorator reads reach the child") — an ambient one would win. The controlled configs
//! drive only modules starship answers **by itself**: under a pty a real starship answers its
//! shell-exec modules (custom commands) empty even as a child of the shell, so a
//! custom-command marker here would pin starship's exec path, not fdshell's behaviour.
//!
//! **A render is a version fact.** What starship draws for a value's control bytes moved at
//! 1.28.0: its sanitiser passes a whole SGR through and shows every other control byte in
//! caret notation (`ESC` → `^[`), so the marker's CSI is no longer on the wire. The two rows
//! that pin a render select the measured one by the installed decorator's version
//! ([`measured_render`]) — the shape LESSONS: "A real decorator answers through host
//! channels, so a pty row states every one it depends on" asks of a bump: one row moves, and
//! it says which version drew it.
//!
//! What lives elsewhere: the usage line and the divergence table (#638), the in-process
//! width rules (`src/repl/prompt/width/tests.rs`), the stored prompt text and the hook
//! installation (`tests/starship_init.rs`), the envfilter delivery name by name
//! (`tests/envvars.rs`), the hook given the previous command's status
//! (`tests/repl.rs::the_hook_is_given_the_previous_command_s_status`), and the
//! decorator-failure mechanisms at the prompt layer (`tests/repl.rs`:
//! `a_decorator_that_exits_nonzero_draws_what_it_printed` — a real starship cannot be forced
//! to exit non-zero without a stub, so no row here — and
//! `a_decorator_that_prints_nothing_draws_an_empty_prompt`, whose real-decorator twin is the
//! silent row below).
//!
//! **No right-prompt row:** the recorded decision (task #634's `decision.md` §4.3) puts the
//! right prompt after #198's redraw and keeps it on the user-sign-off list, and the init
//! script installs no `RPROMPT`, so there is nothing new to pin.

mod common;

use common::{Event, SETTLE, run_pty};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const INIT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/init/starship.fdshell");

/// The prompt the REPL draws on a terminal — the bash default `PS1` string, pinned
/// byte-for-byte by `tests/repl.rs`, so a version bump cannot move the rows below.
const PROMPT: &str = concat!("fdshell-", env!("CARGO_PKG_VERSION"), "$ ");

/// One `env_var` module, so the drawn prompt is starship's own default module render of the
/// value the row states through a name the shell ships to the decorator.
const CONFIG_ENVVAR: &str = "add_newline = false\nformat = \"$env_var\"\n\n[env_var.PTYMARK]\nvariable = \"STARSHIP_SESSION_KEY\"\n";

/// The value of that module, carrying the non-SGR CSI (`ESC [ K`) whose display width the
/// geometry row measures — the issue-#7435 class, end to end, **on a decorator below
/// 1.28.0**: from 1.28.0 on the sanitiser shows those bytes in caret notation, so the value
/// never carries a CSI onto the wire ([`measured_render`]).
const MARKER: &str = "AAA\u{1b}[KY";

/// The render a decorator **below 1.28.0** draws for that value, measured on this box
/// (starship 1.25.1, 2026-11-28): starship's own style bytes around the value verbatim,
/// kept byte-exact only where a row's point is the real decorator's answer.
const DRAWN_PASSTHROUGH: &str = "with \u{1b}[1;2;30mAAA\u{1b}[KY\u{1b}[0m ";

/// That prompt's **display** width: `with ` + `AAA` + `Y` + the trailing space = 10
/// printable, the CSI contributing 0. Counting the CSI's three bytes would answer 13, and
/// counting every byte of the render 26; the erase walk answers 10.
const PASSTHROUGH_WIDTH: usize = 10;

/// The render **1.28.0 and later** draw for that value, measured on this box 2026-12-15:
/// the sanitiser of GHSA-xx2g-fvcw-25r5 (`34258e4`, "remove terminal control characters
/// from untrusted prompt text") passes a **whole SGR** through and shows every other control
/// byte in caret notation, so the marker's `ESC` arrives as the visible pair `^[`.
const DRAWN_SANITISED: &str = "with \u{1b}[1;2;30mAAA^[[KY\u{1b}[0m ";

/// That prompt's **display** width: `with ` + `AAA` + `^[[KY` + the trailing space = 14
/// printable, the decorator's own SGR bytes contributing 0. There is no CSI left to cost
/// nothing here — the non-SGR fact is pinned in process from 1.28.0 on.
const SANITISED_WIDTH: usize = 14;

/// The render the installed decorator draws, and the display width it forces. The cut is
/// starship 1.28.0's sanitiser: a whole SGR survives it, everything else arrives in caret
/// notation, so which of the two measured renders lands on the wire is a version fact.
fn measured_render(version: (u32, u32)) -> (&'static str, usize) {
    if version >= (1, 28) {
        (DRAWN_SANITISED, SANITISED_WIDTH)
    } else {
        (DRAWN_PASSTHROUGH, PASSTHROUGH_WIDTH)
    }
}

/// The size the geometry row sets for itself, before anything is pinned
/// (`tests/winsize.rs`): the line it types is 25 columns, so it lands on the second row and
/// the erase walk covers the rows it empties.
const ROW_SIZE: &str = "stty rows 10 cols 20";

/// The line the geometry row types, the key that kills it, and the line that runs after it.
/// The kill key is consumed by the editor and never echoed, so the pinned segment runs the
/// echoed text straight into the redraw.
const TYPED: &str = "echo aaaaaaaaaaaaaaaaaaaa";
const KILL: &str = "\u{15}";

/// The erase walk measured on this box (2026-11-28) for a prompt of the given display
/// width: up to the row the killed text starts on, back to its first column, erase down
/// through the rows it emptied, back to the prompt's end — the run of rights is the prompt's
/// display width ([`measured_render`]).
fn walk(width: usize) -> String {
    format!(
        "\u{1b}[A\u{8}\u{8}\u{8}\u{8}\u{8}\u{1b}[K\r\u{1b}[B\u{1b}[K\u{1b}[A\r{}",
        "\u{1b}[C".repeat(width)
    )
}

/// starship's built-in continuation render, measured on this box (2026-11-28). The row that
/// pins it is about exactly that: the shell draws the decorator's continuation, not its own
/// `> `.
const CONTINUATION: &str = "\u{1b}[90m\u{2219}\u{1b}[0m ";

/// The render of one `env_var` module — starship's module default, measured on this box —
/// so a row can name the value it expects to see.
fn rendered(value: &str) -> String {
    format!("with \u{1b}[1;2;30m{value}\u{1b}[0m ")
}

/// A row's environment: the control set (`None` **removes** the name), so no expectation
/// depends on the harness, with the row's own names applied on top.
fn control(rows: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = CONTROL_NAMES
        .iter()
        .map(|name| (name.to_string(), None))
        .collect();
    for (key, value) in rows {
        match out.iter_mut().find(|(name, _)| name == key) {
            Some(slot) => slot.1 = value.map(str::to_string),
            None => out.push((key.to_string(), value.map(str::to_string))),
        }
    }
    out
}

/// The names every row states for itself (`tests/envvars.rs`'s set, plus
/// `STARSHIP_CONFIG`, which is shipped to a child here), so no expectation depends on the
/// harness's environment. A row's `None` removes the name.
const CONTROL_NAMES: [&str; 7] = [
    "PWD",
    "SHLVL",
    "TERM",
    "HOME",
    "STARSHIP_SHELL",
    "STARSHIP_SESSION_KEY",
    "STARSHIP_CONFIG",
];

/// The stub the delivery row answers with — the exact shape `tests/starship_init.rs`
/// established (`session` answers a key, every other call echoes its argv as words), so
/// one stub shape serves both files.
const ARGV_STUB: &str = "#!/bin/sh\nif [ \"$1\" = session ]; then echo \"stubkey0000000001\"; exit 0; fi\nprintf 'ARGS:'\nfor a in \"$@\"; do printf ' [%s]' \"$a\"; done\nprintf '\\n'\n";

/// The row's starship config, at `<scratch>/.config/starship.toml`. Both channels are named
/// by the row — `HOME` discovery and `STARSHIP_CONFIG` — since the shell ships both names to
/// the decorator and an ambient one would decide the render.
fn write_config(dir: &Path, text: &str) -> PathBuf {
    let conf = dir.join(".config");
    std::fs::create_dir(&conf).unwrap();
    let path = conf.join("starship.toml");
    std::fs::write(&path, text).unwrap();
    path
}

/// An executable file of the row's scratch dir — the `#!/bin/sh` stub shape
/// `tests/starship_init.rs` established for the stub `starship`.
fn write_exec(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A tool from the **inherited** `PATH`: the harness's own pty tool (two rows name their own
/// `PATH`), and the tools a row reaches only through an absolute path for the same reason.
fn tool(name: &str) -> Option<PathBuf> {
    let path = std::env::var("PATH").ok()?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// The installed decorator's version as `(major, minor)`, `None` when there is none to ask —
/// its `--version` first line is `starship X.Y.Z` on both this host's build and the nixpkgs
/// one, and an unparseable line answers `None` so no row guesses.
fn starship_version() -> Option<(u32, u32)> {
    let bin = tool("starship")?;
    let printed = Command::new(bin)
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?
        .stdout;
    let first_line = String::from_utf8_lossy(&printed);
    let mut fields = first_line.lines().next()?.split_whitespace();
    if fields.next()? != "starship" {
        return None;
    }
    let mut numbers = fields.next()?.split('.');
    let major = numbers.next()?.parse().ok()?;
    let minor = numbers.next()?.parse().ok()?;
    Some((major, minor))
}

/// The rows that need no render, only a decorator: they probe the installed one and skip
/// with this idiom when there is none answering, so a plain `cargo nextest run` stays green
/// on a box without it; the nix flake check, which wires starship into the test environment,
/// is the enforcement point (the environment-gated rows of `tests/redirect.rs` and
/// `tests/openat2_path.rs` skip the same way).
fn have_starship() -> bool {
    let answered = starship_version().is_some();
    if !answered {
        eprintln!("skipped: no starship answering `--version` on the inherited PATH");
    }
    answered
}

/// `script -qec <command> /dev/null` with the row's environment applied: the shape every
/// pty row here runs on. `script` is resolved from the inherited `PATH`, because two rows
/// name their own.
fn pty_command(command: &str, env: &[(String, Option<String>)]) -> Command {
    let script = tool("script").unwrap_or_else(|| PathBuf::from("script"));
    let mut cmd = Command::new(script);
    cmd.args(["-qec", command, "/dev/null"]);
    let owned: Vec<(&str, Option<&str>)> = env
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_deref()))
        .collect();
    common::apply_env(&mut cmd, &owned);
    cmd
}

/// The pty run every row shares, over the harness's pacing and event loop
/// ([`common::run_pty`]): `script` — resolved from the inherited `PATH`, because two rows
/// name their own — runs `command`; the row's event is its own `exit`, whose exit closes
/// the pipes, so the drain itself is the event. `cwd` and `env` are stated per row; a
/// `None` env value removes the name. The returned stream is the pty's bytes: it echoes
/// the input and inserts `\r\n`, so assert `contains` and counts, never exact equality.
fn run_tty(
    command: &str,
    input: &str,
    cwd: Option<&Path>,
    env: &[(String, Option<String>)],
) -> (String, Option<i32>) {
    let mut cmd = pty_command(command, env);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let (bytes, code, _) = run_pty(cmd, input, Event::Exit, SETTLE);
    (String::from_utf8_lossy(&bytes).to_string(), code)
}

/// [`run_tty`]'s paced sibling ([`common::run_pty_chunks`]): the chunks go one per write
/// with the shell's answer waited for between them, so a byte that has to be **its own
/// read** arrives alone — the single write would deliver it with the next byte, and the
/// decoder answers the cut-short lead instead.
fn run_tty_chunks(
    command: &str,
    chunks: &[&str],
    env: &[(String, Option<String>)],
) -> (String, Option<i32>) {
    let (bytes, code) = common::run_pty_chunks(pty_command(command, env), chunks);
    (String::from_utf8_lossy(&bytes).to_string(), code)
}

/// The input, one line per line, as the pty sees it.
fn typed(lines: &[&str]) -> String {
    lines.iter().fold(String::new(), |mut acc, line| {
        acc.push_str(line);
        acc.push('\n');
        acc
    })
}

/// `source <init>`, the first input line of every row that installs the script.
fn source_line() -> String {
    format!("source {INIT}")
}

/// The row the epic asks for first: the starship prompt is **drawn** under a pty, and it is
/// drawn as raw ANSI — the decorator's own style bytes reach the wire verbatim, and no
/// `\[…\]`/`%{…%}` delimiter appears anywhere on the stream. Which render the **value** gets
/// is a version fact ([`measured_render`]): a decorator below 1.28.0 passes the marker's
/// non-SGR CSI through, so the raw-CSI half of this fact is that version's alone, and 1.28.0
/// and later sanitise it into the caret pair the row pins instead. The init script writes no
/// delimiters (#635 pins the stored text); this is the drawing.
#[test]
fn the_drawn_prompt_carries_the_decorators_raw_ansi() {
    let Some(version) = starship_version() else {
        eprintln!("skipped: no starship --version to read a render from on the inherited PATH");
        return;
    };
    let (drawn, _) = measured_render(version);
    let dir = scratch("starship-pty-raw-ansi");
    let config = write_config(&dir, CONFIG_ENVVAR);
    let env = control(&[
        ("HOME", Some(dir.to_str().unwrap())),
        ("STARSHIP_CONFIG", Some(config.to_str().unwrap())),
        ("STARSHIP_SESSION_KEY", Some(MARKER)),
    ]);
    let (out, code) = run_tty(BIN, &typed(&[&source_line(), "exit"]), None, &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert!(out.contains(drawn), "the drawn prompt, raw: {out:?}");
    assert_eq!(
        out.matches(drawn).count(),
        1,
        "one draw, for the row's own `exit`: {out:?}"
    );
    for delimiter in ["\\[", "\\]", "%{", "%}"] {
        assert!(
            !out.contains(delimiter),
            "no {delimiter} delimiter on the wire: {out:?}"
        );
    }
}

/// The same prompt, now the geometry: the display width the editor edits with is computed
/// from the raw ANSI, so the decorator's own SGR bytes cost **no** columns and the erase
/// walk's run of rights is the printable count ([`measured_render`]). On a decorator below
/// 1.28.0 the marker's non-SGR CSI is on the wire and this row measures that it costs no
/// columns end to end — 10, where counting the CSI's three bytes would answer 13 and
/// counting every byte 26. From 1.28.0 on the sanitiser leaves no CSI on the wire at all, so
/// the row pins the sanitised render's width (14) and the non-SGR fact is carried in process
/// by `src/repl/prompt/width/tests.rs::a_non_sgr_csi_is_zero` and its neighbours, and
/// `tests/repl.rs::the_display_width_of_a_starship_shaped_prompt_is_measured_from_the_record`
/// pins the mechanism with a shaped prompt — this row is the first one with the real thing.
/// The pinned segment starts at the echo of the line the row types
/// (`tests/winsize.rs::the_line_rewraps_at_the_width_the_row_set` is the shape).
#[test]
fn a_non_sgr_csi_in_the_drawn_prompt_costs_no_width() {
    let Some(version) = starship_version() else {
        eprintln!("skipped: no starship --version to read a render from on the inherited PATH");
        return;
    };
    let (_, width) = measured_render(version);
    let dir = scratch("starship-pty-csi-width");
    let config = write_config(&dir, CONFIG_ENVVAR);
    let env = control(&[
        ("HOME", Some(dir.to_str().unwrap())),
        ("STARSHIP_CONFIG", Some(config.to_str().unwrap())),
        ("STARSHIP_SESSION_KEY", Some(MARKER)),
    ]);
    let input = typed(&[
        &source_line(),
        ROW_SIZE,
        &format!("{TYPED}{KILL}echo ok"),
        "exit",
    ]);
    let (out, code) = run_tty(BIN, &input, None, &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    let segment = format!("{TYPED}{}echo ok\r\nok\r\n", walk(width));
    assert!(
        out.contains(&segment),
        "the erase walk from the prompt the row's own width draws: {out:?}"
    );
}

/// The names a decorator reads reach the `starship prompt` child through `envfilter`: `PWD`
/// (the name the shell maintains, so the row sets its own directory) and the decorator's own
/// namespace. The shell name is pinned through a decoy — a host's fish leaves
/// `STARSHIP_SHELL=fish` in the environment, the row states the decoy, and the prompt answers
/// `fdshell`, which is exactly bash's init behaviour. The session key is pinned through a
/// value the row states, so the render proves arrival and the script's keep-the-inherited-key
/// rule at once (the rule itself is unit-pinned by #635, not re-implemented here).
#[test]
fn the_names_a_decorator_reads_reach_the_child() {
    if !have_starship() {
        return;
    }
    let dir = scratch("starship-pty-names");
    let config = write_config(
        &dir,
        "add_newline = false\nformat = \"$env_var\"\n\n[env_var.SHNAME]\nvariable = \"STARSHIP_SHELL\"\n\n[env_var.SKEY]\nvariable = \"STARSHIP_SESSION_KEY\"\n",
    );
    let env = control(&[
        ("HOME", Some(dir.to_str().unwrap())),
        ("STARSHIP_CONFIG", Some(config.to_str().unwrap())),
        ("STARSHIP_SHELL", Some("fish")),
        ("STARSHIP_SESSION_KEY", Some("keymark")),
    ]);
    let (out, code) = run_tty(BIN, &typed(&[&source_line(), "exit"]), None, &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_eq!(
        out.matches(&rendered("fdshell")).count(),
        1,
        "the script's own name, not the inherited decoy: {out:?}"
    );
    assert_eq!(
        out.matches(&rendered("keymark")).count(),
        1,
        "the inherited key reaches the child untouched: {out:?}"
    );
    assert_eq!(out.matches("fish").count(), 0, "the decoy is gone: {out:?}");
}

/// The same row's `PWD` half, kept separate because its pin is a path the harness chose: the
/// shell's own `PWD` — the printed path from the startup seed, refreshed by `cd`
/// (`tests/envvars.rs::the_startup_seed_answers_getcwd_and_one`) — reaches the decorator,
/// and the row's cwd is the name the module renders.
#[test]
fn the_printed_path_reaches_the_child() {
    if !have_starship() {
        return;
    }
    let dir = scratch("starship-pty-pwd");
    let config = write_config(
        &dir,
        "add_newline = false\nformat = \"$env_var\"\n\n[env_var.PWDN]\nvariable = \"PWD\"\n",
    );
    let env = control(&[
        ("HOME", Some(dir.to_str().unwrap())),
        ("STARSHIP_CONFIG", Some(config.to_str().unwrap())),
    ]);
    let (out, code) = run_tty(BIN, &typed(&[&source_line(), "exit"]), Some(&dir), &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_eq!(
        out.matches(&rendered(dir.to_str().unwrap())).count(),
        1,
        "the name the shell maintains reaches the child: {out:?}"
    );
}

/// The `--keymap` delivery, end to end: the mode row the shell writes at its own prompt
/// boundary reaches the decorator as an argument. The value is **invisible in a real
/// render** today — upstream collapses `STARSHIP_SHELL=fdshell` to `Shell::Unknown`, and
/// every keymap value draws the insert symbol (measured 2026-12-16 on starship 1.28.0) —
/// so there is no render difference to pin; the proof is the argument itself, which is
/// what the argv-echoing stub puts on the wire. The stored text is
/// `tests/starship_init.rs::the_prompt_holds_the_decorator_call`'s and the write's own
/// rows are `src/repl/line/keymap/tests.rs`.
#[test]
fn the_keymap_reaches_the_decorator_as_an_argument() {
    let dir = scratch("starship-pty-keymap");
    write_exec(&dir, "starship", ARGV_STUB);
    let env = control(&[
        ("PATH", Some(dir.to_str().unwrap())),
        ("SHELL", Some("/bin/sh")),
    ]);
    let (out, code) = run_tty(BIN, &typed(&[&source_line(), "exit"]), None, &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_eq!(
        out.matches("--keymap=viins").count(),
        1,
        "the mode the editor reports, once, on the prompt before `exit`: {out:?}"
    );
}

/// The `--keymap` delivery of the mode the editor moves **to** (#775), end to end: a lone
/// `ESC` selects normal and the prompt boundary after it reports `vicmd` to the decorator.
/// The chain this pins is the whole one — the transition writes back through the session's
/// `set_mode` seam into `ShellState`, and the next boundary reads it back, which is the
/// mode's home being the state and not the per-prompt editor.
///
/// The pacing is the row's whole cost ([`common::run_pty_chunks`]): the `ESC` has to be
/// its own read, because written with the next byte it decodes as `Control(0x1b)`, the
/// cut-short lead, and the shell would insert it instead of changing mode. `x` goes first
/// so the transition has a unit to move the cursor back onto — an empty buffer's `ESC`
/// moves nothing and writes no byte — and the Enter that follows accepts that line, which
/// is what buys the prompt that reports the new mode.
///
/// The row ends on `i` then `exit`, not on `exit` alone: normal mode is still on, and
/// `exit` typed there is `e`, `x`, `i` (which enters insert), `t` — a mangled line, not a
/// command. The `i` re-enters insert first. (The end-of-input **key** would not do it
/// either: this shell seeds `ignoreeof`, so `C-d` prints the hint and stays — measured.)
/// [`common::run_pty_chunks`] bounds the drain and kills a live child, so a regression
/// that left the editor in normal fails this row at its assertion rather than at a hang.
#[test]
fn a_lone_escape_reaches_the_decorator_as_vicmd() {
    let dir = scratch("starship-pty-keymap-vicmd");
    write_exec(&dir, "starship", ARGV_STUB);
    let env = control(&[
        ("PATH", Some(dir.to_str().unwrap())),
        ("SHELL", Some("/bin/sh")),
    ]);
    let sourced = format!("{}\n", source_line());
    let (out, code) = run_tty_chunks(BIN, &[&sourced, "x", "\u{1b}", "\n", "i", "exit\n"], &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_eq!(
        out.matches("--keymap=viins").count(),
        1,
        "the prompt before the transition: {out:?}"
    );
    assert_eq!(
        out.matches("--keymap=vicmd").count(),
        1,
        "the prompt after the transition: {out:?}"
    );
}

/// The `--jobs` delivery, end to end: the recorded background-job count the shell
/// writes at its own prompt boundary reaches the decorator as an argument. The pin
/// is the **argument**, not a render difference — the stub echoes argv, so no real
/// starship render is required (the #673 rule). `sleep`/`kill` are external, so
/// they are resolved with [`tool`] and typed as absolute paths; the row's `PATH`
/// stays the scratch dir alone, so the `ARGV_STUB` is the only `starship`. The
/// The `kill $!; wait` line guarantees no orphaned `sleep` outlives the row
/// and reaps it before the next prompt, so `--jobs=1` appears exactly once —
/// on the prompt after the launch — and `--jobs=0` on the prompt after the
/// kill/wait. (Separate `kill` and `wait` lines would leave an intermediate
/// prompt whose count depends on whether the kill had been reaped yet.)
/// The stored text is `tests/starship_init.rs`'s and the write's own rows are
/// `src/job_count/tests.rs`.
#[test]
fn the_jobs_count_reaches_the_decorator_as_an_argument() {
    let (Some(sleep), Some(kill)) = (tool("sleep"), tool("kill")) else {
        eprintln!("skipped: no coreutils sleep/kill on the inherited PATH");
        return;
    };
    let dir = scratch("starship-pty-jobs");
    write_exec(&dir, "starship", ARGV_STUB);
    let env = control(&[
        ("PATH", Some(dir.to_str().unwrap())),
        ("SHELL", Some("/bin/sh")),
    ]);
    let input = typed(&[
        &source_line(),
        &format!("{} 30 &", sleep.display()),
        &format!("{} $!; wait", kill.display()),
        "exit",
    ]);
    let (out, code) = run_tty(BIN, &input, None, &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_eq!(
        out.matches("--jobs=1").count(),
        1,
        "the one recorded job, on the prompt after the launch: {out:?}"
    );
    assert!(
        out.contains("--jobs=0"),
        "no recorded job left, on the prompt after the kill/wait: {out:?}"
    );
}

/// `TERM=dumb` leaves the decorator's own answer: the shell's only part is to deliver the
/// value untouched (README envvars section; `tests/envvars.rs::
/// the_filter_is_per_name_so_term_dumb_arrives_untouched` pins the delivery in-process), and
/// starship's `get_prompt` answers with its own line. The row states `TERM` **after** the
/// shell — `script` may run the command through a shell, and the direct-exec form would
/// measure that shell's startup environment — and states the config names too, since the
/// answer is what starship gives with no config of its own. The log line starship writes to
/// stderr rides the same pty stream and is not pinned.
#[test]
fn term_dumb_leaves_the_decorators_own_answer() {
    if !have_starship() {
        return;
    }
    let env = control(&[]);
    let (out, code) = run_tty(
        &format!("env TERM=dumb {BIN}"),
        &typed(&[&source_line(), "exit"]),
        None,
        &env,
    );
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert!(
        out.contains("Starship disabled due to TERM=dumb > "),
        "the decorator's own answer, delivered: {out:?}"
    );
}

/// The continuation prompt renders for a wrapped line: after sourcing, an unterminated `"`
/// buffers, and the drawn `PS2` is **starship's** built-in render; fdshell's own `> ` is gone
/// from the stream entirely, which is the pin that the script's `PS2` is in charge. The row
/// ends with `exit`, so only what lands before the exit is counted (the LESSONS pacing rule
/// above), and the primary prompts are a controlled marker so the only default bytes pinned
/// here are the continuation's.
#[test]
fn the_continuation_prompt_renders_for_a_wrapped_line() {
    if !have_starship() {
        return;
    }
    let dir = scratch("starship-pty-continuation");
    let config = write_config(&dir, CONFIG_ENVVAR);
    let env = control(&[
        ("HOME", Some(dir.to_str().unwrap())),
        ("STARSHIP_CONFIG", Some(config.to_str().unwrap())),
        ("STARSHIP_SESSION_KEY", Some("PTMARK")),
    ]);
    let input = typed(&[&source_line(), "echo \"unterminated", "\"", "exit"]);
    let (out, code) = run_tty(BIN, &input, None, &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_eq!(
        out.matches(&rendered("PTMARK")).count(),
        2,
        "the primary prompt is drawn twice: {out:?}"
    );
    assert_eq!(
        out.matches(CONTINUATION).count(),
        1,
        "the continuation prompt, once, for the buffered line: {out:?}"
    );
    assert_eq!(
        out.matches("> ").count(),
        0,
        "fdshell's own PS2 is not drawn: {out:?}"
    );
    assert!(
        out.contains("unterminated\r\n"),
        "the buffered line ran when the quote closed: {out:?}"
    );
}

/// `$?` and the pipestatus survive the pre-prompt hook into the `--status`/`--pipestatus`
/// arguments: the user hook runs *after* the script's save-first line, so the prompt answers
/// the **user command's** statuses — `false | true` is `1 0`, and had the hook's own status
/// decided, the prompt would show nothing at all (starship's status module skips a zero
/// status, which is what makes the render an unambiguous pin). What the hook is *given* at its
/// first line is pinned by `tests/repl.rs::the_hook_is_given_the_previous_command_s_status`
/// (#658); this is the real decorator reading the arguments it was handed.
#[test]
fn the_status_and_pipestatus_survive_the_pre_prompt_hook() {
    if !have_starship() {
        return;
    }
    let dir = scratch("starship-pty-status");
    let config = write_config(
        &dir,
        "add_newline = false\nformat = \"$status\"\n\n[status]\ndisabled = false\npipestatus = true\n",
    );
    let env = control(&[
        ("HOME", Some(dir.to_str().unwrap())),
        ("STARSHIP_CONFIG", Some(config.to_str().unwrap())),
    ]);
    let input = typed(&[
        "PROMPT_COMMAND=true",
        &source_line(),
        "false | true",
        "exit",
    ]);
    let (out, code) = run_tty(BIN, &input, None, &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    let drawn =
        "[\u{1b}[1;31m\u{274c}1\u{1b}[0m |\u{1b}[1;31m0\u{1b}[0m ] => \u{1b}[1;31m\u{1b}[0m ";
    assert_eq!(
        out.matches(drawn).count(),
        1,
        "the pipeline's own statuses, in the prompt before `exit`: {out:?}"
    );
    assert!(
        !out.contains("\u{274c}0"),
        "the hook's own status never reached the arguments: {out:?}"
    );
}

/// The fallback family, first member: no decorator to talk to. The row names its own `PATH`
/// — a scratch dir with no `starship` in it, and the shell by absolute path — and the guard
/// leaves the shell exactly as it was: sourcing prints nothing, every prompt is the default
/// one, and the run ends normally. The guard itself is unit-pinned by #635
/// (`tests/starship_init.rs::the_guard_leaves_the_shell_alone_without_starship`); this is its
/// pty twin.
#[test]
fn the_guard_leaves_the_default_prompt_under_a_pty() {
    let dir = scratch("starship-pty-guard");
    let env = control(&[
        ("PATH", Some(dir.to_str().unwrap())),
        ("SHELL", Some("/bin/sh")),
    ]);
    let input = typed(&[&source_line(), "builtin echo tail", "exit"]);
    let (out, code) = run_tty(BIN, &input, None, &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    let shape =
        format!("{PROMPT}source {INIT}\r\n{PROMPT}builtin echo tail\r\ntail\r\n{PROMPT}exit\r\n");
    assert!(
        out.contains(&shape),
        "sourcing changed nothing a bare shell did not do: {out:?}"
    );
}

/// The silent member of the fallback family: a controlled config renders nothing, and an empty
/// prompt is legal — drawn as nothing, silently, and the shell keeps prompting (the documented
/// rule; `tests/repl.rs::a_decorator_that_prints_nothing_draws_an_empty_prompt` pins the
/// mechanism with a shaped decorator, this is the real-decorator twin).
#[test]
fn a_silent_decorator_draws_nothing_and_the_shell_keeps_prompting() {
    if !have_starship() {
        return;
    }
    let dir = scratch("starship-pty-silent");
    let config = write_config(&dir, "add_newline = false\nformat = \"\"\n");
    let env = control(&[
        ("HOME", Some(dir.to_str().unwrap())),
        ("STARSHIP_CONFIG", Some(config.to_str().unwrap())),
    ]);
    let input = typed(&[&source_line(), "builtin echo MARK", "exit"]);
    let (out, code) = run_tty(BIN, &input, None, &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_eq!(
        out.matches("MARK").count(),
        2,
        "the echo and the answer: {out:?}"
    );
    assert!(
        out.contains("builtin echo MARK\r\nMARK\r\nexit\r\n"),
        "no prompt bytes between the echoed line, its answer, and the row's exit: {out:?}"
    );
}

/// The killed member: a decorator that sleeps past the script's 2 s bound. A real starship
/// cannot be made to overrun — its own command timeout answers first, and under a pty it does
/// not even run the command — so this row runs the `#!/bin/sh` stub shape
/// `tests/starship_init.rs` established: the stub answers `session` and then sleeps past the
/// bound, on a `PATH` the row names (its `timeout` is the shell's own builtin). What the row
/// pins is the documented rule end to end: the run is bounded by the script's `timeout`, the
/// prompt draws the bytes the decorator printed before it died, nothing is torn, the shell
/// keeps prompting, and the run ends on the bound's status. The mechanism is pinned at the
/// prompt layer by `tests/repl.rs::a_decorator_killed_by_a_signal_is_reported_and_draws_what_it_printed`
/// (task #655); this is the real shape around it.
#[test]
fn a_decorator_killed_by_the_scripts_bound_draws_what_it_printed() {
    let Some(sleep) = tool("sleep") else {
        eprintln!("skipped: no coreutils sleep on the inherited PATH");
        return;
    };
    let dir = scratch("starship-pty-killed");
    write_exec(
        &dir,
        "starship",
        &format!(
            "#!/bin/sh\nif [ \"$1\" = session ]; then echo key; exit 0; fi\nprintf STUBMARK\n{} 3\n",
            sleep.display()
        ),
    );
    let env = control(&[
        ("PATH", Some(dir.to_str().unwrap())),
        ("SHELL", Some("/bin/sh")),
    ]);
    let (out, code) = run_tty(BIN, &typed(&[&source_line(), "exit"]), None, &env);
    assert_eq!(
        out.matches("killed by a signal or by its timeout").count(),
        1,
        "one report, for the one prompt drawn: {out:?}"
    );
    assert!(
        out.contains("STUBMARKexit\r\n"),
        "the prompt drew what the decorator printed before it died: {out:?}"
    );
    assert_eq!(
        code,
        Some(124),
        "the run ended on the bound's status, at the row's own `exit`: {out:?}"
    );
}
