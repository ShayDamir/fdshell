// mutants: --include-test landlock

//! uapi `landlock.h` layout: filesystem access rights, rule types, and the
//! kernel-side structs. Only the FS rights the v1 `landlock` command can
//! grant are defined; net-port and scope rights stay out of scope.

/// `LANDLOCK_ACCESS_FS_EXECUTE`: execute a file.
pub const ACCESS_FS_EXECUTE: u64 = 1 << 0;
/// `LANDLOCK_ACCESS_FS_WRITE_FILE`: write a file.
pub const ACCESS_FS_WRITE_FILE: u64 = 1 << 1;
/// `LANDLOCK_ACCESS_FS_READ_FILE`: read a file.
pub const ACCESS_FS_READ_FILE: u64 = 1 << 2;
/// `LANDLOCK_ACCESS_FS_READ_DIR`: list a directory.
pub const ACCESS_FS_READ_DIR: u64 = 1 << 3;
/// `LANDLOCK_ACCESS_FS_REMOVE_DIR`: remove an empty directory.
pub const ACCESS_FS_REMOVE_DIR: u64 = 1 << 4;
/// `LANDLOCK_ACCESS_FS_REMOVE_FILE`: remove a non-directory.
pub const ACCESS_FS_REMOVE_FILE: u64 = 1 << 5;
/// `LANDLOCK_ACCESS_FS_MAKE_DIR`: create a directory.
pub const ACCESS_FS_MAKE_DIR: u64 = 1 << 7;
/// `LANDLOCK_ACCESS_FS_MAKE_REG`: create a regular file.
pub const ACCESS_FS_MAKE_REG: u64 = 1 << 8;
/// `LANDLOCK_ACCESS_FS_MAKE_SOCK`: create a socket.
pub const ACCESS_FS_MAKE_SOCK: u64 = 1 << 9;
/// `LANDLOCK_ACCESS_FS_MAKE_FIFO`: create a fifo.
pub const ACCESS_FS_MAKE_FIFO: u64 = 1 << 10;
/// `LANDLOCK_ACCESS_FS_MAKE_SYM`: create a symlink.
pub const ACCESS_FS_MAKE_SYM: u64 = 1 << 12;
/// `LANDLOCK_ACCESS_FS_REFER`: use a path as a `*at` base.
pub const ACCESS_FS_REFER: u64 = 1 << 13;
/// `LANDLOCK_ACCESS_FS_TRUNCATE`: truncate a file (ABI version 3 and later).
pub const ACCESS_FS_TRUNCATE: u64 = 1 << 14;

/// `LANDLOCK_RULE_PATH_BENEATH`: a rule over a file hierarchy.
pub const RULE_PATH_BENEATH: u32 = 1;

/// `LANDLOCK_CREATE_RULESET_VERSION`: `create_ruleset` flag returning the
/// highest supported Landlock ABI version (with a NULL attr and size 0).
pub const CREATE_RULESET_VERSION: u32 = 1 << 0;

/// `LANDLOCK_RESTRICT_SELF_NO_NEW_PRIVS`: `restrict_self` flag setting
/// `no_new_privs` if and only if enforcement succeeds.
pub const RESTRICT_SELF_NO_NEW_PRIVS: u32 = 1 << 4;

/// Every filesystem right defined above. A right left out of
/// `handled_access_fs` is unrestricted, not denied by default.
pub const ACCESS_FS_ALL: u64 = ACCESS_FS_EXECUTE
    + ACCESS_FS_WRITE_FILE
    + ACCESS_FS_READ_FILE
    + ACCESS_FS_READ_DIR
    + ACCESS_FS_REMOVE_DIR
    + ACCESS_FS_REMOVE_FILE
    + ACCESS_FS_MAKE_DIR
    + ACCESS_FS_MAKE_REG
    + ACCESS_FS_MAKE_SOCK
    + ACCESS_FS_MAKE_FIFO
    + ACCESS_FS_MAKE_SYM
    + ACCESS_FS_REFER
    + ACCESS_FS_TRUNCATE;

/// `struct landlock_ruleset_attr` prefix: only `handled_access_fs` is used.
/// Passing the 8-byte prefix is the backward-compatible form the `size`
/// argument exists for; the kernel reads only the fields it knows.
#[repr(C)]
pub struct RulesetAttr {
    pub handled_access_fs: u64,
}

/// `struct landlock_path_beneath_attr`: packed, no trailing padding.
#[repr(C, packed)]
pub struct PathBeneathAttr {
    pub allowed_access: u64,
    pub parent_fd: i32,
}

const _: () = assert!(core::mem::size_of::<RulesetAttr>() == 8);
const _: () = assert!(core::mem::size_of::<PathBeneathAttr>() == 12);
const _: () = assert!(core::mem::offset_of!(PathBeneathAttr, allowed_access) == 0);
const _: () = assert!(core::mem::offset_of!(PathBeneathAttr, parent_fd) == 8);
