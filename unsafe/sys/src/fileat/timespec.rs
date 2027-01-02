/// A timestamp, mirroring the uapi `struct timespec` for `utimensat`.
///
/// `tv_sec` is epoch seconds, `tv_nsec` nanoseconds. For the special values
/// (`UTIME_NOW`/`UTIME_OMIT`) the kernel requires `tv_sec == 0` with the marker
/// in `tv_nsec`.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Timespec {
    pub tv_sec: i64,
    pub tv_nsec: i64,
}
