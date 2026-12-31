# Implementation

The fdshell binary is a dynamically linked Linux x86_64 binary with no
dependencies beyond the kernel APIs it calls directly via syscalls. Currently
only Linux x86_64 is supported.

The project is a workspace with three crates:

* `safe/fdshell` — main shell logic, spawning and receiving file descriptors
* `safe/builtins` — builtin commands (no_std, `forbid(unsafe)`)
* `unsafe/sys` — syscall wrappers (no_std, unsafe allowed)

The safe crates cannot call libc directly; all raw file descriptors live in
`unsafe/sys`, behind `LocalFd`/`ImportedFd`/`ExportedFd` types that encode
ownership and close-on-exec rules.

# Compatibility

fdshell implements the POSIX shell language and the POSIX utilities it
provides; see [POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md) for the few
deliberate, permanent deviations.
