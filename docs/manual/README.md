# Manual

This is the full manual for fdshell. The root [README.md](../../README.md) is
the showcase; this directory holds the behaviour documentation, chaptered by
topic.

| Chapter | Covers |
|---|---|
| [File descriptor variables](file-descriptors.md) | `%name` fd variables, passing and receiving descriptors, the prompt-decorator hand-off contract |
| [Protocol](protocol.md) | The `FDSHELL_SOCKET` protocol: transport, framing, tags, versioning |
| [Client libraries](clients.md) | Sender client libraries (C, Rust, Python, Go) for the `FDSHELL_SOCKET` protocol |
| [Background tasks](jobs.md) | Named background tasks, the `jobs` listing, event-case `wait`, terminal job control (`fg` / `bg`) |
| [Builtins](builtins.md) | Builtin reference: the fd family and the shell commands |
| [Redirection](redirection.md) | Redirection forms and here-documents |
| [The shell language](language.md) | Words and quoting, variables, parameter expansion, command and process substitution, pathname expansion, brace expansion, arithmetic |
| [Conditionals and loops](control.md) | Conditionals and loops, `[[ … ]]`, functions and groups, pipelines and lists |
| [Signals and traps](signals.md) | Signals, traps, and aliases |
| [Interactive shell](interactive.md) | Startup configuration, prompt-time expansion, `history` / `fc`, history expansion, `PROMPT_COMMAND`, `$CMD_DURATION`, `$KEYMAP`, `$JOBS` |
| [Starship integration](starship.md) | Loading the init script, the exported environment, supported features and divergences |
| [Strict mode](strict-mode.md) | `shopt -s strict`: explicit `--dirfd`, modes, and relative paths |
| [Sockets](sockets.md) | AF_UNIX and AF_INET sockets, `sendmsg` / `recvmsg` |
| [Randomness](security.md) | Randomness sources and security properties |
| [Implementation](implementation.md) | Implementation notes and the POSIX compatibility pointer |
