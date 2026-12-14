// ——— A failed capture names the capture layer (task #528). STYLE §4.7 and §4.16:
// the frame a failed capture prints must be the one that actually failed. The capture
// socketpair *is* created (`launch.rs` / `pipeline.rs` own that frame honestly), so a
// middle frame naming its creation contradicts the actionable `CaptureError` under it;
// the capture layer's own display is the frame instead. Printed text is the pin — the
// `at …` source frames are not (debug builds add them and they move). The rc does not
// move: the failure still reaches `main`'s error arm and exits 1.

#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// `fdshell -c script` as `(stdout, stderr, exit code)`.
fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// The task's first reproducer: a foreground capture whose target is unsatisfied.
/// The report names the launch layer and the capture's own message; nothing names a
/// socketpair that was created.
#[test]
fn an_incomplete_capture_names_the_capture_layer() {
    let (_out, err, rc) = run("echo hi %>%x");
    assert_eq!(rc, 1, "stderr={err}");
    assert!(err.contains("launch failed"), "stderr={err}");
    assert!(err.contains("incomplete capture"), "stderr={err}");
    assert!(
        !err.contains("socketpair"),
        "the socketpair was created, stderr={err}"
    );
}

/// The task's second reproducer: the second `pipe` captures into a target the first
/// one set. Same shape, `Exists` as the actionable message.
#[test]
fn an_existing_capture_target_names_the_capture_layer() {
    let (_out, err, rc) = run("builtin pipe %rd>%r %wr>%w; builtin pipe %rd>%r %wr>%w");
    assert_eq!(rc, 1, "stderr={err}");
    assert!(err.contains("launch failed"), "stderr={err}");
    assert!(
        err.contains("capture target already exists"),
        "stderr={err}"
    );
    assert!(
        !err.contains("socketpair"),
        "the socketpair was created, stderr={err}"
    );
}

/// The pipeline path's same shape: the first line sets `%r`, the pipeline's last
/// stage exits 0 so `run_pipeline` applies the capture, and the slot bails `Exists`
/// before any receive. `pipeline execution failed` is gone with the misnaming.
#[test]
fn a_failed_capture_in_a_pipeline_names_the_capture_layer() {
    let (_out, err, rc) = run("builtin pipe %rd>%r; builtin echo x | builtin echo y %rd>%r");
    assert_eq!(rc, 1, "stderr={err}");
    assert!(err.contains("pipeline failed"), "stderr={err}");
    assert!(
        err.contains("capture target already exists"),
        "stderr={err}"
    );
    assert!(
        !err.contains("socketpair"),
        "the socketpair was created, stderr={err}"
    );
    assert!(
        !err.contains("pipeline execution failed"),
        "the pipeline ran, stderr={err}"
    );
}
