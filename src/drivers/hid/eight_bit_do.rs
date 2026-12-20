//! 8BitDo's controllers, as they report to a program that asks them to.

use super::controller::Said;
use super::plain::{Plain, resting, run};
use super::{Controller, GRAVITY, Gone, Kind, address, bytes, coarse, dpad, number, press, sticks, trigger_buttons, triggers};
use crate::Button::{self, *};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Info, Labels, Power};
use std::time::Duration;

pub(super) const EIGHT_BIT_DO: Kind = Kind {
    may_be: |info, _| info.id.0 == VENDOR_8BITDO && Model::of(info.id.1).is_some(),
    run: |controller| Model::of(controller.listed.id.1).map_or(Ok(()), |model| eight_bit_do(controller, model)),
};

type Buttons = &'static [(u8, Button)];

const PLACES: Buttons = &[(0x01, South), (0x02, East), (0x08, West), (0x10, North)];
const LETTERS: Buttons = &[(0x01, East), (0x02, South), (0x08, North), (0x10, West)];

struct Model {
    /// If the one it gives itself isn't it.
    name: Option<&'static str>,
    /// The four buttons. Some have them by their letters, A to the east.
    round: Buttons,
    back: Buttons,
    /// Those that have a byte of their own.
    top: Buttons,
    /// How often its sensors say something: over Bluetooth, and over USB without a clock of their own and with one.
    rates: [u32; 3],
}

impl Model {
    fn of(product: u16) -> Option<Model> {
        const BACK: Buttons = &[(0x20, LeftPaddle1), (0x04, RightPaddle1)];
        const BACK_UNDER_TOP: Buttons = &[(0x20, LeftPaddle2), (0x04, RightPaddle2)];
        const TOP: Buttons = &[(0x01, LeftPaddle1), (0x02, RightPaddle1)];
        let model = |name, round, back, top, rates| Some(Model { name, round, back, top, rates });
        match product {
            PRODUCT_8BITDO_SF30_PRO | PRODUCT_8BITDO_SF30_PRO_BT => model(Some("8BitDo SF30 Pro"), LETTERS, &[], &[], [70, 100, 200]),
            PRODUCT_8BITDO_SN30_PRO | PRODUCT_8BITDO_SN30_PRO_BT => model(Some("8BitDo SN30 Pro"), LETTERS, &[], &[], [70, 100, 200]),
            PRODUCT_8BITDO_PRO_2 | PRODUCT_8BITDO_PRO_2_BT => model(Some("8BitDo Pro 2"), LETTERS, BACK, &[], [85, 100, 200]),
            PRODUCT_8BITDO_PRO_3 => model(Some("8BitDo Pro 3"), LETTERS, BACK_UNDER_TOP, TOP, [85, 100, 200]),
            PRODUCT_8BITDO_ULTIMATE2_WIRELESS => model(None, PLACES, BACK_UNDER_TOP, TOP, [120, 1000, 1000]),
            PRODUCT_8BITDO_ULTIMATE3 => model(None, PLACES, &[], &[], [120; 3]),
            _ => None,
        }
    }
}

fn eight_bit_do(controller: &mut Controller, model: Model) -> Result<(), Gone> {
    let (mut pad, mut serial, mut first) = (EightBitDo::new(model), None, None);
    // Asking for this switches one to its whole reports. (One has them anyhow, unless its firmware is the first.)
    match controller.listed.id.1 {
        PRODUCT_8BITDO_ULTIMATE2_WIRELESS => {
            first = controller.read(Duration::from_millis(240))?;
            pad.has_all(first.as_ref().is_some_and(|report| report.len() >= 34));
        }
        PRODUCT_8BITDO_ULTIMATE3 => {
            pad.has_all(true);
            pad.stamps = true;
            if let Some(answer) = insist(controller, 0x30)? {
                let has = |at: usize| answer.get(at).copied().unwrap_or_default();
                pad.rumble = has(3) != 0;
                pad.trigger_rumble = has(3) & 2 != 0;
                (pad.senses, pad.stamps) = (has(4) != 0, has(4) != 0);
                serial = bytes::<6>(&answer, 11).map(|serial| (serial, serial[0]));
            }
        }
        _ => {
            if let Some(answer) = insist(controller, 0x06)? {
                pad.has_all(true);
                pad.stamps = answer.get(13) == Some(&0xaa);
                serial = bytes::<6>(&answer, 5).filter(|_| answer.len() >= 12).map(|serial| (serial, serial[5]));
            }
        }
    }
    let serial = serial.filter(|(_, there)| *there != 0).map(|(serial, _)| address(serial.into_iter().rev()));

    let info = controller.info();
    let info = if let Some(name) = pad.model.name { info.named(name) } else { info };
    let more: Vec<Button> = [pad.model.back, pad.model.top].concat().into_iter().map(|(_, button)| button).collect();
    let labels = if pad.model.round == LETTERS { Some(Labels::Nintendo) } else { info.labels };
    let mut info = Info { labels, serial: serial.or(info.serial.clone()), rumble: pad.rumble, trigger_rumble: pad.trigger_rumble, ..info.with(&more) };
    if pad.senses {
        let [bluetooth, usb, stamped] = pad.model.rates;
        let rate = if controller.listed.bluetooth {
            bluetooth
        } else if pad.stamps {
            stamped
        } else {
            usb
        };
        pad.every = Duration::from_nanos(1_000_000_000 / u64::from(rate));
        info = info.sensing(rate as f32);
    }
    run(controller, info, first, pad)
}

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

struct EightBitDo {
    model: Model,
    rumble: bool,
    trigger_rumble: bool,
    /// What its motors and its triggers' were told last, as one report has both.
    motors: [[u8; 2]; 2],
    powered: bool,
    senses: bool,
    /// Whether somebody wants to know.
    asked: bool,
    /// Whether it says when its sensors felt something.
    stamps: bool,
    stamp: Option<u32>,
    /// How long after the last its sensors say something, and the time by that.
    every: Duration,
    clock: Duration,
}

impl EightBitDo {
    fn new(model: Model) -> EightBitDo {
        EightBitDo {
            model,
            rumble: false,
            trigger_rumble: false,
            motors: [[0; 2]; 2],
            powered: false,
            senses: false,
            asked: false,
            stamps: false,
            stamp: None,
            every: Duration::ZERO,
            clock: Duration::ZERO,
        }
    }

    /// Whether it has what one with newer firmware has.
    fn has_all(&mut self, all: bool) {
        (self.rumble, self.powered, self.senses) = (all, all, all);
    }

    /// How its sensors felt it move.
    fn feels(&mut self, report: &[u8], said: &mut Said) -> Option<()> {
        const TURNS: f32 = 2000.0 * std::f32::consts::PI / 180.0 / 32767.0;
        const SPEEDS_UP: f32 = GRAVITY / 4096.0;
        let _: [u8; 12] = bytes(report, 15)?;
        if self.stamps {
            let stamp = u32::from_le_bytes(bytes(report, 27)?);
            let since = self.stamp.replace(stamp).filter(|last| *last != 0).map(|last| stamp.wrapping_sub(last));
            // (Any longer, and it has been somewhere else.)
            if let Some(since) = since.filter(|since| *since < 100_000) {
                self.every = Duration::from_micros(since.into());
            }
        }
        // (Its axes point to the front, the left and up.)
        let at = |from: usize, scale: f32| [-number(report, from + 2) * scale, number(report, from + 4) * scale, -number(report, from) * scale];
        said.feels(self.clock, at(21, TURNS), at(15, SPEEDS_UP));
        self.clock += self.every;
        Some(())
    }
}

impl Plain for EightBitDo {
    fn read(&mut self, report: &[u8], _: Duration, said: &mut Said) -> Option<()> {
        const SECOND: Buttons = &[(0x10, Guide), (0x04, Back), (0x08, Start), (0x20, LeftStick), (0x40, RightStick)];
        const SHOULDERS: Buttons = &[(0x40, LeftShoulder), (0x80, RightShoulder)];
        let pad = &mut said.pad;
        match *report {
            // Before its firmware had the whole reports:
            [first, second, around, left_x, left_y, right_x, right_y, _, _] => {
                [self.model.round, SHOULDERS].into_iter().for_each(|buttons| press(pad, first, buttons));
                press(pad, second, SECOND);
                dpad(pad, around);
                sticks(pad, [left_x, left_y, right_x, right_y].map(|at| resting(at, 0x7f)));
                trigger_buttons(pad, [0x01, 0x02].map(|bit| second & bit != 0));
            }
            [1 | 3 | 4, around, left_x, left_y, right_x, right_y, right, left, first, second, ref more @ ..] => {
                [self.model.round, SHOULDERS, self.model.back].into_iter().for_each(|buttons| press(pad, first, buttons));
                press(pad, second, SECOND);
                if let Some(top) = more.first() {
                    press(pad, *top, self.model.top);
                }
                dpad(pad, around);
                sticks(pad, [left_x, left_y, right_x, right_y].map(|at| resting(at, 0x7f)));
                triggers(pad, [left, right]);
                if let Some(left) = report.get(14).filter(|_| self.powered) {
                    let percent = left & 0x7f;
                    let power = match left >> 7 {
                        _ if percent == 100 => Power::Charged,
                        0 => Power::Battery,
                        _ => Power::Charging,
                    };
                    pad.set_battery(Battery { power, percent: Some(percent.min(100)) });
                }
                if self.asked {
                    self.feels(report, said);
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        match ask {
            Ask::Rumble(motors, _) if self.rumble => self.motors[0] = coarse(motors),
            Ask::RumbleTriggers(motors, _) if self.trigger_rumble => self.motors[1] = coarse(motors),
            Ask::Sensors(wanted) => {
                self.asked = wanted && self.senses;
                return;
            }
            _ => return,
        }
        controller.send(&[&[0x05], self.motors.as_flattened()].concat());
    }
}
