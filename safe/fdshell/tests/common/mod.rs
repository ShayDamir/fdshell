//! The suite's shared bounded-wait harness: the timing shape every flaky row
//! re-derives, written once.
//!
//! A timing-sensitive row decides on an **event** under a deadline — the child
//! exiting, a needle landing on a pty, the kernel's own job state — and never on a
//! wall clock. The copies of this shape drift (a fixed sleep here, a bare `poll`
//! there, a kill that leaves the grandchildren alive), and a load-dependent copy is
//! a bug in every copy, so the bound, the cadence and the cleanup live here instead
//! of in each row.
//!
//! Three rules the harness encodes:
//!
//! 1. **Event, never sleep** — `.config/nextest.toml`'s 10 s `slow-timeout` is the
//!    suite's bound; every bound below it is a diagnostic, not a wait.
//! 2. **A bound kills the whole tree** — the child *and* every process it forked,
//!    recursively (`descendants` walks `children_of` level by level, so a
//!    `script → $SHELL → fdshell` chain dies to the bottom), so a regression
//!    panics with the script instead of leaving orphans holding the pipes.
//! 3. **End of input is a key, re-sent when lost** — closing the harness's stdin is
//!    not a delivery under load (task #761 measures 1 leg in 8 losing it): the EOF
//!    key is written with the row's input, and re-sent only when the event is
//!    absent, so the happy path keeps its single event.

use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::str;
use std::time::{Duration, Instant};

use sys::Pid;
use sys::poll::{POLLIN, PollFd, poll};
use sys::signal::{SIGKILL, kill};

/// The shell under test — every row spawns this binary, never a build path.
pub const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// The bounded child's bound: strictly under nextest's 10 s `slow-timeout`, so the
/// harness's panic — not a bare timeout — reports a regression.
pub const BOUND: Duration = Duration::from_secs(5);

/// The pty event loop's bound: the same rule, for a row that waits on an event
/// instead of a child's exit.
pub const SETTLE: Duration = Duration::from_secs(5);

/// The `poll` timeout, i.e. the event loop's cadence.
pub const POLL_STEP_MS: i32 = 50;

/// Bytes one poll-guarded read takes; pty lines are far shorter.
const CHUNK: usize = 1024;

/// The `ignoreeof` hint: the only observable proving the option took effect, and
/// the event the pty EOF rows decide on.
pub const HINT: &str = "use `exit' to leave";

/// The byte the shell reads as the end of input on an empty line (task #643: raw
/// mode took the kernel's EOF away, so the key is the delivery).
const EOF_KEY: u8 = 0x04;

/// How many times the event loop re-sends the end of input before it gives up.
/// A re-send fires only when the event is **absent**, so a healthy leg never pays
/// one and the hint-count pins (`count == 1`) stay put.
const EOF_RESENDS: u32 = 2;

/// All pids whose parent is `parent`.
///
/// `/proc/<pid>/stat`'s `comm` field may hold spaces and parens, so the fields are
/// read from the last `)` on: `state ppid …` follow it.
pub fn children_of(parent: u32) -> Vec<u32> {
    let mut pids = Vec::new();
    for entry in std::fs::read_dir("/proc").unwrap() {
        let name = entry.unwrap().file_name();
        let Ok(pid) = name.to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        let fields = stat.rsplit(')').next().unwrap_or("");
        let ppid = fields
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok());
        if ppid == Some(parent) {
            pids.push(pid);
        }
    }
    pids
}

/// Every descendant of `root`, breadth-first: the children, then the children's
/// children, so a `script → $SHELL → fdshell` chain is walked to the bottom
/// (task #862: a one-level walk killed only the `$SHELL` and left the shell
/// spinning on the pty).
fn descendants(root: u32) -> Vec<u32> {
    let mut found = children_of(root);
    let mut next = 0;
    while let Some(&pid) = found.get(next) {
        found.extend(children_of(pid));
        next += 1;
    }
    found
}

/// SIGKILL every descendant of `child`, then `child` itself, but do not reap: the
/// caller's `wait_with_output` still has to drain the pipes. The descendants are
/// collected before anything is signalled, so killing the parent first cannot
/// reparent a grandchild out from under the walk.
pub fn kill_descendants(child: &mut Child) {
    for pid in descendants(child.id()) {
        let _ = kill(Pid::from_raw(pid as i32), SIGKILL);
    }
    let _ = child.kill();
}

/// SIGKILL `child` and every process it forked, recursively, then reap it. A bound
/// that kills only the child leaves the grandchildren holding the harness's pipes,
/// which is what makes a killed row look slow to the next one.
pub fn kill_tree(child: &mut Child) {
    kill_descendants(child);
    let _ = child.wait();
}

/// A `Child` that cleans up its own tree on drop: every `script -qec` spawn the
/// rows drive by hand (`tests/job_control.rs`) ends killed-or-exited, because a
/// `panic!` in a `wait_for` or a nextest `terminate-after` kill of the test
/// binary strands the chain otherwise. Disarmed by [`GuardedChild::wait_bounded`]
/// once the child has exited and been reaped.
pub struct GuardedChild {
    inner: Option<Child>,
    armed: bool,
}

impl GuardedChild {
    /// Spawn `cmd`, armed: dropping it before a successful wait kills the tree.
    pub fn spawn(cmd: &mut Command) -> Self {
        Self {
            inner: Some(cmd.spawn().unwrap()),
            armed: true,
        }
    }

    /// Wait for the child up to `budget`, poll-guarded; on expiry the whole tree
    /// dies and the wait still drains, so a hanging row reports with its stream
    /// instead of burning nextest's bound. Disarms the guard: the child is reaped
    /// here, so drop has nothing left to kill.
    pub fn wait_bounded(&mut self, budget: Duration) -> std::process::Output {
        // Take stdin out first: `wait_with_output` drops it, which makes
        // `script` exit before its own child (a `fdshell` still finishing a
        // background job) — and then the descendant walk finds nobody, the
        // parent having already reparented the shell to init (task #862).
        let _stdin = self.inner.as_mut().unwrap().stdin.take();
        let deadline = Instant::now() + budget;
        loop {
            let exited = self.inner.as_mut().unwrap().try_wait().unwrap().is_some();
            if exited || Instant::now() >= deadline {
                // Kill descendants either way: on expiry the tree is still
                // ours to walk, and a `script` that exited does not wait for
                // its own child either.
                kill_descendants(self.inner.as_mut().unwrap());
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.armed = false;
        self.inner.take().unwrap().wait_with_output().unwrap()
    }
}

impl std::ops::Deref for GuardedChild {
    type Target = Child;

    fn deref(&self) -> &Child {
        self.inner.as_ref().unwrap()
    }
}

impl std::ops::DerefMut for GuardedChild {
    fn deref_mut(&mut self) -> &mut Child {
        self.inner.as_mut().unwrap()
    }
}

impl Drop for GuardedChild {
    fn drop(&mut self) {
        if self.armed
            && let Some(mut child) = self.inner.take()
        {
            kill_tree(&mut child);
        }
    }
}

/// Run `script` with a bounded child: on the bound the whole tree dies and the row
/// panics with `why` naming the regression, not a bare timeout.
pub fn run_bounded(script: &str, why: &str) -> (String, String, i32) {
    let mut child = Command::new(BIN)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + BOUND;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {}
            Err(e) => panic!("try_wait failed: {e}"),
        }
        if Instant::now() >= deadline {
            kill_tree(&mut child);
            panic!("`{script}` did not finish in {BOUND:?} — {why}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().unwrap();
    (
        str::from_utf8(&out.stdout).unwrap().to_string(),
        str::from_utf8(&out.stderr).unwrap().to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// The bound of [`until_stopped`]: tries × step, measured at ~27 ms per try on a
/// 32-core host (a `cut` and a `sleep` fork per try), so 100 tries bound a stalled
/// leg at ~2.7 s — ~100x the 24 ms stop-landing latency measured under a 40-spinner
/// load, and inside every consuming row's kill.
const WAIT_STOPPED_TRIES: u32 = 100;

/// The script fragment that waits until the kernel has really stopped the job the
/// shell variable `var` names.
///
/// `kill -STOP` only queues the signal, and fdshell's job state is a
/// `waitid(WUNTRACED|WNOHANG)` probe that **consumes** the pending stop
/// (`unsafe/sys/src/localfd/wait_pidfd.rs::poll_stop_or_exit`,
/// `safe/fdshell/src/state/jobs/list.rs::stopped`), so the row's `bg`/`fg`/`jobs`
/// must be the first to see it *and* the stop must already have landed when they
/// look. A fixed sleep is the wall-clock assumption that fails on a loaded host
/// (measured: 3/20 and 5/20 misses of the jobspec matrix at 40 spinners against a
/// ~0 gap); this reads the kernel's own task state instead, and stays bounded so a
/// row whose job died first still fails at its assertion.
///
/// Field 3 of `/proc/<pid>/stat` is the state only while `comm` holds no space —
/// true for `sleep` and `sh`, the commands these rows launch.
/// LESSONS: "The parent-side `setpgid` is the racy one, so a group read back from
/// `/proc` is a probabilistic pin (task #18)"
pub fn until_stopped(var: &str) -> String {
    format!(
        "for ((i=0;i<{WAIT_STOPPED_TRIES};i++)); do \
         [ \"$(cut -d' ' -f3 /proc/${var}/stat 2>/dev/null)\" = T ] && break; \
         sleep 0.02; done;"
    )
}

/// The bounded event a pty row decides on.
pub enum Event<'a> {
    /// The row ends with `exit` (or its line replaces the shell): the child's exit
    /// closes the pty's pipes, so the drain itself is the event.
    Exit,
    /// The row's event is `needle` landing on stdout while the shell is alive.
    Seen(&'a str),
    /// The row's event is the child's exit, bounded by the budget: a child still
    /// alive at the bound is killed and reported as alive (a row about a **key** —
    /// the shell blocks, and the row pins that it is alive).
    ExitBounded,
}

/// Poll std's own stdout pipe for [`POLL_STEP_MS`] and append what a poll-guarded
/// read yields: readiness means data or EOF is available, so the read cannot block,
/// and nothing is read after the event. The fd is std's own pipe, borrowed for one
/// `poll`, so no fd-type rule is bent (STYLE §5.1).
pub fn poll_into(child: &mut Child, observed: &mut Vec<u8>) {
    let Some(pipe) = child.stdout.as_mut() else {
        return;
    };
    let mut pfd = [PollFd::new(pipe.as_raw_fd(), POLLIN)];
    if poll(&mut pfd, POLL_STEP_MS).unwrap() == 0 {
        return;
    }
    let mut buf = vec![0u8; CHUNK];
    let read = pipe.read(&mut buf).unwrap();
    buf.truncate(read);
    observed.append(&mut buf);
}

/// Block until the child has produced **something** — the first prompt, which the
/// session draws after it has entered raw mode (task #643) — or has exited. The
/// input a row writes afterwards therefore lands under the mode the row is about,
/// with the editor as the only producer of its echo. Bytes read here belong to the
/// row's stream, so the caller keeps them in front of the rest.
pub fn pace_first_output(child: &mut Child, observed: &mut Vec<u8>) {
    let deadline = Instant::now() + SETTLE;
    while observed.is_empty() && Instant::now() < deadline {
        poll_into(child, observed);
    }
}

/// The shape that ends on the child's own exit: write, close the pty's stdin, drain.
pub fn write_and_close(child: &mut Child, input: &str) {
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    drop(child.stdin.take().unwrap());
}

/// Write `input` followed by the end-of-input **key**, and keep the harness's end
/// of the pipe open so the key can be re-sent. The close is not the delivery: under
/// load the pty loses it (task #761), while a key written with the row's bytes
/// arrives with them.
fn write_and_hold(child: &mut Child, input: &str) {
    let mut body = input.as_bytes().to_vec();
    if !input.ends_with('\u{4}') {
        body.push(EOF_KEY);
    }
    let stdin = child.stdin.as_mut().unwrap();
    stdin.write_all(&body).unwrap();
    stdin.flush().unwrap();
}

/// The end of input, again — the bounded re-send of a leg that never saw it.
fn resend_eof(child: &mut Child) {
    let stdin = child.stdin.as_mut().unwrap();
    stdin.write_all(&[EOF_KEY]).unwrap();
    stdin.flush().unwrap();
}

/// The paced pty run every row shape shares, over a child the caller spawns: wait for
/// the first prompt, write `input`, wait for `event` under `budget`, then `kill` a
/// live child and drain. Reports the pty's bytes (the paced ones first), the exit code
/// (`None` while the shell is alive) and whether it was.
///
/// The wait is the event, never a fixed sleep, and `try_wait` is checked first on
/// every iteration, so an exit always decides the verdict and a deadline is never
/// read as "alive". A `Seen` row that has not seen its needle by the deadline gets
/// the end of input re-sent [`EOF_RESENDS`] times before the loop gives up.
///
/// The child's stdout **and** stderr both go to the pty, so the stream is the two of
/// them as the pty saw them, plus the echo of the input and its `\r\n`: assert
/// `contains` and counts, never exact equality.
fn run_child(
    child: Child,
    input: &str,
    event: Event,
    budget: Duration,
) -> (Vec<u8>, Vec<u8>, Option<i32>, bool) {
    let mut child = child;
    let mut paced: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut paced);
    let mut observed: Vec<u8> = Vec::new();
    match event {
        Event::Exit => {
            // The row ends with `exit` (or its line replaces the shell): the child's
            // exit closes the pty's pipes, so the drain itself is the event. The wait
            // is bounded by `budget` (task #862): an unbounded `wait_with_output`
            // stranded the whole `script` chain when a mutant hung the row, and
            // nextest's kill of the test binary reaped nothing under it.
            write_and_close(&mut child, input);
            let deadline = Instant::now() + budget;
            let mut alive = false;
            while Instant::now() < deadline && child.try_wait().unwrap().is_none() {
                poll_into(&mut child, &mut observed);
            }
            if child.try_wait().unwrap().is_none() {
                alive = true;
            }
            // Descendants either way: `script` exiting does not wait for its own
            // child, so a lingering `fdshell` would outlive the row (task #862).
            kill_descendants(&mut child);
            let output = child.wait_with_output().unwrap();
            observed.extend_from_slice(&output.stdout);
            return (paced, observed, output.status.code(), alive);
        }
        Event::Seen(needle) => {
            write_and_hold(&mut child, input);
            let mut deadline = Instant::now() + budget;
            let mut resends = EOF_RESENDS;
            let mut seen = false;
            loop {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                poll_into(&mut child, &mut observed);
                // The needle is ASCII, so a split read can delay the event by one
                // iteration at most.
                if String::from_utf8_lossy(&observed).contains(needle) {
                    seen = true;
                    break;
                }
                if Instant::now() >= deadline {
                    if resends == 0 {
                        break;
                    }
                    resends -= 1;
                    resend_eof(&mut child);
                    deadline = Instant::now() + budget;
                }
            }
            // The event ends the wait, not the stream: the bytes the shell writes
            // *after* the needle (the prompt that follows an ignored EOF) are the
            // row's, and the readiness window that delivered the needle is still open
            // for one more read. Without it a row that counts what follows the event
            // reads the shell's next draw as missing (measured: the snapshot row's
            // second prompt lands in the same window or not at all).
            if seen {
                poll_into(&mut child, &mut observed);
            }
        }
        Event::ExitBounded => {
            write_and_close(&mut child, input);
            let deadline = Instant::now() + budget;
            while Instant::now() < deadline && child.try_wait().unwrap().is_none() {
                poll_into(&mut child, &mut observed);
            }
        }
    }
    let alive = child.try_wait().unwrap().is_none();
    // The whole tree (task #862), not just `child`: a `Seen`/`ExitBounded` row
    // that leaves the shell alive must not leave the `script` chain, and a
    // `script` that exited does not wait for its own child either.
    kill_descendants(&mut child);
    let output = child.wait_with_output().unwrap();
    observed.extend_from_slice(&output.stdout);
    (paced, observed, output.status.code(), alive)
}

/// [`run_child`] on `script -qec <command> /dev/null`: `command` is what the pty runs
/// (the binary, or `env PS1=… <bin>` for a row whose `PS1` must be in place before its
/// first prompt).
pub fn run_script(
    command: &str,
    input: &str,
    event: Event,
    budget: Duration,
) -> (Vec<u8>, Option<i32>, bool) {
    run_script_env(command, &[], input, event, budget)
}

/// [`run_script`] with the child's environment the row supplies: a `Some` value sets
/// the name, a `None` removes it (a row whose prompt-time value must **not** be
/// inherited — `tests/history.rs`' editor rows).
pub fn run_script_env(
    command: &str,
    envs: &[(&str, Option<&str>)],
    input: &str,
    event: Event,
    budget: Duration,
) -> (Vec<u8>, Option<i32>, bool) {
    let mut cmd = Command::new("script");
    cmd.args(["-qec", command, "/dev/null"]);
    apply_env(&mut cmd, envs);
    run_pty(cmd, input, event, budget)
}

/// [`run_child`] on the pty child the caller has configured — `script -qec <command>
/// /dev/null` with its own cwd and environment (a row that names its own `PATH`, or
/// runs the session in a scratch directory). The harness sets the three pipes.
pub fn run_pty(
    mut cmd: Command,
    input: &str,
    event: Event,
    budget: Duration,
) -> (Vec<u8>, Option<i32>, bool) {
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (paced, observed, code, alive) = run_child(cmd.spawn().unwrap(), input, event, budget);
    let mut stream = paced;
    stream.extend_from_slice(&observed);
    (stream, code, alive)
}

/// [`run_pty`] reporting only what follows the pace: a row whose pins are whole lines of
/// the transcript, where the first prompt shares a line with the first keystroke's echo
/// (`tests/history.rs` drops the paced bytes for the same reason).
pub fn run_pty_after_pace(
    mut cmd: Command,
    input: &str,
    event: Event,
    budget: Duration,
) -> (Vec<u8>, Option<i32>, bool) {
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (_paced, observed, code, alive) = run_child(cmd.spawn().unwrap(), input, event, budget);
    (observed, code, alive)
}

/// The quiet window [`run_pty_chunks`]' settle waits for.
///
/// "The stream grew" is not "the shell answered this chunk": the prompt is a subprocess,
/// so its bytes land async and satisfy a growth settle before the shell has read
/// anything. The settle therefore waits for the growth to **stop** — the only observable
/// of "it is back at its read", which is what a chunk that has to be its own read needs.
const QUIET: Duration = Duration::from_millis(200);

/// The paced run: [`run_pty`]'s shape with the input written in **chunks**, one chunk per
/// write and the shell's own answer waited for between them, so a byte that has to be
/// **its own read** arrives alone. The single-write shape cannot carry one — a lone `ESC`
/// sent with the next byte decodes as `Control(0x1b)`, the cut-short lead, not the mode
/// key — which is why every editor row lives in process and this is the one pty shape
/// that pays for pacing (task #775's `vicmd` row).
///
/// The event is the child's exit, so the row's **last chunk has to end the shell**:
/// closing the harness's stdin does not (`script` keeps the pty open, measured). The
/// drain is therefore **bounded** and a live child is killed, so a row whose last chunk
/// did not end the shell fails at its own assertion — with its stream — instead of
/// burning nextest's bound. Each settle is bounded by [`SETTLE`] too, and a chunk that
/// answers with nothing spends the bound, so a row's chunks answer.
pub fn run_pty_chunks(mut cmd: Command, chunks: &[&str]) -> (Vec<u8>, Option<i32>) {
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut paced: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut paced);
    let mut observed: Vec<u8> = Vec::new();
    for (index, chunk) in chunks.iter().enumerate() {
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(chunk.as_bytes()).unwrap();
        stdin.flush().unwrap();
        if index + 1 == chunks.len() {
            break;
        }
        let deadline = Instant::now() + SETTLE;
        let mut last = observed.len();
        let mut quiet = Instant::now();
        while child.try_wait().unwrap().is_none() && Instant::now() < deadline {
            poll_into(&mut child, &mut observed);
            if observed.len() != last {
                last = observed.len();
                quiet = Instant::now();
            } else if quiet.elapsed() >= QUIET {
                break;
            }
        }
    }
    drop(child.stdin.take().unwrap());
    let deadline = Instant::now() + SETTLE;
    while Instant::now() < deadline && child.try_wait().unwrap().is_none() {
        poll_into(&mut child, &mut observed);
    }
    // The whole tree (task #862), not just `child`: the last chunk that did not
    // end the shell must not leave the `script` chain behind, and a `script`
    // that exited does not wait for its own child either.
    kill_descendants(&mut child);
    let output = child.wait_with_output().unwrap();
    observed.extend_from_slice(&output.stdout);
    paced.extend_from_slice(&observed);
    (paced, output.status.code())
}

/// Apply a row's environment: a `Some` value sets the name, a `None` removes it.
pub fn apply_env(cmd: &mut Command, envs: &[(&str, Option<&str>)]) {
    for (name, value) in envs {
        match value {
            Some(value) => {
                cmd.env(name, value);
            }
            None => {
                cmd.env_remove(name);
            }
        }
    }
}

/// [`run_script`] on the shell binary, decoded lossily (every needle a row uses is
/// ASCII).
pub fn run_tty(input: &str, event: Event) -> (String, Option<i32>, bool) {
    let (bytes, code, alive) = run_script(BIN, input, event, SETTLE);
    (String::from_utf8_lossy(&bytes).to_string(), code, alive)
}

/// [`run_script`] with a row's own budget, for a row that spends [`SETTLE`] many
/// times over and cannot inherit it.
pub fn run_tty_bounded(input: &str, event: Event, budget: Duration) -> (String, Option<i32>, bool) {
    let (bytes, code, alive) = run_script(BIN, input, event, budget);
    (String::from_utf8_lossy(&bytes).to_string(), code, alive)
}

/// The exit-shaped pty run: every row whose input ends in `exit`, reported as the
/// pty's bytes and the child's exit code.
pub fn run_tty_exit(command: &str, input: &str) -> (String, Option<i32>) {
    let (bytes, code, _) = run_script(command, input, Event::Exit, SETTLE);
    (String::from_utf8_lossy(&bytes).to_string(), code)
}
