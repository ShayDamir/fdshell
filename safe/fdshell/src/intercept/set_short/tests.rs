#![allow(clippy::unwrap_used)]

use super::*;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use sys::fork_cell::ForkCell;

fn word(text: &str) -> ShortCStr {
    ShortCStr::from_vec(Vec::from(text.as_bytes())).unwrap()
}

/// The items of one flag word; `None` is a word that carries no flag.
fn items(text: &str) -> Option<Vec<WordItem>> {
    word_items(&word(text)).unwrap()
}

fn bit(text: &str, index: usize) -> WordItem {
    items(text).unwrap().into_iter().nth(index).unwrap()
}

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// The byte semantics of a flag word: `-` sets, `+` clears, and the bytes are
/// the option table's short flags, so `set -C` and `$-` cannot disagree.
#[test]
fn cluster_items_follow_the_word_order() {
    assert_eq!(
        items("-eu").unwrap(),
        vec![
            WordItem::Bit {
                bit: crate::options::ERREXIT,
                enable: true
            },
            WordItem::Bit {
                bit: crate::options::NOUNSET,
                enable: true
            },
        ],
        "`-` sets"
    );
    assert_eq!(
        items("+ef").unwrap(),
        vec![
            WordItem::Bit {
                bit: crate::options::ERREXIT,
                enable: false
            },
            WordItem::Bit {
                bit: crate::options::NOGLOB,
                enable: false
            },
        ],
        "`+` clears"
    );
}

#[test]
fn single_flag_words_still_parse() {
    assert_eq!(
        items("-e").unwrap(),
        vec![WordItem::Bit {
            bit: crate::options::ERREXIT,
            enable: true
        }],
        "`set -e` is one byte"
    );
    assert_eq!(
        items("+v").unwrap(),
        vec![WordItem::Bit {
            bit: crate::options::VERBOSITY,
            enable: false
        }]
    );
    assert_eq!(
        bit("-x", 0),
        WordItem::Bit {
            bit: crate::options::XTRACE,
            enable: true
        },
        "`x` is a flag byte (bash: `set -xf`)"
    );
}

#[test]
fn table_short_flags_are_flag_words() {
    // The accepted bytes are the option table's short flags, so `-C` (noclobber)
    // and `-i` (ignoreeof) ride it like `e u f v x` do — and `m` (monitor) the
    // same way (task #231, task #684).
    for (text, want, enable) in [
        ("-C", crate::options::NOCLOBBER, true),
        ("+C", crate::options::NOCLOBBER, false),
        ("-i", crate::options::IGNOREEOF, true),
        ("+i", crate::options::IGNOREEOF, false),
        ("-m", crate::options::MONITOR, true),
        ("+m", crate::options::MONITOR, false),
        ("-H", crate::options::HISTEXPAND, true),
    ] {
        assert_eq!(bit(text, 0), WordItem::Bit { bit: want, enable }, "{text}");
    }
    assert_eq!(
        items("-Ci").unwrap(),
        vec![
            WordItem::Bit {
                bit: crate::options::NOCLOBBER,
                enable: true
            },
            WordItem::Bit {
                bit: crate::options::IGNOREEOF,
                enable: true
            },
        ],
        "bits follow the word order"
    );
}

#[test]
fn duplicate_flag_bytes_stay_repeated() {
    assert_eq!(
        items("-ee").unwrap(),
        vec![
            WordItem::Bit {
                bit: crate::options::ERREXIT,
                enable: true
            },
            WordItem::Bit {
                bit: crate::options::ERREXIT,
                enable: true
            },
        ],
        "applying a flag twice is harmless"
    );
}

/// bash's `-o` byte is not a table flag: it takes the **next word** as the
/// option name, inside a cluster as well as alone (`set -eo pipefail`).
#[test]
fn the_o_byte_is_a_name_item() {
    assert_eq!(items("-o").unwrap(), vec![WordItem::Name { enable: true }]);
    assert_eq!(items("+o").unwrap(), vec![WordItem::Name { enable: false }]);
    assert_eq!(
        items("-eo").unwrap(),
        vec![
            WordItem::Bit {
                bit: crate::options::ERREXIT,
                enable: true
            },
            WordItem::Name { enable: true },
        ],
        "`o` keeps its place in the word"
    );
    assert_eq!(
        items("-oe").unwrap(),
        vec![
            WordItem::Name { enable: true },
            WordItem::Bit {
                bit: crate::options::ERREXIT,
                enable: true
            },
        ]
    );
}

#[test]
fn unknown_flag_byte_is_an_error_naming_the_word() {
    for text in [
        "-z",
        "-ez",
        "-e+u",
        "-abc",
        "-F",
        "-c",
        "-aC",
        "--stdout-capture-limit",
    ] {
        let err = word_items(&word(text)).unwrap_err();
        assert!(
            matches!(
                err.current_context(),
                CmdError::ShellOptionUnknown("set", _)
            ),
            "{text}: {err:?}"
        );
        assert!(
            format!("{err:?}").contains(text),
            "error must name the whole word {text}: {err:?}"
        );
    }
}

/// The word walk answers those shapes itself, so a flag word carries nothing.
#[test]
fn signless_empty_and_lone_sign_words_carry_no_flag() {
    for text in ["", "-", "+", "a", "ab"] {
        assert_eq!(items(text), None, "{text:?} must carry no flag");
    }
}

#[test]
fn apply_bit_sets_and_clears_the_named_bit() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options = crate::options::ERREXIT | crate::options::NOGLOB;
    }
    apply_bit(crate::options::ERREXIT, false, &cell).unwrap();
    assert_eq!(
        cell.borrow().unwrap().options,
        crate::options::NOGLOB,
        "`+e` clears only its own bit"
    );
    apply_bit(crate::options::NOCLOBBER, true, &cell).unwrap();
    assert_eq!(
        cell.borrow().unwrap().options,
        crate::options::NOGLOB | crate::options::NOCLOBBER
    );
    assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 0);
}
