// mutants: -C --lib -C --test -C cli_args -- -E 'test(/^cli::/) | binary(cli_args)'

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};

use crate::api::AppError;

/// Read script content from a LocalFd into a Vec<u8>, failing with
/// [`AppError::ScriptTooLarge`] once `limit` bytes would be read.
pub fn load_script(fd: &sys::LocalFd, limit: usize) -> Result<Vec<u8>, Report<AppError>> {
    let mut content = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = fd.read(&mut buf).change_context(AppError::ScriptRead)?;
        if n == 0 {
            break;
        }
        let slice = buf.get(..n).ok_or(AppError::ScriptRead)?;
        if content.len() + slice.len() > limit {
            bail!(AppError::ScriptTooLarge);
        }
        content.extend_from_slice(slice);
    }
    Ok(content)
}

/// Parsed result of CLI argument parsing.
pub struct CliArgs {
    pub dirfd: Option<sys::ImportedFd>,
    pub script_fd: Option<sys::LocalFd>,
    /// Origin of `--fd` script content (the fd number); `None` without `--fd`.
    pub script_origin: Option<sys::Origin>,
    pub positional: Vec<sys::ImportedStr>,
}

/// Parse `--dirfd`, `--fd`, and positional arguments.
///
/// `all_args` is already the `skip(1)` slice (i.e. does not include the binary name).
pub fn parse_cli_args(all_args: &[sys::ShortCStr]) -> Result<CliArgs, Report<AppError>> {
    let mut dirfd: Option<sys::ImportedFd> = None;
    let mut script_fd: Option<sys::LocalFd> = None;
    let mut script_origin: Option<sys::Origin> = None;
    let mut positional: Vec<sys::ImportedStr> = Vec::new();

    let mut i = 0;
    while i < all_args.len() {
        let arg = all_args.get(i).ok_or(AppError::Usage)?;
        match arg.as_bytes().change_context(AppError::Never)? {
            b"--dirfd" => {
                i += 1;
                let num_str = all_args.get(i).ok_or(AppError::MissingValue("dirfd"))?;
                dirfd = Some(
                    sys::ImportedFd::try_from(num_str)
                        .change_context(AppError::InvalidFdNumber("dirfd"))?,
                );
            }
            b"--fd" => {
                i += 1;
                let num_str = all_args.get(i).ok_or(AppError::MissingValue("fd"))?;
                let imported = sys::ImportedFd::try_from(num_str)
                    .change_context(AppError::InvalidFdNumber("fd"))?;
                script_fd = Some(
                    imported
                        .try_into_local()
                        .change_context(AppError::CloexecFailed)?,
                );
                script_origin = Some(sys::Origin::Read(num_str.clone()));
            }
            _ => {
                positional.push(sys::ImportedStr::new(
                    arg.clone(),
                    sys::Trace::boundary(sys::Origin::CliArgument(i + 1)),
                ));
            }
        }
        i += 1;
    }

    Ok(CliArgs {
        dirfd,
        script_fd,
        script_origin,
        positional,
    })
}

#[cfg(test)]
mod tests;
