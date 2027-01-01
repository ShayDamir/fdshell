// mutants: --include-test shortcstr
use crate::shortcstr::ShortCStrError;

#[derive(Clone, Copy)]
#[repr(u8)]
pub enum InlineSize {
    _0,
    _1,
    _2,
    _3,
    _4,
    _5,
    _6,
    _7,
    _8,
    _9,
    _10,
    _11,
    _12,
    _13,
    _14,
    _15,
    _16,
    _17,
    _18,
    _19,
    _20,
    _21,
    _22,
    _23,
    _24,
    _25,
    _26,
    _27,
    _28,
    _29,
    _30,
}

impl InlineSize {
    pub(crate) fn try_from_u8(v: u8) -> Result<Self, ShortCStrError> {
        match v {
            0 => Ok(Self::_0),
            1 => Ok(Self::_1),
            2 => Ok(Self::_2),
            3 => Ok(Self::_3),
            4 => Ok(Self::_4),
            5 => Ok(Self::_5),
            6 => Ok(Self::_6),
            7 => Ok(Self::_7),
            8 => Ok(Self::_8),
            9 => Ok(Self::_9),
            10 => Ok(Self::_10),
            11 => Ok(Self::_11),
            12 => Ok(Self::_12),
            13 => Ok(Self::_13),
            14 => Ok(Self::_14),
            15 => Ok(Self::_15),
            16 => Ok(Self::_16),
            17 => Ok(Self::_17),
            18 => Ok(Self::_18),
            19 => Ok(Self::_19),
            20 => Ok(Self::_20),
            21 => Ok(Self::_21),
            22 => Ok(Self::_22),
            23 => Ok(Self::_23),
            24 => Ok(Self::_24),
            25 => Ok(Self::_25),
            26 => Ok(Self::_26),
            27 => Ok(Self::_27),
            28 => Ok(Self::_28),
            29 => Ok(Self::_29),
            30 => Ok(Self::_30),
            _ => Err(ShortCStrError::TooLarge),
        }
    }

    pub(crate) fn as_u8(self) -> u8 {
        self as u8
    }
}

#[cfg(test)]
mod tests;
