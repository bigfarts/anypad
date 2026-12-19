//! Its devices' mappings. Made from SDL 3.4.14's SDL_gamepad_db.h by tools/import-sdl.py (LICENSE-SDL.txt): change it there.

use crate::{Axis::*, Button::*};
use crate::mapping::guid::Guid;
use crate::mapping::{DOWN, Input::*, LEFT, Mapping, Output::*, RIGHT, Span::*, UP};
use std::borrow::Cow::Borrowed;

/// The one every gamepad has that has none of its own.
pub static STANDARD: &[Mapping] = &[
    // *
    Mapping { id: Guid::hex(0x00000000000000000000000000000000), crc: None, binds: Borrowed(&[(Press(South), Button(0)), (Press(East), Button(1)), (Press(Back), Button(6)), (Press(DPadDown), Hat(0, DOWN)), (Press(DPadLeft), Hat(0, LEFT)), (Press(DPadRight), Hat(0, RIGHT)), (Press(DPadUp), Hat(0, UP)), (Press(Guide), Button(10)), (Press(LeftShoulder), Button(4)), (Press(LeftStick), Button(8)), (Move(TriggerLeft, Upper), Axis(4, Whole)), (Move(LeftX, Whole), Axis(0, Whole)), (Move(LeftY, Whole), Axis(1, Whole)), (Press(RightShoulder), Button(5)), (Press(RightStick), Button(9)), (Move(TriggerRight, Upper), Axis(5, Whole)), (Move(RightX, Whole), Axis(2, Whole)), (Move(RightY, Whole), Axis(3, Whole)), (Press(Start), Button(7)), (Press(West), Button(2)), (Press(North), Button(3))]) },
];
