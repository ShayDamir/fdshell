# The `FDSHELL_SOCKET` protocol

This chapter is the normative specification of the socket fdshell hands a
child so the child can send file descriptors back to the parent. Version 1
is exactly what the code already does: one tag plus one file descriptor per
message, over an anonymous socketpair, with the version advertised in the
environment. There is no handshake and no wire change in this version; the
specification codifies the existing framing so that senders written against
it do not drift from the receiver.

The code that owns this protocol is
[`shellfd.rs`](../../unsafe/sys/src/shellfd.rs) (the version constant and
`TAG_MAX`), [`send_fd.rs`](../../unsafe/sys/src/shellfd/send_fd.rs) and
[`recv_fd.rs`](../../unsafe/sys/src/shellfd/recv_fd.rs) (the frame), and
[`capture.rs`](../../safe/fdshell/src/capture.rs) (dispatch). The transport
is created in [`launch.rs`](../../safe/fdshell/src/launch.rs) and the
environment rows in [`environ.rs`](../../safe/fdshell/src/exec/environ.rs).
Where this chapter states a rule, those files are its implementation, not a
second copy of it.

## Transport

Every launch creates one anonymous `socketpair(AF_UNIX, SOCK_STREAM |
SOCK_CLOEXEC | SOCK_NONBLOCK)`. There is no filesystem object, no listening
socket and no connection: the pair already exists when the child runs. The
parent (receiving) end gets `SO_PASSCRED` — see
[`socketpair_with_passcred`](../../unsafe/sys/src/net.rs) — and the child
end is `dup`ed in the fork window, so the number the child sees is its own
dup, never the shell's, and it survives the child's `exec`. The child is
named the dup by `FDSHELL_SOCKET=<number>` in the injected environment.

The socket is non-blocking on both ends. The receive loop therefore
ends on `EAGAIN`: `recvmsg` answering `EAGAIN` is treated as "nothing
more right now" (see [Dispatch](#dispatch)).

`FDSHELL_SOCKET` is injected unconditionally with respect to
`envfilter`, and an inherited copy of the row is stripped, so a child
cannot be handed a stale number from its own environment. The same holds
for `FDSHELL_PROTOCOL` below. (The sibling `FDSHELL_DIRFD` row is the
exception: it is decided per name by `envfilter`.)

## Versioning and negotiation

The current version is **1**. It is advertised as a decimal integer in
`FDSHELL_PROTOCOL`, whose value is the
[`PROTOCOL_VERSION`](../../unsafe/sys/src/shellfd.rs) constant in
`unsafe/sys`.

- `FDSHELL_PROTOCOL` is injected **if and only if** a socket is injected:
  it co-travels with `FDSHELL_SOCKET`, never with `FDSHELL_PID` alone.
  A no-fork `exec`/`become` ships neither row.
- An inherited `FDSHELL_PROTOCOL` is stripped and a user export cannot
  shadow the injected row; the row is unconditional with respect to
  `envfilter`, like `FDSHELL_PID` and `FDSHELL_SOCKET`.
- The shell never *reads* `FDSHELL_PROTOCOL`: nested-shell detection in
  [`init.rs`](../../safe/fdshell/src/init.rs) stays `FDSHELL_PID` +
  `FDSHELL_SOCKET` only. Negotiation is one-directional — the parent
  advertises its compiled version and a client caps its features at
  `min(advertised, its own version)`.

Fallback for parents that predate this specification:

- Absent `FDSHELL_PROTOCOL` means a pre-spec parent. The wire is
  identical, so a client assumes version 1 and uses no version-gated
  features.
- A non-numeric or `0` value is treated as absent.
- A value above the client's own version is capped at the client's
  version.

The version bumps **only** on a wire-incompatible change: new frame
kinds, payloads, multi-fd messages, a handshake, or mandatory credential
checking. Feature additions that fit the existing frame — a new tag, for
example — are additive within version 1 and do not bump it.

## Framing

One `sendmsg` per file descriptor, one `recvmsg` per file descriptor.
`SOCK_STREAM` does not preserve message boundaries in the kernel, so this
is a normative convention that the current code honours, not a guarantee
the transport provides; a sender MUST NOT coalesce or split frames.

| Part | Rule |
|---|---|
| Data | The tag as a NUL-terminated byte string, at most `TAG_MAX` (4096) bytes **including** the NUL. The first NUL terminates the tag; an interior NUL is malformed. No length prefix, header or checksum. |
| Control | Exactly one `SCM_RIGHTS` control message carrying exactly one file descriptor. This is normative for senders. |
| Receive flags | Receivers set `MSG_CMSG_CLOEXEC` on `recvmsg`, so every received descriptor arrives close-on-exec. |
| Credentials | `SO_PASSCRED` is set on the receiving end. When an `SCM_CREDENTIALS` message arrives, its pid MUST match the expected child pid; absence of a credentials message is accepted in version 1. |

The frame carries no payload other than the descriptor itself: the tag
names what the descriptor is, and its contents are read through the
descriptor after receipt.

Send-side limits are local errors, not wire events: a tag longer than
`TAG_MAX` answers `E2BIG`, and the in-process `send_fd` refuses with
`ENOENT` when capture is inactive (see below). A receiver whose buffer
is shorter than the arriving data, or whose data is not NUL-terminated,
answers `TagTooLong` / `TagNotNul` respectively.

### The capture gate for builtins

The builtins that send over the socket run in a forked child, and their
`send_fd` is gated on a capture-active flag set by the child's socket
setup and by nested-shell initialisation. A builtin running without a
capture socket therefore fails locally with `ENOENT`. An external program
has no such flag: it sees only `FDSHELL_SOCKET` (and `FDSHELL_PROTOCOL`)
in its environment, and sends with its own `sendmsg` calls.

## Tags and dispatch

Matching is by exact tag string, in
[`capture.rs`](../../safe/fdshell/src/capture.rs). A tagged capture
(`%tag>%name`) accepts only that tag; an untagged capture accepts any
tag. An unbounded capture takes exactly one descriptor; a bounded capture
(`%arr[N]`) appends up to `N` descriptors.

A message whose tag matches no waiting capture is closed immediately and
silently, and the receive loop continues with the next message. There is
no negative acknowledgement and no retry: a sender cannot tell from the
wire whether its descriptor was wanted.

Registered tags, one per builtin:

| Tag | Sender |
|---|---|
| `memfd` | `memfd` |
| `dirfd` | `mkdirat` |
| `eventfd` | `eventfd` |
| `timerfd` | `timerfd` |
| `fifo` | `mkfifoat` |
| `rd` | `pipe` (read end) |
| `wr` | `pipe` (write end) |
| `openat2` | `openat2` |
| `resolve` | `resolve` |
| `connect` | `connect` |
| `bind` | `bind` |
| `listen` | `listen` |
| `accept` | `accept` |
| `import_fd` | `import_fd` |

Tags are per-builtin constants, so a new builtin registers its own tag
rather than reusing another builtin's. Three senders use a user-chosen
tag instead: the builtins `send_fd [tag] %var` (defaulting to the
variable name) and `export_fd [tag] %var`, and the standalone `fdsend`
helper binary, shipped next to `fdshell`, whose `fdsend TAG FD [FD...]`
form sends one frame per fd number under the single tag. Adding a tag is
additive within version 1 (see
[Versioning and negotiation](#versioning-and-negotiation)). External
programs that send descriptors should use one of the sender client
libraries in [Client libraries](clients.md) (C, Rust, Python, Go).

## Error reporting

Version 1 has **no error reporting on the wire**: no error frame, no
NACK, no retry. Failure is local, on whichever side detects it.

- Sender: `ENOENT` when capture is inactive, `E2BIG` for an over-long
  tag, or the `sendmsg` errno, propagated and re-contexted by the caller
  per STYLE §4.
- Receiver: a `RecvFdError` (for example `NoFd`, `PidMismatch`,
  `CtrlTruncated`, `TagTooLong`, `TagNotNul`) becomes
  `CaptureError::ReceiveFailed`. The one exception is `Closed` — EOF, or
  `EAGAIN` on the non-blocking socket — which ends the receive loop; if
  captures are then still unmet, the command fails with
  `CaptureError::Incomplete`.

## Non-goals

The following share machinery with this protocol but are not it:

- The dedicated report socketpair carrying `$_`, `:=` and `fatal`
  messages. It uses the same `send_fd`/`recv_fd` primitives, but it is
  never exported, has no environment name, and is not `FDSHELL_SOCKET`.
- `sendmsg` / `recvmsg` over a socket a script owns
  ([Sockets](sockets.md)): a user protocol between peers, not the
  capture hand-off.
- The socket-form prompt-decorator push, structured payloads alongside
  descriptors, bidirectional broker / open requests, and readiness
  conventions. Those are future work, and any of them that changes the
  wire is a version bump under the rule above, not a version 1 extension.
