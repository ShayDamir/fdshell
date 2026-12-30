#![allow(clippy::unwrap_used)]
// mutants: --test-lib
use super::*;
use crate::redirect::{RedirectDirection, RedirectSource};
use crate::state::read_pending::Identity;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use testutil::{Scratch, scratch};

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// A pid + counter scratch dir named after `tag` (the old
/// `fdshell_scope_<tag>_<pid>` files live inside it now); returns the path of
/// a file in it plus the guard — bind both (`let (a, _sa) = …`).
fn temp_path(tag: &str) -> (String, Scratch) {
    let guard = scratch(&format!("scope-{tag}"));
    (guard.join("f").to_str().unwrap().to_string(), guard)
}

fn cstr(s: &String) -> sys::ShortCStr {
    sys::ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

/// What fd `n` points at: `/proc/self/fd/N` is a symlink to the open file.
fn link(n: i32) -> std::path::PathBuf {
    std::fs::read_link(format!("/proc/self/fd/{n}")).unwrap()
}

fn write_fd(n: i32, bytes: &[u8]) {
    ImportedFd::from_number(n)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}

/// Open `path` and move it onto the shell fd `target` (`dup2` clears `CLOEXEC`,
/// so `target` is a plain shell fd like `exec 9> file` leaves it).
fn open_at(path: &String, target: i32) {
    let name = sys::ExportedCStr::from(cstr(path));
    let fd = sys::openat2::open(
        &name,
        sys::fcntl::O_RDWR + sys::fcntl::O_CREAT + sys::fcntl::O_TRUNC,
    )
    .unwrap();
    fd.export_to(target).unwrap();
}

/// Read the redirect target and remove it.
fn body(path: &String) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let _ = std::fs::remove_file(path);
    text
}

#[test]
fn open_applies_the_redirection_and_restore_restores_stdout() {
    // Two successive file targets, one per scope: the second scope saves the fd
    // the first restore put back, so the save/restore cycle is repeatable.
    let (a, _sa) = temp_path("stdout_a");
    let (b, _sb) = temp_path("stdout_b");
    let before = link(1);
    let cell = cell();
    let scope = Scope::open(&[RedirectDef::write_path(1, cstr(&a))], &cell).unwrap();
    write_fd(1, b"x");
    assert_eq!(
        link(1),
        std::path::Path::new(&a),
        "the redirect is applied to fd 1"
    );
    scope.restore().unwrap();
    assert_eq!(
        link(1),
        before,
        "fd 1 is back on the shell's original target"
    );
    let scope = Scope::open(&[RedirectDef::write_path(1, cstr(&b))], &cell).unwrap();
    write_fd(1, b"y");
    assert_eq!(
        link(1),
        std::path::Path::new(&b),
        "the second target is applied"
    );
    scope.restore().unwrap();
    assert_eq!(link(1), before, "and the second restore puts fd 1 back");
    assert_eq!(body(&a), "x");
    assert_eq!(body(&b), "y");
}

#[test]
fn restore_of_a_closed_fd_leaves_it_closed() {
    // A number the test binary owns and frees, so the target is closed at restore.
    let opened = sys::openat2::open(c"/dev/null", sys::fcntl::O_RDONLY).unwrap();
    let fd = opened.as_raw();
    assert!(sys::dup::dup_cloexec(fd).is_ok(), "the target is open");
    drop(opened);
    // `None` = the target was closed when the scope opened, so the restore closes
    // it best-effort: an already-closed fd is not an actionable error (§4.12).
    let cell = cell();
    let scope = Scope {
        saved: vec![(fd, None, None)],
        cell: &cell,
    };
    scope.restore().unwrap();
    assert!(
        sys::dup::dup_cloexec(fd).is_err(),
        "the target stays closed"
    );
}

#[test]
fn restore_of_an_open_fd_reopens_the_original() {
    let (a, _sa) = temp_path("orig_a");
    let (b, _sb) = temp_path("orig_b");
    open_at(&a, 9);
    assert_eq!(link(9), std::path::Path::new(&a));
    let cell = cell();
    let scope = Scope::open(&[RedirectDef::write_path(9, cstr(&b))], &cell).unwrap();
    assert_eq!(
        link(9),
        std::path::Path::new(&b),
        "the redirect replaces fd 9"
    );
    scope.restore().unwrap();
    assert_eq!(
        link(9),
        std::path::Path::new(&a),
        "fd 9 is back on the file it saved"
    );
}

#[test]
fn last_wins_within_one_scope() {
    let (a, _sa) = temp_path("lw_a");
    let (b, _sb) = temp_path("lw_b");
    let before = link(1);
    let cell = cell();
    // Two write targets to fd 1 in source order: the list is sorted by fd and
    // stable within one fd, so `b` is applied last and its write wins.
    let scope = Scope::open(
        &[
            RedirectDef::write_path(1, cstr(&a)),
            RedirectDef::write_path(1, cstr(&b)),
        ],
        &cell,
    )
    .unwrap();
    write_fd(1, b"x");
    assert_eq!(
        link(1),
        std::path::Path::new(&b),
        "the last redirection to fd 1 wins"
    );
    // Reverse restore undoes the winner first, so fd 1 comes back on the shell's
    // original target; a forward restore would stop on the loser `a`.
    scope.restore().unwrap();
    assert_eq!(
        link(1),
        before,
        "fd 1 is restored past the loser, not on it"
    );
    assert_eq!(body(&b), "x", "the winner keeps the write");
    assert_eq!(
        body(&a),
        "",
        "the loser was opened and truncated, and got nothing"
    );
}

#[test]
fn reverse_restore_leaves_the_shell_fd_on_its_original_target() {
    // The discriminating pin for the reverse apply order. fd 1 is the shell's
    // stdout, so the post-restore write is observable by absence: a forward
    // restore ends on the loser `a`, so this write lands in `a` and the
    // `a`-is-empty assertion fails.
    let (a, _sa) = temp_path("rev_a");
    let (b, _sb) = temp_path("rev_b");
    let before = link(1);
    let cell = cell();
    let scope = Scope::open(
        &[
            RedirectDef::write_path(1, cstr(&a)),
            RedirectDef::write_path(1, cstr(&b)),
        ],
        &cell,
    )
    .unwrap();
    write_fd(1, b"x");
    scope.restore().unwrap();
    write_fd(1, b"after");
    assert_eq!(
        link(1),
        before,
        "fd 1 is back on the shell's original target"
    );
    assert_eq!(
        body(&a),
        "",
        "the post-restore write did not land on the loser `a`"
    );
    assert_eq!(body(&b), "x");
}

#[test]
fn post_restore_write_lands_on_the_restored_target() {
    // The same rule with a file as the shell's original target, so the
    // post-restore write is observable in its body. The save copies `orig`'s
    // file description (offset included), so the restore resumes it where the
    // shell left off, and `after` appends to `orig`.
    let (orig, _so) = temp_path("rw_orig");
    let (a, _sa) = temp_path("rw_a");
    let (b, _sb) = temp_path("rw_b");
    open_at(&orig, 9);
    write_fd(9, b"orig\n");
    let cell = cell();
    let scope = Scope::open(
        &[
            RedirectDef::write_path(9, cstr(&a)),
            RedirectDef::write_path(9, cstr(&b)),
        ],
        &cell,
    )
    .unwrap();
    write_fd(9, b"body");
    assert_eq!(
        link(9),
        std::path::Path::new(&b),
        "the last redirection wins"
    );
    scope.restore().unwrap();
    assert_eq!(
        link(9),
        std::path::Path::new(&orig),
        "fd 9 is back on `orig`"
    );
    write_fd(9, b"after");
    assert_eq!(
        body(&orig),
        "orig\nafter",
        "the post-restore write lands on the restored target"
    );
    assert_eq!(body(&a), "");
    assert_eq!(body(&b), "body");
}

/// The `&>` family in the in-shell scope (`exec &> f`, a function body, an
/// in-process builtin): the single open is shared by fd 1 and fd 2, so fd 2's
/// write appends after fd 1's — bash's `hi\ne\n`, where the two-open form wrote
/// `e\n\n` (fd 2's open landed at offset 0; task #251). Both shell fds come
/// back on restore.
#[test]
fn combined_def_shares_one_description_between_fd1_and_fd2() {
    let (a, _sa) = temp_path("combined_share");
    let out_before = link(1);
    let err_before = link(2);
    let cell = cell();
    let scope = Scope::open(
        &[RedirectDef::combined(
            RedirectDirection::Write,
            RedirectSource::path(cstr(&a), Vec::new()),
        )],
        &cell,
    )
    .unwrap();
    write_fd(1, b"hi\n");
    write_fd(2, b"e\n");
    scope.restore().unwrap();
    assert_eq!(link(1), out_before, "fd 1 is back on the shell's stdout");
    assert_eq!(link(2), err_before, "fd 2 is back on the shell's stderr");
    assert_eq!(
        body(&a),
        "hi\ne\n",
        "one description: fd 2's write follows fd 1's, not offset 0"
    );
}

/// The `max_target` fold is observable with fd 2 closed: the combined def's
/// fd-2 target must raise the minimum, or the def's own pre-open lands on fd 2
/// and its `Drop` closes the target the def just installed (LESSONS "redirect
/// source fds must be allocated above the command's highest target"). With the
/// `extra_to` half removed the fd-2 write fails with `EBADF`.
#[test]
fn combined_def_target_folds_into_the_source_minimum() {
    let _ = sys::dup::close(2);
    let (a, _sa) = temp_path("combined_min_fd");
    let out_before = link(1);
    let cell = cell();
    let scope = Scope::open(
        &[RedirectDef::combined(
            RedirectDirection::Write,
            RedirectSource::path(cstr(&a), Vec::new()),
        )],
        &cell,
    )
    .unwrap();
    write_fd(1, b"hi\n");
    write_fd(2, b"e\n");
    scope.restore().unwrap();
    assert_eq!(link(1), out_before, "fd 1 is restored");
    // Give the harness a stderr again so a failure below is reportable.
    open_at(&"/dev/null".to_string(), 2);
    assert_eq!(body(&a), "hi\ne\n");
}

#[test]
fn open_failure_is_a_redirect_error() {
    let cell = cell();
    let report = Scope::open(&[RedirectDef::write_path(1, c"/nope/x")], &cell)
        .err()
        .unwrap();
    assert!(matches!(report.current_context(), CmdError::Redirect));
}

#[test]
fn resolve_failure_is_a_redirect_error() {
    // A `%var` source that is not in the fd table: `f &> %log` / `cd /tmp &>
    // %log` with `%log` unset. The failure must surface as a redirect error,
    // not as the raw `VarNotFound` frame.
    let cell = cell();
    let report = Scope::open(&[RedirectDef::var(1, c"unset")], &cell)
        .err()
        .unwrap();
    assert!(matches!(report.current_context(), CmdError::Redirect));
}

#[test]
fn restore_of_a_lost_saved_copy_is_a_redirect_error() {
    // The restore's `dup2` needs its source: once the saved copy is gone the
    // export fails, and the failure surfaces as a redirect error. The script that
    // reaches this arm closes the copy **above** the floor —
    // `tests/redirect_scope.rs::body_that_closes_the_saved_copy_above_the_floor_fails_the_restore`
    // and its measured twin `run/parent/tests.rs::body_that_closes_the_saved_copy_fails_the_command`
    // — because a close of a fd the script never had is silent, so a plain
    // `exec 6>&-` never gets here. This unit pin is the deterministic version,
    // independent of where the copy lands.
    let (a, _sa) = temp_path("lost_copy_a");
    let cell = cell();
    let scope = Scope::open(&[RedirectDef::write_path(1, cstr(&a))], &cell).unwrap();
    let copy = scope.saved.first().unwrap().1.as_ref().unwrap().as_raw();
    sys::dup::close(copy).unwrap();
    let report = scope.restore().err().unwrap();
    assert!(matches!(report.current_context(), CmdError::Redirect));
    assert_eq!(body(&a), "");
}

#[test]
fn saved_copy_survives_a_later_dup2() {
    // Closing fd 2 leaves a hole below `min_fd`. A plain `dup_cloexec` save would
    // land the copy of fd 1 in that hole, and the `2>&1` `dup2` — which closes fd
    // 2 — would clobber it, so the restore would put the wrong fd back on stdout.
    // Saving above every target keeps it safe; with the floor the *binding*
    // minimum here is the floor (`MIN_SHELL_FD`), so the fold above the floor is
    // pinned by `saved_copy_above_the_floor_survives_a_lower_target_dup2`.
    let _ = sys::dup::close(2);
    let (a, _sa) = temp_path("dup_a");
    let before = link(1);
    let cell = cell();
    let scope = Scope::open(
        &[RedirectDef::write_path(1, cstr(&a)), RedirectDef::dup(2, 1)],
        &cell,
    )
    .unwrap();
    write_fd(1, b"x");
    // Both fds are on `a`: the write redirect wins fd 1, and `2>&1` copies the
    // fd 1 that the earlier redirection of the same command installed — the
    // state bash's one-by-one apply leaves, not the pre-scope stdout (LESSONS:
    // "A redirect source resolves against the fd state the earlier redirections
    // left"; task #337 closed it).
    assert_eq!(link(1), std::path::Path::new(&a));
    assert_eq!(link(2), std::path::Path::new(&a));
    scope.restore().unwrap();
    // fd 1 is back to the pre-scope stdout. fd 2 was closed when the scope
    // opened, so its save is `None` and the restore leaves it closed.
    assert_eq!(link(1), before);
    assert!(sys::dup::dup_cloexec(2).is_err());
    // Give the harness a stderr again so a failure below is reportable.
    open_at(&"/dev/null".to_string(), 2);
    assert_eq!(body(&a), "x");
}

/// A fresh `/dev/null` for the fd-table pins below (kept alive by the caller).
fn open_dev_null() -> LocalFd {
    sys::openat2::open(c"/dev/null", sys::fcntl::O_RDONLY).unwrap()
}

/// The floor pin: this command's only target is fd 1, so the anti-clobber minimum
/// is `2` and the copy sits at `MIN_SHELL_FD` **only** because of the floor — out
/// of the range a script can name, which is what makes the parent-level `restore`
/// failure unconstructible from a script. Deleting the floor lands the copy on the
/// lowest free fd (a slot below the floor) and fails this pin;
/// `saved_copy_above_the_floor_survives_a_lower_target_dup2` keeps the fold
/// observable above the floor.
#[test]
fn saved_copy_lands_above_the_shell_fd_floor() {
    let (a, _sa) = temp_path("floor_copy");
    let cell = cell();
    let scope = Scope::open(&[RedirectDef::write_path(1, cstr(&a))], &cell).unwrap();
    let copy = scope.saved.first().unwrap().1.as_ref().unwrap().as_raw();
    assert!(
        copy >= MIN_SHELL_FD,
        "the saved copy sits at fd {copy}, inside the range a script can name"
    );
    scope.restore().unwrap();
    assert_eq!(body(&a), "");
}

/// The LESSONS rule "A command's fds must be saved above every redirect target of
/// that command", pinned **above** the floor: the test fills the fd table below the
/// floor with its own opens, so the hole the second def's `dup2` closes is the lowest
/// free fd and the binding minimum is `max_target + 1` — the write target's fd plus
/// one — not the floor. A save that used the lowest free fd — the plain
/// `dup_cloexec`, or the floor alone — lands the copy in that hole, the `dup2` closes
/// it, and the restore puts the file back on `target` instead of `/dev/null`.
#[test]
fn saved_copy_above_the_floor_survives_a_lower_target_dup2() {
    let mut fill: Vec<LocalFd> = Vec::new();
    while fill.last().map(|f| f.as_raw()).unwrap_or(0) < MIN_SHELL_FD - 1 {
        fill.push(open_dev_null());
    }
    let probe = open_dev_null();
    let hole = probe.as_raw();
    let target_fd = hole + 1;
    // The second def's target is a hole when the scope opens, so its save is
    // `None` and its `dup2` closes whatever the *first* def's save landed on.
    drop(probe);
    // The save only copies shell fds, so the target is a plain (non-`CLOEXEC`) fd
    // like `exec 9> file` leaves, one number above the hole so `max_target + 1` is
    // the binding minimum.
    open_at(&"/dev/null".to_string(), target_fd);
    let (a, _sa) = temp_path("fold_above_floor");
    let before = link(target_fd);
    assert_eq!(
        before,
        std::path::Path::new("/dev/null"),
        "the fd table is as built"
    );
    let cell = cell();
    let scope = Scope::open(
        &[
            RedirectDef::write_path(target_fd, cstr(&a)),
            RedirectDef::dup(hole, target_fd),
        ],
        &cell,
    )
    .unwrap();
    assert_eq!(
        link(target_fd),
        std::path::Path::new(&a),
        "the write applied"
    );
    assert_eq!(
        link(hole),
        std::path::Path::new(&a),
        "the dup copies what the write installed"
    );
    scope.restore().unwrap();
    assert_eq!(
        link(target_fd),
        before,
        "the restore put `target` back on its original /dev/null"
    );
    assert_eq!(body(&a), "", "nothing was written through the scope");
}

/// The save/restore invariant under the fd-state resolution: a scope whose
/// second redirection dups the fd its first one installed saves **both** shell
/// fds before their first export, so the restore puts both back and every
/// post-restore write reaches the shell's original descriptors, not the file.
/// Deleting the per-entry save (or restoring in apply order) sends the
/// post-restore `after`/`err` bytes into `a`.
#[test]
fn interleaved_scope_restores_both_fds_after_a_dup() {
    let (a, _sa) = temp_path("interleave");
    let out_before = link(1);
    let err_before = link(2);
    let cell = cell();
    let scope = Scope::open(
        &[RedirectDef::write_path(1, cstr(&a)), RedirectDef::dup(2, 1)],
        &cell,
    )
    .unwrap();
    write_fd(2, b"in");
    assert_eq!(
        link(2),
        std::path::Path::new(&a),
        "fd 2 is the file fd 1 got"
    );
    scope.restore().unwrap();
    write_fd(1, b"after");
    write_fd(2, b"err");
    assert_eq!(link(1), out_before, "fd 1 is back on the shell's stdout");
    assert_eq!(link(2), err_before, "fd 2 is back on the shell's stderr");
    assert_eq!(body(&a), "in", "the post-restore writes missed the file");
}

// --- `Scope::run`: the combinator the block executors and `run_group` use ----

/// `run` applies the scope for the closure, returns its value, and puts the
/// fds back on success.
#[test]
fn run_restores_the_fds_after_the_closure() {
    let (a, _sa) = temp_path("run_ok");
    let before = link(1);
    let cell = cell();
    let value = Scope::open(&[RedirectDef::write_path(1, cstr(&a))], &cell)
        .unwrap()
        .run(|| {
            write_fd(1, b"in-scope");
            assert_eq!(link(1), std::path::Path::new(&a), "fd 1 is redirected");
            Ok(7u8)
        })
        .unwrap();
    assert_eq!(value, 7, "the closure's value comes back");
    assert_eq!(link(1), before, "fd 1 is back on its original target");
    assert_eq!(body(&a), "in-scope");
}

/// The report path: the closure's report is the actionable error and survives
/// `run` with its own context, and the fds are restored best-effort (LESSONS
/// "the redirect scope restores in reverse apply order, on every exit path").
#[test]
fn run_restores_on_the_report_path_and_keeps_the_report() {
    let (a, _sa) = temp_path("run_err");
    let before = link(1);
    let cell = cell();
    let report = Scope::open(&[RedirectDef::write_path(1, cstr(&a))], &cell)
        .unwrap()
        .run(|| -> Result<(), Report<CmdError>> {
            write_fd(1, b"body");
            Err(Report::new(CmdError::NestingTooDeep))
        })
        .err()
        .unwrap();
    assert!(
        matches!(report.current_context(), CmdError::NestingTooDeep),
        "the closure's report is what `run` hands back"
    );
    assert_eq!(link(1), before, "the restore ran on the error path");
    assert_eq!(body(&a), "body");
}

/// The reverse-restore order, through `run`: the winner of two targets to fd 1
/// keeps the write, and the post-`run` write lands on the shell's original
/// stdout — a forward restore would stop on the loser `a` (deleting `.rev()`
/// in `restore` fails this pin, exactly as the `restore`-level one does).
#[test]
fn run_restores_in_reverse_apply_order() {
    let (a, _sa) = temp_path("run_rev_a");
    let (b, _sb) = temp_path("run_rev_b");
    let before = link(1);
    let cell = cell();
    Scope::open(
        &[
            RedirectDef::write_path(1, cstr(&a)),
            RedirectDef::write_path(1, cstr(&b)),
        ],
        &cell,
    )
    .unwrap()
    .run(|| {
        write_fd(1, b"x");
        Ok(())
    })
    .unwrap();
    write_fd(1, b"after");
    assert_eq!(link(1), before, "fd 1 is restored past the loser");
    assert_eq!(body(&b), "x", "the winner keeps the write");
    assert_eq!(
        body(&a),
        "",
        "the loser was opened and truncated, and got nothing"
    );
}

// --- task #783: the scope parks the read buffer of each target fd -----------

/// Store a one-byte tail under fd 1's key — what the parse layer's buffered
/// remainder looks like to the scope. The identity is the test's own, so the
/// bookkeeping pins are deterministic and pay no syscall.
fn store_tail(cell: &ForkCell<ShellState>) {
    cell.borrow_mut().unwrap().store_read_pending(
        ReadKey::Fd(c"1".into()),
        || Some(Identity { dev: 7, ino: 40 }),
        vec![b't', b'\n'],
    );
}

/// The bytes under fd 1's key, **taken** — the entry after the scope closed.
fn take_tail(cell: &ForkCell<ShellState>) -> Vec<u8> {
    cell.borrow_mut()
        .unwrap()
        .take_read_pending(&ReadKey::Fd(c"1".into()), || {
            Some(Identity { dev: 7, ino: 40 })
        })
}

/// The scope parks the target fd's read buffer: the entry is gone for the
/// command's duration — a `read` inside the scope reads its redirected source
/// instead of swallowing the buffer — and comes back at restore, when the fd
/// is the descriptor the bytes belong to again.
#[test]
fn a_scope_parks_its_target_fds_buffer_and_returns_it() {
    let (a, _sa) = temp_path("park_round_trip");
    let cell = cell();
    store_tail(&cell);

    Scope::open(&[RedirectDef::write_path(1, cstr(&a))], &cell)
        .unwrap()
        .run(|| {
            assert!(
                cell.borrow_mut().unwrap().read_pending.is_empty(),
                "the entry is parked for the command's duration"
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(
        take_tail(&cell),
        vec![b't', b'\n'],
        "the entry is back after the scope closes"
    );
}

/// A target with no buffered entry parks nothing (the common case — a command
/// with no prior `read` tail): the scope runs and restores as before, and
/// nothing appears in or vanishes from the state.
#[test]
fn a_scope_over_an_unbuffered_target_parks_nothing() {
    let (a, _sa) = temp_path("park_no_entry");
    let cell = cell();
    Scope::open(&[RedirectDef::write_path(1, cstr(&a))], &cell)
        .unwrap()
        .run(|| Ok(()))
        .unwrap();
    assert!(cell.borrow_mut().unwrap().read_pending.is_empty());
}

/// The failing-open path leaves the state untouched: the open pass aborts
/// before any def exports, so nothing is parked and the stored entry is still
/// there after the failed open.
#[test]
fn a_failed_open_leaves_the_buffer_unparked() {
    let cell = cell();
    store_tail(&cell);
    let report = Scope::open(&[RedirectDef::write_path(1, c"/nope/x")], &cell)
        .err()
        .unwrap();
    assert!(matches!(report.current_context(), CmdError::Redirect));
    assert_eq!(take_tail(&cell), vec![b't', b'\n'], "nothing was parked");
}

/// Two nested scopes on one fd return the entry exactly once: the outer parks
/// it, the inner finds nothing to park (the entry is already out) and its
/// restore unparks nothing, and the outer's restore puts it back.
#[test]
fn two_nested_scopes_on_one_fd_return_the_entry_once() {
    let (a, _sa) = temp_path("park_nested_a");
    let (b, _sb) = temp_path("park_nested_b");
    let cell = cell();
    store_tail(&cell);

    Scope::open(&[RedirectDef::write_path(1, cstr(&a))], &cell)
        .unwrap()
        .run(|| {
            Scope::open(&[RedirectDef::write_path(1, cstr(&b))], &cell)
                .unwrap()
                .run(|| {
                    assert!(
                        cell.borrow_mut().unwrap().read_pending.is_empty(),
                        "the inner scope finds the entry already parked"
                    );
                    Ok(())
                })
                .unwrap();
            assert!(
                cell.borrow_mut().unwrap().read_pending.is_empty(),
                "the inner restore unparks nothing"
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(take_tail(&cell), vec![b't', b'\n'], "returned exactly once");
}

/// The drain at `restore` reaps an exited process-substitution body and
/// accrues its CPU times (task #841): the body burns CPU in a loop, the
/// handler reads the rendered path to EOF — so the body has exited —
/// and `restore`'s drain collects it. Deleting the accrual loses the
/// times, though the body is still reaped. The bound is 100, not the
/// 500 the test shipped with: at 500 the body took ~1.1 s, and under
/// single-CPU load the reap could land past the bounded retry below,
/// failing with `utime=0 stime=0` before any reap happened (task #907);
/// at 100 the body takes ~0.1–0.3 s and still accrues tens of
/// milliseconds, far above the rusage floor.
#[test]
fn restore_reaps_a_procsub_body_and_accrues_its_times() {
    let cell = cell();
    let scope = Scope::open(&[], &cell).unwrap();
    let word =
        sys::ShortCStr::from_vec(b"<(n=0; while [ $n -lt 100 ]; do n=$((n+1)); done)".to_vec())
            .unwrap();
    let mask = alloc::vec![
        crate::mask::MaskBit::Unquoted;
        word.as_bytes().unwrap().len()
    ];
    let (path, _) =
        crate::substitute::substitute_arg(&word, &mask, &[], &mut hashbrown::HashMap::new(), &cell)
            .unwrap();
    let text = std::str::from_utf8(path.as_bytes().unwrap())
        .unwrap()
        .to_string();
    let _ = std::fs::read(&text).unwrap();
    scope.restore().unwrap();
    // Reading to EOF does not guarantee the body has exited: `restore`'s
    // drain is a single non-blocking poll, and a body still running at that
    // boundary is retained for the next one (`state/procsub.rs`). Re-open an
    // empty scope and restore again, boundedly, until the reap accrues — the
    // next-boundary shape every asynchronous reap uses
    // (`state/procsub/tests.rs`).
    for _ in 0..40 {
        let state = cell.borrow().unwrap();
        if state.child_utime + state.child_stime > 0 {
            break;
        }
        drop(state);
        Scope::open(&[], &cell).unwrap().restore().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let state = cell.borrow().unwrap();
    assert!(
        state.child_utime + state.child_stime > 0,
        "the reaped body accrued its CPU times: utime={} stime={}",
        state.child_utime,
        state.child_stime
    );
}
