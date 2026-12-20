//! Controllers that speak SInput, an open protocol that has them say what parts they have
//! (<https://docs.handheldlegend.com/s/sinput>).

use super::controller::Said;
use super::plain::{Plain, run};
use super::{Controller, GRAVITY, Gone, Kind, STICKS, TRIGGERS, address, bytes, coarse, number, place, trigger_buttons};
use crate::devices::PadType;
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Finger, Info, Labels, Light, Power, Sensor, SensorInfo};
use crate::mapping::{Output, Span};
use crate::pads::Pad;
use crate::{Axis, Button, Button::*};
use std::time::Duration;

pub(super) const SINPUT: Kind = Kind {
    may_be: |info, _| {
        matches!(
            info.id,
            (
                VENDOR_RASPBERRYPI,
                PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC
                    | PRODUCT_HANDHELDLEGEND_PROGCC
                    | PRODUCT_HANDHELDLEGEND_GCULTIMATE
                    | PRODUCT_BONZIRICHANNEL_FIREBIRD
                    | PRODUCT_VOIDGAMING_PS4FIREBIRD
            ) | (VENDOR_ANDGAMER, PRODUCT_VOIDGAMING_GENESIS_SINPUT)
        )
    },
    run: sinput,
};

fn sinput(controller: &mut Controller) -> Result<(), Gone> {
    let mut ask = [0; 48];
    ask[..2].copy_from_slice(&[0x03, 0x02]);
    // (It may not listen at once.)
    if !(0..8).any(|_| controller.write(&ask).is_ok()) {
        return Ok(());
    }
    let answer = controller.hear(Duration::from_millis(100), |report| {
        if report.len() == 64 && report.starts_with(&[0x02, 0x02]) { bytes::<24>(report, 2) } else { None }
    })?;
    let Some(answer) = answer else { return Ok(()) };
    let parts = Parts::new(answer[2], [answer[13], answer[14], answer[15]]);
    let (has, word) = (|bit: u8| answer[2] & bit != 0, |at: usize| u16::from_le_bytes([answer[at], answer[at + 1]]));

    const TYPES: [PadType; 12] = {
        use PadType::*;
        [Standard, Standard, Xbox360, XboxOne, Ps3, Ps4, Ps5, SwitchPro, JoyConLeft, JoyConRight, JoyConPair, GameCube]
    };
    let info = controller.info().typed(TYPES.get(usize::from(answer[4])).copied().unwrap_or_default());
    let info = match controller.listed.id.1 {
        PRODUCT_HANDHELDLEGEND_GCULTIMATE => info.named("HHL GC Ultimate"),
        PRODUCT_HANDHELDLEGEND_PROGCC => info.named("HHL ProGCC"),
        PRODUCT_VOIDGAMING_PS4FIREBIRD => info.named("Void Gaming PS4 FireBird"),
        PRODUCT_VOIDGAMING_GENESIS_SINPUT => info.named("Void Gaming Void GENESIS"),
        PRODUCT_BONZIRICHANNEL_FIREBIRD => info.named("Bonziri FireBird"),
        _ => info,
    };
    let mut guid = info.guid.with_version(parts.styles);
    guid.0[15] = answer[5];
    // (Two touchpads have one finger each.)
    let touchpads = match answer[16] {
        _ if answer[3] & 0x01 == 0 => vec![],
        0 | 1 => vec![answer[17]],
        _ => vec![1, 1],
    };
    let sensors = [(0x08, Sensor::Gyroscope), (0x04, Sensor::Accelerometer)].into_iter().filter(|(bit, _)| has(*bit));
    let rate = 1_000_000.0 / f32::from(word(6));
    let mut buttons: Vec<Button> = parts.buttons.iter().map(|(.., button)| *button).collect();
    buttons.sort_by_key(|button| *button as usize);
    let info = Info {
        guid,
        serial: Some(address(answer[18..].iter().copied())),
        buttons,
        axes: parts.axes(),
        touchpads: touchpads.clone(),
        sensors: sensors.map(|(_, sensor)| SensorInfo { sensor, rate }).collect(),
        rumble: has(0x01),
        light: if answer[3] & 0x02 != 0 { Light::Color } else { Light::None },
        player_light: has(0x02),
        labels: Some(match answer[5] >> 5 {
            2 => Labels::GameCube,
            3 => Labels::Nintendo,
            4 => Labels::PlayStation,
            _ => Labels::Xbox,
        }),
        ..info
    };
    let scales = [
        f32::from(word(10)) / 32768.0 * std::f32::consts::PI / 180.0,
        f32::from(word(8)) / 32768.0 * GRAVITY,
    ];
    let does = [has(0x01), has(0x02), answer[3] & 0x02 != 0];
    run(controller, info, None, SInput { parts, touchpads, turns: has(0x08), speeds_up: has(0x04), scales, does, stamp: 0, clock: Duration::ZERO })
}

struct SInput {
    parts: Parts,
    touchpads: Vec<u8>,
    /// Whether it has either sensor, and what each step of theirs is.
    turns: bool,
    speeds_up: bool,
    scales: [f32; 2],
    /// Whether it rumbles, and has lights for its player and one of a color.
    does: [bool; 3],
    /// When its sensors felt something last, by its own clock.
    stamp: u32,
    clock: Duration,
}

impl Plain for SInput {
    fn read(&mut self, report: &[u8], _: Duration, said: &mut Said) -> Option<()> {
        let pad = &mut said.pad;
        self.parts.held(pad, report)?;
        let percent = Some(report[2].min(100));
        match report[1] {
            1 => pad.set_battery(Battery { power: Power::Wired, percent: None }),
            2 => pad.set_battery(Battery { power: Power::Charging, percent }),
            3 => pad.set_battery(Battery { power: Power::Charged, percent: Some(100) }),
            4 => pad.set_battery(Battery { power: Power::Battery, percent }),
            _ => {}
        }
        let fingers = match *self.touchpads {
            [] => &[][..],
            [0 | 1] => &[(0, 0, 35)],
            [_] => &[(0, 0, 35), (0, 1, 41)],
            _ => &[(0, 0, 35), (1, 0, 41)],
        };
        for (touchpad, finger, at) in fingers {
            let pressure = bytes(report, at + 4).map_or(0, u16::from_le_bytes);
            let across = |at| number(report, at) / 65536.0 + 0.5;
            let touch = Finger { x: across(*at), y: across(at + 2), pressure: f32::from(pressure) / 32768.0 };
            pad.touch(*touchpad, *finger, (pressure > 0).then_some(touch));
        }
        if let Some(stamp) = bytes(report, 19).map(u32::from_le_bytes) {
            self.clock += Duration::from_micros(stamp.wrapping_sub(std::mem::replace(&mut self.stamp, stamp)).into());
            // (Its axes point to the front, the left and up.)
            let at = |from: usize, scale: f32| [-number(report, from) * scale, number(report, from + 4) * scale, -number(report, from + 2) * scale];
            if self.turns {
                said.turns(self.clock, at(29, self.scales[0]));
            }
            if self.speeds_up {
                said.speeds_up(self.clock, at(23, self.scales[1]));
            }
        }
        Some(())
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        let [rumble, players, light] = self.does;
        let mut report = match ask {
            Ask::Rumble(motors, _) if rumble => {
                let [low, high] = coarse(motors);
                vec![0x03, 0x01, 0x02, low, 0, high, 0]
            }
            Ask::Player(player) if players => vec![0x03, 0x03, player.map_or(0, |player| player.saturating_add(1))],
            Ask::Light([red, green, blue]) if light => vec![0x03, 0x04, red, green, blue],
            _ => return,
        };
        report.resize(48, 0);
        controller.send(&report);
    }
}

/// What a controller has.
#[derive(Debug, PartialEq)]
struct Parts {
    left_stick: bool,
    right_stick: bool,
    /// Which triggers say how far they are pressed.
    triggers: [bool; 2],
    /// Whether they are buttons only.
    trigger_buttons: bool,
    /// Its buttons, by their byte and bit.
    buttons: Vec<(usize, u8, Button)>,
    /// All of that as a number, which its id has for its version.
    styles: u16,
}

impl Parts {
    /// By what a controller says it has, and which buttons, whose first byte every one has all of.
    fn new(has: u8, [second, third, fourth]: [u8; 3]) -> Parts {
        let (left_stick, right_stick) = (has & 0x10 != 0, has & 0x20 != 0);
        let triggers = [has & 0x40 != 0, has & 0x80 != 0];
        let (analog, pressed) = (triggers != [false; 2], second & 0x30 != 0);

        let mut buttons = vec![(0, 0x01, South), (0, 0x02, East), (0, 0x04, West), (0, 0x08, North)];
        buttons.extend([(0, 0x10, DPadUp), (0, 0x20, DPadDown), (0, 0x40, DPadLeft), (0, 0x80, DPadRight), (2, 0x01, Start)]);
        let mut add = |there: bool, more: &[(usize, u8, Button)]| if there { buttons.extend(more) };
        add(left_stick, &[(1, 0x01, LeftStick)]);
        add(right_stick, &[(1, 0x02, RightStick)]);
        match second & 0x0c {
            0x0c => add(true, &[(1, 0x04, LeftShoulder), (1, 0x08, RightShoulder)]),
            // (An only one is the left, wherever it is.)
            only => add(only != 0, &[(1, only, LeftShoulder)]),
        }
        let paddles = second & 0xc0 != 0;
        add(paddles, &[(1, 0x40, LeftPaddle1), (1, 0x80, RightPaddle1)]);
        add(paddles && third & 0x30 != 0, &[(2, 0x10, LeftPaddle2), (2, 0x20, RightPaddle2)]);
        // (One that has any of these has those before it too.)
        add(third & 0x0e != 0, &[(2, 0x02, Back)]);
        add(third & 0x0c != 0, &[(2, 0x04, Guide)]);
        add(third & 0x08 != 0, &[(2, 0x08, Misc1)]);
        add(third & 0x40 != 0, &[(2, 0x40, Touchpad)]);

        // Those without a name come first, then the clicks at the triggers' ends, and the second touchpad.
        const MORE: [Button; 5] = [Misc2, Misc3, Misc4, Misc5, Misc6];
        let unnamed = match fourth & 0x0f {
            0x01 => 1,
            0x03 => 2,
            0x07 => 3,
            0x0f => 4,
            _ => 0,
        };
        add(true, &std::array::from_fn::<_, 4, _>(|at| (3, 1 << at, MORE[at]))[..unnamed]);
        let clicks = analog && pressed;
        // (The clicks are the third and the fourth if they can be, as on a GameCube's.)
        let mut left = MORE.into_iter().skip(if clicks { unnamed.max(1) } else { unnamed });
        let rest = [(1, 0x10, clicks), (1, 0x20, clicks), (2, 0x80, third & 0xc0 == 0xc0)];
        for ((byte, bit, _), button) in rest.into_iter().filter(|(.., there)| *there).zip(&mut left) {
            add(true, &[(byte, bit, button)]);
        }
        // Which way it has each, and how many ways there are.
        let touches = third >> 6 & 3;
        let styles = [
            (usize::from(left_stick) + usize::from(right_stick) * 2, 4),
            ((second & 0x0c).count_ones() as usize, 3),
            (usize::from(analog) + usize::from(pressed) * 2, 4),
            (if paddles { 1 + usize::from(third & 0x30 != 0) } else { 0 }, 3),
            ((third & 0x0e).checked_ilog2().unwrap_or(0) as usize, 4),
            (if touches & 1 != 0 { usize::from(touches).div_ceil(2) } else { 0 }, 3),
            (unnamed, 5),
        ];
        let styles = styles.into_iter().fold(0, |all, (style, ways)| all * ways + style) as u16;
        Parts { left_stick, right_stick, triggers, trigger_buttons: pressed && !analog, buttons, styles }
    }

    fn axes(&self) -> Vec<Axis> {
        let has = [self.left_stick, self.right_stick, self.trigger_buttons || self.triggers != [false; 2]];
        let axes = STICKS.into_iter().chain(TRIGGERS).enumerate().filter(|(at, _)| has[at / 2]);
        axes.map(|(_, axis)| axis).collect()
    }

    fn held(&self, pad: &mut Pad, report: &[u8]) -> Option<()> {
        let [0x01, _, _, held @ ..] = bytes::<7>(report, 0)? else { return None };
        let at = |place: usize| Some(i32::from(i16::from_le_bytes(bytes(report, place)?)));
        self.buttons.iter().for_each(|(byte, bit, button)| pad.set(*button, held[*byte] & bit != 0));
        for (there, axes, from) in [(self.left_stick, [Axis::LeftX, Axis::LeftY], 7), (self.right_stick, [Axis::RightX, Axis::RightY], 11)] {
            if there {
                pad.set_axis(axes[0], place(at(from)?));
                pad.set_axis(axes[1], place(at(from + 2)?));
            }
        }
        if self.trigger_buttons {
            trigger_buttons(pad, [held[1] & 0x10 != 0, held[1] & 0x20 != 0]);
        }
        for ((axis, there), from) in TRIGGERS.into_iter().zip(self.triggers).zip([15, 17]) {
            if there {
                pad.set_axis(axis, (at(from)? + 0x8000) as f32 / 65535.0);
            }
        }
        Some(())
    }
}

/// The buttons in the order of their numbers, where triggers that are buttons have some too, and the axes, of one that
/// has these [`Parts::styles`]. (There are more buttons than names for them, and those without one have a number too.)
pub fn numbers(mut styles: u16) -> (Vec<Option<Output>>, Vec<Axis>) {
    let mut style = |ways: u16| {
        let style = usize::from(styles % ways);
        styles /= ways;
        style
    };
    let (unnamed, touches, meta, paddles, trigger, bumpers, sticks) = (style(5), style(3), style(4), style(3), style(4), style(3), style(4));
    let (left, right) = (sticks & 1 != 0, sticks & 2 != 0);
    const UNNAMED: [Button; 5] = [Misc2, Misc3, Misc4, Misc5, Misc6];
    let mut more = UNNAMED.into_iter().skip(if trigger == 3 { unnamed.max(1) } else { unnamed });

    let mut has: Vec<Option<Output>> = Vec::new();
    let mut add = |buttons: &[Button]| has.extend(buttons.iter().map(|button| Some(Output::Press(*button))));
    add(&[South, East, West, North]);
    add(if left { &[LeftStick] } else { &[] });
    add(if right { &[RightStick] } else { &[] });
    add(&[LeftShoulder, RightShoulder][..bumpers]);
    match trigger {
        2 => has.extend(TRIGGERS.map(|axis| Some(Output::Move(axis, Span::Whole)))),
        3 => has.extend([more.next(), more.next()].map(|button| button.map(Output::Press))),
        _ => {}
    }
    let mut add = |buttons: &[Button]| has.extend(buttons.iter().map(|button| Some(Output::Press(*button))));
    add(if paddles > 0 { &[LeftPaddle1, RightPaddle1] } else { &[] });
    add(&[Start]);
    add(&[Back, Guide, Misc1][..meta]);
    add(if paddles > 1 { &[LeftPaddle2, RightPaddle2] } else { &[] });
    add(if touches > 0 { &[Touchpad] } else { &[] });
    if touches > 1 {
        has.push(more.next().map(Output::Press));
    }
    has.extend(UNNAMED[..unnamed].iter().map(|button| Some(Output::Press(*button))));

    let axes = [(left, [Axis::LeftX, Axis::LeftY]), (right, [Axis::RightX, Axis::RightY]), (trigger & 1 != 0, TRIGGERS)];
    (has, axes.into_iter().filter(|(there, _)| *there).flat_map(|(_, axes)| axes).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What one has by its styles is what it has.
    #[test]
    fn all_it_has_is_numbered() {
        for has in (0..=0xff).step_by(0x10) {
            for buttons in (0..0x1_0000_u32).step_by(7) {
                let parts = Parts::new(has, [buttons as u8, (buttons >> 8) as u8, (buttons >> 13) as u8]);
                let (numbered, axes) = numbers(parts.styles);
                let d_pad = |button: &Button| matches!(button, DPadUp | DPadDown | DPadLeft | DPadRight);
                let missing = parts.buttons.iter().map(|(.., button)| *button).find(|button| !d_pad(button) && !numbered.contains(&Some(Output::Press(*button))));
                assert_eq!(missing, None, "{has:x}, {buttons:x}: {numbered:?}");
                let turned = |axis: &Axis| axes.contains(axis) || numbered.contains(&Some(Output::Move(*axis, Span::Whole)));
                assert!(parts.axes().iter().all(turned), "{has:x}, {buttons:x}: {axes:?}");
            }
        }
    }

    #[test]
    fn a_controller_has_what_it_says() {
        let button = |parts: &Parts, byte, bit| parts.buttons.iter().find(|part| (part.0, part.1) == (byte, bit)).map(|part| part.2);
        // A GameCube's: the triggers' clicks leave the second place free.
        let gamecube = Parts::new(0xf0, [0x38, 0x01, 0]);
        assert_eq!([button(&gamecube, 1, 0x10), button(&gamecube, 1, 0x20)], [Some(Misc3), Some(Misc4)]);
        assert_eq!((button(&gamecube, 1, 0x08), button(&gamecube, 2, 0x02)), (Some(LeftShoulder), None));
        // A small one, whose triggers are buttons.
        let small = Parts::new(0, [0x3c, 0x03, 0]);
        assert!(small.trigger_buttons && !small.left_stick && button(&small, 1, 0x10).is_none());
        // One with more than there are places for.
        let full = Parts::new(0xf0, [0xff, 0xff, 0x0f]);
        assert_eq!([button(&full, 3, 0x08), button(&full, 1, 0x10), button(&full, 1, 0x20)], [Some(Misc5), Some(Misc6), None]);
    }
}
