//! The controllers that are there for as long as their device is, and say all there is in their reports: how they are
//! run, and the plainest of them, Google's Stadia and Amazon's Luna.

use super::controller::{EVER, Heard, Said};
use super::{Controller, Gone, Half, Kind, bytes, dpad, place, press, stick, sticks, triggers};
use crate::Axis;
use crate::Button::*;
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Info, Power};
use crate::pads::Pad;
use std::time::Duration;

/// Such a controller.
pub(super) trait Plain {
    /// Take what a report says, or return `None` if that is nothing of the controller's state. `now` is the time since
    /// it was found.
    fn read(&mut self, report: &[u8], now: Duration, said: &mut Said) -> Option<()>;

    /// Have it do something that is asked of it, if it can.
    fn does(&mut self, _: &mut Controller, _: Ask) {}

    /// It is the time that was [`Controller::wakes`].
    fn wakes(&mut self, _: &mut Controller) {}

    /// It said something, which has been passed on.
    fn heard(&mut self, _: &mut Controller) {}

    /// How long it may say nothing, and what to do then. It may be [away](Controller::away).
    fn patience(&self) -> Duration {
        EVER
    }

    fn silent(&mut self, _: &mut Controller) {}

    /// Whether it is known to be there before it has said anything.
    fn is_there(&self) -> bool {
        true
    }

    /// Which half of a pair it is, if it is one.
    fn half(&self) -> Option<Half> {
        None
    }

    /// Nobody wants it any more, and it is still there.
    fn is_left(&mut self, _: &mut Controller) {}
}

/// Read one till it is gone, `first` being what it has said already.
pub(super) fn run(controller: &mut Controller, info: Info, first: Option<Vec<u8>>, mut plain: impl Plain) -> Result<(), Gone> {
    let (mut said, start) = (Said::default(), controller.now());
    if let Some(first) = first {
        plain.read(&first, Duration::ZERO, &mut said);
    }
    controller.found_half(info, plain.half());
    if plain.is_there() {
        controller.says(&mut said);
    }
    loop {
        let heard = controller.attend(plain.patience(), |report, now| plain.read(report, now - start, &mut said));
        if heard.is_err() && !controller.wanted() {
            plain.is_left(controller);
        }
        match heard? {
            Heard::Said(()) => {
                controller.says(&mut said);
                plain.heard(controller);
            }
            Heard::Asked(_, ask) => plain.does(controller, ask),
            Heard::Time => plain.wakes(controller),
            Heard::Nothing => plain.silent(controller),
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

/// A battery that runs down, with so many 255ths left.
pub(super) fn running_down(left: u8) -> Battery {
    Battery { power: Power::Battery, percent: Some((f32::from(left) / 255.0 * 100.0).round() as u8) }
}

pub(super) const STADIA: Kind = Kind {
    may_be: |info, _| info.id == (VENDOR_GOOGLE, PRODUCT_GOOGLE_STADIA_CONTROLLER),
    run: |controller| {
        let rumble = controller.write(&[5, 0, 0, 0, 0]).is_ok();
        let info = controller.info().named("Google Stadia Controller").with(&[Misc1, Misc2]);
        run(controller, Info { rumble, ..info }, None, Stadia)
    },
};

struct Stadia;

impl Plain for Stadia {
    fn read(&mut self, report: &[u8], _: Duration, Said { pad, .. }: &mut Said) -> Option<()> {
        let [3, around, first, second, places @ .., left, right] = bytes::<10>(report, 0)? else { return None };
        dpad(pad, around);
        press(pad, first, &[(0x40, Back), (0x10, Guide), (0x20, Start), (0x80, RightStick), (0x01, Misc1), (0x02, Misc2)]);
        press(pad, second, &[(0x40, South), (0x20, East), (0x10, West), (0x08, North)]);
        press(pad, second, &[(0x04, LeftShoulder), (0x02, RightShoulder), (0x01, LeftStick)]);
        // (They go from 1.)
        sticks(pad, places.map(|at| if at == 0x80 { 0.0 } else { place((((f32::from(at) - 1.0) / 254.0) * 65535.0) as i32 - 0x8000) }));
        triggers(pad, [left, right]);
        Some(())
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        if let Ask::Rumble([low, high], _) = ask {
            let ([low, low_high], [high, high_high]) = (low.to_le_bytes(), high.to_le_bytes());
            controller.send(&[5, low, low_high, high, high_high]);
        }
    }
}

pub(super) const LUNA: Kind = Kind {
    may_be: |info, _| {
        matches!(info.id, (VENDOR_AMAZON, PRODUCT_AMAZON_LUNA_CONTROLLER) | (BLUETOOTH_VENDOR_AMAZON, BLUETOOTH_PRODUCT_LUNA_CONTROLLER))
    },
    run: |controller| {
        // (macOS doesn't send it that. The tests' controllers are none of macOS's.)
        let rumble = controller.listed.id.1 == BLUETOOTH_PRODUCT_LUNA_CONTROLLER && (cfg!(test) || !cfg!(target_os = "macos"));
        let info = controller.info().named("Amazon Luna Controller").with(&[Misc1]);
        run(controller, Info { rumble, ..info }, None, Luna { rumble })
    },
};

struct Luna {
    rumble: bool,
}

impl Plain for Luna {
    fn read(&mut self, report: &[u8], _: Duration, Said { pad, .. }: &mut Said) -> Option<()> {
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
            // Over Bluetooth, where this button and the battery have reports of their own:
            [2, guide, ..] => press(pad, guide, &[(0x01, Guide)]),
            [4, left, ..] => pad.set_battery(running_down(left)),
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

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        if let Ask::Rumble(motors, _) = ask
            && self.rumble
        {
            // (As an Xbox One's: in percent, for so long and so many times.)
            let [low, high] = motors.map(|strength| (strength / 655) as u8);
            controller.send(&[0x03, 0x0f, 0, 0, low, high, 0xff, 0, 0xeb]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::buttons;
    use super::*;

    /// What one report leaves of another is as it was.
    #[test]
    fn a_report_of_one_button_leaves_the_rest() {
        let (mut luna, mut said) = (Luna { rumble: true }, Said::default());
        let mut read = |report: &[u8]| luna.read(report, Duration::ZERO, &mut said).map(|()| buttons(&said.pad));
        let mut whole = [0; 17];
        (whole[0], whole[14]) = (1, 0x01);
        assert_eq!(read(&whole).unwrap(), [South]);
        assert_eq!(read(&[2, 1]).unwrap(), [South, Guide]);
        assert_eq!(read(&[5, 1]), None);
    }

    #[test]
    fn a_resting_stick_is_at_rest() {
        let mut said = Said::default();
        Stadia.read(&[3, 8, 0, 0, 0x80, 1, 0xff, 0x80, 0, 255], Duration::ZERO, &mut said).unwrap();
        let axes = [Axis::LeftX, Axis::LeftY, Axis::RightX, Axis::TriggerLeft, Axis::TriggerRight].map(|axis| said.pad.axis(axis));
        assert_eq!(axes, [0.0, -1.0, 1.0, 0.0, 1.0]);
    }
}
