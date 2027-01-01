# Randomness

The `sys` layer's entropy source is the `getrandom(2)` system call: it fills a
buffer the caller supplies and creates no file descriptor. The flag argument is
passed to the kernel as it is — flag `0` draws from the urandom source and may
block until the entropy pool has been initialised, `GRND_NONBLOCK` answers
`EAGAIN` instead of blocking, and an unknown flag answers `EINVAL`. A read of
256 bytes or less from an initialised source always comes back full and is never
interrupted by a signal, which is what the 16-character session key (the
prompt-decorator runtime's starship `session` key) relies on; bigger reads can
come back short, so the wrapper returns the number of bytes the kernel wrote.

`$RANDOM` is the first shell surface that consumes it: the generator is seeded
through this wrapper at startup, on `unset RANDOM`, and in every fork that keeps
running shell code. There the shell asks for `GRND_NONBLOCK` — bash's own startup
seed is time+pid and never blocks, and a shell must not stop on an uninitialised
pool — so a pool that is not ready answers `EAGAIN` and the seed falls back to the
pid. Eight bytes from an initialised pool always come back full, which is what a
seed needs; the per-shell numbers are fdshell's own and only their determinism under
a given seed is comparable with bash (`tests/random.rs`).

# Security

Descriptors received from subprocesses are accepted with the
`MSG_CMSG_CLOEXEC` flag, which atomically sets the close-on-exec bit, so a
child cannot reach into the shell's descriptors. When fdshell passes a
descriptor to a child, `dup`/`dup2` run between `fork` and `exec` and strip
that bit only for the descriptors the child is meant to have. The shell's
capture socket is reserved close-on-exec at startup, and nested shells
re-apply the flag to the inherited socket, so it never leaks past an `exec`.

Every forked child (pipeline stages, launched commands, `$(…)` bodies, `wait`
arms) runs with `SIGPIPE` at its default disposition, so a pipeline stage
dies silently when its reader goes away (`seq 1000000 | echo got` prints
`got` and nothing else), while the interactive shell itself survives a closed
stdout.

The `:=`/`$_` report channel is a dedicated socketpair per launch that the
shell's own expansion machinery alone can reach: it is never exported (no
`FDSHELL_SOCKET` name, no `dup` into an `exec`), so an exec'd program —
including a prompt decorator — cannot inject a variable assignment or a
last-argument report into the parent shell. The capture socket
([`FDSHELL_SOCKET`](protocol.md#transport)) carries only fd hand-offs. The fatal-expansion tag
travels on the dedicated report socket.

* Data-driven recursion — the arithmetic evaluator/parser, `test` expressions
  and brace expansion — is capped at 1 000 levels of nesting. bash computes
  deeper input; fdshell reports a clean error instead of aborting on a stack
  overflow.
