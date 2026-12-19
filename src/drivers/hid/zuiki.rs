//! ZUIKI's controllers: the Mascon for trains, and the Evotops.

use super::controller::Said;
use super::plain::{Plain, resting, run, wide, wide_triggers};
use super::{Controller, FIRST, GRAVITY, Kind, bytes, coarse, dpad, number, press, sticks, trigger_buttons};
use crate::Button::*;
use crate::devices::ids::*;
use crate::gamepad::{Ask, Info};
use std::collections::VecDeque;
use std::time::Duration;

pub(super) const ZUIKI: Kind = Kind {
    may_be: |info, _| {
        matches!(
            info.id,
            (VENDOR_ZUIKI, PRODUCT_ZUIKI_MASCON_PRO | PRODUCT_ZUIKI_EVOTOP_UWB_DINPUT | PRODUCT_ZUIKI_EVOTOP_PC_DINPUT | PRODUCT_ZUIKI_EVOTOP_PC_BT)
        )
    },
    run: |controller| {
        // (One that says nothing is not to be read this way.)
        let Some(first) = controller.read(FIRST)? else { return Ok(()) };
        let info = Info { rumble: true, ..controller.info() };
        let bluetooth = controller.listed.id.1 == PRODUCT_ZUIKI_EVOTOP_PC_BT;
        let (info, rate) = match controller.listed.id.1 {
            PRODUCT_ZUIKI_MASCON_PRO => (info.named("ZUIKI MASCON PRO"), None),
            PRODUCT_ZUIKI_EVOTOP_PC_DINPUT => (info, Some(200.0)),
            PRODUCT_ZUIKI_EVOTOP_UWB_DINPUT => (info, Some(100.0)),
            _ => (info.named("ZUIKI EVOTOP"), first.get(16).is_some_and(|has| *has != 0).then_some(50.0)),
        };
        let info = if let Some(rate) = rate { info.sensing(rate) } else { info };
        run(controller, info, Some(first), Zuiki { bluetooth, senses: rate.is_some(), turns: Default::default() })
    },
};

struct Zuiki {
    /// Whether it is the Evotop over Bluetooth, whose reports are others.
    bluetooth: bool,
    senses: bool,
    /// The last numbers of its gyroscope, which jump.
    turns: [VecDeque<f32>; 3],
}

impl Plain for Zuiki {
    fn read(&mut self, report: &[u8], now: Duration, said: &mut Said) -> Option<()> {
        let pad = &mut said.pad;
        if self.bluetooth {
            let [around, first, second]: [u8; 3] = bytes(report, 13)?;
            let two = |at| bytes::<2>(report, at);
            sticks(pad, [two(1)?, two(3)?, two(5)?, two(7)?].map(wide));
            wide_triggers(pad, [two(9)?, two(11)?], 0x3ff);
            // (Its directions go around from 1.)
            dpad(pad, around.wrapping_sub(1));
            press(pad, first, &[(0x01, South), (0x02, East), (0x08, West), (0x10, North), (0x40, LeftShoulder), (0x80, RightShoulder)]);
            press(pad, second, &[(0x04, Back), (0x08, Start), (0x10, Guide), (0x20, LeftStick), (0x40, RightStick)]);
        } else {
            let [first, second, around, places @ ..] = bytes::<7>(report, 0)?;
            dpad(pad, around);
            press(pad, first, &[(0x01, North), (0x02, East), (0x04, South), (0x08, West), (0x10, LeftShoulder), (0x20, RightShoulder)]);
            press(pad, second, &[(0x01, Back), (0x02, Start), (0x04, LeftStick), (0x08, RightStick), (0x10, Guide)]);
            sticks(pad, places.map(|at| resting(at, 0x7f)));
            trigger_buttons(pad, [0x40, 0x80].map(|bit| first & bit != 0));
        }
        let from = if self.bluetooth { 17 } else { 8 };
        if self.senses && report.len() >= from + 12 {
            const TURNS: f32 = 1024.0 / 32768.0 * std::f32::consts::PI / 180.0;
            const SPEEDS_UP: f32 = 8.0 / 32768.0 * GRAVITY;
            let at = |place: usize| number(report, from + place * 2);
            let turned = [at(0), at(2), -at(1)];
            let turned = std::array::from_fn(|axis| usual(&mut self.turns[axis], turned[axis] * TURNS));
            said.feels(now, turned, [at(3), at(5), -at(4)].map(|number| number * SPEEDS_UP));
        }
        Some(())
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        match ask {
            Ask::Rumble(motors, _) => {
                let [low, high] = coarse(motors);
                controller.send(&[0, 0, 0, 0, low, high, 0, 0]);
            }
            Ask::Send(report) => controller.send(&report),
            _ => {}
        }
    }
}

/// The middle one of the last eleven, now that there is another.
fn usual(last: &mut VecDeque<f32>, now: f32) -> f32 {
    last.push_back(now);
    if last.len() > 11 {
        last.pop_front();
    }
    let mut sorted: Vec<f32> = last.iter().copied().collect();
    sorted.sort_by(f32::total_cmp);
    sorted[sorted.len() / 2]
}
