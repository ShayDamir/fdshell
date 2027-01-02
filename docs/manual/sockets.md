# Sockets

`bind`, `listen`, `accept` and `connect` give a script both the server and
the client side of an AF_UNIX or AF_INET v4 socket. `accept` blocks until a
connection arrives, then returns it as an fd variable:

```shell
builtin listen @srv %>%l
builtin accept %l %>%conns[8]     # up to 8 connections
```

`@name` is the abstract socket namespace (no filesystem object); a path is a
filesystem socket the script must `unlinkat` after use; `--addr ADDR --port N`
is AF_INET v4, and `--port 0` asks the kernel for a free ephemeral port.
AF_INET sockets are bound with `SO_REUSEADDR`, so a server may rebind a port
its own closed connection left in `TIME_WAIT`; the option does not free a port
a live listener holds. Backgrounding an `accept` (`builtin accept %l %>%c
&>&t; waitpid &t`) or using it in a `wait readable` arm keeps the script
responsive.

A `wait`-driven echo server is one `readable` arm looping until the `after`
arm breaks it; the echo happens inside the arm child, which owns the
accepted `%c`. The AF_INET form differs only in the `listen` address:

```shell
builtin listen @srv %>%l
echo ready
while true; do wait
    readable %l) builtin accept %l %>%c; read -u %c LINE; printf "%s\n" "$LINE" >%c ;;
    after 3000) break ;;
done; done
```

`sendmsg` and `recvmsg` move a byte payload together with any number of fd
variables in one SCM_RIGHTS message and are the primitive for custom AF_UNIX
protocols:

```shell
sendmsg %sock [--msg TEXT | --msgfd %var COUNT] [--fd %var]... [--passcred]
recvmsg [--cred VAR] %sock VAR [%fdvar ...]
```

With `--passcred` (sender) and `--cred CRED` (receiver), `recvmsg` also
reports the peer's identity as `PID:UID:GID`. On EOF (the peer closed),
`recvmsg` leaves `VAR` empty and exits 1.
