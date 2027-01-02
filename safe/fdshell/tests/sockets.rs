//! E2E: the socket-lifecycle builtins `bind`, `listen`, `accept`,
//! `connect`.
//!
//! For `bind`/`listen`/`accept` the test side plays the network peer
//! (abstract or AF_INET), the shell side plays the server; for `connect`
//! the script is the client (sometimes of its own server, which is the
//! point of the builtin). Abstract names are system-wide, so every address
//! is unique per test run.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::process::{Child, Command, Stdio};
use std::str;
use std::sync::atomic::{AtomicU64, Ordering};
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// A unique abstract-socket name (the abstract namespace is system-wide).
fn uniq(tag: &str) -> String {
    format!(
        "fdshell-sock-{tag}-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    )
}

/// Above the well-known ports; the span ends below the kernel's ephemeral
/// range (20000+), so a loopback `connect`'s kernel-chosen source port can
/// never equal the port a test names (LESSONS: a pid-derived fixed test port
/// is a shared name, its "passes on re-run" is pid luck, not timing).
const INET_PORT_BASE: u32 = 5_000;
const INET_PORT_SPAN: u32 = 14_000;

/// The floor of the kernel's ephemeral source-port range (Linux's default is
/// 20000–60999; hosts may start higher). Test ports stay strictly below it.
const EPHEMERAL_PORT_FLOOR: u32 = 20_000;

// The band must end below the ephemeral range: pinned at compile time so a
// future `INET_PORT_BASE`/`INET_PORT_SPAN` edit cannot silently re-open the
// collision the unique naming closed (the runtime half of the pin is
// `inet_ports_are_unique_and_below_the_ephemeral_range`).
const _: () = assert!(INET_PORT_BASE + INET_PORT_SPAN <= EPHEMERAL_PORT_FLOOR);

/// A port for one AF_INET test: unique per **call** (the same `NEXT_ID` the
/// abstract names use), stepped by a number coprime with the span so two
/// call sites in one binary never share a port, and stepped by the pid with
/// a coprime step so concurrent test binaries with adjacent pids do not land
/// on the same port. The value is not an assertion — only its uniqueness is.
/// The products are computed in `u64`: a Linux pid reaches 4.1M, and
/// `pid * 7_919` overflows `u32` under the debug profile's overflow checks.
fn inet_port() -> u16 {
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let pid = u64::from(std::process::id());
    let port = u64::from(INET_PORT_BASE) + (pid * 7_919 + seq * 613) % u64::from(INET_PORT_SPAN);
    u16::try_from(port).unwrap()
}

fn connect_abstract(name: &str) -> UnixStream {
    let addr = SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    UnixStream::connect_addr(&addr).unwrap()
}

fn run(script: &str) -> (String, String, i32) {
    let out = Command::new(BIN)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&out.stdout).unwrap().to_string(),
        str::from_utf8(&out.stderr).unwrap().to_string(),
        out.status.code().unwrap_or(-1),
    )
}

fn run_in(dir: &std::path::Path, script: &str) -> (String, String, i32) {
    let out = Command::new(BIN)
        .args(["-c", script])
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&out.stdout).unwrap().to_string(),
        str::from_utf8(&out.stderr).unwrap().to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// `EADDRINUSE`/`EADDRNOTAVAIL`: the port is taken. 98 is already pinned in
/// this file (`bind_abstract_no_file_created`). With the helper's errexit,
/// `111` (`ECONNREFUSED`) from the self-connect can only mean the script's
/// **own** listener is not live at a port its own `listen` bound — a real-bug
/// signature, so it stays out of the retry list.
const PORT_BUSY: [i32; 2] = [98, 99];
const INET_ATTEMPTS: u32 = 5;

/// Run an AF_INET script with a **bounded** retry, each attempt naming a
/// fresh port. Only the two port-busy exits are retried: every other status
/// is returned untouched, so a genuine failure still fails the test's own
/// assertion. No sleeps, at most `INET_ATTEMPTS` script runs, and the
/// assertions stay exactly as they are (`code == 0`, `out == "got:hi\n"`) —
/// a retry re-attempts the test, it never widens its tolerance.
///
/// The retry sees only the script's **final** status, so the script runs
/// under `set -e`: it must die at the failing socket builtin, with that
/// builtin's errno as the exit code, for 98/99 to be observable at all. A
/// script that continues past the failed builtin masks the port-busy status
/// behind a later rc-1 launch failure (the unset-`%c` redirect), and rc 1 is
/// not a status the retry may accept (LESSONS: "A pid-derived test port is a
/// shared name"; task #341). A caller that wants non-errexit inet semantics
/// must use `run` directly.
fn run_inet(script: &dyn Fn(u16) -> String) -> (String, String, i32) {
    let attempt = |port: u16| {
        let (out, err, code) = run(&format!("set -e; {}", script(port)));
        (code, (out, err))
    };
    let (code, (out, err)) = spawn_inet(attempt, band_ports());
    (out, err, code)
}

/// Bounded rename-and-re-attempt around a whole AF_INET cycle (spawn, peer
/// side, reap), a fresh port per attempt — `run_inet`'s rule for cycles whose
/// peer is the test process. The script runs under `set -e` (the callers
/// prefix it) so a port collision is the failing builtin's errno, not a later
/// rc 1. Only `PORT_BUSY` is re-attempted; the peer-side outcomes are
/// *returned*, not asserted, so a retried attempt swallows nothing — the test
/// asserts the returned outcome, unchanged. `ports` is a parameter so a pin
/// can name the sequence and force a collision on the attempts it controls;
/// production callers pass band naming.
fn spawn_inet<T>(
    mut attempt: impl FnMut(u16) -> (i32, T),
    mut ports: impl Iterator<Item = u16>,
) -> (i32, T) {
    let mut last = attempt(ports.next().unwrap());
    for _ in 1..INET_ATTEMPTS {
        if !PORT_BUSY.contains(&last.0) {
            break;
        }
        last = attempt(ports.next().unwrap());
    }
    last
}

/// The band-naming sequence production callers hand to `spawn_inet`: one
/// fresh `inet_port()` per attempt, its rule untouched.
fn band_ports() -> impl Iterator<Item = u16> {
    std::iter::from_fn(|| Some(inet_port()))
}

/// Spawn a shell that serves on a unique abstract address until the test
/// side connects; the script is the server.
fn spawn_server(script: &str) -> Child {
    Command::new(BIN)
        .args(["-c", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// `bind @name %>%s`: success, `statx` agrees, and no filesystem object
/// exists (abstract namespace).
#[test]
fn bind_abstract_no_file_created() {
    let dir = scratch("sock-abstract");
    let n = uniq("abs");
    let (out, err, code) = run_in(&dir, &format!("builtin bind @{n} %>%s; builtin statx %s"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("kind=sock"), "stdout={out:?}");
    assert!(!dir.join(&n).exists());
    // A second bind to the same abstract name while the first is held:
    // EADDRINUSE (98) — the script's last status.
    let (out, err, code) = run_in(
        &dir,
        &format!("builtin bind @{n} %>%s1; builtin bind @{n} %>%s2"),
    );
    assert_eq!(code, 98, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
}

/// `bind path %>%s`: the kernel resolves against the CWD and creates a
/// socket file; a stale path (left behind by an earlier shell) is
/// EADDRINUSE until unlinked; after unlink, rebind succeeds.
#[test]
fn bind_path_creates_socket_file() {
    let dir = scratch("sock-path");
    let (out, err, code) = run_in(&dir, "builtin bind sock %>%s; builtin statx %s");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("kind=sock"), "stdout={out:?}");
    let meta = std::fs::metadata(dir.join("sock")).unwrap();
    assert!(meta.file_type().is_socket());
    // The shell exited but the socket file remains: binding the same path
    // again is EADDRINUSE — the kernel's stale-path signal.
    let (out, err, code) = run_in(&dir, "builtin bind sock %>%s");
    assert_eq!(code, 98, "stdout={out:?} stderr={err:?}");
    // The script owns the path: unlink, then rebind succeeds.
    std::fs::remove_file(dir.join("sock")).unwrap();
    let (_out, err, code) = run_in(&dir, "builtin bind sock %>%s");
    assert_eq!(code, 0, "stderr={err:?}");
}

/// A second bind to the same path while the first fd var is held: the
/// script's last status is EADDRINUSE (98).
#[test]
fn bind_path_duplicate_while_held_is_eaddrinuse() {
    let dir = scratch("sock-pathdup");
    let (out, err, code) = run_in(&dir, "builtin bind sock %>%s1; builtin bind sock %>%s2");
    assert_eq!(code, 98, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
}

/// Pin of the AF_INET port-naming rule the tests below rest on (LESSONS: a
/// pid-derived test port is a shared name; "passes on re-run" is pid luck):
/// every `inet_port()` lands below the kernel's ephemeral range, and
/// successive calls never repeat a port. Both properties are load-bearing —
/// a `INET_PORT_BASE`/`INET_PORT_SPAN` edit that breaks either silently
/// restores the `EADDRINUSE` (98) flake task #239 removed.
#[test]
fn inet_ports_are_unique_and_below_the_ephemeral_range() {
    let mut seen = HashSet::new();
    for _ in 0..INET_ATTEMPTS * 8 {
        let port = inet_port();
        assert!(
            (INET_PORT_BASE as u16..EPHEMERAL_PORT_FLOOR as u16).contains(&port),
            "port {port} is not in the band below the ephemeral range"
        );
        assert!(seen.insert(port), "port {port} reused by a later call");
    }
}

/// One dgram-bind cycle's outcome: `(code, (bytes sent, timed recv))`.
type DgramOutcome = (
    i32,
    (Result<usize, std::io::Error>, Result<usize, std::io::Error>),
);

/// One dgram-bind cycle on `port`: the script binds and holds, the test side
/// probes. The peer outcomes are *returned* for the same reason as the TCP
/// rows — a panic inside the retry loop is fatal — and the test asserts them
/// after the loop.
fn dgram_probe_attempt(port: u16) -> DgramOutcome {
    let mut child = spawn_server(&format!(
        "set -e; builtin bind --type dgram --bind 127.0.0.1 --port {port} %>%s; sleep 1"
    ));
    std::thread::sleep(std::time::Duration::from_millis(500));
    let probe = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    probe.connect(("127.0.0.1", port)).unwrap();
    let sent = probe.send(b"x");
    probe
        .set_read_timeout(Some(std::time::Duration::from_millis(500)))
        .unwrap();
    // The datagram was queued for the shell's socket: no ICMP
    // port-unreachable, so a timed recv just waits. On a port the shell
    // never held, the connected probe answers ECONNREFUSED (111) instead.
    let r = probe.recv(&mut [0u8; 1]);
    let status = child.wait().unwrap();
    (status.code().unwrap_or(-1), (sent, r))
}

/// The assertions both dgram rows share. The probe is **connected** so the
/// assertion is a real guard: an *unconnected* probe answers `WouldBlock` to
/// a timed recv whether or not the port is bound (measured — send Ok, timed
/// recv just waits), so only the connected probe sees the ICMP
/// `ECONNREFUSED` (111) of a port the shell never held. The **status** is the
/// other guard; on retried attempts both peer outcomes are discarded, so
/// these assertions only ever see the final attempt.
fn check_dgram_probe(
    code: i32,
    sent: Result<usize, std::io::Error>,
    r: Result<usize, std::io::Error>,
) {
    assert!(
        matches!(sent, Ok(1)),
        "the peer's send must succeed, code={code} r={r:?}"
    );
    assert!(
        matches!(r, Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock),
        "port must be bound, got {r:?}"
    );
    assert_eq!(code, 0, "sent={sent:?} r={r:?}");
}

/// `bind --bind ADDR --port N` binds a real AF_INET v4 endpoint: a UDP
/// probe to the port succeeds (no ICMP port-unreachable comes back) while
/// the shell holds the dgram socket. A stream connect is not used — a bound
/// socket is not listening, and the kernel refuses it by design. The whole
/// cycle rides the bounded rename, and the row is guarded by the status and
/// by the connected probe (see `check_dgram_probe`).
#[test]
fn bind_inet_loopback() {
    let (code, (sent, r)) = spawn_inet(dgram_probe_attempt, band_ports());
    check_dgram_probe(code, sent, r);
}

/// Deterministic detector of the rename, in the **UDP** family the test uses
/// (a cross-family holder does not collide, measured): the pin holds one
/// name in the test process, so the spine must rename it and land the next
/// attempt on the free band. The bound is pinned by the TCP pin
/// (`listen_accept_inet_roundtrip_renames_a_port_held_by_another_process`).
#[test]
fn bind_inet_loopback_renames_a_port_held_by_another_process() {
    let held = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let ports = std::iter::once(held.local_addr().unwrap().port()).chain(band_ports());
    let (code, (sent, r)) = spawn_inet(dgram_probe_attempt, ports);
    check_dgram_probe(code, sent, r);
}

/// A non-numeric `--bind` address is `inet_pton`'s EINVAL (exit 22).
#[test]
fn bind_inet_non_numeric_address_is_einval() {
    let (out, err, code) = run("builtin bind --bind notanip --port 1 %>%s");
    assert_eq!(code, 22, "stderr={err:?}");
    assert!(out.is_empty());
}

/// Usage errors are exit 1 with a one-line report on stderr.
#[test]
fn bind_parse_errors() {
    let long = "a".repeat(108);
    let cases = [
        (
            "builtin bind",
            "missing argument address",
            "Pass an @name, a path, or --addr ADDR --port N",
        ),
        (
            "builtin bind --type bogus x",
            "invalid argument type",
            "Use stream or dgram",
        ),
        (
            "builtin bind --bind 127.0.0.1",
            "invalid argument port",
            "Pass the port with --port N",
        ),
        (
            "builtin bind --addr 127.0.0.1",
            "invalid argument port",
            "Pass the port with --port N",
        ),
        (
            "builtin bind --backlog 1 x",
            "invalid argument backlog",
            "--backlog is accepted only by listen",
        ),
        (
            "builtin bind sock --bind 1.2.3.4 --port 1",
            "invalid argument address",
            "Use the positional ADDRESS or --bind/--port, not both",
        ),
        (
            &format!("builtin bind {long}"),
            "invalid argument address",
            "Address must be at most 107 bytes",
        ),
        (
            "builtin bind --bind 127.0.0.1 --port 65536",
            "invalid argument port",
            "Port must be a number in 0..=65535",
        ),
    ];
    for (script, msg, suggestion) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "script={script:?} stderr={err:?}");
        assert!(out.is_empty(), "stdout={out:?}");
        assert!(err.contains(msg), "script={script:?} stderr={err:?}");
        assert!(err.contains(suggestion), "script={script:?} stderr={err:?}");
    }
}

/// `listen` + `accept` stream round-trip over an abstract socket: the script
/// serves one line, the test side is the client.
#[test]
fn listen_accept_abstract_roundtrip() {
    let n = uniq("rt");
    let child = spawn_server(&format!(
        "builtin listen @{n} %>%s; echo ready; \
         builtin accept %s %>%c; read -u %c L; echo \"got:$L\""
    ));
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut client = connect_abstract(&n);
    client.write_all(b"hello\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={:?}",
        str::from_utf8(&out.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "ready\ngot:hello\n");
}

/// One AF_INET round-trip cycle's outcome: `(code, (stdout, connect, write))`.
type RoundtripOutcome = (
    i32,
    (
        String,
        Result<(), std::io::Error>,
        Option<Result<(), std::io::Error>>,
    ),
);

/// One AF_INET round-trip cycle on `port`: the script serves one line, the
/// test side is the peer. The peer outcomes are *returned*, not asserted — a
/// collided attempt answers `ECONNREFUSED` (111) on connect (measured), and a
/// panic inside the retry loop is fatal — so the test asserts them after the
/// loop (the honest spelling of the two unwraps this test used to carry).
fn inet_roundtrip_attempt(port: u16) -> RoundtripOutcome {
    let child = spawn_server(&format!(
        "set -e; builtin listen --bind 127.0.0.1 --port {port} %>%s; echo ready; \
         builtin accept %s %>%c; read -u %c L; echo \"got:$L\""
    ));
    std::thread::sleep(std::time::Duration::from_millis(500));
    let (mut client, connect) = match std::net::TcpStream::connect(("127.0.0.1", port)) {
        Ok(client) => (Some(client), Ok(())),
        Err(e) => (None, Err(e)),
    };
    let write = client.as_mut().map(|client| client.write_all(b"hello\n"));
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        (
            str::from_utf8(&out.stdout).unwrap().to_string(),
            connect,
            write,
        ),
    )
}

/// The assertions both round-trip rows share: status, stdout — the ones the
/// test asserts today — plus the two peer results.
fn check_roundtrip(
    code: i32,
    stdout: &str,
    connect: Result<(), std::io::Error>,
    write: Option<Result<(), std::io::Error>>,
) {
    assert_eq!(
        code, 0,
        "stdout={stdout:?} connect={connect:?} write={write:?}"
    );
    assert_eq!(stdout, "ready\ngot:hello\n");
    assert!(
        matches!(connect, Ok(())),
        "the peer's connect must succeed, code={code} write={write:?}"
    );
    assert!(
        matches!(write, Some(Ok(()))),
        "the peer's write must succeed, code={code} connect={connect:?}"
    );
}

/// The AF_INET variant: the test side connects over `std::net::TcpStream`,
/// and the whole cycle rides the bounded rename — a collision lands on the
/// **test** side here: the script's `listen` dies 98 under `set -e`, and the
/// peer's connect sees 111.
#[test]
fn listen_accept_inet_roundtrip() {
    let (code, (stdout, connect, write)) = spawn_inet(inet_roundtrip_attempt, band_ports());
    check_roundtrip(code, &stdout, connect, write);
}

/// Deterministic detector of the rename, in the **TCP** family the test uses
/// (a cross-family holder does not collide, measured): the pin holds the
/// first `INET_ATTEMPTS - 1` ports with live std `TcpListener`s inside the
/// test process, so the spine must rename exactly that many times and land
/// the last attempt on the free band. The count is spelled literally — it is
/// `INET_ATTEMPTS - 1`: shrinking the bound, or deleting the loop, leaves a
/// held port as the final attempt and this row fails.
#[test]
fn listen_accept_inet_roundtrip_renames_a_port_held_by_another_process() {
    let held: Vec<std::net::TcpListener> = (0..4)
        .map(|_| std::net::TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let ports = held
        .iter()
        .map(|l| l.local_addr().unwrap().port())
        .chain(band_ports());
    let (code, (stdout, connect, write)) = spawn_inet(inet_roundtrip_attempt, ports);
    check_roundtrip(code, &stdout, connect, write);
}

/// One TIME_WAIT rebind cycle's outcome:
/// `(rebind code, (server code, stdout, connect))`.
type TimeWaitOutcome = (i32, (i32, String, Result<(), std::io::Error>));

/// One TIME_WAIT rebind cycle on `port`: the script serves one connection
/// and exits — the shell's exit is the **active close** that parks the port
/// in `FIN_WAIT`/`TIME_WAIT` — then a fresh script rebinds the same port.
/// The ordering is load-bearing: the client rides alive until the shell has
/// exited, or the *client* takes `TIME_WAIT` on its ephemeral port and the
/// rebind succeeds even without `SO_REUSEADDR` (a vacuous pin). The peer
/// outcomes are *returned*, never asserted inside — a panic inside the
/// retry loop is fatal.
fn time_wait_rebind_attempt(port: u16) -> TimeWaitOutcome {
    let mut child = spawn_server(&format!(
        "set -e; builtin listen --bind 127.0.0.1 --port {port} %>%l; echo ready; builtin accept %l %>%c"
    ));
    // The stdout handle is taken for the ready-line sync, so `wait_with_output`
    // captures no stdout: the reader stays alive and the rest is drained after
    // the wait (the script writes nothing past `ready`).
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    // A colliding attempt dies at `listen` before `ready`, so there is no
    // exchange to run; the rebind code still drives the retry.
    let client = (line == "ready\n").then(|| std::net::TcpStream::connect(("127.0.0.1", port)));
    let out = child.wait_with_output().unwrap();
    let connect = match client {
        Some(Ok(client)) => {
            // The shell has exited: dropping the client completes the
            // exchange and leaves the port in `TIME_WAIT` for the rebind.
            drop(client);
            Ok(())
        }
        Some(Err(e)) => Err(e),
        None => Err(std::io::Error::other("the script died before `ready`")),
    };
    let mut rest = String::new();
    reader.read_to_string(&mut rest).unwrap();
    let (_, _, rebind) = run(&format!(
        "set -e; builtin listen --bind 127.0.0.1 --port {port} %>%l"
    ));
    (
        rebind,
        (
            out.status.code().unwrap_or(-1),
            format!("{line}{rest}"),
            connect,
        ),
    )
}

/// The assertions the TIME_WAIT row makes: the rebind — the value the retry
/// reads — plus the server's status, stdout and the peer's connect.
fn check_time_wait_rebind(
    code: i32,
    server: i32,
    stdout: &str,
    connect: Result<(), std::io::Error>,
) {
    assert_eq!(
        code, 0,
        "server={server} stdout={stdout:?} connect={connect:?}"
    );
    assert_eq!(server, 0, "stdout={stdout:?} connect={connect:?}");
    assert_eq!(stdout, "ready\n", "server={server} connect={connect:?}");
    assert!(
        matches!(connect, Ok(())),
        "server={server} stdout={stdout:?}"
    );
}

/// A server that actively closes its accepted connection leaves the port in
/// `TIME_WAIT`; only `SO_REUSEADDR` on the AF_INET bind path lets a fresh
/// shell rebind it (pre-fix: the rebind exits 98, task #331). `listen` is
/// the rebind because that is the server-restart shape the task describes;
/// `bind` takes the same `bind_socket` seam, so the option covers it
/// identically. The cycle rides the bounded rename; the close ordering the
/// pin rests on is in `time_wait_rebind_attempt`.
#[test]
fn listen_rebinds_a_port_its_own_active_close_left_in_time_wait() {
    let (code, (server, stdout, connect)) = spawn_inet(time_wait_rebind_attempt, band_ports());
    check_time_wait_rebind(code, server, &stdout, connect);
}

/// `accept` on a bound (not listening) socket: EINVAL (22).
#[test]
fn accept_on_bound_not_listening_is_einval() {
    let n = uniq("nol");
    let (out, err, code) = run(&format!("builtin bind @{n} %>%s; builtin accept %s %>%c"));
    assert_eq!(code, 22, "stderr={err:?}");
    assert!(out.is_empty());
}

/// `listen` on a dgram socket: EOPNOTSUPP (95).
#[test]
fn listen_on_dgram_is_enotsupp() {
    let n = uniq("dgram");
    let (out, err, code) = run(&format!("builtin listen --type dgram @{n} %>%s"));
    assert_eq!(code, 95, "stderr={err:?}");
    assert!(out.is_empty());
}

/// `accept %nope %>%c`: no such fd var, exit 1 with the report.
#[test]
fn accept_unknown_fd_var() {
    let (out, err, code) = run("builtin accept %nope %>%c");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(
        err.contains("no fd variable with that name is set"),
        "stderr={err:?}"
    );
    assert!(out.is_empty());
}

/// Bounded capture is the accept-and-close cap: with `%>%conns[2]`, the
/// third connection is accepted by the child but never received by the
/// parent, so the kernel closes it (clean EOF) while conns[0..2] are held.
#[test]
fn bounded_capture_closes_overflow_connections() {
    let n = uniq("cap");
    let child = spawn_server(&format!(
        "builtin listen @{n} %>%s; echo ready; \
         builtin accept %s %>%conns[2]; \
         builtin accept %s %>%conns[2]; \
         builtin accept %s %>%conns[2]; \
         for %x in %conns; do echo conn; done; \
         sleep 2"
    ));
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut c1 = connect_abstract(&n);
    let c2 = connect_abstract(&n);
    let mut c3 = connect_abstract(&n);
    // c3 was never received: EOF while the shell still holds c1/c2.
    c3.set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    let mut buf = [0u8; 1];
    assert_eq!(c3.read(&mut buf).unwrap(), 0, "c3 should see EOF");
    // c1 is still open: a timed read sees neither data nor EOF.
    c1.set_read_timeout(Some(std::time::Duration::from_millis(300)))
        .unwrap();
    assert!(
        matches!(
            c1.read(&mut buf),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
        ),
        "c1 should still be open"
    );
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "ready\nconn\nconn\n");
    drop(c1);
    drop(c2);
}

/// Tagged bounded capture, the general form: `%accept>%conns[2]` only takes
/// fds sent with tag `accept` (from `builtin accept`) and caps `%conns` at
/// 2 entries in total. `builtin pipe` runs while the cap has room: its
/// `rd`/`wr` fds must stay out of `%conns`. The third accepted connection is
/// beyond the cap, so it is closed (clean EOF) while c1/c2 are held.
#[test]
fn tagged_bounded_capture_via_accept() {
    let n = uniq("captag");
    let child = spawn_server(&format!(
        "builtin listen @{n} %>%s; echo ready; \
         builtin pipe %accept>%conns[2] %rd>%r %wr>%w; echo piped; \
         builtin accept %s %accept>%conns[2]; \
         builtin accept %s %accept>%conns[2]; \
         builtin accept %s %accept>%conns[2]; \
         for %x in %conns; do echo conn; done; \
         sleep 2"
    ));
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut c1 = connect_abstract(&n);
    let c2 = connect_abstract(&n);
    let mut c3 = connect_abstract(&n);
    // c3 was beyond the cap: EOF while the shell still holds c1/c2.
    c3.set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    let mut buf = [0u8; 1];
    assert_eq!(c3.read(&mut buf).unwrap(), 0, "c3 should see EOF");
    // c1 is still open: a timed read sees neither data nor EOF.
    c1.set_read_timeout(Some(std::time::Duration::from_millis(300)))
        .unwrap();
    assert!(
        matches!(
            c1.read(&mut buf),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
        ),
        "c1 should still be open"
    );
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={:?}",
        str::from_utf8(&out.stderr).unwrap()
    );
    // `conn` exactly twice: the pipe's rd/wr fds stayed out of `%conns`
    // (tag mismatch, cap had room), and the cap held at 2.
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap(),
        "ready\npiped\nconn\nconn\n"
    );
    drop(c1);
    drop(c2);
}

/// Backgrounding is the non-blocking accept form: `&>&x` returns at once,
/// `waitpid &x` reaps + commits, and `%c` is usable.
#[test]
fn background_accept_commits_on_waitpid() {
    let n = uniq("bg");
    let mut child = spawn_server(&format!(
        "builtin listen @{n} %>%s; echo ready; \
         builtin accept %s %>%c &>&x; echo bg-started; \
         waitpid &x; builtin statx %c"
    ));
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    line.clear();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "bg-started\n");
    // The shell is blocked in `waitpid`; the accept child is blocked in
    // `accept`. Only now connect.
    let client = connect_abstract(&n);
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let status = child.wait().unwrap();
    assert!(status.success(), "rest={rest:?}");
    assert!(rest.contains("kind=sock"), "rest={rest:?}");
    drop(client);
}

/// One-shot `wait` arm (previews the event-loop form, task #52): the
/// `readable` arm fires when a connection is queued, the arm accepts, reads
/// the line, and the `after` arm never runs.
#[test]
fn wait_arm_accept_one_shot() {
    let n = uniq("wait");
    let child = spawn_server(&format!(
        "builtin listen @{n} %>%s; echo ready; \
         wait readable %s %>%conns[1]) builtin accept %s %>%c; read -u %c L; echo \"got:$L\" ;; \
         after 3000) echo TIMEOUT ;; done"
    ));
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut client = connect_abstract(&n);
    client.write_all(b"hi\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={:?}",
        str::from_utf8(&out.stderr).unwrap()
    );
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(stdout.contains("got:hi"), "stdout={stdout:?}");
    assert!(!stdout.contains("TIMEOUT"), "stdout={stdout:?}");
    drop(client);
}

/// One script is both client and server: `connect` returns as soon as the
/// peer is queued in the listener's backlog, so no backgrounding is needed.
#[test]
fn connect_listen_accept_in_one_script_abstract() {
    let n = uniq("one-abs");
    let (out, err, code) = run(&format!(
        "builtin listen @{n} %>%l; \
         builtin connect @{n} %>%c; \
         builtin accept %l %>%s; \
         printf \"hi\\n\" >%c; \
         read -u %s L; echo \"got:$L\""
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "got:hi\n");
}

/// The AF_INET one-script variant. `run_inet` runs it under errexit, so a
/// port collision exits with the failing builtin's errno (98/99) and is
/// retried on a fresh port.
#[test]
fn connect_listen_accept_in_one_script_inet() {
    let (out, err, code) = run_inet(&|port| {
        format!(
            "builtin listen --bind 127.0.0.1 --port {port} %>%l; \
             builtin connect --bind 127.0.0.1 --port {port} %>%c; \
             builtin accept %l %>%s; \
             printf \"hi\\n\" >%c; \
             read -u %s L; echo \"got:$L\""
        )
    });
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "got:hi\n");
}

/// The `--addr` alias, one script: it is the peer-shaped spelling for
/// `connect`, and `listen` keeps accepting `--backlog` (the only builtin
/// that calls `listen(2)`). Errexit comes from `run_inet`, so a port
/// collision surfaces as 98/99 and is retried.
#[test]
fn connect_listen_accept_in_one_script_inet_addr_alias() {
    let (out, err, code) = run_inet(&|port| {
        format!(
            "builtin listen --backlog 4 --addr 127.0.0.1 --port {port} %>%l; \
             builtin connect --addr 127.0.0.1 --port {port} %>%c; \
             builtin accept %l %>%s; \
             printf \"hi\\n\" >%c; \
             read -u %s L; echo \"got:$L\""
        )
    });
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "got:hi\n");
}

/// Datagram form, one script: `bind --type dgram` + `connect --type dgram`.
#[test]
fn connect_and_bind_in_one_script_dgram() {
    let n = uniq("one-dgram");
    let (out, err, code) = run(&format!(
        "builtin bind --type dgram @{n} %>%s; \
         builtin connect --type dgram @{n} %>%c; \
         printf \"ping\\n\" >%c; \
         read -u %s L; echo \"got:$L\""
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "got:ping\n");
}

/// Cross-process pin of the connect-side `addrlen`: the listener lives in
/// the test process, the *script* is the client (LESSONS: a padded connect
/// length would fail `ECONNREFUSED` here, while a same-process connect on
/// both sides would pass either way).
#[test]
fn connect_to_script_client_from_test_process() {
    let n = uniq("xproc");
    let listener = sys::net::socket(sys::net::AF_UNIX, sys::net::SOCK_STREAM).unwrap();
    listener
        .bind_uds_abstract(std::ffi::CString::new(n.as_str()).unwrap())
        .unwrap();
    listener.listen(1).unwrap();
    let (out, err, code) = run(&format!("builtin connect @{n} %>%c; printf \"hi\\n\" >%c"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    let conn = listener.accept().unwrap();
    let mut buf = [0u8; 3];
    let mut got = 0;
    while got < buf.len() {
        let n = conn.read(&mut buf[got..]).unwrap();
        assert!(n > 0, "accepted fd must stay readable");
        got += n;
    }
    assert_eq!(&buf, b"hi\n");
}

/// The UDS-path form against a non-fdshell peer: the listener is a std
/// `UnixListener` in the test process, the script connects by path, and
/// bytes are exchanged both ways.
#[test]
fn connect_uds_path_to_external_listener() {
    let dir = scratch("sock-pathpeer");
    let path = dir.join("sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let child = spawn_server(&format!(
        "builtin connect {} %>%c; \
         printf \"hi\\n\" >%c; \
         read -u %c R; echo \"got:$R\"",
        path.display()
    ));
    let (mut conn, _) = listener.accept().unwrap();
    let mut buf = [0u8; 3];
    let mut got = 0;
    while got < buf.len() {
        let n = conn.read(&mut buf[got..]).unwrap();
        assert!(n > 0, "connection must stay readable");
        got += n;
    }
    assert_eq!(&buf, b"hi\n");
    conn.write_all(b"yo\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={:?}",
        str::from_utf8(&out.stderr).unwrap()
    );
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "got:yo\n");
}

/// `connect` to an unbound abstract name: `ECONNREFUSED` (111), matching
/// how `bind` tests surface kernel errnos.
#[test]
fn connect_refused_exits_with_errno() {
    let n = uniq("refused");
    let (out, err, code) = run(&format!("builtin connect @{n} %>%c"));
    assert_eq!(code, 111, "stderr={err:?}");
    assert!(out.is_empty());
}

/// The `wait`-driven echo-server POC (task #52): one script listens, then
/// loops on `wait` — a `readable` arm accepts and echoes the line back on
/// the accepted connection (inside the arm child, which owns `%c`), and an
/// `after` arm breaks the loop once the server goes idle.
fn echo_server_script(addr: &str) -> String {
    format!(
        "builtin listen {addr} %>%l; echo ready; \
         while true; do wait\n\
         \x20   readable %l) builtin accept %l %>%c; read -u %c LINE; printf \"%s\\n\" \"$LINE\" >%c ;;\n\
         \x20   after 3000) break ;;\n\
         done; done"
    )
}

/// One abstract echo exchange: send `word` on a fresh connection and read
/// the echoed line back.
fn echo_abstract(name: &str, word: &str) -> String {
    let mut client = connect_abstract(name);
    client
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    client.write_all(word.as_bytes()).unwrap();
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\n") {
        let n = client.read(&mut byte).unwrap();
        assert!(n > 0, "echo of {word:?} closed without a reply");
        buf.push(byte[0]);
    }
    str::from_utf8(&buf).unwrap().to_string()
}

/// The sequential POC: two clients in turn, each echoed verbatim, then the
/// idle `after` arm ends the loop at rc 0. The `ready` line (not a fixed
/// sleep) synchronizes the first connection with the listener.
#[test]
fn echo_server_abstract_serves_sequential_clients_then_times_out() {
    let n = uniq("echo-seq");
    let mut child = spawn_server(&echo_server_script(&format!("@{n}")));
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    assert_eq!(echo_abstract(&n, "alpha\n"), "alpha\n");
    assert_eq!(echo_abstract(&n, "beta\n"), "beta\n");
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0), "rest={rest:?}");
    assert_eq!(rest, "", "the `after` arm breaks silently");
}

/// Both clients connect before either sends: both echoes come back (the
/// backlog queues the second connection for the next round).
#[test]
fn echo_server_abstract_serves_concurrent_clients() {
    let n = uniq("echo-conc");
    let mut child = spawn_server(&echo_server_script(&format!("@{n}")));
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    let mut first = connect_abstract(&n);
    let mut second = connect_abstract(&n);
    first.write_all(b"one\n").unwrap();
    second.write_all(b"two\n").unwrap();
    let read_echo = |client: &mut UnixStream| -> String {
        client
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let mut buf = Vec::new();
        let mut byte = [0u8; 1];
        while !buf.ends_with(b"\n") {
            let n = client.read(&mut byte).unwrap();
            assert!(n > 0, "echo closed without a reply");
            buf.push(byte[0]);
        }
        str::from_utf8(&buf).unwrap().to_string()
    };
    assert_eq!(read_echo(&mut first), "one\n");
    assert_eq!(read_echo(&mut second), "two\n");
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0), "rest={rest:?}");
    assert_eq!(rest, "");
}

/// A client that connects and closes without sending makes the arm's
/// `read` fail, yet the listener keeps serving: the next client is echoed
/// and the loop still ends at rc 0 on the idle timeout.
#[test]
fn echo_server_abstract_survives_a_client_that_closes_without_sending() {
    let n = uniq("echo-close");
    let mut child = spawn_server(&echo_server_script(&format!("@{n}")));
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    drop(connect_abstract(&n));
    assert_eq!(echo_abstract(&n, "after-close\n"), "after-close\n");
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0), "rest={rest:?}");
    assert_eq!(rest, "");
}

/// One AF_INET echo cycle's outcome: `(code, (reply, rest))`.
type InetEchoOutcome = (i32, (Option<String>, String));

/// One AF_INET echo cycle on `port`: the script serves one line, the test
/// side is the peer. The peer outcome is *returned*, not asserted — a
/// collided attempt dies at `listen` before `ready`, so there is no
/// exchange to run, and the server's code drives the bounded retry.
fn inet_echo_attempt(port: u16) -> InetEchoOutcome {
    let mut child = spawn_server(&format!(
        "set -e; {}",
        echo_server_script(&format!("--bind 127.0.0.1 --port {port}"))
    ));
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    let reply = if line == "ready\n" {
        let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        client
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        client.write_all(b"inet-hello\n").unwrap();
        let mut buf = Vec::new();
        let mut byte = [0u8; 1];
        while !buf.ends_with(b"\n") {
            let n = client.read(&mut byte).unwrap();
            assert!(n > 0, "echo closed without a reply");
            buf.push(byte[0]);
        }
        Some(str::from_utf8(&buf).unwrap().to_string())
    } else {
        None
    };
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let status = child.wait().unwrap();
    (status.code().unwrap_or(-1), (reply, rest))
}

/// The AF_INET form of the POC: same loop, `--bind`/`--port` address. The
/// cycle rides the bounded rename on a named band port (a script cannot
/// learn a `--port 0` ephemeral port — no builtin reports it).
#[test]
fn echo_server_inet_serves_a_client() {
    let (code, (reply, rest)) = spawn_inet(inet_echo_attempt, band_ports());
    assert_eq!(code, 0, "reply={reply:?} rest={rest:?}");
    assert_eq!(reply.as_deref(), Some("inet-hello\n"), "rest={rest:?}");
    assert_eq!(rest, "");
}

/// Usage errors are exit 1 with a one-line report on stderr.
#[test]
fn connect_parse_errors() {
    let long = "a".repeat(108);
    let cases = [
        (
            "builtin connect",
            "missing argument address",
            "Pass an @name, a path, or --addr ADDR --port N",
        ),
        (
            "builtin connect --type bogus x",
            "invalid argument type",
            "Use stream or dgram",
        ),
        (
            "builtin connect --bind 127.0.0.1",
            "invalid argument port",
            "Pass the port with --port N",
        ),
        (
            "builtin connect --addr 127.0.0.1",
            "invalid argument port",
            "Pass the port with --port N",
        ),
        (
            "builtin connect --backlog 1 x",
            "invalid argument backlog",
            "--backlog is accepted only by listen",
        ),
        (
            "builtin connect sock --bind 1.2.3.4 --port 1",
            "invalid argument address",
            "Use the positional ADDRESS or --bind/--port, not both",
        ),
        (
            &format!("builtin connect {long}"),
            "invalid argument address",
            "Address must be at most 107 bytes",
        ),
        (
            "builtin connect --bind 127.0.0.1 --port 65536",
            "invalid argument port",
            "Port must be a number in 0..=65535",
        ),
    ];
    for (script, msg, suggestion) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "script={script:?} stderr={err:?}");
        assert!(out.is_empty(), "stdout={out:?}");
        assert!(err.contains(msg), "script={script:?} stderr={err:?}");
        assert!(err.contains(suggestion), "script={script:?} stderr={err:?}");
    }
}
