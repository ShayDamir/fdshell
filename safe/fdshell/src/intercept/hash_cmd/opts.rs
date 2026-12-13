// mutants: -C --lib -C --test -C hash -- -E 'test(/^intercept::hash_cmd::/) | binary(hash)'

//! `hash`'s option parser: the **leading** `-` words are options — clusters
//! of flag letters, `-p` taking the next field as its pathname — the first
//! non-option word ends the run, and `--` is consumed as the terminator
//! (measured: `hash ls -r` hashes `-r` as a name, `hash -- -r` the same). A
//! lone `-` carries no flag bytes, so it is a name word (the
//! `ulimit_cmd/parse.rs` rule).

use crate::error::cmd::CmdError;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

/// The parsed option flags and the name words that follow them.
pub(super) struct Parsed<'a> {
    pub(super) list: bool,
    pub(super) reset: bool,
    pub(super) delete: bool,
    pub(super) translate: bool,
    pub(super) pathname: Option<&'a ShortCStr>,
    pub(super) names: &'a [ShortCStr],
}

/// Options are read on the **expanded** fields (LESSONS: a parent-side
/// intercept's words are a substitution surface): `hash $(echo -r)` clears
/// the table, `hash -d $(echo ls)` deletes the expanded name.
pub(super) fn parse(fields: &[ShortCStr]) -> Result<Parsed<'_>, Report<CmdError>> {
    let mut parsed = Parsed {
        list: false,
        reset: false,
        delete: false,
        translate: false,
        pathname: None,
        names: &[],
    };
    let mut rest = fields;
    while let Some((word, tail)) = rest.split_first() {
        let bytes = word.as_bytes().change_context(CmdError::Never)?;
        // A `-` word is an option cluster only when it starts with a dash and
        // carries bytes past it; a lone `-` has none, so it is a name word.
        // The filters fold the guards into the `Option`, so there is no
        // `len() > 1` operator for a `>=`/`==`/`<` twin to move (rules 11/24).
        let Some(cluster) = bytes
            .first()
            .filter(|&&b| b == b'-')
            .and_then(|_| bytes.get(1..))
            .filter(|c| !c.is_empty())
        else {
            break;
        };
        if word.eq_bytes(b"--") {
            rest = tail;
            break;
        }
        rest = set_flags(&mut parsed, cluster, tail)?;
    }
    parsed.names = rest;
    Ok(parsed)
}

/// One option word: the flag bytes set their flags; `p` must end the cluster
/// (the attached `-pVALUE` form is fdshell's usage error) and takes the next
/// field as the pathname, so it returns the fields left after the word.
fn set_flags<'a>(
    parsed: &mut Parsed<'a>,
    cluster: &[u8],
    tail: &'a [ShortCStr],
) -> Result<&'a [ShortCStr], Report<CmdError>> {
    let mut rest = tail;
    for (j, &ch) in cluster.iter().enumerate() {
        match ch {
            b'l' => parsed.list = true,
            b'r' => parsed.reset = true,
            b'd' => parsed.delete = true,
            b't' => parsed.translate = true,
            b'p' => {
                if cluster.get(j + 1).is_some() {
                    bail!(CmdError::HashUsage);
                }
                let Some((path, after)) = tail.split_first() else {
                    bail!(CmdError::HashUsage);
                };
                parsed.pathname = Some(path);
                rest = after;
            }
            _ => bail!(CmdError::HashUsage),
        }
    }
    Ok(rest)
}
