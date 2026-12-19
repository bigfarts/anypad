//! The PlayStation 3's controllers, and the other makers' that say they are one.

use super::plain::{run, run_lit};
use super::playstation::may_say_so;
use super::{Controller, Gone, Kind, bytes, dpad, press, stick, sticks, trigger_buttons, triggers};
use crate::Button::*;
use crate::platform::desktop::devices::PadType;
use crate::platform::desktop::ids::*;
use crate::platform::pads::Pad;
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
        if controller.info.id != CHILLSTREAM && !says_so(controller) {
            return Ok(());
        }
        let cyborg = controller.info.id == (VENDOR_SAITEK, PRODUCT_SAITEK_CYBORG_V3);
        run(controller, None, None, |pad, report| others(pad, report, cyborg))
    },
};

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
    if controller.info.bluetooth {
        let _ = controller.set_feature(&[0xf4, 0x42, 0x03, 0x00, 0x00]);
    } else {
        let (Ok(_), Ok(answer)) = (controller.feature(0xf2, 17), controller.feature(0xf5, 8)) else { return Ok(()) };
        let shanwans = matches!(controller.info.id.0, VENDOR_SHANWAN | VENDOR_SHANWAN_ALT)
            || controller.info.name().to_ascii_lowercase().starts_with("shanwan");
        // (ShanWan's may rumble without end if they are sent anything.)
        if !shanwans {
            let _ = controller.write(&answer[..1]);
        }
    }
    // (Its lights blink till it has said something, whatever they are told.)
    let first = controller.hear(Duration::from_secs(1), |report| held(&mut Pad::default(), report).map(|()| report.to_vec()))?;
    run_lit(controller, None, first, |player| Some(lights(player)), held)
}

/// The report that has the light of a player on, of the four there are.
fn lights(player: u8) -> Vec<u8> {
    // (How long each goes on and off, which is all the time.)
    const ON: [u8; 5] = [0xff, 0x27, 0x10, 0x00, 0x32];
    let mut report = [&[0x01, 0x01, 0xff, 0x00, 0xff, 0x00, 0, 0, 0, 0, 0x02 << (player % 4)], &ON.repeat(4)[..]].concat();
    report.resize(49, 0);
    report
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

/// What another maker's says. Saitek's `cyborg` has its d-pad only in how hard each way is pressed.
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
    use super::super::Info;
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
            let info = Info { id: (VENDOR_SONY, PRODUCT_SONY_DS3), product: product.into(), ..Info::default() };
            Bench::new(info, script(), &[])
        };
        let mut bench = attach("PLAYSTATION(R)3 Controller");
        assert_eq!(bench.written, [[0xf5]]);
        assert!(attach("SHANWAN PS3 GamePad").written.is_empty());

        let mut report = [0; 49];
        (report[0], report[3], report[18]) = (1, 0x40, 255);
        let pad = bench.says(&report).unwrap();
        assert_eq!((buttons(&pad), pad.axis(Axis::TriggerLeft)), (vec![South], 1.0));
    }

    /// Another maker's is only one if it says so.
    #[test]
    fn another_makers_is_asked() {
        let attach = |features: &[(u8, Vec<u8>)]| {
            let info = Info { id: (VENDOR_HORI, 0xffff), ..Info::default() };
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
