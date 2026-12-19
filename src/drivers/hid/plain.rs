//! The controllers that say what they hold from the start, with nothing to set up: Google's Stadia, Amazon's Luna,
//! NVIDIA's SHIELD, HORI's for Steam, ZUIKI's and 8BitDo's.

use super::controller::{EVER, Heard};
use super::{Controller, Gone, Kind, address, bytes, dpad, place, press, stick, sticks, trigger_buttons, triggers};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Info};
use crate::pads::Pad;
use crate::{Axis, Button, Button::*};
use std::time::Duration;

pub(super) const STADIA: Kind = Kind {
    may_be: |info, _| info.id == (VENDOR_GOOGLE, PRODUCT_GOOGLE_STADIA_CONTROLLER),
    run: |controller| run(controller, None, None, stadia),
};

pub(super) const LUNA: Kind = Kind {
    may_be: |info, _| {
        matches!(info.id, (VENDOR_AMAZON, PRODUCT_AMAZON_LUNA_CONTROLLER) | (BLUETOOTH_VENDOR_AMAZON, BLUETOOTH_PRODUCT_LUNA_CONTROLLER))
    },
    run: |controller| run(controller, None, None, luna),
};

pub(super) const SHIELD: Kind = Kind {
    may_be: |info, _| {
        matches!(info.id, (VENDOR_NVIDIA, PRODUCT_NVIDIA_SHIELD_CONTROLLER_V103 | PRODUCT_NVIDIA_SHIELD_CONTROLLER_V104))
    },
    run: |controller| run(controller, None, None, shield),
};

pub(super) const HORI: Kind = Kind {
    may_be: |info, _| matches!(info.id, (VENDOR_HORI, PRODUCT_HORI_STEAM_CONTROLLER | PRODUCT_HORI_STEAM_CONTROLLER_BT)),
    run: |controller| {
        // (Over USB its address is in its reports.)
        let usb = controller.listed.id.1 == PRODUCT_HORI_STEAM_CONTROLLER;
        let first = if usb { controller.read(FIRST)? } else { None };
        let serial = first.as_deref().and_then(|report| bytes::<6>(report, 38)).map(address);
        run(controller, serial, first, hori)
    },
};

pub(super) const ZUIKI: Kind = Kind {
    may_be: |info, _| {
        matches!(
            info.id,
            (VENDOR_ZUIKI, PRODUCT_ZUIKI_MASCON_PRO | PRODUCT_ZUIKI_EVOTOP_UWB_DINPUT | PRODUCT_ZUIKI_EVOTOP_PC_DINPUT | PRODUCT_ZUIKI_EVOTOP_PC_BT)
        )
    },
    run: |controller| {
        let read = if controller.listed.id.1 == PRODUCT_ZUIKI_EVOTOP_PC_BT { evotop } else { zuiki };
        match controller.read(FIRST)? {
            Some(first) => run(controller, None, Some(first), read),
            // (One that says nothing is not to be read this way.)
            None => Ok(()),
        }
    },
};

pub(super) const EIGHT_BIT_DO: Kind = Kind {
    may_be: |info, _| info.id.0 == VENDOR_8BITDO && eight_bit_do(info.id.1).is_some(),
    run: |controller| {
        let product = controller.listed.id.1;
        let Some(read) = eight_bit_do(product) else { return Ok(()) };
        // Asking for this switches it to its whole reports. (One has them anyhow.)
        let serial = match product {
            PRODUCT_8BITDO_ULTIMATE2_WIRELESS => None,
            PRODUCT_8BITDO_ULTIMATE3 => insist(controller, 0x30)?.and_then(|answer| bytes::<6>(&answer, 11)),
            _ => insist(controller, 0x06)?.and_then(|answer| bytes::<6>(&answer, 5)),
        };
        let serial = serial.filter(|serial| serial[5] != 0).map(|serial| address(serial.into_iter().rev()));
        run(controller, serial, None, read)
    },
};

/// How long one that always has something to say may take to.
const FIRST: Duration = Duration::from_millis(100);

/// Ask for a feature report a few times: over Bluetooth it may not listen at first.
fn insist(controller: &mut Controller, number: u8) -> Result<Option<Vec<u8>>, Gone> {
    for _ in 0..5 {
        if let Ok(answer) = controller.feature(number, 64) {
            return Ok(Some(answer));
        }
        controller.sleep(Duration::from_millis(10))?;
    }
    Ok(None)
}

/// What reads a report: it is given what was held before, and returns `None` if the report says nothing of that.
type Read = fn(&mut Pad, &[u8]) -> Option<()>;

/// Read a controller for as long as it is there, `first` being what it has said already.
pub(super) fn run(
    controller: &mut Controller,
    serial: Option<String>,
    first: Option<Vec<u8>>,
    read: impl FnMut(&mut Pad, &[u8]) -> Option<()>,
) -> Result<(), Gone> {
    run_lit(controller, serial, first, |_| None, read)
}

/// The same for one with lights: `lights` is the report that has them show whose it is.
pub(super) fn run_lit(
    controller: &mut Controller,
    serial: Option<String>,
    first: Option<Vec<u8>>,
    lights: impl Fn(u8) -> Option<Vec<u8>>,
    mut read: impl FnMut(&mut Pad, &[u8]) -> Option<()>,
) -> Result<(), Gone> {
    let mut pad = Pad::default();
    if let Some(first) = first {
        read(&mut pad, &first);
    }
    let info = controller.info();
    controller.found(Info { serial: serial.or(info.serial.clone()), ..info });
    controller.holds(pad);
    loop {
        match controller.attend(EVER, |report| read(&mut pad, report))? {
            Heard::Said(()) => controller.holds(pad),
            Heard::Asked(_, Ask::Player(Some(player))) => {
                // (If it has gone, the next read says so.)
                let _ = lights(player).map(|lights| controller.write(&lights));
            }
            Heard::Asked(..) | Heard::Nothing => {}
        }
    }
}

/// Where a stick is that rests on one number, which isn't quite the middle.
pub(super) fn resting(at: u8, rest: u8) -> f32 {
    if at == rest { 0.0 } else { stick(at) }
}

/// Triggers that say where they are in two bytes, up to `most`.
pub(super) fn wide_triggers(pad: &mut Pad, places: [[u8; 2]; 2], most: u16) {
    for (axis, place) in [Axis::TriggerLeft, Axis::TriggerRight].into_iter().zip(places) {
        pad.set_axis(axis, f32::from(u16::from_le_bytes(place)) / f32::from(most));
    }
}

/// A stick's two-byte number, whose middle is half of all.
pub(super) fn wide(number: [u8; 2]) -> f32 {
    place(i32::from(u16::from_le_bytes(number)) - 0x8000)
}

fn stadia(pad: &mut Pad, report: &[u8]) -> Option<()> {
    let [3, around, first, second, places @ .., left, right] = bytes::<10>(report, 0)? else { return None };
    dpad(pad, around);
    press(pad, first, &[(0x40, Back), (0x10, Guide), (0x20, Start), (0x80, RightStick), (0x01, Misc1), (0x02, Misc2)]);
    press(pad, second, &[(0x40, South), (0x20, East), (0x10, West), (0x08, North), (0x04, LeftShoulder), (0x02, RightShoulder), (0x01, LeftStick)]);
    // (They go from 1.)
    sticks(pad, places.map(|at| if at == 0x80 { 0.0 } else { place((((f32::from(at) - 1.0) / 254.0) * 65535.0) as i32 - 0x8000) }));
    triggers(pad, [left, right]);
    Some(())
}

fn luna(pad: &mut Pad, report: &[u8]) -> Option<()> {
    match *report {
        // Over USB:
        [_, first, second, around, left_x, left_y, right_x, right_y, left, right] => {
            press(pad, first, &[(0x01, South), (0x02, East), (0x04, West), (0x08, North)]);
            press(pad, first, &[(0x10, LeftShoulder), (0x20, RightShoulder), (0x40, Back), (0x80, Start)]);
            press(pad, second, &[(0x01, Guide), (0x02, Misc1), (0x04, LeftStick), (0x08, RightStick)]);
            dpad(pad, around & 0x0f);
            sticks(pad, [left_x, left_y, right_x, right_y].map(|at| resting(at, 0x7f)));
            triggers(pad, [left, right]);
        }
        // Over Bluetooth, where this button has a report of its own:
        [2, guide, ..] => press(pad, guide, &[(0x01, Guide)]),
        [1, _, left_x, _, left_y, _, right_x, _, right_y, left_low, left_high, right_low, right_high, around, first, second, third, ..] => {
            // (Its directions go around from 1.)
            dpad(pad, (around & 0x0f).wrapping_sub(1));
            press(pad, first, &[(0x01, South), (0x02, East), (0x08, West), (0x10, North), (0x40, LeftShoulder), (0x80, RightShoulder)]);
            press(pad, second, &[(0x08, Start), (0x20, LeftStick), (0x40, RightStick)]);
            press(pad, third, &[(0x01, Back), (0x02, Misc1)]);
            sticks(pad, [left_x, left_y, right_x, right_y].map(|at| resting(at, 0x7f)));
            wide_triggers(pad, [[left_low, left_high & 3], [right_low, right_high & 3]], 0x3ff);
        }
        _ => return None,
    }
    Some(())
}

fn shield(pad: &mut Pad, report: &[u8]) -> Option<()> {
    const FIRST: [(u8, Button); 8] = [
        (0x01, South),
        (0x02, East),
        (0x04, West),
        (0x08, North),
        (0x10, LeftShoulder),
        (0x20, RightShoulder),
        (0x40, LeftStick),
        (0x80, RightStick),
    ];
    let two = |at| bytes::<2>(report, at);
    match *report {
        // The first one's, and its touchpad's:
        [1, first, second, around, ..] if report.len() == 16 => {
            press(pad, first, &FIRST);
            press(pad, second, &[(0x02, Start), (0x08, Misc3), (0x10, Misc2), (0x40, Back), (0x80, Guide)]);
            dpad(pad, around);
            sticks(pad, [two(4)?, two(6)?, two(8)?, two(10)?].map(wide));
            wide_triggers(pad, [two(12)?, two(14)?], 0xffff);
        }
        [2, touchpad, ..] => press(pad, touchpad, &[(0x01, Touchpad)]),
        // The second one's:
        [1, _, around, first, second, ..] if report.len() >= 23 => {
            press(pad, first, &FIRST);
            press(pad, second, &[(0x01, Start)]);
            press(pad, report[17], &[(0x02, Back), (0x01, Guide)]);
            dpad(pad, around);
            sticks(pad, [two(9)?, two(11)?, two(13)?, two(15)?].map(wide));
            wide_triggers(pad, [two(19)?, two(21)?], 0xffff);
        }
        _ => return None,
    }
    Some(())
}

fn hori(pad: &mut Pad, report: &[u8]) -> Option<()> {
    let [0 | 7, places @ .., first, second, third, right, left] = bytes::<10>(report, 0)? else { return None };
    sticks(pad, places.map(|at| resting(at, 0x80)));
    dpad(pad, first & 0x0f);
    press(pad, first, &[(0x10, South), (0x20, East), (0x40, Misc1), (0x80, West)]);
    press(pad, second, &[(0x01, North), (0x02, LeftPaddle2), (0x04, LeftShoulder), (0x08, RightShoulder), (0x40, Back), (0x80, Start)]);
    press(pad, third, &[(0x01, Guide), (0x02, LeftStick), (0x04, RightStick), (0x08, RightPaddle2)]);
    // (The sticks feel a thumb on them.)
    press(pad, third, &[(0x10, Misc3), (0x20, Misc4), (0x40, LeftPaddle1), (0x80, RightPaddle1)]);
    triggers(pad, [left, right]);
    Some(())
}

fn zuiki(pad: &mut Pad, report: &[u8]) -> Option<()> {
    let [first, second, around, places @ ..] = bytes::<7>(report, 0)?;
    dpad(pad, around);
    press(pad, first, &[(0x01, North), (0x02, East), (0x04, South), (0x08, West), (0x10, LeftShoulder), (0x20, RightShoulder)]);
    press(pad, second, &[(0x01, Back), (0x02, Start), (0x04, LeftStick), (0x08, RightStick), (0x10, Guide)]);
    sticks(pad, places.map(|at| resting(at, 0x7f)));
    trigger_buttons(pad, [0x40, 0x80].map(|bit| first & bit != 0));
    Some(())
}

fn evotop(pad: &mut Pad, report: &[u8]) -> Option<()> {
    let [around, first, second]: [u8; 3] = bytes(report, 13)?;
    let two = |at| bytes::<2>(report, at);
    sticks(pad, [two(1)?, two(3)?, two(5)?, two(7)?].map(wide));
    wide_triggers(pad, [two(9)?, two(11)?], 0x3ff);
    // (Its directions go around from 1.)
    dpad(pad, around.wrapping_sub(1));
    press(pad, first, &[(0x01, South), (0x02, East), (0x08, West), (0x10, North), (0x40, LeftShoulder), (0x80, RightShoulder)]);
    press(pad, second, &[(0x04, Back), (0x08, Start), (0x10, Guide), (0x20, LeftStick), (0x40, RightStick)]);
    Some(())
}

/// How one of 8BitDo's is read, by its product. Some have their buttons by their letters, A to the east.
fn eight_bit_do(product: u16) -> Option<Read> {
    type Buttons = &'static [(u8, Button)];
    const PLACES: Buttons = &[(0x01, South), (0x02, East), (0x08, West), (0x10, North)];
    const LETTERS: Buttons = &[(0x01, East), (0x02, South), (0x08, North), (0x10, West)];
    const NO_BACK: Buttons = &[];
    const BACK: Buttons = &[(0x20, LeftPaddle1), (0x04, RightPaddle1)];
    const BACK_AND_TOP: Buttons = &[(0x20, LeftPaddle2), (0x04, RightPaddle2)];

    fn read(pad: &mut Pad, report: &[u8], round: Buttons, back: Buttons) -> Option<()> {
        const SECOND: Buttons = &[(0x10, Guide), (0x04, Back), (0x08, Start), (0x20, LeftStick), (0x40, RightStick)];
        const SHOULDERS: Buttons = &[(0x40, LeftShoulder), (0x80, RightShoulder)];
        match *report {
            // Before its firmware had the whole reports:
            [first, second, around, left_x, left_y, right_x, right_y, _, _] => {
                [round, SHOULDERS].into_iter().for_each(|buttons| press(pad, first, buttons));
                press(pad, second, SECOND);
                dpad(pad, around);
                sticks(pad, [left_x, left_y, right_x, right_y].map(|at| resting(at, 0x7f)));
                trigger_buttons(pad, [0x01, 0x02].map(|bit| second & bit != 0));
            }
            [1 | 3 | 4, around, left_x, left_y, right_x, right_y, right, left, first, second, ref more @ ..] => {
                [round, SHOULDERS, back].into_iter().for_each(|buttons| press(pad, first, buttons));
                press(pad, second, SECOND);
                if let (Some(top), true) = (more.first(), std::ptr::eq(back, BACK_AND_TOP)) {
                    press(pad, *top, &[(0x01, LeftPaddle1), (0x02, RightPaddle1)]);
                }
                dpad(pad, around);
                sticks(pad, [left_x, left_y, right_x, right_y].map(|at| resting(at, 0x7f)));
                triggers(pad, [left, right]);
            }
            _ => return None,
        }
        Some(())
    }

    Some(match product {
        PRODUCT_8BITDO_SF30_PRO | PRODUCT_8BITDO_SF30_PRO_BT | PRODUCT_8BITDO_SN30_PRO | PRODUCT_8BITDO_SN30_PRO_BT => {
            |pad, report| read(pad, report, LETTERS, NO_BACK)
        }
        PRODUCT_8BITDO_PRO_2 | PRODUCT_8BITDO_PRO_2_BT => |pad, report| read(pad, report, LETTERS, BACK),
        PRODUCT_8BITDO_PRO_3 => |pad, report| read(pad, report, LETTERS, BACK_AND_TOP),
        PRODUCT_8BITDO_ULTIMATE2_WIRELESS => |pad, report| read(pad, report, PLACES, BACK_AND_TOP),
        PRODUCT_8BITDO_ULTIMATE3 => |pad, report| read(pad, report, PLACES, NO_BACK),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::buttons;
    use super::*;

    /// What one report leaves of another is as it was.
    #[test]
    fn a_report_of_one_button_leaves_the_rest() {
        let mut pad = Pad::default();
        let mut whole = [0; 17];
        (whole[0], whole[14]) = (1, 0x01);
        assert!(luna(&mut pad, &whole).is_some() && luna(&mut pad, &[2, 1]).is_some() && luna(&mut pad, &[4, 1]).is_none());
        assert_eq!(buttons(&pad), [Button::South, Button::Guide]);
    }

    #[test]
    fn a_resting_stick_is_at_rest() {
        let mut pad = Pad::default();
        stadia(&mut pad, &[3, 8, 0, 0, 0x80, 1, 0xff, 0x80, 0, 255]).unwrap();
        let axes = [Axis::LeftX, Axis::LeftY, Axis::RightX, Axis::TriggerLeft, Axis::TriggerRight].map(|axis| pad.axis(axis));
        assert_eq!(axes, [0.0, -1.0, 1.0, 0.0, 1.0]);
    }
}
