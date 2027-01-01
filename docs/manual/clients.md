# Client libraries

Small sender libraries for the `FDSHELL_SOCKET` protocol
([Protocol](protocol.md), version 1). Each lets an external child
program send one file descriptor back to fdshell under a user-chosen
tag, exactly like the `fdsend` helper binary. They are senders only:
receiving descriptors is fdshell's job. Every library is
standard-library / system-headers only and is tested against a raw
`socketpair` peer, not against the fdshell binary.

## Shared rules

- Read the socket number from `FDSHELL_SOCKET` (a decimal descriptor
  number, `>= 0`; missing, non-numeric or negative values are errors
  naming the variable).
- Cap features at `min(advertised, own version)` from
  `FDSHELL_PROTOCOL`. Absent, non-numeric or `0` values mean a
  pre-spec parent: assume version 1. Values above the client's own
  version are capped at it. All four clients speak version 1 only.
- Exactly one `sendmsg` per file descriptor: data is the tag as a
  NUL-terminated byte string, at most 4096 bytes **including** the NUL
  (over-long tags fail locally with `E2BIG`), and control is exactly
  one `SCM_RIGHTS` carrying exactly one descriptor. Never coalesce or
  split frames.
- The source descriptor is duplicated close-on-exec (above fd 3 where
  the platform offers a minimum) before sending, so the caller's
  descriptor stays open and untouched,
  duplicates in a caller's fd list are preserved, and shared file
  offsets behave as with a plain `dup`. Neither the socket nor the
  source descriptor is closed by the library.
- Failure is local: the underlying `errno` / `OSError` / `error` is
  preserved. Version 1 has no wire error reporting.

## C

Header-only: [`libs/c/fdshell.h`](../../libs/c/fdshell.h). `#include`
it; there is no build step.

```c
#include "fdshell.h"

int sock = fdshell_socket();
if (sock == -1) {
    /* errno set; FDSHELL_SOCKET missing or invalid */
}
unsigned version = fdshell_protocol_version(); /* capped at 1 */
if (fdshell_send_fd(sock, fd, "my-tag") == -1) {
    /* errno: E2BIG for an over-long tag, EBADF, sendmsg errno, ... */
}
```

`fdshell_send_fd` returns `-1` with `errno` set on failure and `0` on
success. Tags are byte strings (`const char *`); non-UTF-8 tags work.

## Rust

Crate [`libs/rust`](../../libs/rust) (`fdshell-client`), `std` plus
`libc` only, no dependency on fdshell's internal crates.

```rust
use fdshell_client::{PROTOCOL_VERSION, socket_fd, send_fd};

let sock = socket_fd()?; // error names FDSHELL_SOCKET
let _version = fdshell_client::protocol_version(); // capped at 1
send_fd(sock, fd, b"my-tag")?; // io::Error preserves errno (E2BIG, EBADF, ...)
```

`send_fd` takes a byte tag; an interior NUL byte fails with
`EINVAL`. `PROTOCOL_VERSION` and `TAG_MAX` (4096) are exported
constants.

## Python

Single stdlib-only module:
[`libs/python/fdshell.py`](../../libs/python/fdshell.py).

```python
import fdshell

sock = fdshell.socket_fd()  # OSError naming FDSHELL_SOCKET
fdshell.send_fd(sock, fd, "my-tag")  # OSError preserves errno
```

Tags may be `str` (UTF-8 encoded) or `bytes`; a tag with non-UTF-8
bytes needs `bytes`. An embedded NUL raises `OSError` with
`errno.EINVAL`, an over-long tag with `errno.E2BIG`.

## Go

Stdlib-only package
[`libs/go`](../../libs/go)
(`github.com/ShayDamir/fdshell/libs/go`).

```go
import "github.com/ShayDamir/fdshell/libs/go"

sock, err := fdshell.SocketFD()
version := fdshell.ProtocolVersionFromEnv() // capped at 1
err = fdshell.SendFD(sock, fd, "my-tag")    // syscall.E2BIG, EBADF, ...
```

Tags are Go strings; an embedded NUL byte is an error. A tag with
non-UTF-8 bytes is out of scope for the text API — use the C or Rust
byte APIs for that.

## Testing

The Rust client is covered by `cargo nextest` (and the coverage
gate). The other three run through
[`tools/test-clients.sh`](../../tools/test-clients.sh), gated by
`nix flake check --build-all`:

```sh
tools/test-clients.sh
python3 -m unittest discover -s libs/python -v
cc -std=c11 -Wall -Wextra -Werror -o /tmp/fdshell-c-test libs/c/test_fdshell.c
/tmp/fdshell-c-test
cd libs/go && go test ./...
```

`go test` needs no network: the Go module has no dependencies.
