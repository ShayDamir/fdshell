# `fdshell` Style Guide


## 1 Formatting guide

1.1 All code must conform to `cargo fmt`.
1.2 There must be exactly one empty line between logical entities like fn, type declarations, enum blocks etc.
1.3 Code should be split into logically consistent readable blocks delimited by empty lines as paragraphs. Long walls of code are forbidden.

## 2 Code complexity control

2.1 Code must be readable and should not contain complex conditions/decisions packed into one line.
2.2 Each source file except tests must not contain more than 90 lines of code (counted by `tokei`).
2.3 Files in the 80-90 lines-of-code band are tracked by `tools/complexity.py` as the standing complexity **Chore**'s work list; they are not flagged as follow-up work on an unrelated task.
2.4 If code requires more than 4 levels of logical depth (not counting impl block), it must be flagged for future refactoring.
2.5 Recurring refactoring work (the 80-90 band, dense-code cleanups) is organized as a `Chore` task in the yask fdshell project, not recorded as a per-task follow-up flag. A Chore's `Done` re-spawns the next occurrence (see AGENTS.md Chore workflow).
2.6 Refactoring includes extracting complex logic into helper functions, extracting types/functions/impl blocks into separate files.
2.7 `tokei` metric is authoritative, `wc -l` includes comments, empty lines etc etc.
2.8 Unit tests must live in a separate file in a directory named after the module file (`foo.rs` → `foo/tests.rs`), declared at the end of the source file as `#[cfg(test)] mod tests;`. Inline `#[cfg(test)] mod tests { ... }` blocks are forbidden — they bloat the source file and defeat the §2.2 line limit.
2.9 Module `foo::bar` is always located at `src/foo/bar.rs` (sibling file layout); `src/foo/bar/mod.rs` is forbidden. Submodules and the test file (§2.8) of such a module live in the directory next to the module file, e.g. `src/foo/bar/baz.rs` and `src/foo/bar/tests.rs`. Crate roots remain `src/lib.rs` (library) / `src/main.rs` (binary).

## 3 Use directives

3.1 All external types are imported via `use` at the start of the source file. In case of name clash, use `as` to rename types.
3.2 If external type or function was not imported via `use`, it is not allowed to be used.
3.3 Each `use` directive must fit one line after `cargo fmt` is run.
3.4 Group `use` directives for the same module using {}, for example use crate::module::{Type1, Type2, Type3}. If the line is too long and `cargo fmt` splits it, split it manually into two or more lines.
3.5 `use` directives for different modules must be on different lines. Do not `use crate::{mod1::Type1, mod2::Type2}` - use separate lines for `mod1` and `mod2`.

## 4 Error handling
4.1 Error handling is done by using custom enum types. Fallible functions use `Report` from `error_stack` to wrap those custom enums.
4.2 Plain enum variants are preferred instead of variants with associated data. Possible exceptions - flag/argument name for InvalidFlag/InvalidArgument.
4.3 Encapsulating one error type into another is strictly forbidden.
4.4 Using `.map_err()` and dropping error types without propagating or handling is strictly forbidden. Enforced by the `clippy::map_err_ignore` deny lint; the only sanctioned exceptions are `core::fmt::Write` impls whose trait signature forces `fmt::Error`, and those carry an `#[allow(clippy::map_err_ignore)]` with a rationale comment. Related deny guards: `clippy::result_unit_err` (a `()` error carries no fixable information) and `clippy::unused_io_amount` (partial read/write byte counts must not be ignored).
4.5 Conversion of one error type to another is done via `ResultExt` trait from `error_stack` and using `Report::change_context()`.
4.6 For custom enum types, derive `Debug` and `displaydoc::Display`, then `impl core::error::Error for Error {}`.
4.7 Error variant description must be precise and actionable by user.
4.8 If possible, attach `Suggestion` via `Report::attach_opaque` to provide user with more guidance on how to fix the error. Suggestion will be printed via debug hook when the error is printed.
4.9 `unwrap`, `expect` or `indexing` and other forms of panics are completely forbidden in the production code, but preferred in tests.
4.10 If something should never happen - map it to `Never` variant, and handle as usual. No `unreachable!`.
4.11 Specifically, since indexing is not allowed, use `slice.get(i).ok_or(Error::Never)?` instead of `slice[i]`.
4.12 Prefer `Option` over `Result` if the `None` variant is not a sign of error that user can fix. Prefer `Result` over `Option` if function failure requires different actions from user to fix them. Overall, prefer `Result` over `Option` since `Result` is easier to extend in the future.
4.13 Rustdoc comments for error variants will be rendered as Display implementation, look at existing Error types as examples.
4.14 `bail!` from `error_stack` should be used to return errors instead of `return Err(Report::new(Error))`, unless you need to chain `.change_context()` or `.attach_opaque()`.
4.15 `ensure!` from `error_stack` should be used to provide conditional errors if condition is a simple, positive predicate. For complex and negated conditions use `if` + `bail!()`.
4.16 Never chain multiple `.change_context()` calls in one expression — at most one per expression. The end consumer of every error is the user, who must read the chain of frames to understand (1) when and why the error happened and (2) how it can be fixed — by modifying the script (e.g. a typo) or the environment (e.g. file permissions). A context no longer properly produced by current code is vestigial: it adds nothing to (1) or (2), so delete the variant and flatten the error instead of chaining through a dead frame.
4.17 A produced `Never` variant may only be `.change_context()`-ed to another `Never` variant — an invariant violation must never be relabeled as a domain error the user can fix. By 4.16, a `Never` produced and re-contexted within one expression adds no information: `get(..).ok_or(Error1::Never).change_context(Error2::Never)` collapses to `get(..).ok_or(Error2::Never)`.

## 5 File descriptor types

The rules below own the fd *types* the prompt-decorator hand-off runs under; the hand-off itself — its forms, the decorator's bounds, strict mode and the display path — is [README's fd hand-off contract for prompt decorators](docs/manual/file-descriptors.md#the-fd-hand-off-contract-for-prompt-decorators), which points back here for the types. Neither file paraphrases the other, so they cannot drift.

5.1 Raw file descriptors (`i32`) are only allowed in `unsafe/sys` crate. All other crates should use specific Fd types.
5.2 `LocalFd` is an owned (`close` on `Drop`) file descriptor with `CLOEXEC` flag set on.
5.3 All file descriptors that fdshell produces (except exporting to ExportFd) must be of type `LocalFd`.
5.4 `ImportedFd` is always open file descriptor without `CLOEXEC`, which was passed by the parent process. Examples of `ImportedFd` are file descriptors `0`, `1` and `2`. Those are usually passed to all forked subprocesses. The const statics for `0`/`1`/`2` cannot verify the bit at construction; `sys::stdio::init()` clears `FD_CLOEXEC` on them at startup, before any use.
5.5 New `ImportedFd` is not produced as a result of a syscall — it is passed via arguments, environment variables or scripts. The only source of `ImportedFd` outside of `0`, `1` and `2` is a string, which is parsed to a number.
5.6 `ExportedFd` is always open file descriptor without `CLOEXEC` that `fdshell` passes to subprocesses. It is produced from `LocalFd` after `fork`, but before `exec` or builtin call. It can be rendered to string via `fmt::Display`. It is not considered a leak, the ownership is transferred to the subprocess.
5.7 `ImportedFd` can only be converted to `LocalFd`, and `LocalFd` can only be converted to `ExportedFd`.
5.8 I/O operations are only possible on `LocalFd` and `ImportedFd`.
5.9 Only `LocalFd` can be closed by dropping it.
5.10 Some syscalls in *at family (`openat`, `execveat`) require a special file descriptor type `AtFd`, which is a borrowed view into `LocalFd`.
5.11 The `ExportedFd` a child owns is created by the `dup`/`dup2` of 5.6 — `LocalFd::export()` and `LocalFd::export_to()` in `unsafe/sys/src/localfd.rs` — inside the fork window, and the number the child reads, in an argv word or an environment name, is that dup's number and never the shell's. Nothing created in the shell process itself qualifies: the shell's fd-variable descriptor is `CLOEXEC` (5.2) and never crosses an `exec()`, so a process that is not forked hands over no descriptor — `exec`/`become` are exactly that case (`safe/fdshell/src/replacer/external.rs` passes no socket fd), README ["Passing file descriptors to a subprocess"](docs/manual/file-descriptors.md#passing-file-descriptors-to-a-subprocess) owns the no-fork case, and LESSONS: "An export dup is only ever created in a forked child (task #503)" owns the code side (`safe/fdshell/src/substitute/percent.rs`).
5.12 The hand-off is the one case where stripping `CLOEXEC` is the point rather than the exception: what is handed over has to survive the child's `exec()`, and the plain `dup`/`dup2` of 5.6 does not carry the bit. The existing proof is `safe/fdshell/src/exec.rs`, which dups the shellfd socket in the forked child, and `safe/fdshell/src/exec/environ.rs`, which renders the number that dup names — `FDSHELL_SOCKET` today, and the contract's env name when #670 lands, under this same rule. Received descriptors keep the bit: `MSG_CMSG_CLOEXEC` in `unsafe/sys/src/net/recvmsg.rs` and `unsafe/sys/src/shellfd/recv_fd.rs` is what lets them enter `LocalFd` (`unsafe/sys/src/net/cmsg.rs`), and LESSONS: "A received `SCM_RIGHTS` fd is always `CLOEXEC`".
5.13 Ownership transfers to the child (5.6): it owns the descriptor it receives and may close it, while the shell's own fd variable and its `CLOEXEC` descriptor stay untouched because the dup is a separate fd-table entry. The shell never assumes the child kept the fd open for the shell's lifetime. A decorator that *is* fdshell takes the handed number as its own: it parses it into `ImportedFd` (5.5) and takes ownership by converting it to `LocalFd` (`ImportedFd::try_into_local()` in `unsafe/sys/src/importedfd.rs`, reached from `import_fd` in `safe/fdshell/src/child/fdpass.rs`).
5.14 No raw fd number outside `unsafe/sys` (5.1): a decorator that is a script reaches the handed-off fd through the shell's own builtins — `statx`, `ls` (`getdents64`), `readlink` and `fdexplain` in `safe/fdshell/src/child/` — or through the socket, and only a decorator that is itself fdshell touches the number, and then only through the `sys` fd types (5.5).
5.15 Everything done with a handed-off fd is `*at` work relative to it: the fd enters the syscall as `AtFd` (5.10), the name argument is relative and short (6.3, exported per 6.6 at the syscall edge), and an omitted/`AT_FDCWD` dirfd plus absolute names are banned under `shopt -s strict` (`safe/builtins/src/strict.rs`). The contract's own rules — `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`, parsed by `safe/builtins/src/resolve.rs`, and `..` walked as a relative open — are the rules the `*at` builtins already follow; README states them and #672 pins them.

## 6 String types

6.1 Similar to file descriptors, there are three types of strings - imported, local and exported.
6.2 Imported strings are coming from external sources, such as program arguments, environment variables and read from files. They can be `*const c_char` or `&CStr` (from `libc` calls) or `Vec<u8>`. Imported strings should be converted to local ones as soon as feasible, and all parsing should be done on local strings.
6.3 The type for local strings is `ShortCStr`. It has very cheap `clone()` and subslicing via `get()`, and it does not contain `nul` bytes inside. This is the only type that can be stored in internal structures. To produce literals of such type, use ShortCStr::from(c"literal"), or, if the `ShortCStr` type can be inferred, c"literal".into().
6.4 `ShortCStr` is the primary type that allows operations similar to `&str`. If some operation is needed, but is missing for `ShortCStr`, it must be added, covered by tests and used instead of calling `ShortCStr::as_bytes()` and operating on `&[u8]`.
6.5 `ShortCStr` supports mutations: `push_byte(byte)` and `push_checked(&[u8])` check for NUL bytes and can fail; `push<T: NoNul>(&T)` is infallible because types implementing the `NoNul` trait (e.g. `&ShortCStr`, `&CStr`, `CString`) are guaranteed NUL-free by type invariant. `concat(&[&ShortCStr])` is also infallible.
6.6 `ExportedCStr` is an owned, nul-terminated string, similar to `CString` and can be cheaply constructed from `ShortCStr::export(&self)`, `&ShortCStr`, or via `From<ShortCStr>`. It provides `ExportedCStr::as_ref(&self) -> &CStr`, and is used to pass strings to the kernel.
6.7 Conversion to utf-8 and back should never be done on imported strings. This conversion is lossy and can lead to denial-of-service or security vulnerabilities due to corrupted data.
6.8 Build local strings in place: start from `ShortCStr::new()` and use `push_checked`, `push`, `push_byte`, or `sys::write!`/`sys::format!`. Never allocate a temporary `Vec<u8>` or `String` solely to pass to `from_vec` (`slice.to_vec()`, `format!(...).into_bytes()`, `Vec::new()`/`extend` then `from_vec`); for a value ≤ `INLINE_MAX` the `Vec` is copied inline and dropped, so the allocation is wasted.
6.9 Borrowed bytes, no round-trip: a borrowed `&[u8]` becomes a `ShortCStr` via `from_slice`; a non-static `&CStr` via `from_cstr` (infallible, `NoNul`); a `NoNul` value appended to an existing one via `push` (§6.5). Never round-trip through `Vec`/`to_vec()`. `push_checked` appends to an existing value; `from_slice` constructs a fresh one.
6.10 One buffer, many views: when one owned buffer yields several local strings (lines, fields, `NAME\0VALUE` socket frames), wrap it once in `Arc<Vec<u8>>` and take views with `from_arc_range` (or `from_vec_range` for a buffer just wrapped), or use `get` on an existing `ShortCStr`; do not copy each slice into its own `ShortCStr`.
6.11 Do not build then rebuild: transform bytes before constructing the final `ShortCStr`, or derive views with `get`, `strip_prefix`/`strip_suffix`, `split_once`, or build once with `concat`. Never create an intermediate `ShortCStr`/`Vec`/`String` solely for a strip/fold/concat pass and then replace it.
6.12 `from_vec` stays legitimate for already-owned buffers (I/O, parser output) moved in by value; above `INLINE_MAX` the `Vec` becomes the `Arc` backing. Clone an existing `ShortCStr` (§6.3), never rebuild it via `from_vec`.

## 7 Safe Rust

7.1 Unsafe code is only allowed in `unsafe/sys` crate. Every other crate is `forbid(unsafe_code)` for both production code and tests.
7.2 Every unsafe block needs // SAFETY: comment, stating why the unsafe block is safe to use.
7.3 Every unsafe function needs `# Safety` rustdoc section that explains which invariants must be upheld by the caller.
7.4 Owned types with `unsafe` constructors must provide  `verify(&self)` methods that can check the invariants during runtime.

## 8 Commits

8.1 Commit messages follow Conventional Commits v1.0.0 (https://www.conventionalcommits.org/en/v1.0.0/): `<type>(<scope>)!?: <description>`. The scope is optional and the `!` marks a breaking change.
8.2 The type is one of the closed set `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`. `revert` is `revert: <reverted subject>`.
8.3 The scope, when present, is lower-case and one token naming the crate or module the change touches (e.g. `substitute`, `parse`, `sys`, `gamma`, `nix`). Omit it when the change is diffuse (e.g. `docs: …`). There is no scope registry.
8.4 A breaking change is marked with `!` before the colon and may carry a `BREAKING CHANGE: <description>` footer. Reserve it for user-visible breakage (shell behavior, flags, builtins); internal refactors are not breaking.
8.5 The body is optional and separated from the subject by a blank line; it carries the *why* the subject cannot. Footers are `Token: value` or `Token #value`, separated from the body by a blank line. Task references go in a `Refs: #<n>` footer, never embedded in the subject.
8.6 One logical change per commit; join the few clauses of one topic with `;`. The description is present imperative, lower-case initial letter (proper nouns and file names excepted), and has no trailing period.
