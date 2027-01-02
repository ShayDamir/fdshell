# Linux syscalls and uapi

## Recursive glob_match caused stack overflow on long inputs
`match_glob` used two recursive calls — star backtracking loop +
literal-character match path. 10K literal chars = 10K frames. Converted to
iterative star-backtracking (DFA-style with `star_pi`/`star_si` pointers).
When a function recurses linearly on input length, prefer iterative with
explicit backtrack state.

## A NUL byte is reachable only at the entry points that ingest outside bytes

`ShortCStr::from_vec` fails for exactly one byte, so a `NulByte` is an
invariant violation — `Never` (STYLE §4.10, §4.17) — wherever the bytes are
the shell's own: argv and environment arrive as C strings, where a NUL is what
*ends* them, and every internal conversion works on text that already cleared
one. A byte the user can edit is a domain error (§4.7), so each entry point
that ingests outside bytes owns a variant: the script file passed as an
argument (`AppError::ScriptNul`, task #502), a sourced file
(`CmdError::SourceNul`), a stdin line (`AppError::Read`), a socket payload
(`CmdError::RecvmsgPayloadNul`, `CmdError::SendmsgBadPayload`). The outer
frame names what the user handed in and stays actionable; the inner names the
cause — the two must not read as one sentence (see
LESSONS: "`.change_context()` with same-message variants"). The same mechanism
at word granularity: a UTF-8 parse of a **user word** at an argument-parsing
entry point is a domain error too — `signalfd --flags 0x<non-UTF-8>` answers
`SignalfdBadFlag`, because the word is the user's and the printed message can
name it.

Two more classes join this adjudication. **Command-substitution output** is an
ingestion point too, and it owns a variant of its own:
`v=$(printf 'a\0b'); echo "$v"` reports `ResolveError::SubstNul` — the
*producer's* bytes, so the frame names the substitution and not a variable name
(task #527), pinned by `tests/cmd_subst.rs::a_nul_in_captured_output_names_the_substitution`;
the `$( … )` capture inside an arithmetic body answers the same variant at its splice
(task #763), pinned by
`tests/arith.rs::a_nul_in_a_capture_inside_an_arith_body_names_the_substitution`.
And the **fork path is not an escape hatch** for the RefCell class:
`ForkCell::fork_pidfd` calls
`reset_after_fork()` in the child, so a `ForkCellError` needs a borrow *held*
across a nested borrow of the same cell — see LESSONS: "Never hold a ForkCell
borrow across a recursive call that re-borrows".

A variant with **zero producers repo-wide** is the trivially-unreproducible
case: no script can print it, the proof is a repo-wide grep, and AGENTS.md's
`dead_code` allowance is what keeps the variant. And a dispatch catch-all is
proven at the dispatch level: `validate_intercept` produces exactly two
variants, both mapped explicitly at the `timeout` call site, so its `_ =>` arm
there is completeness padding, not a reachable error.

A `Never` whose producer is a real, user-visible failure must not stand.
`hash NAME` prints the resolved path, and that print is the first thing on the
**user's** stdout that can fail, so `hash NAME >/dev/full` is the reproducible
probe — `/dev/full` answers `ENOSPC` deterministically, no load, no timing, no
pipe. A full or closed destination is a fact about the user's environment they
can act on (§4.7), so the site owns `CmdError::HashWriteFailed` and the errno
rides in the chain as the source frame (§4.5, one `.change_context()`); the
NUL-bookkeeping `Never` one line above it stays. A `Never` is truly
unreachable only when no script can reach its producer.

The class covers the **listing** form too: the destination, not the command
form, decides, so `hash > /dev/full` answers the same variant on a non-empty
table. A `Never` whose report the caller drops is not unprintable: bash's rc 1
where fdshell is silent at rc 0 is the reproduction; the remedy propagates it
(§4.4).

The class then reaches every builtin that lists on the user's stdout, and the
whole set rides one coordinate, `CmdError::ListingWriteFailed`, whose field names
the command: `envfilter --list`, bare `local`, `ulimit` (both the `-a` list and
the single-value form), `umask`'s report site, and `set` / `set -F` / `set -o`.
Each of those was silent at rc 0 on `/dev/full` before the propagation. The
field names the **command**, never the form, so one surface can carry several
shapes on one coordinate — `ulimit`'s two, and (task #767) `alias`'s bare listing
and its `alias name…` display, plus `trap`'s list form, `times`, bare `shopt`
(the `--dirfd`-pinned form prints nothing, so it has no site) and `envfilter
--help`. A listing is buffered by construction — the whole output is built, then
written once — so a full destination fails on the first byte: stdout stays empty
and rc 1, never bash's partial-listing-then-error shape.

Pins: the printed-words row
`tests/cli_args.rs::script_file_with_a_nul_byte_names_the_nul_and_not_an_impossible_state`
— the rc alone cannot tell these paths apart, every one of them exits 1 —
beside the in-process variant assert
`intercept/source/tests.rs::run_source_nul_byte_content_fails`, the printed
rows `tests/hash.rs::hash_name_write_failure_is_reported` and
`tests/hash.rs::hash_list_write_failure_is_reported` (the `/dev/full` write
probes), the listing-builtins rows
`tests/envvars.rs::envfilter_listing_write_failure_is_reported`,
`tests/local.rs::local_listing_write_failure_is_reported`,
`tests/ulimit.rs::ulimit_listing_write_failure_is_reported`,
`tests/ulimit.rs::ulimit_value_write_failure_is_reported`,
`tests/umask.rs::umask_write_failure_is_reported`,
`tests/set_cmd.rs::set_listing_write_failure_is_reported`,
`tests/set_cmd.rs::set_fd_listing_write_failure_is_reported`,
`tests/set_opts.rs::set_option_listing_write_failure_is_reported`,
`tests/alias.rs::alias_listing_write_failure_is_reported`,
`tests/alias.rs::alias_named_form_write_failure_is_reported`,
`tests/trap.rs::trap_listing_write_failure_is_reported`,
`tests/times.rs::times_write_failure_is_reported`,
`tests/shopt.rs::shopt_listing_write_failure_is_reported`,
`tests/envvars.rs::envfilter_help_write_failure_is_reported` and the
printed row
`tests/signalfd.rs::signalfd_non_utf8_flag_value_names_the_argument`. Debug
builds add `at …` source frames to the report, so assert text, never a frame.

## Ignoring `close()` errors masks over-counted `SCM_RIGHTS` fds in `recv_fd`
`recv_fd` computes `nfds = (cmsg_len - sizeof(cmsghdr)) / sizeof(i32)` and
closes every fd after the first. The `/`→`*` mutant over-counts (1 fd → 16)
and `close()`s adjacent stack bytes. With the `close()` return ignored, the
invalid fds only yield discarded EBADFs and the first (real) fd is kept either
way — no observable difference, unkillable. Propagating the error
(`.change_context(RecvFdError::Never)`, per §4.4 discarding errors is
forbidden) turns the first EBADF into a returned `Never` and the existing
success-path test kills the mutant. Kernel-delivered fds always close cleanly,
so the check costs nothing on the happy path.

## `recv_fd` cmsg-type guard `&&`→`||` is equivalent — compare tuples instead
The `else if level == SOL_SOCKET && ctype == SCM_CREDENTIALS` branch is only
reached by cmsgs the kernel sends on a Unix socket, and the kernel delivers
only `SOL_SOCKET` `SCM_RIGHTS`/`SCM_CREDENTIALS` there: verified empirically
that `SO_TIMESTAMP`/`SO_TIMESTAMPNS` append nothing on AF_UNIX streams,
sender-side cmsgs of other `SOL_SOCKET` types are rejected with `EINVAL` at
`sendmsg`, and cmsgs of other levels are silently dropped, never delivered.
The mutant was genuinely unkillable — so, as with disjoint flag `|`→`+`,
remove the equivalence source: compare tuples, `(level, ctype) == (SOL_SOCKET,
SCM_RIGHTS)`. The `==`→`!=` mutants that replaces it with are killable by the
existing `NoFd`/`PidMismatch` tests.

## A memfd passed via SCM_RIGHTS shares its file offset with the sender
The child wrote the `$_` word into a memfd (offset left at EOF) and sent the
fd to the parent; the parent's first `read` returned 0 bytes — the offset is
shared through the open file description, so the reader starts at EOF. The
receiver must `lseek(fd, 0, SEEK_SET)` before reading. Any string-via-memfd
channel needs the same seek.

The rule is the open file description's, not SCM_RIGHTS': a plain `dup` shares
the offset the same way, so in a test the **first** reader of a handed or
dup'ed directory fd owns its entry set and the second finds the offset at the
end (measured: an empty read).

Pins:
`safe/fdshell/tests/fdcontract.rs::the_glued_dirfd_spelling_arrives_verbatim_and_answers_the_same`.

## `readlinkat` empty path on a non-link fd is ENOENT, not EINVAL
The path form of `readlinkat` fails with `EINVAL` on a non-symlink, but the fd
form (empty path behind an open handle) fails with `ENOENT` — so
`readlink %fd` on a regular file exits 2, not 22. Don't assume both forms
share an errno; assert each against real kernel behavior (C repro:
`open("f", O_RDWR); readlinkat(fd, "", buf)` → ENOENT).

## pid + counter is collision-free only if the dir dies with its process

nextest runs each test binary in its own process, but tests *within* one run
on parallel threads sharing a pid — a scratch dir named `fdshell-foo-{pid}` is
shared by every test in that binary, so one test's `Drop` removes another's
dir mid-run (nondeterministic ENOENTs). Name per-test scratch with pid + an
atomic counter — the one shared guard is `testutil::scratch()` in
`safe/testutil/src/lib.rs`, a dev-dependency of all three crates, so the rule
lives once and every call site allocates exclusively through it (task #344).

That name is unique among **live** processes only, so a dir that *outlives*
its process is itself the collision: pids get recycled and a later suite run
inherits the earlier run's dir with that run's files in it (a pinned glob
listing gained an entry from an earlier run's leaked dir). Corollary: an
end-of-test `std::fs::remove_dir_all` is not cleanup — the failing test is
exactly the test that leaks, and so is a nextest slow-timeout kill. **Rule:**
every scratch dir gets a drop guard (`struct Scratch(PathBuf)` + `impl Drop`),
bound to a **named** binding (`let (dir, _scratch) = scratch();` — a bare
`let _ = …` drops at once and deletes the dir mid-test); keep the pid +
counter name itself, because parallel threads share the pid.

Corollary 2: the **creation must be exclusive**. `create_dir_all` accepts a
dir that already exists under any owner, so a pid+counter name allocated with
it is *inherited*, not allocated: a killed run's leak that a recycled pid
(`pid_max` wraparound) or a pid-namespace twin in one `$TMPDIR` lands on.
**Rule:** allocate with `create_dir`, bumping the counter on `AlreadyExists` —
it is monotonic per process, so each try names a fresh path, the loop
terminates, and the dir is provably private. Never delete a name whose create
failed: it can be another run's live dir. Why the verity symptom is `EPERM`,
and *permanent*: its leaked dir holds a verity-enabled file, and
`fsverity_file_open` refuses `MAY_WRITE` on an `IS_VERITY` inode with
`-EPERM`; the flag has no unset ioctl, so the leak is a **landmine** on every
later pid-matching run — a *discovery* rate, not a transient rate, and `EPERM`
never joins a transient-retry set (rc 1 is a pin in
`safe/fdshell/tests/verity.rs`). Nothing else yields `EPERM` at
`open(O_CREAT)`: landlock says `EACCES`, `fs.protected_regular` needs a
**sticky** dir (`mkdir` sets none), fd/memory/fs pressure give
`EMFILE`/`ENOMEM`/`ENOSPC`. Pins: `scratch_dir_is_exclusive` in
`unsafe/sys/tests/fsverity.rs`, `safe/fdshell/tests/verity.rs`.

The rule holds at *file* level: a pid-named temp **file** in `$TMPDIR`
inherits exactly like a dir (measured: 542 leaked by one full-suite run). A
*fixed* name (no pid) is weaker: shared by every concurrent suite run, and no
teardown runs on a panic. Corollary: put pid-named files *inside* a guarded
pid+counter dir — the dir's `Drop` owns the files' lifetime, and per-file
`remove_file` teardowns disappear with it.

**Reproduce pid recycling deterministically** (the durable trick):
`unshare -pf --map-root-user env TMPDIR=$T <test-binary> <test-name>` is pid
**1** on every run, so two such runs in one `$TMPDIR` collide on counter 0.
Planting a verity landmine adds one seed step:
`unshare -pf --map-root-user sh -c 'd="$1/fdshell-verity-1-0"; mkdir -p "$d"; printf x >"$d/f"; cd "$d" && <bin> -c "builtin openat2 --flags O_RDONLY f %>%b; builtin verity %b --enable"' sh "$T"`,
then run the test binary as pid 1 in the same `$T`: pre-fix its write of `f`
panics `EPERM`.

The harness manufactures *concurrently live* equal pids, so it is a collision
**generator**, never a gate: N such runs in one `$TMPDIR` all name counter 0
of one dir, and one run's drop `remove_dir_all` deletes the others' in-flight
dir (task #339: 40/48 runs "FAILED" that way — the fix read as a failure by a
harness breaking its own premise). Gate pid + counter fixes on **plain**
concurrent runs (live pids unique), proved by the shared `$TMPDIR` being
**empty** afterwards.

## `memfd_create` has no NULL/anonymous special case: a NULL name faults with EFAULT
`memfd_create(2)` always copies the name from userspace (`strncpy_from_user`)
— there is no NULL/"anonymous" form, so a NULL name (what the sys wrapper
passed for `Option::<&CStr>::None`) returns EFAULT (errno 14) in *any*
environment. "Anonymous" is the empty string: `memfd_create("")` succeeds and
the fd shows up in `/proc/<pid>/maps` as `memfd:`. The EFAULT was misdiagnosed
as an environmental block ("`memfd_create` is blocked in this dev container"),
which is why some tests (e.g. the copy_file_range exec tests) were written
with regular files from openat2 to dodge memfd — the designs were fine, the
stated rationale was wrong. Two takeaways: when a syscall that takes a string
argument fails with EFAULT, suspect a bad pointer, not the environment; and
cargo-mutants runs fine in the dev container — its
"cargo test failed in an unmutated tree" abort was caused by the failing memfd
tests, not the container, so once the baseline passes no host change is
needed.

## Exact-`COUNT` restore: kernel behaviors of `copy_file_range` short copies (C-verified)
`copy_file_range` into a **non-regular destination fails EINVAL** — the kernel
refuses pipes *and* `/dev/null`, so a short copy only ever happens on seekable
regular destinations. `lseek` on a pipe is **ESPIPE**, on `/dev/null` it
succeeds (returns 0); `ftruncate` on `/dev/null` is **EINVAL**, on an O_RDONLY
regular file EBADF; `ftruncate` preserves the offset when it is past EOF; a
short copy advances both offsets by the copied count. Design rules (in
`copy_file_range::restore`): no `ftruncate`-EINVAL tolerance — restore is only
reached after a *successful* `copy_file_range`, which means a seekable regular
destination, where the truncate cannot fail EINVAL; a tolerant arm would be
unreachable dead code, i.e. an unkillable equivalent mutant, so propagate the
error instead. Same species as the disjoint-flag `|` entry: remove the
equivalence source rather than test around it. The mirror case (skip the
offset capture on a non-seekable `%out`) is likewise left unguarded: a capture
failure and the `copy_file_range` failure both surface as the same plain
`Syscall` context, so the guard would be unobservable.

## `getdents` on an `O_PATH` fd fails EBADF: list with `O_DIRECTORY`
The glob walk originally opened intermediate directories with
`O_PATH + O_DIRECTORY` (no real access needed). Probed empirically:
`openat2(cwd, ".", O_PATH|O_DIRECTORY)` succeeds, but `getdents` on that fd
returns EBADF — an `O_PATH` open file description cannot be listed in this
environment; `O_DIRECTORY` alone lists fine. So every directory the walk
*lists* (root, descent, literal intermediates) opens with plain `O_DIRECTORY`.
A literal non-directory last component needs no open at all: its existence is
probed with `statx(dirfd, name, AT_SYMLINK_NOFOLLOW)` against the already-open
parent (a broken symlink matches, like bash — the name exists in the
directory).

## Paths longer than PATH_MAX: build by relative descent, clean up by relative ascent
A syscall's *path argument* is capped at `PATH_MAX` (4096), but a *result*
path (`getcwd`) can exceed it — so a CWD with a >4 KiB absolute path is only
reachable via a relative `mkdir`/`chdir` chain (one component per step).
Corollaries for tests: `std::fs::create_dir_all` cannot build such a tree
(each cumulative-path `mkdir` fails `ENAMETOOLONG` past the cap), and
`remove_dir_all` cannot remove it either — descend level by level, then
`chdir("..")` + relative `rmdir` per level, and only then remove the short
root. To *spawn* a process at a deep CWD, do the descent in the parent and
spawn with `Command::current_dir(".")` — the child inherits the deep CWD,
while passing the deep path to spawn fails `ENAMETOOLONG`. See the helpers in
`unsafe/sys/tests/env.rs` and `safe/fdshell/tests/pwd.rs` (task #31).

## Retrying on a foreign errno converges only while the loop's last answer is that errno
In `env/getcwd.rs` the buffer grew in two arms (a stack first attempt, then a
doubling loop) and the loop's terminal answer was `err` — the
**last errno it saw**. Four mutants then treated a non-too-small errno (e.g.
`ENOENT` on a deleted CWD) as "grow and retry": the initial arm's
`buffer_too_small(e)` guard → `true`, the loop arm's guard → `true`,
`buffer_too_small` → `true`, and its first `==` → `!=`. Each merely added
`getcwd` attempts in unchanged process state, where a retry fails with the
same errno — the returned error was byte-identical and only the syscall count
differed, so all four were recorded as accepted equivalents. All four are
killed (task #466): past `MAX_GETCWD_SIZE` the answer is
`SyscallError::E2BIG("getcwd")` — no buffer we will allocate fits, so it is
the loop's own terminal condition, not the last errno — and the initial stack
attempt and the growth loop are **one** loop with **one** `buffer_too_small`
guard (`from_stack = heap.is_empty()` keeps the common path allocation-free,
growth is `heap.len().max(INITIAL_GETCWD_SIZE).saturating_mul(2)`, so the size
counter duplicated from the buffer is gone), which leaves every guard mutant
changing the *answer* rather than the count: `getcwd_deleted_cwd_fails_enoent`
goes red on `buffer_too_small → true` and on the guard's second `==` → `!=` (2
becomes 27), `getcwd_over_cap_returns_error` asserts `E2BIG` and goes red on
the guard → `false`, on its first `==` → `!=` and on `||` → `&&`, and
`getcwd_returns_deep_path_over_4k` / `getcwd_returns_deep_path_under_cap` pin
the cap's three directions. The deleted-CWD tests (`unsafe/sys/tests/env.rs`,
`safe/fdshell/tests/pwd.rs`) still pin the observable outcome (errno 2, silent
exit). User-visible: a CWD whose path needs more than `MAX_GETCWD_SIZE` (1
MiB) now fails 27 (`E2BIG`) where it failed 34 (`ERANGE`). **Rule:** a retry
loop that returns the last errno it saw makes *every* too-small-guard mutant
equivalent at once; name the terminal condition as its own error and merge
duplicated attempt arms into one guarded loop (CATCHING_MUTANTS rule 21).

## `_IOW*` over a uapi struct with a trailing flexible array member must be sized to the header, not a fixed `digest[N]` field
The uapi `struct fsverity_digest` ends in a flexible array member
(`__u8 digest[]`), so `sizeof(struct fsverity_digest)` is only the 4-byte
`{__u16 algorithm, __u16 size}` header. `libc::_IOWR::<T>('f', 134)` encodes
`size_of::<T>()` into the ioctl command number, so `T` must be that 4-byte
header. A struct with a fixed `digest: [u8; 64]` field is 68 bytes and yields
a *different* command number → the kernel sees an unknown request and the
ioctl fails `ENOTTY` (25) with zero diagnostic value. Fixed by a 4-byte
`FsverityDigestHead` + `assert!(size_of::<FsverityDigestHead>() == 4)` in
`unsafe/sys/src/fsverity.rs`, which encodes the trap as a compile-time check;
the runtime buffer is the 68-byte header+digest. General rule: when wrapping a
`_IOW*` ioctl whose uapi struct has a trailing flexible array member, the type
passed to `_IOW*` is the fixed prefix (header), and the buffer you hand to the
kernel may be larger than that header.

## fs-verity uapi was redesigned in kernel ≥6.13; `FS_IOC_MEASURE_VERITY` returns the *file digest* (SHA of the on-disk descriptor), not the raw Merkle root
The pre-6.13 interface (`FS_VERITY_FL` via `FS_IOC_SETFLAGS` +
`FS_IOC_GET_VERITY_PROTECT`) is removed in ≥6.13, replaced by three ioctls:
`FS_IOC_ENABLE_VERITY` (133), `FS_IOC_MEASURE_VERITY` (134),
`FS_IOC_READ_VERITY_METADATA` (135). The new API cannot express the old one
and vice versa. `ENABLE` makes the kernel build the Merkle tree itself — on
≥6.13 it is the *only* way to create a verity file (no external
`fsverity-utils` needed). `MEASURE` returns
`{digest_algorithm, digest_size, digest}` = the **file digest**: the SHA over
the on-disk `fsverity_descriptor`, *not* the raw Merkle root (kernel
`fs/verity/measure.c`; the docs' "root hash" wording is loose). Expose it as
`digest=` and document it as the "file digest". Digest output is exactly
`digest_size` bytes (the kernel writeback size), never the 64-byte buffer.
Algorithm codes are 1-based (sha256=1, sha512=2, from the kernel's
`fsverity_hash_algs` table). The pinned sha256/sha512 constants in
`unsafe/sys/tests/fsverity.rs` are interop pins that fail loudly if a future
kernel changes descriptor hashing.

## The kernel silently drops empty `SCM_RIGHTS` cmsgs (sendmsg)
Sending a zero-fd `SCM_RIGHTS` cmsg (`cmsg_len = sizeof(struct cmsghdr)`) on
an AF_UNIX stream succeeds, but the receiver never sees a rights cmsg — probed
with raw `sendmsg`/`recvmsg`: only `SCM_CREDENTIALS` arrives, no `MSG_CTRUNC`,
no error. Consequence: attaching an empty control message to a fragment is
unobservable. That is why `net/sendmsg.rs`'s `attach_ctrl` condition reads
`!ctrl_sent && !fds.is_empty()` rather than `n > 0`: the `>→>=` mutant of
`n > 0` differs only in the zero-fd case — precisely the unkillable equivalent
— while every operator mutant of the `is_empty` form (dropping either `!`,
`&&`→`||`) changes what the first fragment carries and is killed by
`test_sendmsg_retries_eagain_until_fully_sent` (the fd must ride exactly one
fragment).

## Abstract-socket `addrlen` must be exact: a padded len folds the zero tail into the address
An AF_UNIX abstract address is `{sa_family, [sa_data: u8; 108]}`, and
`sa_data` starts with a NUL terminator. `bind` takes `addrlen` in bytes; the
kernel copies `addrlen - offsetof(sa_family)` bytes of the name
*including the NUL* into the hash key. Passing a padded len (e.g. the whole
`sockaddr_un`) folds the NUL *and every zero after it* into the stored name —
the socket is then only reachable at `@name\0\0…`, and a connect at the true
name fails `ECONNREFUSED` (111) with no error at bind time. The len is
`2 + name_bytes` (family + the name including its NUL). Symptom when it goes
wrong: bind succeeds, connect to the same string from another process fails
`ECONNREFUSED` — verify with a cross-process connect, not a same-process one
(the in-process `connect()` in the same address space sees the padded bytes
too, so a test that connects via the *same* padded struct would pass either
way). The exact length is built in one place, `unsafe/sys/src/net/addr.rs`,
and shared by `bind` **and** `connect`; a new caller must take the
`(sockaddr, addrlen)` pair from there, never re-derive the length.

## `inet_pton`'s `s_addr` is `from_ne_bytes`, not `from_be_bytes`
`struct in_addr { __be32 s_addr; }` is network-order *as a whole* — but on a
little-endian host, reading the four bytes of an IPv4 address into a `u32`
with `u32::from_be_bytes` byte-swaps them (`127.0.0.1` → `1.0.0.127`). The
bytes of an `in_addr` must be read with `u32::from_ne_bytes` (identity on the
wire byte order for a `__be32` field's *bytes*; the host-order `u32` value
then encodes the address correctly for the syscall, which compares raw bytes).
Symptom: `bind` succeeds, `connect` fails `EADDRNOTAVAIL` (99) — the socket
bound to an unusable address. Probed empirically before fixing (C repro: bind
both ways, connect to `127.0.0.1`).

## A bound (non-listening) TCP socket refuses connects by design; probe inet binds with UDP
`connect()` to a TCP port that is *bound* but not *listening* gets an
immediate RST (`ECONNREFUSED`), even though `bind` succeeded. So an e2e test
that proves "the inet address form works" must either `listen` first (which
tests `listen`, not just `bind`) or probe connectionlessly: bind
`--type dgram` and `send_to` a UDP datagram — if the port is bound the kernel
queues the datagram (a timed `recv_from` on the sender just times out,
`WouldBlock`); if it is not, the kernel's ICMP port-unreachable surfaces on
the sender's next `recv_from` as `ConnectionRefused`. See
`safe/fdshell/tests/sockets.rs::bind_inet_loopback`.

## Rust 1.95: `UnixAddr` is `SocketAddr`; abstract/inet constructors moved to `SocketAddrExt`
`std::os::unix::net::UnixAddr` was renamed `std::os::unix::net::SocketAddr`,
and its constructors for non-path families moved to
`std::os::linux::net::SocketAddrExt` (`from_abstract_name(bytes)`,
`from_inet_v4`-style builders). `UnixStream::connect_abstract` does not exist;
use `connect_addr(&SocketAddr)`. When a plan or doc names a std socket API,
check the *current* rustc (this env: 1.95.0) — the socket module churns per
release.

## A FIFO opened `O_RDWR` is a non-blocking self-pipe; create builtins default `--mode` to the umask-masked convention
`open(fifo, O_RDWR)` succeeds with no peer end (verified: C probe — write+read
on the same handle round-trips), which is why `mkfifoat` reopens its
just-created FIFO with a single `O_RDWR` flag (one bidirectional handle; two
separate blocking ends would need non-blocking tricks). The `--mode` rule for
the same builtin family: every create builtin ends with a reopen of the object
it just made, and the kernel stores the requested mode as `mode & ~umask`, so
the default must be the coreutils value — `0777` for `mkdirat` (a directory
needs the owner `x` bit for path lookups through the exported fd:
`0666 & ~022 = 0644` is a directory you cannot create files in by path) and
`0666` for `mkfifoat` and `openat2 --flags O_CREAT`. The builtin must **not**
pre-mask the mode: the kernel applies the umask, and the builtin only reads it
(`sys::umask::get()`) to *predict* the stored value. A mode whose masked value
lacks the bits the builtin's own reopen needs (`r|x` for `mkdirat`, `r|w` for
`mkfifoat`) is rejected in parse by `builtins::mode::require_reopenable`:
predicting the kernel's `EACCES` (13) beats relaying it, because the relayed
version runs after the object is on disk with no fd captured, and a bare errno
reads like a permission problem — the guard names `--mode` and `umask` and
creates nothing. Pin modes in e2e tests by putting `umask 0o022` as the first
command of the script (the shell applies it with `umask(2)`, forked builtins
inherit it, and `sys::umask::set` keeps the cache in sync); builtins unit
tests run with the cache uninitialized (`get() == 0`, so effective ==
requested) and assert pure bit boundaries. Never call `sys::umask::set()` in a
unit test: its `debug_assert_eq!` fires when the cache was never initialized
(nextest runs debug profiles) and it changes the umask for every test running
concurrently in the same binary.

## A received `SCM_RIGHTS` fd is always `CLOEXEC`, so a sender's `MFD_CLOEXEC` / `O_CLOEXEC` cannot be observed at the receiver
`recv_fd` passes `MSG_CMSG_CLOEXEC`, and the sender's copy is closed before
the caller regains control, so a capture-based test can only observe *effects*
of the other flags (a seal applied, a size set) — never the `CLOEXEC` bit the
sender requested. Pin the creation flags with an in-process test that creates
the object and checks the invariant (`LocalFd::verify()`, a successful
`set_seals`) — the same reason the sys-level `| EFD_CLOEXEC` wrappers need
their own `unsafe/sys/tests/` coverage. See
`create_flags_yield_a_cloexec_sealable_memfd` (unit) and
`memfd_exec_seals_before_exporting_the_handle` (builtins integration).

Pins:
`safe/fdshell/tests/fdcontract.rs::a_received_descriptor_arrives_close_on_exec`
(the hand-off's two shapes: the fork window's dup arrives with the bit clear
and does work relative to the number; the no-fork `exec` hands over the number
and the exec'd image keeps nothing).

## `connect` returns once the peer is queued in the listen backlog — it does not wait for the peer's `accept`
For both AF_UNIX and AF_INET stream sockets, `connect()` completes the
three-way handshake with the *kernel* (the SYN-ACK comes from the listener's
backlog, not from user space), so it returns as soon as the connection is
queued — the peer's `accept()` may happen later. This is what lets one fdshell
script be both client and server sequentially
(`listen @N %>%l; connect @N %>%c; accept %l %>%s` in a single script, no
backgrounding — `connect_listen_accept_in_one_script_abstract`). Only a *full*
backlog (or an unreachable peer, `ECONNREFUSED`) makes `connect` block/refuse;
a backgrounded `accept` is the non-blocking form for the *server* side, not a
prerequisite for `connect`.

## FICLONE uapi was redesigned in kernel 7.x: the new `_IOW(0x94, 9, int)` is issued on the *destination* fd, and the old number is removed
The pre-7.x `FICLONE` (`_IOR(0x94, 0x42, int)`) is removed — issuing it on
7.2.4 fails `ENOTTY` (25). The redesigned ioctl is `_IOW(0x94, 9, int)`
(0x40049409, `<linux/fs.h>`), issued on the **destination** fd with the
**source** fd as the argument; `libc` (0.2.186) exports the new `FICLONE`
constant, so the sys wrapper re-exports it and pins the number with a
compile-time `assert!(FICLONE == 0x40049409)` (`unsafe/sys/src/ficlone.rs`).
Verified constraints (C probes, btrfs): the destination must be open for
writing and the source for reading — both `EBADF`s are checked *before* the
filesystem, so they are deterministic on any host; a non-empty destination
larger than the source is refused `EINVAL` (no shrinking); an empty source is
a no-op that leaves the destination size untouched; a memfd source is `EXDEV`
(a memfd is its own tmpfs instance, so cross-device on any host). Same species
as the fs-verity >= 6.13 entry: the wrapper targets only the new interface
(probing the old number is out of scope), and the reflink e2e tests keep the
fs-verity skip discipline (skip on exactly `EOPNOTSUPP`/`ENOTTY`, hard-fail on
anything else) for non-reflink hosts.

## Capping the shared line buffer caps the whole multi-line accumulation — and a capped reader must read in chunks
`repl/line.rs::read_line` appends stdin to the REPL's line buffer. Capping it
is a single pre-append check (`buf.len() + take.len() > limit` → bail, same
off-by-one convention as `cli::load_script`: exactly `limit` bytes allowed,
the next byte fails). Because `repl/run.rs` appends the continuation lines of
one logical input to the **same** `buf` in its `while !is_complete` loop,
capping inside the read helper bounds the *cumulative* multi-line construct
too: an attacker cannot accumulate N×cap bytes through an unterminated
`if`/heredoc; the worst case is `cap + 1` (the one `buf.push(b'\n')` in
`read_continuation` past the cap before the next `read_line` bails). Same bomb
class as the unbounded script loaders (#29) and the unbounded
command-substitution capture: every byte-accumulating path gets a `limit`
parameter and a pre-append check, with the constant passed in by the caller
(no hardcoded constants in the helper). Read stdin in
**4 KiB chunks with a persistent position** (`LineReader`, owned by `run`,
shared by all `read_line` calls): a chunk can end mid-line, and bytes after a
`\n` belong to the *next* line — a pipe has no pushback, so byte-at-a-time was
the only stateless option, and it costs one syscall per byte (~5 s for a 64
MiB line on a fast host; past nextest's 10 s slow-timeout in the nix sandbox,
where the suite must stay green). Testing a capped reader end-to-end: write
exactly `cap + 1` bytes in 4 KiB chunks — no 64 MiB allocation in the test
process (nextest caps each test binary's VA at 128 MB), and since the child
consumes every byte before bailing, the final write can never hit EPIPE after
the child exits. The exact-boundary test (a line of exactly `cap` must be
accepted) cannot use a command line:
**the child inherits the test's 128 MB VA rlimit**, so a 64 MiB line can never
finish in the child (line buffer + script copy alone fill the cap — it
SIGABRTs in `to_vec`), and a "command not found" report for a 64 MiB name
would be 134 MB of stderr. Use a `cap`-byte **comment line** (a no-op once
accepted) and assert only the *absence* of the size-limit error — under a
`>=`/`==` mutant the child bails on the cap-th byte with the error and the
test fails.

Task #630 joined the **parse side** to the buffer: on a stdin-fed session the
parse layer reads stdin through this reader *and* the `read` builtin through
the task #609 buffer, and bash answers both from one buffered reader, so they
must share one buffer. Two rules join the reader to it — **consult the buffer
before any syscall** (its bytes precede this reader's reads in stream order; a
buffered `\n` completes the line and its bytes past it go back to the buffer
for the next line, so take-once suffices — the buffer holds one chunk's tail
at most), and **yield what a line did not take** — so at every yield point the
reader's private chunk is empty and the buffer holds all unassigned stdin
bytes. Bytes before/at the `\n` still land straight in `buf`, so the cap
accounting above is unchanged and an empty tail stores nothing — the 64 MiB
cap rows stay byte-for-byte on the old path. Identity is validated through the
same state methods as the builtin side, so an `exec <` mid-session drops the
buffer from the parser side too. Pins: `safe/fdshell/tests/read.rs`
(`a_stdin_fed_session_shares_the_stdin_buffer`,
`a_read_consumes_the_parsers_buffered_line`,
`a_read_putback_is_visible_to_the_parsers_next_line` — the third pins stdout
only: stderr carries command-not-found reports on both shells and their exit
codes disagree).

Cross-reference (do not merge):
LESSONS: "A chunked reader that can stop mid-chunk needs a putback buffer, keyed by source identity (task #609)"
(the buffer this reader now drains first).

## `FS_IOC_READ_VERITY_METADATA` (≥ 6.13): the descriptor is the 256-byte redesigned struct; a single-block tree item is empty; an unsigned signature is `ENODATA`
The ≥ 6.13 on-disk descriptor is *not* the old 20-byte-header-plus-digest
format (the one a pre-6.13 plan would pin): it is the fixed 256-byte
`struct fsverity_descriptor` —
`{u8 version (=1), u8 hash_algorithm (1-based), u8 log_blocksize (log2 block size), u8 salt_size, le32 reserved, le64 data_size, u8 root_hash[64] (only the first `digest_size` bytes meaningful), u8 salt[32], u8 reserved[144]}`.
`READ_METADATA` is `pread()`-like: it returns a byte count (`0` past the
item's end and for a zero-length read), `EINVAL` for an unknown
`metadata_type` or a non-zero `__reserved`, `ENODATA` for a non-verity fd. Two
non-obvious item semantics (probed on kernel 7.2 with a C program before
pinning): a file with a **single data block** has an *empty* Merkle-tree item
(0 bytes — the root hash lives only in the descriptor), and the **signature**
item of an *unsigned* verity file fails `ENODATA` (it is not a 0-byte read).
Task #93's plan pinned the old 52-byte descriptor layout and a 32-byte tree —
both wrong on ≥ 6.13; the tests pin the probed real values instead. Rule: when
a plan pins an on-disk kernel format, probe it first; the descriptor layout is
uapi but is easy to misremember (two distinct formats have shipped).

## A capability base that tracks the process CWD must be pinned by a test that diverges them

Strict mode's resolution base is the shell's pinned `%CWD` fd, not `AT_FDCWD`.
`cd` calls `fchdir`, so inside one process the two are the same directory and
a `base → AtFd::cwd()` mutant is *in-process unkillable*: `openat2(%CWD, rel)`
and `openat2(AT_FDCWD, rel)` open the same inode. The pin has to diverge the
state: spawn with the process CWD at a scratch root, run `cd in` (moves `%CWD`
only), then assert the effect lands in `in/` —
`strict_redirect_base_follows_cd` (`cd in; builtin echo hi > f` must create
`in/f`, never the root `f`) — and for the PATH search park a same-named decoy
in the launch dir that *cannot* be exec'd
(`strict_exec_search_base_follows_cd`: root `probe` is mode 0644, so the
`O_PATH` probe succeeds and `execveat` fails) and pin the pinned program by
its exit 42. Same species as the "pin with a test that diverges the state"
entries.

Rule: a ban inside a search loop must *escape* the loop. `search_path`
probes entries with `if let Ok(..)`; the strict absolute-`PATH`-entry ban
returns an `Err` from inside that arm, so the loop swallowed it and the search
ended in a plain `NotFound` — the ban compiled, ran, and was unobservable
(harness `PATH=".:nonexistent:/bin"` proved it). Hoist the ban to the loop
head as its own `bail!`, and pin it with a `PATH` whose relative entries miss
and whose absolute entry is reached.

Rule: a shell-behavior test must make the *shell* own the redirect. A script
body's `echo x > f` is the child shell's redirect — it tests bash, not
fdshell. fdshell is PATH-first for bare words (a builtin needs the `builtin`
keyword or `shopt -s builtin_first`), and `<>` on a bare command lands at a
free fd with no dup to 1 (bash: `exec 3<>f` is the way to write through it),
so the strict pins are `builtin echo hi > out` /
`exec 3<>f; builtin echo z >&3`, run with the harness `PATH` set to relative
entries, and use helper *binaries* (`EXEC_OK_PATH`, `ARG_PRINT_PATH`) copied
into the scratch dir: no `/bin/sh`, no coreutils dependency, deterministic
exit codes.

## `$_` is the last expanded field: expanding intercepts hand their list to one frame (task #376)

**`$_` is the last field the command consumed** — the expanded field when the
handler ran the substitution pipeline, the parsed word when it consumed raw
words, and the command word **only** when there were no operand words at all.
A fully quoted word that expands to nothing is an (empty) field, so it wins
over the fallback (`eval "$zz"` leaves `$_` empty, as bash). Measured against
bash 5.3.9 on every row pinned below.

The field list travels as the dispatch tuple (`intercept/dispatch.rs` →
`intercept.rs::try_intercept` → `intercept/last_arg_frame.rs`): the handlers
whose words go through the pipeline report their list, and a handler that does
not report `None` and keeps the raw-word rule. Task #632 moved nearly every
intercept to the expanded rule; three keep the raw one and each for a reason —
`become`/`exec` replace the process image (their words expand inside
`replacer::execute`) and `times` consumes no operand word. Task #712 moved
`export` to the expanded rule too: it reports the **consumed** word — name, `=`,
expanded value — because that is the word it processed, and a rejected operand
counts as consumed, named with its expanded value.
**Why the handler reports and the frame does not expand:** the pipeline
already ran, and a frame that expanded on its own would re-run command
substitutions and forks. Two adapters (`handled_fields` for an optional list,
`handled_words` for a handler's own) and one rule site (`last_arg::last_word`)
keep the sentence in one place.
`cd`'s `%name` path reports `None`, because its pipeline never ran; `local` and
`export` report the **consumed** word — name, `=`, expanded value — because that
is the word they processed, and each surface rebuilds it with its own copy of the
builder (task #692): `export`'s copy is `exports.rs::named`, the same builder the
name rule's diagnostic names.

**The same list now feeds `xtrace` (task #782):** each expanding handler
traces it once, immediately after its expansion and before its body
(`xtrace::trace` in the handler, not a deferred central trace in
`intercept.rs::try_intercept`), because a deferred trace would reorder
`eval`/`source`/`timeout` lines behind their inner commands, judge
`shopt -s xtrace` / `set -x` by the new option value, and never print at
all for `exec`/`become`, which replace the process. The raw trio
(`become`/`exec`/`times`), `cd %name` and pre-expansion bails keep the
central raw `trace_cmd`; an expansion failure traces nothing, as bash
measures. `declare` prefixes the scan-accepted literal option words ahead
of its consumed operands, so `declare -a m=(…)` traces `+ declare -a m`
(its assignment line stays the documented divergence).

`eval`/`source` land their value *after* their run returns, which is exactly
bash's timing: the `with_eval_frame` rule suppresses inner updates, so the
command's own field is what survives. `set --` hands the shared rule its
**whole** consumed list — the `--` word itself plus the expanded operands (the
frame skips it: the handler decides which form ran), so a bare `set --` leaves
`--` (task #508 closed). Function-call `$_` is the same rule applied after the
body returns (task #509 closed): inner updates stay visible inside the body —
a call is **no** `eval`/`source` frame — and the call stamps its last expanded
argument, its command word when it consumed none, on every exit path including
`return`. Loops keep the body's last command, as bash does.

Pins: `tests/last_arg.rs` (`eval_reports_its_expanded_word`,
`let_reports_the_expanded_expression`, `local_reports_the_consumed_word`,
`export_reports_the_expanded_word`,
`wait_reports_the_expanded_pid`, `source_reports_its_expanded_path`,
`eval_reports_the_quoted_word_that_expanded_to_nothing`,
`zero_field_expansion_falls_back_to_command_name`,
`expanded_command_name_is_the_fallback`,
`bare_set_positional_stores_the_dashdash_word`,
`function_call_reports_its_last_expanded_argument`,
`function_call_falls_back_to_the_command_word`,
`function_call_stamps_after_the_body_returns`,
`pipeline_function_call_keeps_the_parents_value`), the flipped
`tests/cd_expand.rs::cd_last_arg_is_the_expanded_field` and its `'…'` twin,
`tests/hash.rs::last_arg_is_the_expanded_field`,
`tests/envvars.rs::the_export_last_arg_is_the_expanded_word`, and the unit pins that go
through `try_intercept` — `intercept/cd/tests.rs`,
`intercept/hash_cmd/tests.rs`, `intercept/source/tests.rs`,
`intercept/local/tests.rs`, `intercept/tests.rs` — each with real per-word
masks (LESSONS: "No substitution surface takes an empty mask").

## The kernel's `RESOLVE_*` bit values are not in name order — `NO_XDEV` is bit 0 and `NO_SYMLINKS` is bit 2

`unsafe/sys/src/openat2.rs` declared `RESOLVE_NO_SYMLINKS = 1` and
`RESOLVE_NO_XDEV = 4` — a copy from memory that swapped the two. The uapi
header (`include/uapi/linux/openat2.h`, and torvalds/linux) gives
`NO_XDEV 0x01`, `NO_MAGICLINKS 0x02`, `NO_SYMLINKS 0x04`, `BENEATH 0x08`,
`IN_ROOT 0x10`, `CACHED 0x20`. Nothing caught the swap: the builtins' tests
asserted the *parsed* value of `--resolve`, so a swapped constant still
"parsed" to the same number, while every `--resolve RESOLVE_NO_SYMLINKS`
asked the kernel for `NO_XDEV` and the other way around. The rule: never
recall the bit order — read the uapi header or measure the errno — and pin a
flag's **observable** errno, not only its parsed value. The measured errno
table (task #229, Linux 7.3.7, `openat2(2)` on a real dirfd): `NO_SYMLINKS`
over a symlink component (final or middle) answers `ELOOP` and leaves `..`
alone; `NO_XDEV` over an absolute symlink target answers `EXDEV`; `BENEATH`
over `..` answers `EXDEV`. A consequence for error classification: under the
strict mode's resolve flag an `ELOOP` from a base-rooted open can only mean "a
symlink was in the path", so the strict opens classify it as their own
violation (`StrictSymlinkTarget` for a redirect target, `StrictSymlink` for a
program) instead of a generic open failure — the errno is actionable exactly
because the flag makes it unambiguous.

Pins: `unsafe/sys/tests/openat2.rs::resolve_constants_are_the_uapi_values`,
`resolve_no_symlinks_rejects_symlink_components`,
`resolve_no_xdev_rejects_absolute_symlink_targets`;
`safe/builtins/tests/parse.rs::resolve_or`, `safe/builtins/tests/mkdirat.rs::resolve_or`,
`safe/builtins/tests/mkdirat.rs::resolve_no_xdev`,
`safe/builtins/tests/mkfifoat.rs::resolve_or`,
`safe/builtins/tests/mkfifoat.rs::resolve_no_xdev`.

## SO_REUSEADDR frees a TIME_WAIT name, not a live one

Task #331 measured the option's split before pinning it: over a **live** TCP
listener (or a live UDP socket) `SO_REUSEADDR` still answers 98 — the option
never steals a listening port; over a connection the shell **actively** closed
it answers OK with the option and 98 without, in `FIN_WAIT` while the peer is
still open and in `TIME_WAIT` after. Two consequences: the rename pins — which
hold the port with a *live* std listener — cannot pass for the wrong reason,
and the option is safe to set on the server side only (`bind_socket`'s Inet
arm; `connect` never rebinds its own port). The e2e's ordering is
load-bearing: the shell must exit — the active close — while the test's client
is still open, or the *client* takes `TIME_WAIT` on its ephemeral port and the
rebind succeeds even without the option, a vacuous pin. Pins:
`unsafe/sys/tests/sockets.rs::test_set_reuseaddr_reads_back` (the raw
read-back — a bare `is_ok()` would not kill the wrapper's `Ok(())` mutant)
and `safe/fdshell/tests/sockets.rs::listen_rebinds_a_port_its_own_active_close_left_in_time_wait`
(rebind exits 0 post-fix, 98 pre-fix).

## A policy threaded per-walk is lost by any helper that builds its own `OpenHow` (task #737)

Strict mode's `RESOLVE_NO_SYMLINKS` reached the glob walk through
`walk.rs`'s own `OpenHow`, but `walk/descend.rs::literal_component` built
`OpenHow::new(O_DIRECTORY, 0)` itself — a second open site, so a *literal*
middle component that is a symlink was still followed while the patterned
siblings dropped. The threading looked complete because the flag was set once,
at the walk's entry, and each open site owns its own `OpenHow`: the policy has
to reach **every** open, not just the first. The rule: when a policy is a field
of the open descriptor, every construction site is a policy site — grep for
`OpenHow::new`, not for the flag's name.

The shape is measurable: `descend.rs`'s resolver is flag-free, so the base-rooted
arm answers `slink/alpha` and the CWD arm answers the same — two arms that must
differ are the detector (the divergence shape the strict pins use). With the flag
threaded the base-rooted arm is empty; pre-fix the pin is red on the literal arm
only, because the strict *redirect* open already rejects the link — the
end-to-end integration row passes either way, so the unit arm is the regression
pin and the integration row is the behaviour guard.

Pins: `safe/fdshell/src/glob/tests.rs::base_rooted_walk_rejects_a_symlinked_literal_component`
(the two arms), `safe/fdshell/tests/strict.rs::strict_glob_drops_a_symlinked_literal_component`;
the patterned sibling is `base_rooted_walk_rejects_a_symlinked_component`.

## `EAGAIN` is not EOF: a non-blocking socket answers both while senders live

`socketpair()` creates both ends `SOCK_NONBLOCK`, so `recvmsg` answers
`EAGAIN` while any holder of the peer end lives and `0` only when every
holder has closed. `recv_fd` conflated the two into `RecvFdError::Closed`,
so `do_captures` drained on the first `EAGAIN` and dropped the capture
socket: a descendant that inherited the exported `FDSHELL_SOCKET` dup
(the plain `dup` in `exec.rs`, non-`CLOEXEC` by design) and sent after
the direct child exited got a closed peer, and the capture reported
`Incomplete` (unbounded) or a silently under-cap slot (bounded).
Waiting for EOF instead is the original defect — EOF needs every
descendant to exit, unbounded — and counting senders is impossible:
`fork` inherits the whole fd table and `exec` hands out a fresh dup
per `prepare_envp`. The fix splits the signals at the source
(`SyscallError::EAGAIN` → `RecvFdError::WouldBlock`, `0` and other
errors → `Closed`, as before) and gates a bounded grace poll
(`capture/wait.rs`, 100 ms, `POLLIN` only, `EINTR` re-polled) on
`WouldBlock` + `pending > 0` in `do_captures` only. `Closed` still
returns immediately, so the common case pays no grace; expiry reuses
the existing tail (`Incomplete`, bounded slots `satisfied()`). The
`$_`/`fatal`/`:=` report sockets have no descendant senders, so there
`WouldBlock` means "no message", exactly as `Closed` did.
Pins: `unsafe/sys/tests/shellfd.rs::test_recv_fd_would_block_on_empty_socket_with_sender_open`,
`::test_recv_fd_closed_once_sender_drops`,
`::test_recv_fd_queued_data_still_received_after_would_block`;
`safe/fdshell/src/capture/tests.rs::a_late_send_from_a_living_holder_lands_within_the_grace`,
`::a_lingering_holder_costs_only_the_grace_then_incomplete`,
`::a_closed_peer_returns_without_waiting_the_grace`;
`safe/fdshell/src/capture/wait/tests.rs`.

## The Go stdlib `syscall` socket helpers churned in Go 1.27 (task #34)

nixpkgs `release-26.11` ships Go 1.27.4, where the pre-1.27 shapes do
not compile: `syscall.Sendmsg` returns only `error` (no byte count),
`syscall.CMSG_SPACE` is `syscall.CmsgSpace`, and
`syscall.ParseUnixRights` takes a `*SocketControlMessage` obtained
from `syscall.ParseSocketControlMessage` (measured in
`nix develop`). There is also no `syscall.FcntlInt`; fd inspection
goes through `syscall.Syscall(SYS_FCNTL, ...)`, the same raw shape
the client's `F_DUPFD_CLOEXEC` dup uses — `syscall.Dup` was not
needed. `go.mod` therefore declares `go 1.27` to match the toolchain
that actually compiles it, and `tools/test-clients.sh` only ever
runs under nix. Pins: `libs/go/fdshell_test.go` (8 rows).

## Landlock: an unhandled right is unrestricted, not denied by default

`handled_access_fs` names the rights a ruleset *restricts*: a right
left out of it stays unrestricted, so a union of only the granted
rights (e.g. `READ_FILE + READ_DIR` for `--allow-ro`) still allows
`O_CREAT` anywhere — measured on kernel 7.4 with a C probe: read of an
outside file failed `EACCES` while create outside succeeded. The
handler therefore handles every FS right it knows about
(`sys::landlock::ACCESS_FS_ALL`, defined in
`unsafe/sys/src/landlock/uapi.rs`, minus `TRUNCATE` below ABI 3) and
lets the rules grant subsets; `REFER` is handled unconditionally by
`handled_access`, so it is denied only because no rule grants it. The
same probe pinned the syscall shapes the plan had wrong:
`create_ruleset` is 3-arg (attr, size, flags),
`LANDLOCK_CREATE_RULESET_VERSION` is the *flags* value 1 (ABI 12 on
this kernel), `add_rule` is 4-arg (no size), and an 8-byte
`RulesetAttr` plus `F_SETFD` on the returned fd establish the
`LocalFd` invariant. Pins: `unsafe/sys/tests/landlock.rs`,
`safe/fdshell/tests/landlock.rs::restrict_ro_denies_writes_inside`.
The same restriction denies the post-`restrict_self` profraw flush:
`sys::exit` writes `LLVM_PROFILE_FILE` on exit, but after enforcement
the collector directory is outside the allowed tree and the write is
denied. Measure it by redirecting the child shell's
`LLVM_PROFILE_FILE` under the allowed tree (the `--allow-rw` row in
`safe/fdshell/tests/landlock.rs`) and having the unrestricted parent
test process copy the profraw file(s) back into the collector
directory before its own exit flush; `restrict_self` also flushes
coverage before the syscall (the `execveat` precedent) so the
pre-syscall lines survive even in a forked child whose exit flush is
denied. The only remaining 0% line is the handler's `_ => Never`
validator arm, proven unreachable: `validate_intercept` produces
exactly the two variants mapped above it. The remaining uncovered
regions (11 of 118) are the `?` error continuations of the syscall
calls, the `ForkCell` borrow errors and the non-`%` `strip_prefix`
arm — none injectable through the shell (no fault injection, and
`parse` rejects non-`%` names first) — plus the `check_version`
continuation, which needs an ABI below 3 (this kernel reports 12;
the gate itself is unit-pinned). `nix build .#coverage` on task #36:
`unsafe/sys/src/landlock.rs` 100% line / 97.37% region,
`landlock_cmd.rs` 49/50 lines / 90.68% region, `parse.rs` 100% /
97.56%, `dispatch/bridge.rs` 100% / 100%.

## `sendfile`'s socket-only destination is not enforced on this kernel (task #41)

The `sendfile(2)` description says the output fd must be a socket, but
kernel 7.4.0 accepts a regular file (and a pipe) as `out_fd` and copies
normally, advancing both offsets — probed with `os.sendfile`, and pinned
in `unsafe/sys/tests/sendfile.rs::sendfile_to_regular_file_copies` and
`::sendfile_to_pipe_copies`. The enforced requirement is on the
*input*: a non-regular-file source (a socket, a pipe) answers
`EINVAL` (`::sendfile_from_socket_errors`). So `sendfile`'s
rejection is only observable through its input, and a regular-file
destination is a working copy path, not an error row. The `sendfile`
builtin therefore keeps its no-probe rule (`unsafe/sys/src/sendfile.rs`,
`safe/builtins/src/sendfile.rs`): whatever the kernel accepts, the
builtin copies; whatever it rejects surfaces as `BuiltinError::Syscall`.

## `splice`/`sendfile` answer `EAGAIN`, not `0`, when nonblocking and would block (task #932)

A `0` from `splice(2)`/`sendfile(2)` means end of input; it is not
the nonblocking signal. With `SPLICE_F_NONBLOCK` (or an `O_NONBLOCK`
fd) `splice` answers `EAGAIN` when no data is available or the output
is full, and `sendfile` answers `EAGAIN` when an `O_NONBLOCK`
destination would block — probed against the kernel (7.4.0), e.g.
`splice` on an empty pipe with the writer open. A loop that breaks
only on `0` therefore turns a normal nonblocking stop into a syscall
error and discards the bytes already moved (no count is printed).
`splice_exec`/`sendfile_exec` now break on `SyscallError::EAGAIN`
and report the total so far; other errors still propagate.
Pins: `safe/builtins/src/splice/tests.rs::nonblock_partial_then_eagain_reports_moved`,
`::nonblock_empty_pipe_reports_zero`, `::o_nonblock_empty_pipe_reports_zero`;
`safe/builtins/src/sendfile/tests.rs::nonblock_pipe_destination_reports_sent_so_far`;
`safe/fdshell/tests/splice.rs::nonblock_partial_reports_moved`.

## Clearing O_NONBLOCK with F_SETFL keeps SOCK_CLOEXEC (task #945)
`socketpair()` returns both ends `SOCK_NONBLOCK`, so a client that
wants a read-until-complete-frame must clear `O_NONBLOCK` on its own
end with `fcntl(F_GETFL)` then `F_SETFL` (idempotent when already
clear). That changes only the status flags, not `FD_CLOEXEC`.
Polling/`EAGAIN` handling is the alternative only for callers that
must not block; a synchronous frame reader blocks instead and stops
on the frame's total-length prefix, not on EOF. Pins:
`unsafe/sys/src/localfd/flags.rs::set_blocking`,
`unsafe/sys/tests/localfd.rs::set_blocking_on_a_socketpair_end_is_ok_and_idempotent`,
`safe/fdshell/src/completion/companion/io.rs`.

## `O_TMPFILE` + `linkat` `AT_EMPTY_PATH` publishes only an fd the caller opened (task #42)
`open(dir, O_RDWR|O_TMPFILE, mode)` creates an unlinked file in `dir`
(the path names a directory, not a file); `O_TMPFILE|O_CREAT` fails
`EINVAL` and `mode` is honoured, umask-masked as usual. The finished
file is published with `linkat(fd, "", dirfd, name, AT_EMPTY_PATH)`;
republishing over an existing name fails `EEXIST`, and there is no
no-replace flag beyond that. Measured on kernel 7.4.0: the same
`linkat` call succeeds on an fd opened in the calling process but
fails `ENOENT` on an fd inherited across `fork()` or received via
`SCM_RIGHTS` — even after `dup()` — while reopening the received fd
through `/proc/self/fd/N` with `O_PATH` makes it succeed. So a shell
that runs builtins in forked children cannot publish an `O_TMPFILE`
through a handed-over fd variable unless the builtin re-opens the fd
in the child: `linkat_exec` (`safe/builtins/src/linkat.rs`) does
exactly that, linkat-locally — only when `AT_EMPTY_PATH` is set and
`oldpath` is empty, only for the publish form; a non-empty `oldpath`
is resolved against the fd as usual. The re-open is a new open file
description, so it carries no offset — irrelevant for a publish.
Pins:
`unsafe/sys/tests/linkat.rs::linkat_publishes_tmpfile`,
`::tmpfile_with_o_creat_is_einval`;
`safe/builtins/tests/linkat.rs::exec_publishes_tmpfile_into_newdirfd_only`,
`::exec_empty_path_with_named_oldpath_uses_oldpath`;
`safe/fdshell/tests/linkat.rs::atomic_publish_via_tmpfile`
(the forked-child publish, mode and pre-publish invisibility),
`::publish_twice_is_eexist`.
