//! HORI's controller for Steam.

use super::controller::Said;
use super::plain::{Plain, resting, run};
use super::{FIRST, GRAVITY, Kind, address, bytes, dpad, number, press, sticks, triggers};
use crate::Button::*;
use crate::devices::ids::*;
use crate::gamepad::{Battery, Info, Power};
use std::time::Duration;

pub(super) const HORI: Kind = Kind {
    may_be: |info, _| matches!(info.id, (VENDOR_HORI, PRODUCT_HORI_STEAM_CONTROLLER | PRODUCT_HORI_STEAM_CONTROLLER_BT)),
    run: |controller| {
        // (Over USB its address is in its reports.)
        let usb = controller.listed.id.1 == PRODUCT_HORI_STEAM_CONTROLLER;
        let first = if usb { controller.read(FIRST)? } else { None };
        let serial = first.as_deref().and_then(|report| bytes::<6>(report, 38)).map(address);
        let info = controller.info().named("Wireless HORIPAD For Steam");
        let info = info.with(&[LeftPaddle1, RightPaddle1, LeftPaddle2, RightPaddle2, Misc1, Misc3, Misc4]);
        let (rate, every) = if usb { (250.0, Duration::from_micros(4000)) } else { (120.0, Duration::from_micros(8333)) };
        let info = Info { serial: serial.or(info.serial.clone()), ..info.sensing(rate) };
        run(controller, info, first, Hori { usb, every, clock: Duration::ZERO })
    },
};

struct Hori {
    usb: bool,
    /// How often its sensors say something, which is steadier than what its own clock says.
    every: Duration,
    clock: Duration,
}

impl Plain for Hori {
    fn read(&mut self, report: &[u8], _: Duration, said: &mut Said) -> Option<()> {
        let pad = &mut said.pad;
        let [0 | 7, places @ .., first, second, third, right, left] = bytes::<10>(report, 0)? else { return None };
        sticks(pad, places.map(|at| resting(at, 0x80)));
        dpad(pad, first & 0x0f);
        press(pad, first, &[(0x10, South), (0x20, East), (0x40, Misc1), (0x80, West)]);
        press(pad, second, &[(0x01, North), (0x02, LeftPaddle2), (0x04, LeftShoulder), (0x08, RightShoulder), (0x40, Back), (0x80, Start)]);
        press(pad, third, &[(0x01, Guide), (0x02, LeftStick), (0x04, RightStick), (0x08, RightPaddle2)]);
        // (The sticks feel a thumb on them.)
        press(pad, third, &[(0x10, Misc3), (0x20, Misc4), (0x40, LeftPaddle1), (0x80, RightPaddle1)]);
        triggers(pad, [left, right]);
        if let Some(left) = report.get(24) {
            let power = if left & 0x10 != 0 {
                Power::Charging
            } else if self.usb {
                Power::Charged
            } else {
                Power::Battery
            };
            pad.set_battery(Battery { power, percent: Some(((left & 0x0f) * 10).min(100)) });
        }
        if report.len() >= 24 {
            const FASTEST: f32 = 2048.0 * std::f32::consts::PI / 180.0;
            const HARDEST: f32 = 8.0 * GRAVITY;
            let turned = |at| ((32768.0 - number(report, at)) / 65535.0).clamp(0.0, 1.0) * 2.0 * FASTEST - FASTEST;
            let sped_up = |at| number(report, at) * (HARDEST / 32768.0);
            self.clock += self.every;
            said.feels(self.clock, [turned(16), turned(12), turned(14)], [sped_up(22), -sped_up(20), sped_up(18)]);
        }
        Some(())
    }
}
