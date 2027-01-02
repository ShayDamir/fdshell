#![allow(clippy::unwrap_used)]

//! `$RANDOM` — the bash special parameter, measured end to end (task #651).
//!
//! Nothing here pins a bash **number**: bash's generator is its own LCG and only
//! determinism under a given seed is comparable, so every exact-byte pin seeds
//! first, and the rows that cannot seed pin properties (the range, the format,
//! "differs across runs"). Seed 5's own sequence is fdshell's:
//! `14187 32549 29024 6841`.
//!
//! bash 5.3.9 rows this file mirrors (measured on this box, 2026-11-25; the
//! task #659 rows on 5.3.20, 2026-12-16): the range `0..=32767` decimal with no
//! leading zeros, one draw per reference, an assignment seeding (every write path,
//! an array-element write not), the name stopping being special after `unset
//! RANDOM`, each subshell reseeding, and `set -u` never bailing while the name is
//! registered. The store-reading arms — `${#RANDOM}`, `$((RANDOM))`, the `set`
//! listing and `export RANDOM` — answer the parameter layer too (task #659):
//! bash's numbers there come from its own draw, so only the seeded rows are pinned.

use std::process::{Command, Stdio};
use std::str;
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// Seed 5's first three draws, fdshell's own.
const SEED5: [&str; 3] = ["14187", "32549", "29024"];

/// Seed 7's first three draws, fdshell's own.
const SEED7: [&str; 3] = ["31261", "19291", "31120"];

fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// Run `content` as a **script file** (the mode this repo's rc family names:
// LESSONS: "Bash's `-c` mode exits 127 on an unbound-variable expansion error;
// script mode exits 1" — fdshell keeps its own rc 1 in both, pinned per mode).
fn run_file(tag: &str, content: &str) -> (String, String, i32) {
    // The script lives **inside** a guarded scratch dir, so the dir's `Drop`
    // owns the file's lifetime on every path — a panic here cannot leak it
    // (LESSONS: "pid + counter is collision-free only if").
    let dir = scratch(&format!("random-{tag}"));
    let path = dir.join(format!("{tag}.sh"));
    std::fs::write(&path, content).unwrap();
    let output = Command::new(BIN)
        .arg(path.to_str().unwrap())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// A `printf` of `n` references, one per line, inside a single command: the
/// generator advances per reference (state does not travel across commands).
fn draws_command(n: usize) -> String {
    let refs = vec!["\"$RANDOM\""; n].join(" ");
    format!("RANDOM=5; printf \"%s\\n\" {refs}")
}

// --- the range, the format, one draw per reference ---

#[test]
fn the_range_holds_over_two_hundred_draws() {
    let (out, err, code) = run(&draws_command(200));
    assert_eq!(code, 0, "stderr={err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 200);
    let nums: Vec<u32> = lines.iter().map(|l| l.parse::<u32>().unwrap()).collect();
    assert!(
        nums.iter().all(|n| *n <= 32767),
        "bash's measured range is 0..=32767"
    );
    // fdshell's own pinned min/max of this seeded run (bash's are its LCG's).
    assert_eq!(nums.iter().min().unwrap(), &190);
    assert_eq!(nums.iter().max().unwrap(), &32640);
}

#[test]
fn a_draw_is_decimal_and_has_no_leading_zero() {
    let (out, err, code) = run(&draws_command(200));
    assert_eq!(code, 0, "stderr={err}");
    for line in out.lines() {
        assert!(
            !line.starts_with('0') || line == "0",
            "no leading zeros: {line}"
        );
        assert!(line.bytes().all(|b| b.is_ascii_digit()), "{line}");
    }
    // The same seeded run is byte-identical twice — determinism, not a value.
    assert_eq!(out, run(&draws_command(200)).0);
}

#[test]
fn a_seeded_run_is_byte_identical_across_two_runs() {
    let script = "RANDOM=5; printf \"[%s] [%s] [%s]\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\"";
    let first = run(script);
    let second = run(script);
    assert_eq!(first.1, "", "stderr={:?}", first.1);
    assert_eq!(first, second, "the same seed answers the same bytes");
    assert_eq!(
        first.0,
        format!("[{}] [{}] [{}]\n", SEED5[0], SEED5[1], SEED5[2])
    );
}

#[test]
fn two_references_in_one_word_are_two_draws() {
    // bash: `"$RANDOM$RANDOM"` is two draws (the generator is not re-read once).
    let (out, err, code) = run("RANDOM=5; printf \"[%s]\\n\" \"$RANDOM$RANDOM\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, format!("[{}{}]\n", SEED5[0], SEED5[1]));

    // And each arm answers the same generator, so a pin of two references is two
    // different numbers.
    let (out, _, _) = run("RANDOM=5; printf \"[%s] [%s]\\n\" \"$RANDOM\" \"${RANDOM}\"");
    assert_eq!(out, format!("[{}] [{}]\n", SEED5[0], SEED5[1]));
}

// --- the fork rule: bash reseeds each subshell, fdshell reseeds each of its own ---

#[test]
fn the_command_substitution_child_gets_its_own_seed() {
    let script = "RANDOM=5; c=$(printf \"%s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\"); \
                  printf \"P %s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\"; \
                  printf \"C %s\\n\" \"$c\"";
    let a = run(script);
    let b = run(script);
    assert_eq!(a.1, "", "stderr={:?}", a.1);
    let parent = format!("P {} {} {}", SEED5[0], SEED5[1], SEED5[2]);
    // The parent's seeded sequence is unchanged by what the child drew…
    assert_eq!(a.0.lines().next().unwrap(), parent);
    assert_eq!(b.0.lines().next().unwrap(), parent);
    // …and the child drew from its own seed (three draws apart: 1 in 2^45).
    assert_ne!(a.0.lines().nth(1).unwrap(), b.0.lines().nth(1).unwrap());
}

#[test]
fn a_pipeline_stage_gets_its_own_seed() {
    let script = "RANDOM=5; printf \"%s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\" | cat";
    let a = run(script);
    let b = run(script);
    assert_eq!(a.1, "", "stderr={:?}", a.1);
    assert_ne!(a.0, b.0, "the stage is a subshell, and a subshell reseeds");
}

#[test]
fn a_background_job_gets_its_own_seed() {
    let dir = scratch("random-job");
    let file = dir.join("out");
    let script = format!(
        "RANDOM=5; printf \"%s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\" > {} & wait; cat {}",
        file.display(),
        file.display()
    );
    let a = run(&script);
    let b = run(&script);
    assert_eq!(a.1, "", "stderr={:?}", a.1);
    assert_eq!(a.2, 0);
    assert_ne!(a.0, b.0, "a `&` job is a subshell, and a subshell reseeds");
}

#[test]
fn a_wait_arm_gets_its_own_seed() {
    // The event-case `wait`: a ready descriptor's arm runs in a forked child, and
    // the fork reseeds it — the arm's own three-draw line differs between two runs
    // (1 in 2^45) while the parent's seeded tuples stay pinned on both sides of it.
    // The second `wait` round finalizes the arm before `P2` (task #49:
    // dispatch is async, so the first round only forks it).
    let script = "RANDOM=5\nbuiltin pipe %>%rd %>%wr\necho ping >%wr\n\
                  printf \"P %s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\"\n\
                  wait\n\treadable %rd)\n\t\tread -u %? LINE\n\t\t\
                  printf \"%s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\" ;;\ndone\n\
                  wait\n\tafter 1000) true ;;\ndone\n\
                  printf \"P2 %s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\"\n";
    let a = run_file("arm", script);
    let b = run_file("arm", script);
    assert_eq!(a.1, "", "stderr={:?}", a.1);
    assert_eq!(a.2, 0);
    let parent = format!("{} {} {}", SEED5[0], SEED5[1], SEED5[2]);
    assert_eq!(a.0.lines().next().unwrap(), format!("P {parent}"));
    assert_eq!(a.0.lines().last().unwrap(), format!("P2 {parent}"));
    assert_eq!(b.0.lines().next().unwrap(), format!("P {parent}"));
    assert_eq!(b.0.lines().last().unwrap(), format!("P2 {parent}"));
    assert_ne!(a.0.lines().nth(1).unwrap(), b.0.lines().nth(1).unwrap());
}

// --- the seed rules ---

#[test]
fn every_write_path_seeds_through_the_setter() {
    // bash: `let RANDOM=n` and `((RANDOM=n))` land on the same sequence as
    // `RANDOM=n`; every fdshell write path reaches the one setter entry.
    let plain = run("RANDOM=12345; printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\"");
    for script in [
        "let RANDOM=12345; printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\"",
        "((RANDOM=12345)); printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\"",
    ] {
        let got = run(script);
        assert_eq!(got.1, "", "stderr={:?}", got.1);
        assert_eq!(got, plain, "{script}");
    }
    // The `export` assignment form is an assignment **and** a read (task
    // #790): it seeds, then draws once, so its two printed draws are the
    // plain run's draws two and three.
    let three = run("RANDOM=12345; printf \"%s %s %s\\n\" \"$RANDOM\" \"$RANDOM\" \"$RANDOM\"");
    let mut draws = three.0.split_whitespace();
    let _ = draws.next();
    let expected = format!("{} {}\n", draws.next().unwrap(), draws.next().unwrap());
    let got = run("export RANDOM=12345; printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\"");
    assert_eq!(got.1, "", "stderr={:?}", got.1);
    assert_eq!(got.0, expected, "the export's own draw shifts the sequence");
    // A different seed answers a different sequence (fdshell's own numbers).
    assert_ne!(
        plain.0,
        run("RANDOM=7; printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\"").0
    );
}

#[test]
fn a_non_numeric_seed_lands_where_an_unparseable_one_lands() {
    // bash agrees on this one class: `RANDOM=abc` ≡ `RANDOM=0`.
    let zero = run("RANDOM=0; printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\"");
    assert_eq!(
        run("RANDOM=abc; printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\""),
        zero
    );
    assert_eq!(
        run("RANDOM=18446744073709551615; printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\""),
        zero
    );
}

#[test]
fn an_array_element_write_does_not_seed() {
    // bash measures an array-element write as **not** the assign hook; fdshell's
    // hook is the scalar setter, so the seeded sequence continues (pinned).
    let (out, err, code) =
        run("RANDOM=5; RANDOM[1]=x; printf \"[%s] [%s]\\n\" \"$RANDOM\" \"$RANDOM\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, format!("[{}] [{}]\n", SEED5[0], SEED5[1]));
}

#[test]
fn the_inherited_environment_does_not_seed() {
    // bash: `RANDOM=7 bash -c 'echo $RANDOM'` is not deterministic — an inherited
    // env row registers the name at startup but never seeds the generator.
    let script = "printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\"";
    for _ in 0..2 {
        let a = Command::new(BIN)
            .env("RANDOM", "7")
            .args(["-c", script])
            .output()
            .unwrap();
        let b = Command::new(BIN)
            .env("RANDOM", "7")
            .args(["-c", script])
            .output()
            .unwrap();
        assert_ne!(a.stdout, b.stdout, "two runs of the same env row differ");
    }
}

// --- `set -u`, `unset`, export ---

#[test]
fn set_u_never_bails_while_the_name_is_registered() {
    let (out, err, code) = run("set -u; RANDOM=5; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(
        out,
        format!("[{}]\n", SEED5[0]),
        "the reference is never unbound"
    );
}

#[test]
fn set_u_bails_after_unset_random_and_the_modes_keep_their_rc() {
    // fdshell reports the read and keeps its own rc in **both** modes; the
    // mode-dependent rc is bash's (1 from a script, 127 from `-c`).
    let dash_c = run("set -u; RANDOM=7; unset RANDOM; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(dash_c.2, 1, "`-c` mode keeps fdshell's rc");
    assert!(
        dash_c.1.contains("RANDOM: unbound variable"),
        "stderr={}",
        dash_c.1
    );

    let script = run_file(
        "nounset",
        "set -u\nRANDOM=7\nunset RANDOM\nprintf \"[%s]\\n\" \"$RANDOM\"\n",
    );
    assert_eq!(script.2, 1, "script mode keeps fdshell's rc");
    assert!(
        script.1.contains("RANDOM: unbound variable"),
        "stderr={}",
        script.1
    );

    // The **fresh-shell** half of the same rule (task #789): no store ever held the
    // name, so the plain `unset` has to reach the deregistration through the
    // parameter layer's claim. Bash measures `RANDOM: unbound variable` with its own
    // mode-dependent rc in both (127 from `-c`, 1 from a script, 2026-12-21);
    // fdshell keeps its rc 1 in both, as above.
    let fresh_c = run("set -u; unset RANDOM; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(fresh_c.2, 1, "`-c` mode keeps fdshell's rc");
    assert!(
        fresh_c.1.contains("RANDOM: unbound variable"),
        "stderr={}",
        fresh_c.1
    );

    let fresh_script = run_file(
        "nounset-fresh",
        "set -u\nunset RANDOM\nprintf \"[%s]\\n\" \"$RANDOM\"\n",
    );
    assert_eq!(fresh_script.2, 1, "script mode keeps fdshell's rc");
    assert!(
        fresh_script.1.contains("RANDOM: unbound variable"),
        "stderr={}",
        fresh_script.1
    );
}

#[test]
fn unset_random_ends_the_registration_on_a_fresh_shell() {
    // The row that made this a bug (task #789): on a fresh shell the name is
    // registered and held by no store, so the store-only `unset` door answered
    // "not a variable", took the function branch and left the name drawing. Bash
    // prints `[]` at rc 0 (measured 2026-12-21), and a second `unset` is the
    // silent no-op.
    let (out, err, code) = run("unset RANDOM; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");

    let (out, err, code) = run("unset RANDOM; unset RANDOM; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");

    // A later assignment is an ordinary value from then on, exactly as the
    // assigned-name row below measures it.
    let (out, err, code) = run("unset RANDOM; RANDOM=7; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[7]\n");
}

#[test]
fn unset_random_stops_being_special() {
    // The registration ends and the store row goes with it: empty at rc 0 (bash
    // too), and a later assignment is an ordinary value — the literal `7`.
    let (out, err, code) = run("RANDOM=7; unset RANDOM; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");

    let (out, err, code) = run("RANDOM=7; unset RANDOM; RANDOM=7; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[7]\n", "bash prints `7` the same way");
}

#[test]
fn random_stays_out_of_the_child_environment() {
    let (out, _, _) = run("RANDOM=5; printenv RANDOM; printf \"rc=%s\\n\" $?");
    assert_eq!(out, "rc=1\n", "not exported by default (bash agrees)");
}

#[test]
fn unset_random_leaves_no_export_row() {
    // Task #789's third row: once the registration has ended the name is no longer
    // a parameter, so a bare `export RANDOM` is the **attribute-only** row of
    // #768 — no value, no child row — and `printenv` answers rc 1. Bash measures
    // the same shape (no row, rc 1, 2026-12-21).
    let (out, err, code) =
        run("unset RANDOM; export RANDOM; printenv RANDOM; printf \"rc=%s\\n\" $?");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "rc=1\n", "no child row for an attribute-only name");
}

#[test]
fn an_explicit_export_exports_the_draw() {
    // bash's `export RANDOM` is itself a reference, so it draws and exports the
    // draw (measured 18498 for seed 5); fdshell's export draws through the same
    // entry and records it like any other reference.
    let (out, err, code) = run("RANDOM=5; export RANDOM; printenv RANDOM");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, format!("{}\n", SEED5[0]));

    // `export RANDOM=7` is the assignment form: bash's assignment-and-read
    // seeds from the operand, then draws, and exports the draw (task #790).
    let (out, _, _) = run("RANDOM=5; export RANDOM=7; printenv RANDOM");
    assert_eq!(out, format!("{}\n", SEED7[0]));
}

#[test]
fn an_export_assignment_draws_after_seeding() {
    // The `set` listing shows the export's recorded draw, and a second
    // listing repeats it — the listing never draws.
    let (out, err, code) = run("RANDOM=5; export RANDOM=7; set | grep \"^RANDOM=\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, format!("RANDOM={}\n", SEED7[0]));
    let (out, _, _) =
        run("RANDOM=5; export RANDOM=7; set | grep \"^RANDOM=\"; set | grep \"^RANDOM=\"");
    assert_eq!(
        out,
        format!("RANDOM={}\nRANDOM={}\n", SEED7[0], SEED7[0]),
        "the recorded draw repeats, not a new draw"
    );

    // The next read answers the draw after the export's own.
    let (out, _, _) = run("RANDOM=5; export RANDOM=7; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(out, format!("[{}]\n", SEED7[1]));

    // Unregistered, the name is an ordinary literal (bash agrees).
    let (out, _, _) = run("unset RANDOM; export RANDOM=7; printenv RANDOM");
    assert_eq!(out, "7\n");

    // `declare -x` exports the operand and consumes no draw — the guard
    // that the draw lives in the `export` door, not in `set_export`.
    let (out, _, _) =
        run("RANDOM=5; declare -x RANDOM=7; printenv RANDOM; printf \"[%s]\\n\" \"$RANDOM\"");
    assert_eq!(out, format!("7\n[{}]\n", SEED7[0]));

    // A non-numeric operand seeds 0, like a plain assignment — and the
    // export's own draw consumes the first seed-0 draw, so the next read
    // answers the second.
    let (out, _, _) = run("RANDOM=5; export RANDOM=abc; printf \"[%s]\\n\" \"$RANDOM\"");
    let (zero, _, _) = run("RANDOM=0; printf \"%s %s\\n\" \"$RANDOM\" \"$RANDOM\"");
    let second = zero.split_whitespace().nth(1).unwrap();
    assert_eq!(out, format!("[{second}]\n"));
}

// --- the arms that read the store: they answer the parameter layer (task #659) ---

#[test]
fn the_length_arm_answers_the_length_of_the_draw() {
    // bash: the length of the **drawn** number (measured `[5]`, its draw 18498);
    // fdshell's seeded draw is `SEED5[0]`, five digits, so the row is the same.
    let (out, err, code) = run("RANDOM=5; printf \"[%s]\\n\" \"${#RANDOM}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[5]\n", "the length of the drawn number");
}

#[test]
fn arithmetics_bare_name_answers_the_draw() {
    // bash: a draw (measured 18498 for seed 5, its first). fdshell's arithmetic
    // resolves the bare name through the same lookup, so it answers the draw too.
    let (out, err, code) = run("RANDOM=5; printf \"[%s]\\n\" \"$((RANDOM))\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, format!("[{}]\n", SEED5[0]));
}

#[test]
fn the_indirect_arm_answers_the_draw() {
    // bash: a draw (measured 18498 for seed 5). The indirect arm resolves its
    // target through the parameter layer (task #260), so the gate-claimed name
    // answers the draw here too — parity, and the row's own seed makes the
    // number fdshell's (`SEED5[0]`).
    let (out, err, code) = run("RANDOM=5; n=RANDOM; printf \"[%s]\\n\" \"${!n}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, format!("[{}]\n", SEED5[0]));
}

#[test]
fn the_set_listing_answers_the_recorded_draw() {
    // bash lists the assigned bytes before the first read and the **drawn** number
    // after it, and the listing itself never draws (measured: two reads leave the
    // last draw listed, not a third). fdshell records every draw, so the listing
    // shows the record — and a read that reaches the parent is an **assignment**:
    // a command's own argument expansion runs in the launch child (task #651's
    // shape), so its draw stays in that child.
    let (out, err, code) = run("RANDOM=5; set | grep \"^RANDOM=\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(
        out, "RANDOM=5\n",
        "before a read the store's bytes are listed"
    );

    let (out, _, _) = run("RANDOM=5; y=$RANDOM; set | grep \"^RANDOM=\"");
    assert_eq!(
        out,
        format!("RANDOM={}\n", SEED5[0]),
        "after a read the draw is listed"
    );

    // The export's own draw is what the listing shows — bash measures the same row.
    let (out, _, _) = run("RANDOM=5; export RANDOM; set | grep \"^RANDOM=\"");
    assert_eq!(out, format!("RANDOM={}\n", SEED5[0]));

    // A forked child inherits the record, which is bash's measured subshell row.
    let (out, _, _) =
        run("RANDOM=5; y=$RANDOM; c=$(set | grep \"^RANDOM=\"); printf \"%s\\n\" \"$c\"");
    assert_eq!(out, format!("RANDOM={}\n", SEED5[0]));
}
