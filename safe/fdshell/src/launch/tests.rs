#![allow(clippy::unwrap_used)]

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::child::Command;
use crate::parse::BuiltinPrefix;
use crate::state::ShellState;
use sys::ImportedStr;

const HELPER: &str = env!("EXEC_OK_PATH");

fn word(bytes: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(bytes.to_vec()).unwrap()
}

/// A cell whose `PATH` holds `dir`.
fn cell_with_path(dir: &std::path::Path) -> ForkCell<ShellState> {
    let mut state = ShellState::new();
    state.strings.insert(
        word(b"PATH"),
        ImportedStr::shell(word(dir.to_str().unwrap().as_bytes())),
    );
    ForkCell::new(state)
}

fn copy_helper(dir: &std::path::Path, name: &str) {
    std::fs::copy(HELPER, dir.join(name)).unwrap();
}

fn command(name: &[u8], prefix: BuiltinPrefix) -> Command {
    Command {
        prefix,
        name: word(name),
    }
}

/// A bare name the PATH search resolves is recorded in the hash table;
/// a slash name and a builtin name are not.
#[test]
fn prehash_records_only_a_bare_resolvable_name() {
    let dir = testutil::scratch("launch-prehash");
    copy_helper(&dir, "mybin");
    let cell = cell_with_path(&dir);

    super::prehash::prehash(&command(b"mybin", BuiltinPrefix::None), &cell);
    let guard = cell.borrow().unwrap();
    let pin = guard.hash_table.get(&word(b"mybin")).unwrap();
    assert_eq!(
        pin.path.as_bytes().unwrap(),
        dir.join("mybin").to_str().unwrap().as_bytes()
    );
    let fd = pin.fd.as_ref().unwrap();
    assert!(
        fd.as_raw() >= crate::redirect::MIN_SHELL_FD,
        "the pin fd sits above the shell's fd floor, not just the name (task #849)"
    );
}

/// A slash name that resolves on disk is still not recorded: only the
/// slash guard keeps it out of the table.
#[test]
fn prehash_skips_a_slash_name_that_resolves() {
    let dir = testutil::scratch("launch-prehash-slash");
    std::fs::create_dir(dir.join("mybin")).unwrap();
    copy_helper(&dir, "mybin/x");
    let old = std::env::current_dir().unwrap();
    std::env::set_current_dir(&*dir).unwrap();
    let cell = cell_with_path(&dir);
    super::prehash::prehash(&command(b"mybin/x", BuiltinPrefix::None), &cell);
    std::env::set_current_dir(old).unwrap();
    assert!(cell.borrow().unwrap().hash_table.is_empty());
}

/// A builtin name is not recorded under builtin-first, however well
/// the PATH search would resolve it.
#[test]
fn prehash_skips_a_builtin_name_under_builtin_first() {
    let dir = testutil::scratch("launch-prehash-builtin");
    copy_helper(&dir, "echo");
    let mut state = ShellState::new();
    state.options |= crate::options::BUILTIN_FIRST;
    state.strings.insert(
        word(b"PATH"),
        ImportedStr::shell(word(dir.to_str().unwrap().as_bytes())),
    );
    let cell = ForkCell::new(state);
    super::prehash::prehash(&command(b"echo", BuiltinPrefix::None), &cell);
    assert!(cell.borrow().unwrap().hash_table.is_empty());
}

/// A `builtin`-prefixed command is never recorded.
#[test]
fn prehash_skips_a_builtin_prefix() {
    let dir = testutil::scratch("launch-prehash-prefix");
    copy_helper(&dir, "mybin");
    let cell = cell_with_path(&dir);
    super::prehash::prehash(&command(b"mybin", BuiltinPrefix::Builtin), &cell);
    assert!(cell.borrow().unwrap().hash_table.is_empty());
}
