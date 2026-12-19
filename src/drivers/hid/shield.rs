//! NVIDIA's SHIELD controllers.

use super::controller::Said;
use super::plain::{Plain, run, wide, wide_triggers};
use super::{Controller, Kind, bytes, coarse, dpad, press, sticks};
use crate::Button::{self, *};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Finger, Info, Power};
use std::time::{Duration, Instant};

pub(super) const SHIELD: Kind = Kind {
    may_be: |info, _| {
        matches!(info.id, (VENDOR_NVIDIA, PRODUCT_NVIDIA_SHIELD_CONTROLLER_V103 | PRODUCT_NVIDIA_SHIELD_CONTROLLER_V104))
    },
    run: |controller| {
        let first = controller.listed.id.1 == PRODUCT_NVIDIA_SHIELD_CONTROLLER_V103;
        let info = Info { rumble: true, ..controller.info().named("NVIDIA SHIELD Controller").with(&[Misc1]) };
        let info = if first { Info { touchpads: vec![1], ..info.with(&[Misc2, Misc3, Touchpad]) } } else { info };
        let mut shield = Shield { first, asked: 0, motors: [0; 2], again: None, asks: controller.now(), charging: None, left: None };
        shield.command(controller, CHARGING, &[]);
        shield.wakes(controller);
        run(controller, info, None, shield)
    },
};

const BATTERY: u8 = 0x07;
const RUMBLE: u8 = 0x39;
const CHARGING: u8 = 0x3a;

/// How often to ask for the battery.
const ASKS: Duration = Duration::from_secs(60);

/// How long the second one shakes for.
const SHAKES: Duration = Duration::from_millis(500);

struct Shield {
    /// Whether it is the first one, with a touchpad.
    first: bool,
    /// How many commands it has been sent.
    asked: u8,
    motors: [u8; 2],
    /// When it has to be told again to shake.
    again: Option<Instant>,
    /// When its battery is asked for.
    asks: Instant,
    /// What it said of it.
    charging: Option<bool>,
    left: Option<u8>,
}

impl Shield {
    fn command(&mut self, controller: &mut Controller, command: u8, with: &[u8]) {
        // (macOS hangs for seconds then. The tests' controllers are none of macOS's.)
        if cfg!(target_os = "macos") && !cfg!(test) {
            return;
        }
        let mut report = [0; 33];
        report[..3].copy_from_slice(&[4, command, self.asked]);
        report[3..].iter_mut().zip(with).for_each(|(to, byte)| *to = *byte);
        self.asked = self.asked.wrapping_add(1);
        controller.send(&report);
    }

    /// Have the second one shake as it was told.
    fn shake(&mut self, controller: &mut Controller) {
        let [low, high] = self.motors;
        self.command(controller, RUMBLE, &[1, low, high]);
        self.again = (self.motors != [0; 2]).then(|| controller.now() + SHAKES);
        controller.wakes = Some(self.again.map_or(self.asks, |again| again.min(self.asks)));
    }
}

impl Plain for Shield {
    fn read(&mut self, report: &[u8], _: Duration, Said { pad, .. }: &mut Said) -> Option<()> {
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
            [2, touchpad, x, _, y, ..] => {
                press(pad, touchpad, &[(0x01, Touchpad)]);
                // (It is a triangle. This is the most of it that is as wide everywhere.)
                let across = |at: u8, from: f32, width: f32| (f32::from(at) - from) / width;
                let at = Finger { x: across(x, 112.0, 80.0), y: across(y, 64.0, 21.0), pressure: 1.0 };
                pad.touch(0, 0, (touchpad & 0x80 == 0).then_some(at));
            }
            // The second one's:
            [1, _, around, first, second, ..] if report.len() >= 23 => {
                press(pad, first, &FIRST);
                press(pad, second, &[(0x01, Start)]);
                press(pad, report[17], &[(0x02, Back), (0x01, Guide)]);
                dpad(pad, around);
                sticks(pad, [two(9)?, two(11)?, two(13)?, two(15)?].map(wide));
                wide_triggers(pad, [two(19)?, two(21)?], 0xffff);
            }
            // An answer:
            [3, command @ (CHARGING | BATTERY), _, charging, _, left, ..] => {
                if command == CHARGING { self.charging = Some(charging != 0) } else { self.left = Some(left) }
                let power = if self.charging? { Power::Charging } else { Power::Battery };
                pad.set_battery(Battery { power, percent: Some(self.left?.saturating_mul(20).min(100)) });
            }
            _ => return None,
        }
        Some(())
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        match ask {
            Ask::Rumble(motors, _) if self.first => {
                let [low, high] = coarse(motors);
                controller.send(&[1, 0, low, 0, high, 0, 0]);
            }
            Ask::Rumble(motors, _) => {
                // (They are strong.)
                self.motors = motors.map(|strength| (strength >> 11) as u8);
                self.shake(controller);
            }
            Ask::Send(command) => {
                if let Some((command, with)) = command.split_first().filter(|(_, with)| with.len() <= 30) {
                    self.command(controller, *command, with);
                }
            }
            _ => {}
        }
    }

    fn wakes(&mut self, controller: &mut Controller) {
        let now = controller.now();
        if now >= self.asks {
            self.asks = now + ASKS;
            self.command(controller, BATTERY, &[]);
        }
        controller.wakes = Some(self.asks);
        if let Some(again) = self.again {
            if now >= again { self.shake(controller) } else { controller.wakes = Some(again.min(self.asks)) }
        }
    }
}
