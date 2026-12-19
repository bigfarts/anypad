//! Flydigi's Apex and Vader controllers, by the protocol of their own that has all their buttons.

use super::controller::{EVER, Heard};
use super::plain::{resting, run};
use super::{Controller, Gone, Kind, bytes, dpad, place, press, sticks, triggers};
use crate::Button::{self, *};
use crate::devices::ids::*;
use crate::pads::Pad;
use std::time::Duration;

pub(super) const FLYDIGI: Kind = Kind {
    may_be: |info, _| match info.id {
        // (Another of their interfaces is for the protocol they copy.)
        (VENDOR_FLYDIGI_V1, PRODUCT_FLYDIGI_V1_GAMEPAD) => info.interface == Some(2),
        (VENDOR_FLYDIGI_V2, PRODUCT_FLYDIGI_V2_APEX | PRODUCT_FLYDIGI_V2_VADER) => true,
        _ => false,
    },
    run: |controller| if controller.listed.id.0 == VENDOR_FLYDIGI_V1 { first(controller) } else { second(controller) },
};

/// How long one may take to answer.
const ANSWERS: Duration = Duration::from_millis(100);

/// The buttons a model has besides its paddles: by their bits in the paddles' byte, and in the guide button's.
type More = (&'static [(u8, Button)], &'static [(u8, Button)]);

/// What model it is, by the number it says it has or, for one not known, by its name.
fn more(number: u8, name: &str) -> More {
    const NONE: More = (&[], &[]);
    const VADER: More = (&[(0x01, Misc2), (0x02, Misc3)], &[]);
    const VADER_5: More = (&[(0x01, Misc2), (0x02, Misc3), (0x40, Misc4), (0x80, Misc5)], &[(0x01, Misc6)]);
    const APEX_5: More = (&[(0x40, Misc2), (0x80, Misc3)], &[]);
    match number {
        19 | 24 | 26 | 29 | 84 => NONE,
        20..=23 | 28 | 80 | 81 | 85 | 91 | 105 => VADER,
        130 => VADER_5,
        128 | 129 | 133 | 134 => APEX_5,
        _ if name.contains("Vader 5") => VADER_5,
        _ if ["VADER2", "VADER3", "VADER4"].iter().any(|vader| name.contains(vader)) => VADER,
        _ if name.contains("APEX5") => APEX_5,
        _ => NONE,
    }
}

/// What every report has of the buttons.
fn buttons(pad: &mut Pad, [first, second, paddles, guide]: [u8; 4], more: More) {
    // (It says two ways at once for those between, and any others are none.)
    const AROUND: [u8; 8] = [1, 3, 2, 6, 4, 12, 8, 9];
    let way = AROUND.iter().position(|ways| *ways == first & 0x0f);
    dpad(pad, way.map_or(8, |way| way as u8));
    press(pad, first, &[(0x10, South), (0x20, East), (0x40, Back), (0x80, West)]);
    press(pad, second, &[(0x01, North), (0x02, Start), (0x04, LeftShoulder), (0x08, RightShoulder), (0x40, LeftStick), (0x80, RightStick)]);
    press(pad, paddles, &[(0x04, RightPaddle1), (0x08, LeftPaddle1), (0x10, RightPaddle2), (0x20, LeftPaddle2)]);
    press(pad, guide, &[(0x08, Guide)]);
    press(pad, paddles, more.0);
    press(pad, guide, more.1);
}

/// The first ones, up to the Vader 4 Pro.
fn first(controller: &mut Controller) -> Result<(), Gone> {
    let mut answer = None;
    // (Some take a good many times.)
    for _ in 0..30 {
        let _ = controller.write(&[0x05, 0xec, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        answer = controller.hear(ANSWERS, |report| <[u8; 32]>::try_from(report).ok().filter(|report| report[15] == 0xec))?;
        if answer.is_some_and(|answer| answer[3] != 0) {
            break;
        }
    }
    let more = more(answer.map_or(0, |answer| answer[3]), &controller.listed.name());
    let serial = answer.map(|answer| super::address(answer[5..9].iter().copied()));
    run(controller, serial, None, |pad, report| {
        let [0x04, 0xfe, _, _, _, _, _, paddles, guide, first, second] = bytes(report, 0)? else { return None };
        let [left_x, _, left_y, _, right_x, right_y, left, right] = bytes(report, 17)?;
        buttons(pad, [first, second, paddles, guide], more);
        sticks(pad, [left_x, left_y, right_x, right_y].map(|at| resting(at, 0x7f)));
        triggers(pad, [left, right]);
        Some(())
    })
}

const INFO: u8 = 0x01;
const STATUS: u8 = 0x10;
const STATUS_CHANGED: u8 = 0x11;
const ACQUIRE: u8 = 0x1c;
const INPUT: u8 = 0xef;

/// How long after one has been taken it must be told again.
const TAKEN: Duration = Duration::from_secs(30);

/// The Apex 5 and the Vader 5 Pro, which give another program than Flydigi's their buttons if its user lets them.
fn second(controller: &mut Controller) -> Result<(), Gone> {
    let product = controller.listed.id.1;
    // (A Vader doesn't number its reports.)
    let number = if product == PRODUCT_FLYDIGI_V2_VADER { 0 } else { 3 };
    let ask = |command: &[u8]| [&[number, 0x5a, 0xa5], command].concat();
    let info = ask(&[INFO, 2, 0]);
    let status = ask(&[STATUS]);
    // (With the program's name. This one is known to do.)
    let mut acquire = ask(&[ACQUIRE, 23, 1, b'S', b'D', b'L']);
    acquire.resize(32, 0);

    if controller.write(&info).is_err() {
        return Ok(());
    }
    let answer = controller.hear(ANSWERS, |report| packet(report).filter(|said| said[2] == INFO).map(<[u8]>::to_vec))?;
    let Some(answer) = answer else { return Ok(()) };
    let least = if product == PRODUCT_FLYDIGI_V2_VADER { 0x7141 } else { 0x7031 };
    if u16::from_be_bytes([answer[15], answer[16]]) < least {
        log::warn!("gamepad: {} needs newer firmware to be read", controller.listed.name());
        return Ok(());
    }
    let more = more(answer[5], &controller.listed.name());
    controller.found(controller.info());
    let _ = controller.write(&status);

    let (mut here, mut pad, mut due) = (false, Pad::default(), controller.now());
    loop {
        if here && controller.now() >= due {
            let _ = controller.write(&acquire);
            let _ = controller.write(&info);
            due = controller.now() + TAKEN;
        }
        let wait = if here { ANSWERS.min(due - controller.now()) } else { EVER };
        let report = match controller.attend(wait, |report| Some(report.to_vec()))? {
            Heard::Said(report) => report,
            Heard::Asked(..) => continue,
            // (If it has gone quiet, it may have to be taken again.)
            Heard::Nothing => {
                due = controller.now();
                continue;
            }
        };
        let lets = match packet(&report) {
            Some([_, _, INPUT, said @ ..]) if here => {
                if held(&mut pad, said, more).is_some() {
                    controller.holds(pad);
                }
                true
            }
            Some([_, _, STATUS, said @ ..]) => said[6] == 1,
            Some([_, _, STATUS_CHANGED, ..]) => {
                let _ = controller.write(&status);
                here
            }
            Some([_, _, ACQUIRE, said @ ..]) if said[2] != 1 && said[3] == 0 => false,
            _ => here,
        };
        if lets != here {
            (here, pad, due) = (lets, Pad::default(), controller.now());
            if here { controller.holds(pad) } else { controller.away() }
        }
    }
}

/// What a report says in the second protocol, without its number if it has one.
fn packet(report: &[u8]) -> Option<&[u8]> {
    let said = if report.first() == Some(&0x5a) { report } else { report.get(1..)? };
    (said.len() >= 31 && said.starts_with(&[0x5a, 0xa5])).then_some(said)
}

fn held(pad: &mut Pad, said: &[u8], more: More) -> Option<()> {
    let at = |stick: usize| Some(i32::from(i16::from_le_bytes(bytes(said, stick * 2)?)));
    sticks(pad, [at(0)?, -at(1)?, at(2)?, -at(3)?].map(place));
    buttons(pad, bytes(said, 8)?, more);
    triggers(pad, bytes(said, 12)?);
    Some(())
}
