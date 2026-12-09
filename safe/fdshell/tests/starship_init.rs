#![allow(clippy::unwrap_used)]

//! The starship init script (`init/starship.fdshell`): its own decision surface —
//! the guard, the two exports, the hook installation, and the stored `PS1`/`PS2`
//! text. Every row drives the script through `-c` with a scratch `PATH` stub named
//! `starship` (the `tests/timeout.rs::scratch_bin` `#!/bin/sh` shape, answering
//! `session` and echoing `prompt`'s argv) and the controlled-env shape of
//! `tests/envvars.rs`, so no name is inherited from the harness — and the test `PATH`
//! never includes the ambient one, because this box has a real starship on it.
//!
//! What lives elsewhere: everything that needs a tty (the prompt actually drawn, ANSI
//! width, `TERM=dumb`, non-zero/silent/oversized/killed decorator, the `$?` the
//! preserved user hook is given) is #636's pty harness; the documented usage line and
//! the divergence table are #638's; and `PWD`/`SHLVL`/`TERM`/`HOME`/`STARSHIP_*`
//! behaviour belongs to #656, so it is only *set* here, never pinned.
//!
//! Two grammar facts the pins rest on, both measured on this box against bash
//! 5.3.20 (2026-12-09): `$?` and `${PIPESTATUS[*]}` on a function's **first line**
//! are the caller's values — which is why the hook saves them first — and an
//! `export NAME="$( … )"` declaration runs the substitution and stores its output,
//! exactly like a plain assignment (task #667 fixed that; bash does both). The
//! script therefore uses the upstream one-statement shape, and the row below is
//! the proof that the declaration's value reaches the child.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const HELPER: &str = env!("ENV_PRINT_PATH");
const INIT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/init/starship.fdshell");

/// The names every row states for itself (a `"\0"` value **removes** the name), so no
/// expectation depends on the harness's environment (`tests/envvars.rs`'s control set).
const CONTROL: [(&str, &str); 6] = [
    ("PWD", "\0"),
    ("SHLVL", "\0"),
    ("TERM", "\0"),
    ("HOME", "\0"),
    ("STARSHIP_SHELL", "\0"),
    ("STARSHIP_SESSION_KEY", "\0"),
];

/// The key the stub answers for `session`, so a row can tell "the stub produced it"
/// from "the shell kept the inherited one".
const STUB_KEY: &str = "stubkey0000000001";

/// The stub: `session` prints the key, everything else is echoed as argv words — the
/// shape the pty rows of #636 will read.
const STUB: &str = "#!/bin/sh\nif [ \"$1\" = session ]; then echo \"stubkey0000000001\"; exit 0; fi\nprintf 'ARGS:'\nfor a in \"$@\"; do printf ' [%s]' \"$a\"; done\nprintf '\\n'\n";

/// The prompt-time call as the script stores it: the flag list, the duration flag
/// reached through a plain name the hook prepares, and no delimiter wrapping.
const WANTED_PS1: &str = "$(timeout 2 starship prompt --terminal-width=$COLUMNS --status=$STARSHIP_CMD_STATUS --pipestatus=\"$STARSHIP_PIPE_STATUS\" --shlvl=$SHLVL $STARSHIP_CD)";
const WANTED_PS2: &str = "$(timeout 2 starship prompt --continuation)";

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop — the `tests/timeout.rs`
/// shape: pids are recycled, so a dir that outlives its process is a later run's
/// inherited dir. Removal is `.ok()`-tolerant: teardown never panics.
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl std::ops::Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// `with_stub` writes the `starship` stub (mode 0o755); without it the dir is empty,
/// which is the guard's `PATH`.
fn scratch(tag: &str, with_stub: bool) -> Scratch {
    let c = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "fdshell-starship-init-{tag}-{}-{}",
        std::process::id(),
        c
    ));
    std::fs::create_dir_all(&dir).unwrap();
    if with_stub {
        let path = dir.join("starship");
        std::fs::write(&path, STUB).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    Scratch(dir)
}

/// The controlled `PATH`: the scratch dir, then the helper dir alone — never the
/// ambient `PATH`, so the stub is the only `starship` and the helper the only tool.
fn test_path(dir: &Path) -> String {
    let helper_dir = HELPER
        .rsplit_once('/')
        .map(|(d, _)| d)
        .unwrap_or("/usr/bin");
    format!("{}:{}", dir.display(), helper_dir)
}

/// `fdshell -c` with the control set applied first and `rows` on top, so every row
/// states every name it pins.
fn run(dir: &Path, rows: &[(&str, &str)], script: &str) -> (String, String, i32) {
    let mut cmd = Command::new(BIN);
    cmd.args(["-c", script])
        .env("PATH", test_path(dir))
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in CONTROL.iter().chain(rows.iter()) {
        if *value == "\0" {
            cmd.env_remove(key);
        } else {
            cmd.env(key, value);
        }
    }
    let output = cmd.output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// One row of a child environment, as the `env_print` helper printed it.
fn child_row(out: &str, name: &str) -> Option<String> {
    out.lines()
        .find(|line| line.split_once('=').is_some_and(|(key, _)| key == name))
        .map(str::to_string)
}

/// The state the script leaves behind, read back through one print — so a row compares
/// the whole decision surface, not one name at a time.
fn state_script() -> String {
    format!(
        "source {INIT}; builtin echo \
         \"PS1=[${{PS1}}] PS2=[${{PS2}}] PC=[${{PROMPT_COMMAND}}] \
         SK=[${{STARSHIP_SESSION_KEY}}] SS=[${{STARSHIP_SHELL}}] \
         SPC=[${{STARSHIP_PROMPT_COMMAND}}]\""
    )
}

/// The guard: with no `starship` to resolve, sourcing prints nothing, changes no
/// variable, and leaves the default prompt — the same answer as never sourcing at all,
/// which is the control row it is compared against.
#[test]
fn the_guard_leaves_the_shell_alone_without_starship() {
    let dir = scratch("guard", false);

    let (control, err, code) = run(
        &dir,
        &[],
        r#"builtin echo "PS1=[${PS1}] PS2=[${PS2}] PC=[${PROMPT_COMMAND}] SK=[${STARSHIP_SESSION_KEY}] SS=[${STARSHIP_SHELL}] SPC=[${STARSHIP_PROMPT_COMMAND}]""#,
    );
    assert_eq!(code, 0, "stderr={err:?}");

    let (out, err, code) = run(&dir, &[], &state_script());
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, control,
        "sourcing changed nothing a bare shell did not have"
    );

    // The child env has no `STARSHIP_*` rows either: nothing was exported.
    let (out, err, code) = run(&dir, &[], "env_print");
    assert_eq!(code, 0, "stderr={err:?}");
    for name in ["STARSHIP_SHELL", "STARSHIP_SESSION_KEY"] {
        assert_eq!(child_row(&out, name), None, "{name} must not be exported");
    }
}

/// The session key is the documented source's output — the stub's — so the export path
/// and the source are both proven by the child's row. It also pins the script's
/// one-statement shape: the key arrives through `export NAME="$(starship session)"`,
/// which runs the substitution and stores its output (task #667), so the declaration
/// is the load-bearing surface here, not a workaround around it.
#[test]
fn the_session_key_comes_from_starship_session() {
    let dir = scratch("session", true);

    let (out, err, code) = run(&dir, &[], &format!("source {INIT}; env_print"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "STARSHIP_SESSION_KEY").as_deref(),
        Some(format!("STARSHIP_SESSION_KEY={STUB_KEY}").as_str()),
        "the stub's own output, not the call that produces it"
    );
    assert_eq!(
        child_row(&out, "STARSHIP_SHELL").as_deref(),
        Some("STARSHIP_SHELL=fdshell"),
        "the name the decorator keys its config on"
    );
}

/// A key already in the environment wins over the stub — the nested-shell case, so
/// every shell in a session shares one key.
#[test]
fn an_inherited_session_key_is_kept() {
    let dir = scratch("inherit", true);
    let rows = [("STARSHIP_SESSION_KEY", "inherited-key")];

    let (out, err, code) = run(&dir, &rows, &format!("source {INIT}; env_print"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "STARSHIP_SESSION_KEY").as_deref(),
        Some("STARSHIP_SESSION_KEY=inherited-key"),
        "the inherited key, not the stub's — a second `starship session` would be a fork and a new key"
    );
}

/// The shell name is the script's own: an inherited value (the host's fish leaves
/// `STARSHIP_SHELL=fish`, measured) is overridden, because starship keys its config on
/// it and fdshell is not fish.
#[test]
fn the_shell_name_reaches_the_child_as_fdshell() {
    let dir = scratch("name", true);
    let rows = [("STARSHIP_SHELL", "fish")];

    let (out, err, code) = run(&dir, &rows, &format!("source {INIT}; env_print"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        child_row(&out, "STARSHIP_SHELL").as_deref(),
        Some("STARSHIP_SHELL=fdshell"),
        "overridden for the decorator; bash's init does the same"
    );
}

/// A pre-existing `PROMPT_COMMAND` is kept, not replaced: the old value moves to
/// `STARSHIP_PROMPT_COMMAND` and the hook name takes the column — bash's shape. What
/// the preserved hook is *given* as `$?` needs a tty and is #636's assertion.
#[test]
fn a_pre_existing_hook_is_preserved() {
    let dir = scratch("hook", true);
    let script = format!(
        "PROMPT_COMMAND='user_hook'; source {INIT}; builtin echo \
         \"PC=[${{PROMPT_COMMAND}}] SPC=[${{STARSHIP_PROMPT_COMMAND}}]\""
    );

    let (out, err, code) = run(&dir, &[], &script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "PC=[starship_precmd] SPC=[user_hook]\n");
}

/// Sourcing twice installs the hook once — the `case` idempotence, and with it the fact
/// that a `[ ] !=` literal compare could not have done this job in either shell, so the
/// `case` is load-bearing. Both entry shapes are pinned: nothing installed, and a
/// pre-existing hook (whose value moves exactly once).
#[test]
fn sourcing_twice_installs_the_hook_once() {
    let dir = scratch("twice", true);

    let script = format!(
        "source {INIT}; source {INIT}; builtin echo \
         \"PC=[${{PROMPT_COMMAND}}] SPC=[${{STARSHIP_PROMPT_COMMAND}}]\""
    );
    let (out, err, code) = run(&dir, &[], &script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "PC=[starship_precmd] SPC=[]\n",
        "no second install, so no chain of the hook behind itself"
    );

    let script = format!(
        "PROMPT_COMMAND='user_hook'; source {INIT}; source {INIT}; builtin echo \
         \"PC=[${{PROMPT_COMMAND}}] SPC=[${{STARSHIP_PROMPT_COMMAND}}]\""
    );
    let (out, err, code) = run(&dir, &[], &script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "PC=[starship_precmd] SPC=[user_hook]\n",
        "the user's hook is named once, not twice"
    );
}

/// The stored prompt text: the flag list, the duration flag reached through the plain
/// name the hook prepares (the region itself runs the bare names), and no
/// `\[…\]`/`%{…%}` wrapping anywhere — the prompt is raw ANSI and the width rule
/// belongs to fdshell's own computation.
#[test]
fn the_prompt_holds_the_decorator_call() {
    let dir = scratch("prompt", true);

    let (out, err, code) = run(&dir, &[], &state_script());
    assert_eq!(code, 0, "stderr={err:?}");
    let wanted = format!(
        "PS1=[{WANTED_PS1}] PS2=[{WANTED_PS2}] PC=[starship_precmd] \
         SK=[{STUB_KEY}] SS=[fdshell] SPC=[]\n"
    );
    assert_eq!(out, wanted, "the whole surface after a clean source");

    // Said in the terms the plan names, so a re-shaping that keeps the bytes but loses
    // the intent still fails: no wrapping, and no braced operator form inside the region.
    for marker in ["\\[", "\\]", "%{", "%}", "${"] {
        assert!(
            !WANTED_PS1.contains(marker),
            "no {marker} in the stored prompt"
        );
        assert!(
            !WANTED_PS2.contains(marker),
            "no {marker} in the stored continuation"
        );
    }
    for flag in [
        "--terminal-width=$COLUMNS",
        "--status=$STARSHIP_CMD_STATUS",
        "--pipestatus=\"$STARSHIP_PIPE_STATUS\"",
        "--shlvl=$SHLVL",
        "$STARSHIP_CD",
    ] {
        assert!(WANTED_PS1.contains(flag), "the region must pass {flag}");
    }
    assert!(
        !WANTED_PS1.contains("--jobs") && !WANTED_PS1.contains("--keymap"),
        "no supplier for either; the defaults render nothing"
    );
    assert!(err.is_empty(), "stderr={err:?}");
}
