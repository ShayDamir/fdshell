#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn try_from_u8_zero() {
    assert_eq!(InlineSize::try_from_u8(0).unwrap().as_u8(), 0);
}

#[test]
fn try_from_u8_max() {
    assert_eq!(InlineSize::try_from_u8(30).unwrap().as_u8(), 30);
}

#[test]
fn try_from_u8_every_value_round_trips() {
    for v in 0..=30u8 {
        assert_eq!(InlineSize::try_from_u8(v).unwrap().as_u8(), v);
    }
}

#[test]
fn try_from_u8_above_max_is_too_large() {
    assert!(matches!(
        InlineSize::try_from_u8(31),
        Err(ShortCStrError::TooLarge)
    ));
    assert!(matches!(
        InlineSize::try_from_u8(u8::MAX),
        Err(ShortCStrError::TooLarge)
    ));
}
