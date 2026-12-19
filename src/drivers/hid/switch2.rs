//! The Switch 2's controllers over USB: its Joy-Cons, Pro Controller and GameCube controller. They have to be set up by
//! the commands they take beside their HID interface, and say nothing before. (There is no SDL driver for them over
//! Bluetooth, and none here.)

use super::controller::{EVER, Heard};
use super::switch::lights;
use super::{Controller, Gone, Half, Listed, Kind, STICKS, TRIGGERS, bytes, place, press, trigger_buttons, twelves};
use crate::devices::ids::*;
use crate::gamepad::Ask;
use crate::pads::Pad;
use crate::{Axis, Button::*};
use std::io;

pub(super) const SWITCH_2: Kind = Kind { may_be: |info, _| !info.bluetooth && Model::of(info).is_some(), run };

#[derive(Clone, Copy, PartialEq, Eq)]
enum Model {
    JoyCon(Half),
    Pro,
    GameCube,
}

impl Model {
    fn of(info: &Listed) -> Option<Model> {
        Some(match info.id {
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_LEFT) => Model::JoyCon(Half::Left),
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_RIGHT) => Model::JoyCon(Half::Right),
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_PRO) => Model::Pro,
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_GAMECUBE_CONTROLLER) => Model::GameCube,
            _ => return None,
        })
    }
}

/// What sets one up once its memory is read. (What some of these do is only known as "it has to be sent".)
const SET_UP: [&[u8]; 10] = [
    &[0x07, 0x91, 0, 0x01, 0, 0, 0, 0],
    // What its reports are to have, beside what it holds: where it is moved, for one.
    &[0x0c, 0x91, 0, 0x02, 0, 4, 0, 0, 0x27, 0, 0, 0],
    &[0x11, 0x91, 0, 0x01, 0, 0, 0, 0],
    &[0x0a, 0x91, 0, 0x08, 0, 20, 0, 0, 1, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x35, 0, 0x46, 0, 0, 0, 0, 0, 0, 0, 0],
    &[0x0c, 0x91, 0, 0x04, 0, 4, 0, 0, 0x27, 0, 0, 0],
    &[0x01, 0x91, 0, 0x0c, 0, 0, 0, 0],
    // Its rumble.
    &[0x01, 0x91, 0, 0x01, 0, 0, 0, 0],
    // The buttons on the Joy-Cons' charging grip.
    &[0x08, 0x91, 0, 0x02, 0, 4, 0, 0, 1, 0, 0, 0],
    // The kind of its reports, which is the one every model has alike,
    &[0x03, 0x91, 0, 0x0a, 0, 4, 0, 0, 5, 0, 0, 0],
    // and to send them.
    &[0x03, 0x91, 0, 0x0d, 0, 8, 0, 0, 1, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
];

/// Where one axis of a stick rests, and how far it goes each way from there.
#[derive(Clone, Copy, Default)]
struct Range {
    middle: u16,
    above: u16,
    below: u16,
}

impl Range {
    fn at(self, at: u16) -> f32 {
        if self.middle == 0 || self.above == 0 || self.below == 0 {
            // (It isn't known, so it goes over all the numbers there are.)
            return place((f32::from(at) / 4096.0 * 65535.0) as i32 - 0x8000);
        }
        let from_middle = f32::from(at) - f32::from(self.middle);
        from_middle / f32::from(if from_middle < 0.0 { self.below } else { self.above })
    }
}

/// What its memory says of how it was made, and of how its owner has set it since.
#[derive(Default)]
struct Made {
    /// A stick's across and along.
    left: [Range; 2],
    right: [Range; 2],
    /// Where a GameCube controller's triggers rest.
    triggers: [u8; 2],
}

/// Read one of its memory's blocks, if it answers.
fn block(controller: &mut Controller, at: u32) -> io::Result<Option<[u8; 0x40]>> {
    let mut command = [0x02, 0x91, 0, 0x01, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    command[12..].copy_from_slice(&at.to_le_bytes());
    Ok(bytes(&controller.command(&command)?, 0x10))
}

fn made(controller: &mut Controller, model: Model) -> io::Result<Made> {
    let stick = |packed: &[u8]| {
        let [x, y, above_x, above_y, below_x, below_y] = twelves(packed);
        [Range { middle: x, above: above_x, below: below_x }, Range { middle: y, above: above_y, below: below_y }]
    };
    let mut made = Made::default();
    // (A Joy-Con's only stick is in the first place, whichever it is.)
    let sticks = if matches!(model, Model::JoyCon(_)) { 1 } else { 2 };
    for (stick_at, makers, owners) in [(&mut made.left, 0x13080, 0x1f_c040), (&mut made.right, 0x130c0, 0x1f_c080)].into_iter().take(sticks) {
        if let Some(block) = block(controller, makers)? {
            *stick_at = stick(&block[0x28..]);
        }
        if let Some([0xb2, 0xa1, owners @ ..]) = block(controller, owners)? {
            *stick_at = stick(&owners);
        }
    }
    if model == Model::GameCube
        && let Some([left, right, ..]) = block(controller, 0x13140)?
    {
        made.triggers = [left, right];
    }
    Ok(made)
}

fn run(controller: &mut Controller) -> Result<(), Gone> {
    let Some(model) = Model::of(&controller.listed) else { return Ok(()) };
    let set_up = made(controller, model).and_then(|made| SET_UP.into_iter().try_for_each(|command| controller.command(command).map(drop)).map(|()| made));
    let made = match set_up {
        Ok(made) => made,
        Err(why) => {
            log::warn!("gamepad: setting up {}: {why}", controller.listed.name());
            return Ok(());
        }
    };
    controller.found_half(controller.info(), if let Model::JoyCon(half) = model { Some(half) } else { None });
    controller.holds(Pad::default());
    loop {
        match controller.attend(EVER, |report, _| held(report, model, &made))? {
            Heard::Said(pad) => controller.holds(pad),
            Heard::Asked(_, Ask::Player(Some(player))) => {
                let _ = controller.command(&[0x09, 0x91, 0, 0x07, 0, 8, 0, 0, lights(player), 0, 0, 0, 0, 0, 0, 0]);
            }
            Heard::Asked(..) | Heard::Time | Heard::Nothing => {}
        }
    }
}

fn held(report: &[u8], model: Model, made: &Made) -> Option<Pad> {
    let [first, second, third, fourth]: [u8; 4] = bytes(report, 5)?;
    let [left_x, left_y, right_x, right_y] = twelves(&bytes::<6>(report, 11)?);
    let triggers: [u8; 2] = bytes(report, 61)?;
    let mut pad = Pad::default();
    if model != Model::JoyCon(Half::Right) {
        press(&mut pad, third, &[(0x01, DPadDown), (0x02, DPadUp), (0x04, DPadRight), (0x08, DPadLeft)]);
    }
    let mut stick = |[x, y]: [Axis; 2], at: [u16; 2], ranges: &[Range; 2]| {
        pad.set_axis(x, ranges[0].at(at[0]));
        pad.set_axis(y, -ranges[1].at(at[1]));
    };
    let [left, right] = [[STICKS[0], STICKS[1]], [STICKS[2], STICKS[3]]];
    match model {
        Model::JoyCon(Half::Left) => {
            stick(left, [left_x, left_y], &made.left);
            press(&mut pad, second, &[(0x01, Back), (0x08, LeftStick), (0x20, Misc1)]);
            // (Its rail's buttons can't be reached with it on the grip, whose button is the first of them then.)
            press(&mut pad, third, &[(0x10, LeftPaddle2), (0x40, LeftShoulder)]);
            pad.set(LeftPaddle1, third & 0x20 != 0 || fourth & 0x02 != 0);
            pad.set_axis(Axis::TriggerLeft, f32::from(third >> 7));
        }
        Model::JoyCon(Half::Right) => {
            stick(right, [right_x, right_y], &made.left);
            press(&mut pad, first, &[(0x01, West), (0x02, North), (0x04, South), (0x08, East), (0x20, RightPaddle2), (0x40, RightShoulder)]);
            press(&mut pad, second, &[(0x02, Start), (0x04, RightStick), (0x10, Guide), (0x40, Misc2)]);
            pad.set(RightPaddle1, first & 0x10 != 0 || fourth & 0x01 != 0);
            pad.set_axis(Axis::TriggerRight, f32::from(first >> 7));
        }
        Model::Pro => {
            stick(left, [left_x, left_y], &made.left);
            stick(right, [right_x, right_y], &made.right);
            press(&mut pad, first, &[(0x01, West), (0x02, North), (0x04, South), (0x08, East), (0x40, RightShoulder)]);
            press(&mut pad, second, &[(0x01, Back), (0x02, Start), (0x04, RightStick), (0x08, LeftStick), (0x10, Guide), (0x20, Misc1), (0x40, Misc2)]);
            press(&mut pad, third, &[(0x40, LeftShoulder)]);
            press(&mut pad, fourth, &[(0x01, RightPaddle1), (0x02, LeftPaddle1)]);
            trigger_buttons(&mut pad, [third, first].map(|byte| byte & 0x80 != 0));
        }
        Model::GameCube => {
            stick(left, [left_x, left_y], &made.left);
            stick(right, [right_x, right_y], &made.right);
            // (Its buttons are where a GameCube's are: A in the middle, with B to the west and X to the east.)
            press(&mut pad, first, &[(0x01, North), (0x02, East), (0x04, West), (0x08, South), (0x40, Misc4), (0x80, RightShoulder)]);
            press(&mut pad, second, &[(0x02, Start), (0x10, Guide), (0x20, Misc1), (0x40, Misc2)]);
            press(&mut pad, third, &[(0x40, Misc3), (0x80, LeftShoulder)]);
            for ((axis, at), rest) in TRIGGERS.into_iter().zip(triggers).zip(made.triggers) {
                pad.set_axis(axis, ((f32::from(at) - f32::from(rest)) / (232.0 - f32::from(rest))).clamp(0.0, 1.0));
            }
        }
    }
    Some(pad)
}
