//! Flydigi's Apex and Vader controllers, by the protocol of their own that has all their buttons.

use super::controller::{EVER, Heard, Said};
use super::plain::{Plain, resting, run};
use super::{Controller, GRAVITY, Gone, Kind, bytes, coarse, digits, dpad, number, place, press, sticks, triggers};
use crate::Button::{self, *};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Connection, Info, Power};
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

/// A model: its name and its number in a mapping's id.
struct Model(&'static str, u8, More, Option<Senses>);

/// What a model's sensors are like.
#[derive(Clone, Copy)]
struct Senses {
    /// How often they say something in a second, wireless and wired.
    rates: [u64; 2],
    /// How much the pull of the earth is.
    gravity: f32,
}

/// What model it is, by the number it says it has or, for one not known, by its name.
fn model(number: u8, name: &str) -> Option<&'static Model> {
    const NONE: More = (&[], &[]);
    const C_AND_Z: More = (&[(0x01, Misc2), (0x02, Misc3)], &[]);
    const PRO: Option<Senses> = Some(Senses { rates: [1000, 500], gravity: 256.0 });
    const MODELS: [(Model, &[u8], &str); 10] = [
        (Model("Flydigi Vader 5 Pro", 21, VADER_5, Some(Senses { rates: [500, 500], gravity: 4096.0 })), &[130], "Vader 5"),
        // (The first ones' sensors, and the Apex 4's, say something only while they move a mouse.)
        (Model("Flydigi Vader 2", 16, C_AND_Z, None), &[20, 21, 23], "VADER2"),
        (Model("Flydigi Vader 2 Pro", 17, C_AND_Z, None), &[22], "-"),
        (Model("Flydigi Vader 3", 18, C_AND_Z, None), &[28], "VADER3"),
        (Model("Flydigi Vader 3 Pro", 19, C_AND_Z, PRO), &[80, 81], "-"),
        (Model("Flydigi Vader 4 Pro", 20, C_AND_Z, PRO), &[85, 91, 105], "VADER4"),
        (Model("Flydigi Apex 2", 1, NONE, None), &[19], "APEX2"),
        (Model("Flydigi Apex 3", 2, NONE, None), &[24, 26, 29], "APEX3"),
        (Model("Flydigi Apex 4", 3, NONE, None), &[84], "APEX4"),
        (Model("Flydigi Apex 5", 4, APEX_5, Some(Senses { rates: [295, 970], gravity: 4096.0 })), &[128, 129, 133, 134], "APEX5"),
    ];
    const VADER_5: More = (&[(0x01, Misc2), (0x02, Misc3), (0x40, Misc4), (0x80, Misc5)], &[(0x01, Misc6)]);
    const APEX_5: More = (&[(0x40, Misc2), (0x80, Misc3)], &[]);
    static KNOWN: [(Model, &[u8], &str); 10] = MODELS;
    let known = KNOWN.iter().find(|(_, numbers, _)| numbers.contains(&number));
    known.or_else(|| KNOWN.iter().find(|(.., named)| name.contains(named))).map(|(model, ..)| model)
}

/// What one is, by its model and whether it is there by its dongle, and how far its sensors' clock goes each time.
fn about(controller: &Controller, model: Option<&Model>, wireless: bool) -> (Info, More, Option<(Duration, f32)>) {
    let mut info = Info { rumble: true, ..controller.info().with(&[RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2]) };
    if wireless {
        info.connection = Connection::Wireless;
    }
    let Some(Model(name, number, more, senses)) = model else { return (info, (&[], &[]), None) };
    let added: Vec<Button> = more.0.iter().chain(more.1).map(|(_, button)| *button).collect();
    info = info.named(name).with(&added);
    info.guid.0[15] = *number;
    if senses.is_some() {
        info = info.sensing(if wireless { 1000.0 } else { 500.0 });
    }
    let senses = senses.map(|senses| (Duration::from_nanos(1_000_000_000 / senses.rates[usize::from(!wireless)]), GRAVITY / senses.gravity));
    (info, *more, senses)
}

/// How fast it turns, whose most is `most` degrees a second.
fn turns(number: f32, most: f32) -> f32 {
    ((number + 32768.0) / 65535.0 * 2.0 - 1.0) * most * (std::f32::consts::PI / 180.0)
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
    let model = model(answer.map_or(0, |answer| answer[3]), &controller.listed.name());
    // (Before this firmware it doesn't say how it is attached.)
    let wireless = answer.is_some_and(|answer| u16::from_le_bytes([answer[9], answer[10]]) >= 0x6400 && answer[13] == 0);
    let (info, more, senses) = about(controller, model, wireless);
    let serial = answer.map(|answer| digits(&answer[5..9]));
    run(controller, Info { serial: serial.or(info.serial.clone()), ..info }, None, First { more, senses, clock: Duration::ZERO })
}

struct First {
    more: More,
    /// How long after the last its sensors say something, and how hard each step of theirs is.
    senses: Option<(Duration, f32)>,
    clock: Duration,
}

impl Plain for First {
    fn read(&mut self, report: &[u8], _: Duration, said: &mut Said) -> Option<()> {
        let pad = &mut said.pad;
        let [0x04, 0xfe, _, _, _, _, _, paddles, guide, first, second] = bytes(report, 0)? else { return None };
        let [left_x, _, left_y, _, right_x, right_y, left, right] = bytes(report, 17)?;
        buttons(pad, [first, second, paddles, guide], self.more);
        sticks(pad, [left_x, left_y, right_x, right_y].map(|at| resting(at, 0x7f)));
        triggers(pad, [left, right]);
        if let Some((every, gravity)) = self.senses.filter(|_| report.len() >= 31) {
            // (These are what they seem to be. They are there to move a mouse by.)
            const MOST: f32 = 72000.0;
            let yaw = f32::from(i16::from_le_bytes([report[18], report[20]]));
            let turned = [turns(-number(report, 26), MOST), turns(-yaw, MOST), turns(-number(report, 29), 1200.0)];
            said.feels(self.clock, turned, [-number(report, 11), number(report, 15), number(report, 13)].map(|number| number * gravity));
            self.clock += every;
        }
        Some(())
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        if let Ask::Rumble(motors, _) = ask {
            let [low, high] = coarse(motors);
            controller.send(&[0x05, 0x0f, low, high]);
        }
    }
}

const INFO: u8 = 0x01;
const STATUS: u8 = 0x10;
const STATUS_CHANGED: u8 = 0x11;
const RUMBLE: u8 = 0x12;
const ACQUIRE: u8 = 0x1c;
const INPUT: u8 = 0xef;

/// How long after one has been taken it must be told again.
const TAKEN: Duration = Duration::from_secs(30);

/// The Apex 5 and the Vader 5 Pro, which give another program than Flydigi's their buttons if its user lets them.
fn second(controller: &mut Controller) -> Result<(), Gone> {
    let product = controller.listed.id.1;
    // (A Vader doesn't number its reports.)
    let numbered = if product == PRODUCT_FLYDIGI_V2_VADER { 0 } else { 3 };
    let ask = |command: &[u8]| [&[numbered, 0x5a, 0xa5], command].concat();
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
    let (is, more, senses) = about(controller, model(answer[5], &controller.listed.name()), answer[6] == 2);
    controller.found(is);
    let _ = controller.write(&status);

    let (mut here, mut now, mut due, mut clock) = (false, Said::default(), controller.now(), Duration::ZERO);
    loop {
        if here && controller.now() >= due {
            let _ = controller.write(&acquire);
            let _ = controller.write(&info);
            due = controller.now() + TAKEN;
        }
        let wait = if here { ANSWERS.min(due - controller.now()) } else { EVER };
        let report = match controller.attend(wait, |report, _| Some(report.to_vec()))? {
            Heard::Said(report) => report,
            Heard::Asked(_, Ask::Rumble(motors, _)) => {
                let [low, high] = coarse(motors);
                // (Either takes this with a number.)
                controller.send(&[3, 0x5a, 0xa5, RUMBLE, 6, low, high, 0, 0, 0]);
                continue;
            }
            Heard::Asked(..) | Heard::Time => continue,
            // (If it has gone quiet, it may have to be taken again.)
            Heard::Nothing => {
                due = controller.now();
                continue;
            }
        };
        let lets = match packet(&report) {
            Some([_, _, INPUT, said @ ..]) if here => {
                if held(&mut now.pad, said, more).is_some() {
                    if let Some((every, gravity)) = senses {
                        const MOST: f32 = 2000.0;
                        let turned = [number(said, 14), number(said, 18), -number(said, 16)].map(|number| turns(number, MOST));
                        now.feels(clock, turned, [number(said, 20), number(said, 24), -number(said, 22)].map(|number| number * gravity));
                        clock += every;
                    }
                    controller.says(&mut now);
                }
                true
            }
            Some([_, _, INFO, said @ ..]) if here => {
                let percent = Some((said[8] & 0x0f).min(5) * 20);
                now.pad.set_battery(match said[8] >> 4 {
                    0 => Battery { power: Power::Battery, percent },
                    1 => Battery { power: Power::Charging, percent },
                    2 => Battery { power: Power::Charged, percent: Some(100) },
                    _ => Battery::default(),
                });
                controller.says(&mut now);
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
            (here, now, due) = (lets, Said::default(), controller.now());
            if here { controller.says(&mut now) } else { controller.away() }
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
