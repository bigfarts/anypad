//! The PlayStation 3's controllers, and the other makers' that say they are one.

use super::controller::Said;
use super::plain::{Plain, run};
use super::playstation::may_say_so;
use super::{Controller, GRAVITY, Gone, Kind, bytes, coarse, dpad, press, stick, sticks, trigger_buttons, triggers};
use crate::Button::*;
use crate::devices::PadType;
use crate::devices::ids::*;
use crate::gamepad::{Ask, Connection, Info, Sensor, SensorInfo};
use crate::pads::Pad;
use std::time::Duration;

pub(super) const DUALSHOCK_3: Kind = Kind {
    // (Linux reads them better itself, and Windows doesn't let them be read this way.)
    may_be: |info, _| cfg!(target_os = "macos") && matches!(info.id, (VENDOR_SONY, PRODUCT_SONY_DS3) | (VENDOR_SHANWAN, PRODUCT_SHANWAN_DS3)),
    run: dualshock_3,
};

pub(super) const OTHERS: Kind = Kind {
    may_be: |info, pad_type| {
        info.id == CHILLSTREAM || (pad_type == PadType::Ps3 && info.id.0 != VENDOR_SONY) || may_say_so(info.id, pad_type)
    },
    run: |controller| {
        if controller.listed.id != CHILLSTREAM && !says_so(controller) {
            return Ok(());
        }
        let cyborg = controller.listed.id == (VENDOR_SAITEK, PRODUCT_SAITEK_CYBORG_V3);
        let info = Info { sensors: vec![ACCELEROMETER], ..controller.info().typed(PadType::Ps3) };
        let info = match controller.listed.id {
            CHILLSTREAM => info.named("Logitech ChillStream"),
            // (Its USB device is a dongle.)
            (VENDOR_SWITCH, PRODUCT_SWITCH_RETRO_CONTROLLER) => Info { connection: Connection::Wireless, ..info },
            _ => info,
        };
        run(controller, info, None, Others { cyborg })
    },
};

const ACCELEROMETER: SensorInfo = SensorInfo { sensor: Sensor::Accelerometer, rate: 100.0 };

/// How hard one felt it, whose middle is at 511 or near it.
fn felt(number: i16, middle: f32) -> f32 {
    (f32::from(number) - middle) / 113.0 * GRAVITY
}

const CHILLSTREAM: (u16, u16) = (VENDOR_LOGITECH, PRODUCT_LOGITECH_CHILLSTREAM);

/// Ask a controller if it is one of these.
fn says_so(controller: &mut Controller) -> bool {
    // (Some don't number their reports, and answer with a 0 before the rest.)
    [(3, 8), (0, 9)].into_iter().any(|(number, length)| {
        controller.feature(number, 64).is_ok_and(|answer| answer.len() == length && answer[2] == 0x26)
    })
}

fn dualshock_3(controller: &mut Controller) -> Result<(), Gone> {
    // It says nothing till it is told to: over Bluetooth by this, and over USB by being asked for two reports.
    if controller.listed.bluetooth {
        let _ = controller.set_feature(&[0xf4, 0x42, 0x03, 0x00, 0x00]);
    } else {
        let (Ok(_), Ok(answer)) = (controller.feature(0xf2, 17), controller.feature(0xf5, 8)) else { return Ok(()) };
        let shanwans = matches!(controller.listed.id.0, VENDOR_SHANWAN | VENDOR_SHANWAN_ALT)
            || controller.listed.name().to_ascii_lowercase().starts_with("shanwan");
        // (ShanWan's may rumble without end if they are sent anything.)
        if !shanwans {
            let _ = controller.write(&answer[..1]);
        }
    }
    // (Its lights blink till it has said something, whatever they are told.)
    let first = controller.hear(Duration::from_secs(1), |report| held(&mut Pad::default(), report).map(|()| report.to_vec()))?;
    let info = Info { rumble: true, player_light: true, sensors: vec![ACCELEROMETER], ..controller.info().typed(PadType::Ps3).named("PS3 Controller") };
    run(controller, info, first, DualShock3 { motors: [0; 2], player: None })
}

struct DualShock3 {
    motors: [u8; 2],
    player: Option<u8>,
}

impl Plain for DualShock3 {
    fn read(&mut self, report: &[u8], now: Duration, said: &mut Said) -> Option<()> {
        held(&mut said.pad, report)?;
        if let Some([a, b, c, d, e, f]) = bytes(report, 41) {
            let [x, z, y] = [[a, b], [c, d], [e, f]].map(|number| felt(i16::from_be_bytes(number), 511.0));
            said.speeds_up(now, [x, -y, -z]);
        }
        Some(())
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        // (How long each light goes on and off, which is all the time.)
        const ON: [u8; 5] = [0xff, 0x27, 0x10, 0x00, 0x32];
        let report = match ask {
            Ask::Rumble(motors, _) => {
                self.motors = coarse(motors);
                None
            }
            Ask::Player(player) => {
                self.player = player;
                None
            }
            Ask::Send(report) => Some(report),
            _ => return,
        };
        let mut report = [vec![0x01], report.unwrap_or_else(|| {
            let [low, high] = self.motors;
            // (The motor for high sounds is only on or off. The first of these bits is none of the four lights.)
            let lights = self.player.map_or(0x01, |player| 0x02 << (player % 4));
            [&[0x01, 0xff, u8::from(high != 0), 0xff, low, 0, 0, 0, 0, lights], &ON.repeat(4)[..]].concat()
        })].concat();
        report.resize(49, 0);
        controller.send(&report);
    }
}

fn held(pad: &mut Pad, report: &[u8]) -> Option<()> {
    // A converter's, for a PlayStation 2's controllers:
    if let [right_x, right_y, left_x, left_y, first, second, _] = *report {
        sticks(pad, [left_x, left_y, right_x, right_y].map(stick));
        trigger_buttons(pad, [second & 0x04 != 0, second & 0x08 != 0]);
        dpad(pad, first & 0x0f);
        press(pad, first, &[(0x10, North), (0x20, East), (0x40, South), (0x80, West)]);
        press(pad, second, &[(0x01, LeftShoulder), (0x02, RightShoulder), (0x10, Back), (0x20, Start), (0x40, LeftStick), (0x80, RightStick)]);
        return Some(());
    }
    let [1, mark, first, second, third] = bytes(report, 0)? else { return None };
    // (This marks one that isn't to be taken.)
    if mark == 0xff {
        return None;
    }
    sticks(pad, bytes(report, 6)?.map(stick));
    triggers(pad, bytes(report, 18)?);
    press(pad, first, &[(0x01, Back), (0x02, LeftStick), (0x04, RightStick), (0x08, Start)]);
    press(pad, first, &[(0x10, DPadUp), (0x20, DPadRight), (0x40, DPadDown), (0x80, DPadLeft)]);
    press(pad, second, &[(0x04, LeftShoulder), (0x08, RightShoulder), (0x10, North), (0x20, East), (0x40, South), (0x80, West)]);
    press(pad, third, &[(0x01, Guide)]);
    Some(())
}

/// Another maker's.
struct Others {
    /// Saitek's, which has its d-pad only in how hard each way is pressed.
    cyborg: bool,
}

impl Plain for Others {
    fn read(&mut self, report: &[u8], now: Duration, said: &mut Said) -> Option<()> {
        others(&mut said.pad, report, self.cyborg)?;
        if let Some([a, b, c, d, e, f]) = bytes(report, 19) {
            said.speeds_up(now, [[a, b], [c, d], [e, f]].map(|number| -felt(i16::from_le_bytes(number), 512.0)));
        }
        Some(())
    }
}

fn others(pad: &mut Pad, report: &[u8], cyborg: bool) -> Option<()> {
    // (The ChillStream's are a byte shorter: its d-pad is in with the buttons, and it has no guide button.)
    let (first, second, around, rest) = match *report {
        [first, second, ref rest @ ..] if rest.len() == 16 => (first, second & 0x0f, second >> 4, rest),
        [first, second, around, ref rest @ ..] if rest.len() >= 16 => (first, second, around & 0x0f, rest),
        _ => return None,
    };
    sticks(pad, bytes(rest, 0)?.map(stick));
    let [left, right] = bytes(rest, 14)?;
    // (Some have their triggers as buttons only. The ChillStream has no such bits.)
    let pressed = |at: u8, bit: u8| if report.len() > 18 && first & bit != 0 { 255 } else { at };
    triggers(pad, [pressed(left, 0x40), pressed(right, 0x80)]);
    press(pad, first, &[(0x01, West), (0x02, South), (0x04, East), (0x08, North), (0x10, LeftShoulder), (0x20, RightShoulder)]);
    press(pad, second, &[(0x01, Back), (0x02, Start), (0x04, LeftStick), (0x08, RightStick), (0x10, Guide)]);
    if cyborg {
        let ways: [u8; 4] = bytes(rest, 4)?;
        [DPadRight, DPadLeft, DPadUp, DPadDown].into_iter().zip(ways).for_each(|(way, force)| pad.set(way, force != 0));
    } else {
        dpad(pad, around);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::super::Listed;
    use super::super::controller::bench::{Bench, Script};
    use super::super::tests::buttons;
    use super::*;
    use crate::Axis;

    /// One over USB is asked for its two reports, and sent one; ShanWan's isn't sent any.
    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "only macOS has one read this way")]
    fn a_dualshock_3_is_set_going() {
        let script = || Script { features: [(0xf2, vec![0xf2; 17]), (0xf5, vec![0xf5; 8])].into(), ..Script::default() };
        let attach = |product: &str| {
            let info = Listed { id: (VENDOR_SONY, PRODUCT_SONY_DS3), product: product.into(), ..Listed::default() };
            Bench::new(info, script(), &[])
        };
        let mut bench = attach("PLAYSTATION(R)3 Controller");
        assert_eq!(bench.written, [[0xf5]]);
        assert!(attach("SHANWAN PS3 GamePad").written.is_empty());

        let mut report = [0; 49];
        (report[0], report[3], report[18]) = (1, 0x40, 255);
        let pad = bench.says(&report).unwrap();
        assert_eq!((buttons(&pad), pad.axis(Axis::LeftTrigger)), (vec![South], 1.0));
    }

    /// Another maker's is only one if it says so.
    #[test]
    fn another_makers_is_asked() {
        let attach = |features: &[(u8, Vec<u8>)]| {
            let info = Listed { id: (VENDOR_HORI, 0xffff), ..Listed::default() };
            Bench::new(info, Script { features: features.iter().cloned().collect(), ..Script::default() }, &[])
        };
        let answer = |number, length| {
            let mut answer = vec![0; length];
            (answer[0], answer[2]) = (number, 0x26);
            (number, answer)
        };
        assert!(attach(&[]).found.is_none());
        assert!(attach(&[answer(3, 9)]).found.is_none());
        assert!(attach(&[answer(3, 8)]).found.is_some());
        assert!(attach(&[answer(0, 9)]).found.is_some());
    }
}
