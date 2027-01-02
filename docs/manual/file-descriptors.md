# File descriptor variables

- `%name` is an **fd variable**: it holds a file descriptor, and expands to
  its number. `unset %name` closes the descriptor.
- `%name` bindings are lexically scoped (task #46): a binding created
  inside a `{ …; }` group, an `if`/`case` arm, a loop iteration, or a
  function call is closed at the block's end (RAII), and rebinding a name
  inside a block restores the outer binding on exit. Top-level bindings
  are global and persist. `local %name` / `local %name=%src` declares
  such a binding for the call. `%CWD` and `%?` are shell-maintained and
  never scoped. A use after `unset %name` reports at run time as an
  unset fd variable; there is no parse-time linear-use check yet.
- `cmd %>%name` runs `cmd` and stores the descriptor `cmd` sent back under
  `%name`. A capture on a foreground command waits for it.
- `cmd %>%arr[N]` stores received descriptors in an fd array of at most `N`
  entries (a tagged capture `%tag>%name` only accepts descriptors sent with
  that tag), and `for %x in %arr; do …` iterates the array.
- `%CWD` is the directory the shell started in, kept open; `cd` re-opens it.
  Once a directory is an fd, operations can be pinned to it (`--dirfd %foo`),
  so renaming an ancestor does not redirect them.
- `%?` is the descriptor that became ready, inside a `wait` arm.
- A `%name` that is not bound stays literal text (`%nosuchfd` is
  `%nosuchfd`). A literal percent sign is written `\%`.
- Quoting is the escape at **both** layers (task #252): a quoted `%` is an
  ordinary byte, so `> "%name"` (and `'%name'`, `>| "%name"`, `>> "%name"`,
  `&> "%name"`) opens the **file** named `%name`, as bash does, and at the
  **word** layer a bound `%name` inside quotes stays literal too —
  `echo "%name"` prints `%name`, `printf "%s\n" hi` prints `hi` even with fd
  `s` bound. Only the unquoted spelling expands, and `\%` is the escape
  outside quotes
  ([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#-is-a-file-descriptor-namespace)).

## Passing file descriptors to a subprocess

A descriptor can be handed to a child in the usual ways:

- as a standard descriptor: `<%var`, `>%var`, `2>%var`, `5<%var`;
- as a command-line argument: `prog --fd=%var`. The `%var` word becomes the
  number of a descriptor dup'ed for the child (if `dup()` returned `63`, the
  child sees `--fd=63`).

Redirections are applied with `dup2()` between `fork()` and `exec()`;
arguments are substituted with the number returned by `dup()` in the same
window.

Both the `dup()` and the `dup2()` run in the **forked child**, and that window is
their whole purpose: the descriptor they create is not close-on-exec, so it
survives the child's `exec()` and the child owns it. Where no `fork()` precedes
the expansion there is nothing to hand over, so in the shell process itself —
assignments, `for`/`case` words, `set --`, heredocs, here-strings, `local`, and
`exec`/`become`, which `exec()`s without a `fork()` — `%name` expands to the fd
variable's **own** number and no descriptor is created: two evaluations of one
word render the same text, the shell's fd table does not grow, and a command that
is handed such a number as an argument receives the number only — the fd
variable's own descriptor is close-on-exec and does not cross an `exec()`. What
a decorator does with the number it is handed is the contract below.

## The fd hand-off contract for prompt decorators

A prompt decorator is what a `$( … )` inside `PS1`, or the pre-prompt hook,
runs, and the directory it renders is the shell's pinned `%CWD` descriptor. A
pinned descriptor is the stable handle and a path is not, so a form that hands
back a *path* makes the decorator resolve it again and reopens the
check-to-use window this project exists to close; the hand-off form is a
security decision, not a convenience one ([Security](security.md#security)). The display
path is provenance for the same reason, never a lookup
(LESSONS: "The prompt's directory display is provenance"). Four forms, each
with its status today.

**Fd as an argv word** — `prog --dirfd=%CWD`: the `%var` word becomes the number of
the descriptor dup'ed for the child, so the number the child reads is its own, never
the shell's (LESSONS: "An export dup is only ever created in a forked child").
**Works today**, and it is the canonical form for a decorator that can read argv — in
practice, a decorator written in fdshell syntax.

**Fd via the environment** — `FDSHELL_DIRFD=<n>`, beside the `FDSHELL_PID` and
`FDSHELL_SOCKET` injections in `exec/environ.rs`. The value is **the number the
child sees**: the fork-window export number, because the environment is already
built in the forked child, so the descriptor it names is the child's own. The fd
types and the CLOEXEC rule this form runs under are
[STYLE.md §5](../../STYLE.md#5-file-descriptor-types) — task #669's pointer, not a
paraphrase of it. **Lands with #670**, which implements what is decided here: the
name is injected on a fork that *execs* a program, and a `$( … )` child that runs
shell code has no dup to name, so the name is absent there — the no-fork rule
above. It is ambient like the existing two, not opt-in, and `exec/environ.rs`
treats it per name exactly as it treats them: an inherited copy is stripped and
the shell's own value ships — and, unlike the other two, the name is decided per
name by `envfilter`, so a denied name ships no row and hands over no fd
(`FDSHELL_PID` and `FDSHELL_SOCKET` stay unconditional; see
LESSONS: "The env form of the hand-off names the child's own dup, and a denied name means no dup (task #670)").
A decorator must not assume the name is present unless the shell put it there.

**Fd over the shellfd socket**, with the `dirfd` tag. What exists today is the
`send_fd`/`recv_fd` pair, and what is received is `CLOEXEC`
(LESSONS: "A received `SCM_RIGHTS` fd is always `CLOEXEC`"); tags are per-builtin
constants, and `dirfd` is `mkdirat`'s constant (`safe/builtins/src/mkdirat.rs`), so
a decorator convention must not silently reuse it. Every production sender today
runs in the *child*; the shell-side direction is a test path, so a push *to* a
decorator is protocol work: the capture direction is specified as version 2 of
the [protocol](protocol.md) (one tag plus one fd per message, plus the
[readiness](protocol.md#readiness) frame), while the structured payload #53,
`fdsend` #33, the broker #60 and a push *to* a decorator are not settled. The
one socket shape a script can use today is
`sendmsg --fd %var` and `recvmsg` over a socket the script owns
([Sockets](sockets.md#sockets)): a peer that is another fdshell script.

**The path fallback** `%var:path → /proc/self/fd/N`. The word form is #58 and does
not exist yet; the magic path itself is already accepted as a redirect target and is
**opened** as the redirection runs ([Redirection](redirection.md#redirection)), pinned by
`safe/fdshell/tests/fdpath.rs`. The caveat on it, in full — this section owns the
statement, #638's [starship prose](starship.md#starship-integration) summarises it: the guidance this project follows is to
*pass the descriptor directly, or use an API designed to consume descriptors*, and that
*if a tool requires a pathname, the security boundary has changed*. The fallback names
the pinned directory only at the moment of the hand-off; every lookup the decorator
makes afterwards re-resolves it, so the window is open again (task #70).
`/proc/self/fd/N` is a **magic link**, which is the concrete proof that the caveat is
not rhetoric: a decorator resolving with `RESOLVE_NO_MAGICLINKS` cannot consume the
fallback at all.

Once it has the descriptor, a decorator works **relative to the fd**: `fchdir(fd)`,
`openat2(dirfd, name, RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS)`, `getdents64`,
`fstat`/`statx`, `readlinkat`, and `..` walked as relative opens — openat2(2) answers
`EAGAIN` on a racing `..` and `EXDEV` on an escape. It **never re-resolves a path
string taken from `/proc/self/fd/N`**. What fdshell puts in front of a script decorator
today is the builtins `openat2 --resolve`, `statx`, `ls`, `readlink`, `fdexplain` and
`import_fd`; `fchdir` and `getdents64` are `unsafe/sys` wrappers, used by `cd` and `ls`.

Under `shopt -s strict` the contract is expressible, because the mode wants a dirfd
plus relative names and three of the four forms supply exactly that: the argv and env
forms carry a **number** and the socket form an **fd**. Only the fallback carries an
absolute path, and strict bans absolute paths in the positions it polices — redirect
targets, program words, `hash` pins, `PATH` entries ([Strict mode](strict-mode.md#strict-mode)) — on
the **expanded** word, so a fallback path that only the expansion makes absolute is
refused as well
([Word splitting and pathname expansion](language.md#word-splitting-and-pathname-expansion));
an argument word is not policed, and neither is `cd`'s operand. Decided here, for #672
to pin: the ban stands, with no exception for the magic path, so a strict-mode script
uses the fallback in the argument slot of the program that consumes it, which is where
it is needed anyway, and a script that must put it in a policed position turns the mode
off around that one call (`shopt -u strict`).

The display path for `\w` and `\W` — and for starship's `directory` module — is the
fd's **provenance**, never a filesystem lookup: `cd.rs` stores `Origin::File(path)`,
`fdexplain %CWD` prints it, and #61 extends provenance to env vars.
[Prompt-time expansion](interactive.md#prompt-time-expansion) already pins the escapes answering the
recorded provenance and drawing their own text when it names no path
(LESSONS: "The prompt's directory display is provenance"). The origins that name no
path, and what the prompt draws for each: the startup `open(".")` of `.`
(`Origin::Shell`, `state/setters.rs::insert_cwd`) — the escape text; `cd %dir` from a
captured fd (`Origin::Captured`, which names the tag the fd arrived under) — the escape
text; and env-var provenance (`EnvVar(name)`), which answers a value today only for
`HOME` and the escape text for every other name, until #61 lands.

**The decisions**, recorded here because the epic left them open. For a decorator written
as an fdshell script the canonical form is the **argv word**: it works today and needs no
protocol. For a third-party decorator it is the **env form** `FDSHELL_DIRFD` — starship
reads `STARSHIP_*` names and is path-based end to end, so the name is the surface it can
consume — with the path fallback kept as its compatibility path and the caveat attached.
For a resident daemon it is the **socket form**, the only one without a fork per prompt,
whose costs are the measured ones in [Prompt-time expansion](interactive.md#prompt-time-expansion); its
protocol is version 2 of the [protocol](protocol.md) for the capture
direction; a push *to* a decorator is not settled there. The reference decorator (#671) demos the
**argv** form, delivered as a repo script in fdshell syntax — the starship init script of
#635 is the precedent — because it must demonstrate the contract through public surface
only. A third-party decorator (starship's `--dirfd=N`, epic #201 / task #637) is expected
to consume the **env** form; the upstream-facing proposal itself belongs to #201 and the
starship-facing [prose](starship.md#starship-integration) to #638, so both take the caveat above as given and link here.

Referenced, not settled here: #53, #33, #60, #58, #61, #70, #201. This task
adds no tests: the facts it states are pinned by #672, and the ones already true are
pinned by `safe/fdshell/tests/fdpath.rs`, `tests/strict.rs`, `tests/repl.rs` and
`src/repl/prompt/value/cwd/tests.rs` for `\w`/`\W`.

## Receiving file descriptors from a subprocess

fdshell creates an anonymous UNIX socket for each child, passed through the
`FDSHELL_SOCKET` environment variable. A child that knows the protocol can
send its own descriptors over that socket with `SCM_RIGHTS`, each with a tag
string; fdshell matches the tag against the capture word and stores the
descriptor. Received descriptors not assigned to a variable are closed
immediately. The wire format, tag registry, error reporting and versioning
(`FDSHELL_PROTOCOL`) are specified in the [protocol](protocol.md).

```shell
# creates anonymous pipe file descriptors
builtin pipe %rd>%server %wr>%client
# sends request to the pipe
echo "request" >%client
unset %client # closes the client fd
# receives request from the pipe
REQUEST=$(cat <%server) # REQUEST="request"
```

Any program can hand a descriptor back without speaking the protocol itself:
the `fdsend` helper takes a tag and fd numbers and sends each one over
`FDSHELL_SOCKET`, unmodified. `%var` expands to a number the child owns, so
the helper sees only numbers:

```shell
builtin memfd %>%m; echo hello >%m; builtin lseek %m 0
fdsend m %m %m>%got
cat <%got # hello
```
