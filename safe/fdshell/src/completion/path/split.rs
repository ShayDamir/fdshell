//! The word split at its last `/`: the part re-emitted verbatim, the
//! fragment ranked against the listing, and the directory part opened.

pub(super) struct Split<'a> {
    pub(super) prefix: &'a [u8],
    pub(super) fragment: &'a [u8],
    pub(super) dir_part: Option<&'a [u8]>,
}

pub(super) fn split(word: &[u8]) -> Split<'_> {
    match word.iter().rposition(|&byte| byte == b'/') {
        None => Split {
            prefix: b"",
            fragment: word,
            dir_part: None,
        },
        Some(pos) => {
            let (prefix, fragment) = word.split_at(pos + 1);
            let (dir_part, _) = word.split_at(pos);
            Split {
                prefix,
                fragment,
                dir_part: Some(dir_part),
            }
        }
    }
}

#[cfg(test)]
mod tests;
