// mutants: --include-test fdshell --include-test config

//! The startup configuration's location, as a pure function of the two
//! names it reads: `XDG_CONFIG_HOME` wins when it is set, non-empty and
//! absolute (a relative value is ignored, per the XDG spec); otherwise
//! `$HOME/.config` answers; with no `HOME` there is no configuration.

use sys::ShortCStr;

/// The configuration file under `base`: `base/fdshell/config.fdshell`.
fn under(base: &ShortCStr, suffix: &ShortCStr) -> ShortCStr {
    ShortCStr::concat(&[base, suffix])
}

/// Resolve the startup configuration path from the given `XDG_CONFIG_HOME`
/// and `HOME` values, or `None` when neither yields one.
pub(crate) fn resolve(xdg: Option<&ShortCStr>, home: Option<&ShortCStr>) -> Option<ShortCStr> {
    if let Some(xdg) = xdg
        && !xdg.is_empty()
        && xdg.first_byte() == Some(b'/')
    {
        return Some(under(xdg, &ShortCStr::from(c"/fdshell/config.fdshell")));
    }
    let home = home?;
    if home.is_empty() {
        return None;
    }
    Some(under(
        home,
        &ShortCStr::from(c"/.config/fdshell/config.fdshell"),
    ))
}

#[cfg(test)]
mod tests;
