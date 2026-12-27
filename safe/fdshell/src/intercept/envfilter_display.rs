// mutants: --include-test fdshell --include-test alias --include-test cd_expand --include-test colon --include-test group --include-test hash --include-test help --include-test heredoc --include-test last_arg --include-test loops --include-test pipeline --include-test positional --include-test read --include-test recvmsg --include-test redirect_scope --include-test sendmsg --include-test set_cmd --include-test set_opts --include-test shopt --include-test signalfd --include-test source --include-test strict --include-test test --include-test timeout --include-test times --include-test trap --include-test ulimit --include-test unset --include-test wait --include-test wordsplit --include-test xtrace
use crate::envfilter::EnvFilter;
use sys::ShortCStr;

pub(crate) fn help_text() -> &'static [u8] {
    b"Usage: envfilter [OPTIONS]\n\
                  \nOptions:\n  \
                  --allow <pattern>...   Add allowlist glob patterns\n  \
                  --deny <pattern>...    Add denylist glob patterns\n  \
                  --list                 Show current rules\n  \
                  --clear                Clear all rules\n  \
                  --help, -h             Show this help\n\
                  \nPatterns support * wildcard only.\n\
                  Allowlist is applied first, then denylist removes from it."
}

pub(crate) fn rules_text(filter: &EnvFilter) -> ShortCStr {
    let mut result = ShortCStr::new();
    if !filter.allow.is_empty() {
        result.push(c"allow: ");
        for (i, pattern) in filter.allow.iter().enumerate() {
            if i > 0 {
                result.push(c" ");
            }
            result.push(pattern);
        }
        result.push(c"\n");
    }
    if !filter.deny.is_empty() {
        result.push(c"deny: ");
        for (i, pattern) in filter.deny.iter().enumerate() {
            if i > 0 {
                result.push(c" ");
            }
            result.push(pattern);
        }
        result.push(c"\n");
    }
    result
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
