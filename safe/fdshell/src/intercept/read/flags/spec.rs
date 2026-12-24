//! `read`'s option grammar as data: the letters it accepts, the name its
//! messages carry, and bash's usage line — which bash renders from that same
//! optstring, so the table and the message cannot drift. Moved out of
//! `parse.rs` (task #779) so the long-documentation body can live with it
//! under the 90-LoC cap; the walk stays in [`super::parse`].

use crate::optparse::Spec;

/// The long-documentation body after the first line, verbatim from bash
/// 5.3.20 (`read --help`, measured 2026-12-24); the first line is the
/// spec's own name and usage, so it cannot drift.
static HELP: &[u8] = b"    Read a line from the standard input and split it into fields.
    
    Reads a single line from the standard input, or from file descriptor FD
    if the -u option is supplied.  The line is split into fields as with word
    splitting, and the first word is assigned to the first NAME, the second
    word to the second NAME, and so on, with any leftover words assigned to
    the last NAME.  Only the characters found in $IFS are recognized as word
    delimiters. By default, the backslash character escapes delimiter characters
    and newline.
    
    If no NAMEs are supplied, the line read is stored in the REPLY variable.
    
    Options:
      -a array	assign the words read to sequential indices of the array
    		variable ARRAY, starting at zero
      -d delim	continue until the first character of DELIM is read, rather
    		than newline
      -e	use Readline to obtain the line
      -E	use Readline to obtain the line and use the bash default
    		completion instead of Readline's default completion
      -i text	use TEXT as the initial text for Readline
      -n nchars	return after reading NCHARS characters rather than waiting
    		for a newline, but honor a delimiter if fewer than
    		NCHARS characters are read before the delimiter
      -N nchars	return only after reading exactly NCHARS characters, unless
    		EOF is encountered or read times out, ignoring any
    		delimiter
      -p prompt	output the string PROMPT without a trailing newline before
    		attempting to read
      -r	do not allow backslashes to escape any characters
      -s	do not echo input coming from a terminal
      -t timeout	time out and return failure if a complete line of
    		input is not read within TIMEOUT seconds.  The value of the
    		TMOUT variable is the default timeout.  TIMEOUT may be a
    		fractional number.  If TIMEOUT is 0, read returns
    		immediately, without trying to read any data, returning
    		success only if input is available on the specified
    		file descriptor.  The exit status is greater than 128
    		if the timeout is exceeded
      -u fd	read from file descriptor FD instead of the standard input
    
    Exit Status:
    The return code is zero, unless end-of-file is encountered, read times out
    (in which case it's greater than 128), a variable assignment error occurs,
    or an invalid file descriptor is supplied as the argument to -u.
";

/// bash's `read` optstring as data. The `:` markers are not letters — bash
/// measures `read -e:` as `-:: invalid option`.
pub(crate) static SPEC: Spec = Spec {
    letters: b"EersadinpNtu",
    name: b"read",
    usage: b"read [-Eers] [-a array] [-d delim] [-i text] [-n nchars] [-N nchars] \
            [-p prompt] [-t timeout] [-u fd] [name ...]",
    help: Some(HELP),
};
