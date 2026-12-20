//! The drivers against SDL's own: both are given the same reports, and must have the same gamepad after each.
//!
//! `tools/against-sdl/build.sh` makes the SDL this asks, and says how to run it.

use super::controller::bench::{Bench, Script, hex};
use super::gip::tests::{CAN_SAY_WHEN, CAN_SHARE, CLASS, hello, packet, says_it_is};
use super::switch::tests::{answers, owners, owners_sensors, pack};
use super::*;
use crate::drivers::renumbered::{Renumbered, numbers};
use crate::drivers::steam::Steam;
use crate::gamepad::{Ask, Info};
use crate::mapping::{Input, Mapping, Output, Span};
use crate::oracle::{Dice, Held, Oracle, State, in_words, near, players_of, state, steams_file};
use crate::pads::{AXES, BUTTONS};
use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

type Report = fn(&mut Dice) -> Vec<u8>;

/// A controller, and how it reports.
struct Case {
    what: &'static str,
    info: Listed,
    script: Script,
    /// Whether it is a Joy-Con held as one of a pair.
    upright: bool,
    /// Whether Steam says what is behind its own gamepads.
    steams: bool,
    /// Axes that its kind of report doesn't have, though it is said to have all.
    lacks: &'static [Axis],
    /// How far its triggers may be from SDL's, in 32767ths.
    triggers: u32,
    /// What it says before its reports.
    hello: Option<Vec<u8>>,
    /// Whether it reports as soon as it is there.
    talks: bool,
    report: Report,
    /// What is to be left of a report it is sent, where each counts its own.
    tidy: fn(&mut Vec<u8>),
    /// Which reports are sent again and again, as often as each does. Only those that differ from the last are compared.
    again: Option<fn(&[u8]) -> bool>,
    /// What this says it is that SDL doesn't, by its place in SDL's words for a gamepad.
    knows: &'static [(usize, &'static str, &'static str)],
    /// How long a report of a game's own may be, or is.
    lengths: RangeInclusive<usize>,
    /// How long it takes to be told whose it is, which SDL does before it comes.
    settles: Duration,
    /// How many nanoseconds SDL's clock leaps ahead when that of the sensors has gone around.
    leap: i128,
}

impl Case {
    fn new(what: &'static str, id: UsbId, bluetooth: bool, report: Report) -> Case {
        let info = Listed { id, bluetooth, version: 0x100, usages: vec![(1, 5)], product: "Controller".into(), ..Listed::default() };
        Case { what, info, script: Script::default(), upright: false, steams: false, lacks: &[], triggers: 2, hello: None, talks: true, report, tidy: |_| {}, again: None, knows: &[], lengths: 1..=47, leap: i128::MAX, settles: Duration::ZERO }
    }

    fn named(mut self, name: &str) -> Case {
        self.info.product = name.into();
        self
    }

    fn interface(mut self, interface: u8) -> Case {
        self.info.interface = Some(interface);
        self
    }

    /// An interface read over raw USB, which is told by its class, subclass and protocol.
    fn raw(self, class: (u8, u8, u8)) -> Case {
        let mut case = self.interface(0);
        (case.info.class, case.info.usages) = (class, Vec::new());
        case
    }

    fn upright(mut self) -> Case {
        self.upright = true;
        self
    }

    /// One that stands in front of another.
    fn steams(mut self, number: u8) -> Case {
        (self.steams, self.info.version, self.info.product) = (true, 0, format!("GamePad-{number}"));
        self
    }

    fn without(mut self, axes: &'static [Axis]) -> Case {
        self.lacks = axes;
        self
    }

    /// With nothing to say at first.
    fn quiet(mut self) -> Case {
        self.talks = false;
        self
    }

    /// With a feature report it has.
    fn has(mut self, feature: &[u8]) -> Case {
        self.script.features.insert(feature[0], feature.into());
        self
    }

    /// With things that this says of it and SDL doesn't: the number of a word, SDL's (* is any), and ours.
    fn knows(mut self, knows: &'static [(usize, &'static str, &'static str)]) -> Case {
        self.knows = knows;
        self
    }

    /// Where a byte of some reports it is sent is how many there were.
    fn tidy(mut self, tidy: fn(&mut Vec<u8>)) -> Case {
        self.tidy = tidy;
        self
    }

    /// With the answers of a Switch's controller.
    fn says(mut self, model: u8) -> Case {
        self.script.answers.extend(answers(model));
        self
    }
}

/// `length` bytes that start with these and go on anyhow.
fn anyhow(dice: &mut Dice, length: usize, start: &[u8]) -> Vec<u8> {
    let mut report = dice.bytes(length);
    report[..start.len()].copy_from_slice(start);
    report
}

/// The same with its CRC, but for one in eight.
fn signed(dice: &mut Dice, length: usize, start: &[u8]) -> Vec<u8> {
    let mut report = anyhow(dice, length, start);
    if dice.roll() % 8 != 0 {
        let crc = crc32([0xa1].into_iter().chain(report[..length - 4].iter().copied()));
        report[length - 4..].copy_from_slice(&crc.to_le_bytes());
    }
    report
}

/// The same, where the byte at `AT` isn't 0: SDL takes a 0 there for nothing new in a controller's first report, and
/// so misses the d-pad's up.
fn around<const AT: usize>(dice: &mut Dice, length: usize, start: &[u8]) -> Vec<u8> {
    let mut report = anyhow(dice, length, start);
    report[AT] = report[AT].max(1);
    report
}

fn playstation() -> Vec<Case> {
    // What another maker's has: what kind it is, the parts of that kind, and all that it can do.
    let says = |mark, kind, parts, can, player_lights| {
        let mut answer = vec![0; 48];
        (answer[0], answer[2], answer[4], answer[5], answer[20], answer[24]) = (3, mark, can, kind, player_lights, parts);
        answer
    };
    // What its sensors said at the factory.
    let calibrated = |number, by_way: bool| {
        let turned: [i16; 6] = if by_way { [8900, 9100, 8700, -8800, -9000, -8900] } else { [8900, -8800, 9100, -9000, 8700, -8900] };
        let numbers = [&[12, -7, 30][..], &turned, &[540, 540, 8200, -8100, 8300, -8150, 7900, -8250]].concat();
        [vec![number], numbers.into_iter().flat_map(i16::to_le_bytes).collect(), vec![0; 2]].concat()
    };
    let firmware = |version: u16| {
        let mut answer = vec![0x20; 64];
        answer[44..46].copy_from_slice(&version.to_le_bytes());
        answer
    };
    let dualshock: Report = |dice| around::<5>(dice, 64, &[1]);
    // (SDL leaves out the first report once it has opened this one, so with another left out it would seem gone.)
    let nacons: Report = |dice| {
        let mut report = around::<5>(dice, 64, &[1]);
        report[31] &= !4;
        report
    };
    let dualsense: Report = |dice| anyhow(dice, 64, &[1]);
    // (The pickups are few, so most bytes would be none of them.)
    let ps4_guitar: Report = |dice| {
        let mut report = anyhow(dice, 64, &[1]);
        report[43] %= 8;
        report
    };
    let ps5_guitar: Report = |dice| {
        let mut report = anyhow(dice, 64, &[1]);
        report[40] %= 8;
        report
    };
    let serial = |mut case: Case| {
        case.info.serial = "0a1b2c3d4e5f".into();
        case
    };
    let mut scaled = says(0x27, 0, 0, 0x4e, 0);
    scaled[10..18].copy_from_slice(&[2, 0, 33, 0, 3, 0, 0, 0x40]);
    // (SDL says these have buttons that they never press, and another's dongle is wired.)
    const FEWER: &[(usize, &str, &str)] = &[(12, "107fff", "7fff"), (12, "10ffff", "7fff")];
    // (Its tilt is a second accelerometer, which isn't told apart.)
    const TILTS: &[(usize, &str, &str)] = &[(11, "1:250.0 2:250.0 1:250.0 ", "1:250.0 2:250.0 ")];
    const DONGLE: &[(usize, &str, &str)] = &[(8, "1", "2")];
    // (It has a light that it hangs from.)
    const VICTRIX: &[(usize, &str, &str)] = &[(9, "00010", "00000")];
    const DS4: UsbId = (VENDOR_SONY, 0x09cc);
    const DS5: UsbId = (VENDOR_SONY, 0x0ce6);
    const ALL: u8 = 0x4e;
    vec![
        Case::new("DualShock 4, USB", DS4, false, dualshock).has(&calibrated(2, false)).has(&[0x12, 1, 2, 3, 4, 5, 6]),
        Case::new("DualShock 4, not calibrated", DS4, false, dualshock),
        serial(Case::new("DualShock 4, Bluetooth", DS4, true, |dice| signed(dice, 78, &[0x11, 0xc0]))).has(&calibrated(2, false)).has(&calibrated(5, true)),
        Case::new("DualShock 4, Bluetooth, short", DS4, true, |dice| anyhow(dice, 10, &[1])),
        Case::new("DualShock 4's dongle", (VENDOR_SONY, PRODUCT_SONY_DS4_DONGLE), false, dualshock)
            .has(&[0x12, 1, 2, 3, 4, 5, 6])
            .has(&calibrated(2, true))
            .knows(DONGLE),
        Case::new("DualShock 4's dongle, empty", (VENDOR_SONY, PRODUCT_SONY_DS4_DONGLE), false, dualshock).knows(DONGLE),
        Case::new("Strike Pad", (VENDOR_SONY, PRODUCT_SONY_DS4_STRIKEPAD), false, dualshock),
        Case::new("Nacon's PS4 dongle", (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS4_WIRELESS), false, nacons)
            .has(&says(0x27, 0, 0, ALL, 0))
            .knows(DONGLE),
        Case::new("Razer's Raiju", (VENDOR_RAZER, 0x1000), false, dualshock),
        Case::new("PS4 guitar", (VENDOR_CRKD, 0xfff0), false, ps4_guitar).has(&says(0x27, 1, 7, 0x42, 0)).knows(TILTS),
        Case::new("PS4 pad", (VENDOR_HORI, 0xfff0), false, dualshock).has(&scaled),
        Case::new("PS4 pad with a light", (VENDOR_HORI, 0xfff0), false, dualshock).has(&says(0x27, 0, 0, 4, 0)).knows(FEWER),
        Case::new("PDP's Victrix, PS4", (VENDOR_PDP, PRODUCT_VICTRIX_FS_PRO_V2), false, dualshock).has(&says(0x27, 0, 0, 0x44, 0)).knows(VICTRIX),
        Case::new("DualSense, USB", DS5, false, dualsense).has(&calibrated(5, false)).has(&[9, 1, 2, 3, 4, 5, 6]).has(&firmware(0x0630)),
        Case::new("DualSense, first firmware", DS5, false, dualsense).has(&firmware(0x0200)),
        serial(Case::new("DualSense, Bluetooth", DS5, true, |dice| signed(dice, 78, &[0x31]))).has(&calibrated(5, false)),
        Case::new("DualSense, Bluetooth, short", DS5, true, |dice| around::<5>(dice, 10, &[1])),
        Case::new("DualSense Edge", (VENDOR_SONY, PRODUCT_SONY_DS5_EDGE), false, dualsense).has(&firmware(0x0200)),
        Case::new("Razer's PS5 dongle", (VENDOR_RAZER, PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRELESS), false, dualsense),
        Case::new("Razer's Kitsune", (VENDOR_RAZER, PRODUCT_RAZER_KITSUNE), false, dualsense),
        Case::new("Nacon's for PS5", (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS5_WIRED), false, dualsense).has(&says(0x28, 0, 0, 0x42, 0)),
        Case::new("PS5 guitar", (VENDOR_CRKD, 0xfff0), false, ps5_guitar).has(&says(0x28, 1, 7, 0x42, 0)).knows(TILTS),
        Case::new("PS5 pad", (VENDOR_HORI, 0xfff0), false, dualsense).has(&says(0x28, 0, 0, ALL, 0x80)),
        Case::new("PS5 pad with a light", (VENDOR_HORI, 0xfff0), false, dualsense).has(&says(0x28, 0, 0, 4, 0)).knows(FEWER),
        Case::new("PS5 pad with five", (VENDOR_HORI, 0xfff0), false, dualsense).has(&says(0x28, 0, 0, 0x40, 0x80)),
    ]
}

fn switch() -> Vec<Case> {
    const PRO: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_PRO);
    const LEFT: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT);
    const RIGHT: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT);
    const GRIP: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP);
    /// Its battery is full at most, and now and then its sensors are off.
    fn whole<const LENGTH: usize>(dice: &mut Dice) -> Vec<u8> {
        let mut report = anyhow(dice, LENGTH, &[0x30]);
        report[2] %= 0xa0;
        if dice.roll() % 16 == 0 {
            report[13..].fill(0);
        }
        report
    }
    let (wired, whole): (Report, Report) = (whole::<64>, whole::<49>);
    let simple: Report = |dice| around::<3>(dice, 12, &[0x3f]);
    let input_only: Report = |dice| around::<2>(dice, 7, &[]);
    let mut set = Case::new("Switch Pro, set by its owner", PRO, true, whole);
    set.script.answers.extend([owners(true), owners_sensors()]);
    let mut usual = Case::new("Switch Pro, not calibrated", PRO, true, whole).says(3);
    usual.script.answers.retain(|(asked, _)| !asked.ends_with("1020600000"));
    let mut cases = vec![
        usual,
        Case::new("Switch Pro, another's", (0x0f0d, 0x00f6), true, whole).says(6),
        // (It says its address all the same.)
        Case::new("Switch Pro that doesn't say", PRO, true, whole).says(0).knows(&[(7, "", "01-02-03-04-05-06")]),
        Case::new("PDP's Realmz", (VENDOR_PDP, PRODUCT_PDP_REALMZ_WIRELESS), true, whole).says(3),
        Case::new("Famicom, first", RIGHT, true, whole).named("HVC Controller (1)").says(7),
        Case::new("Famicom, second", RIGHT, true, whole).named("HVC Controller (2)").says(8),
        Case::new("Switch Pro, USB", PRO, false, wired).says(3),
        Case::new("Switch Pro, Bluetooth", PRO, true, whole).says(3),
        Case::new("Switch Pro, Bluetooth, simple", PRO, true, simple).says(3),
        set.says(3),
        Case::new("Joy-Con, left", LEFT, true, whole).named("Joy-Con (L)").says(1),
        Case::new("Joy-Con, left, simple", LEFT, true, simple).named("Joy-Con (L)").says(1),
        Case::new("Joy-Con, left, upright", LEFT, true, whole).named("Joy-Con (L)").says(1).upright(),
        Case::new("Joy-Con, left, upright, simple", LEFT, true, simple).named("Joy-Con (L)").says(1).upright(),
        Case::new("Joy-Con, right", RIGHT, true, whole).named("Joy-Con (R)").says(2),
        Case::new("Joy-Con, right, simple", RIGHT, true, simple).named("Joy-Con (R)").says(2),
        Case::new("Joy-Con, right, upright", RIGHT, true, whole).named("Joy-Con (R)").says(2).upright(),
        Case::new("Joy-Con, right, upright, simple", RIGHT, true, simple).named("Joy-Con (R)").says(2).upright(),
        Case::new("Joy-Con grip, left", GRIP, false, wired).interface(1).says(1),
        Case::new("Joy-Con grip, right", GRIP, false, wired).interface(0).says(2),
        Case::new("Famicom, first", RIGHT, true, whole).named("HVC Controller (1)").says(7),
        Case::new("Famicom, second", RIGHT, true, whole).named("HVC Controller (2)").says(8),
        Case::new("NES", RIGHT, true, whole).named("NES Controller (R)").says(10),
        Case::new("SNES", (VENDOR_NINTENDO, PRODUCT_NINTENDO_SNES_CONTROLLER), true, whole).says(11),
        Case::new("SNES, simple", (VENDOR_NINTENDO, PRODUCT_NINTENDO_SNES_CONTROLLER), true, simple).says(11),
        Case::new("Nintendo 64, Bluetooth", (VENDOR_NINTENDO, PRODUCT_NINTENDO_N64_CONTROLLER), true, whole).says(12),
        Case::new("Nintendo 64, USB", (VENDOR_NINTENDO, PRODUCT_NINTENDO_N64_CONTROLLER), false, wired).says(3),
        Case::new("Genesis", (VENDOR_NINTENDO, PRODUCT_NINTENDO_SEGA_GENESIS_CONTROLLER), true, whole).says(13),
        Case::new("PDP's for Switch", (0x0e6f, 0x0180), false, input_only),
        Case::new("PowerA's GameCube style", (0x20d6, 0xa711), false, input_only),
    ];
    for case in &mut cases {
        // (Each counts its own commands. SDL writes more than its room for a longer one, and sends some to one that
        // doesn't listen.)
        case.tidy = |report| if matches!(report[0], 0x01 | 0x10) { report[1] = 0 };
        // (What the motors do, and that it is to send reports over USB.)
        case.again = Some(|report| report[0] == 0x10 || report.starts_with(&[0x80, 4]));
        case.lengths = 1..=if case.script.answers.is_empty() { 1 } else { 39 };
        // (It is told five times, with no answer.)
        case.settles = Duration::from_millis(if case.info.id.1 == PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP { 2000 } else { 500 });
    }
    cases
}

fn playstation_3() -> Vec<Case> {
    const DUALSHOCK: UsbId = (VENDOR_SONY, PRODUCT_SONY_DS3);
    const CHILLSTREAM: UsbId = (VENDOR_LOGITECH, PRODUCT_LOGITECH_CHILLSTREAM);
    const CYBORG: UsbId = (VENDOR_SAITEK, PRODUCT_SAITEK_CYBORG_V3);
    let sonys: Report = |dice| anyhow(dice, 49, &[1]);
    let others: Report = |dice| around::<2>(dice, 27, &[]);
    let usb = |case: Case| case.has(&[0xf2; 17]).has(&[0xf5; 8]);
    let says = [3, 0, 0x26, 0, 0, 0, 0, 0];
    // (SDL lights them, and doesn't say so.)
    const LIGHTS: &[(usize, &str, &str)] = &[(9, "10000", "10001")];
    vec![
        usb(Case::new("DualShock 3, USB", DUALSHOCK, false, sonys)).knows(LIGHTS),
        Case::new("DualShock 3, Bluetooth", DUALSHOCK, true, sonys).knows(LIGHTS),
        usb(Case::new("PlayStation 2's converter", (VENDOR_SHANWAN, PRODUCT_SHANWAN_DS3), false, |dice| around::<4>(dice, 7, &[]))).knows(LIGHTS),
        Case::new("PS3 pad", (VENDOR_HORI, 0xfff0), false, others).has(&says),
        Case::new("PS3 pad, its reports not numbered", (VENDOR_HORI, 0xfff0), false, others).has(&[0, 0, 0x26, 0, 0, 0, 0, 0, 0]),
        Case::new("Saitek's Cyborg", CYBORG, false, others).has(&says),
        Case::new("Logitech's ChillStream", CHILLSTREAM, false, |dice| around::<1>(dice, 18, &[])),
    ]
}

/// What a report has: the first's usage page and usage, how many bits each has, how many there are, with the usages after
/// that, and how many bits fill it up.
type Part = (u8, u16, u8, u8, u8);

/// A report descriptor, with each report's number.
fn describes(reports: &[(u8, &[Part])]) -> Vec<u8> {
    let mut descriptor = vec![5, 1, 9, 5, 0xa1, 1];
    for (number, parts) in reports {
        descriptor.extend([0x85, *number]);
        for (page, usage, bits, count, filled) in *parts {
            let ([low, high], [last_low, last_high]) = (usage.to_le_bytes(), (usage + u16::from(*count) - 1).to_le_bytes());
            descriptor.extend([5, *page, 0x1a, low, high, 0x2a, last_low, last_high, 0x75, *bits, 0x95, *count, 0x81, 2]);
            if *filled > 0 {
                descriptor.extend([0x75, *filled, 0x95, 1, 0x81, 3]);
            }
        }
    }
    descriptor.push(0xc0);
    descriptor
}

const STICK: Part = (1, 0x30, 16, 2, 0);
const OTHER_STICK: [Part; 2] = [(1, 0x32, 16, 1, 0), (1, 0x35, 16, 1, 0)];
const PEDALS: [Part; 2] = [(2, 0xc5, 10, 1, 6), (2, 0xc4, 10, 1, 6)];
const AROUND: Part = (1, 0x39, 4, 1, 4);
const FIFTEEN: Part = (9, 1, 1, 15, 1);

/// An Xbox One controller's, with these after its left stick, and its guide button in a report of its own.
fn xbox_ones(parts: &[&[Part]]) -> Vec<u8> {
    describes(&[(1, &[&[STICK][..], &parts.concat()].concat()), (2, &[(12, 0x223, 1, 1, 7)])])
}

#[cfg(target_os = "linux")]
pub(super) fn described_xbox_one() -> Vec<u8> {
    xbox_ones(&[&OTHER_STICK, &PEDALS, &[AROUND, FIFTEEN, (12, 0x224, 1, 1, 7)]])
}

fn xbox_one() -> Vec<Case> {
    /// A state report, or now and then another.
    fn report<const LENGTH: usize>(dice: &mut Dice) -> Vec<u8> {
        let mut report = anyhow(dice, LENGTH, &[1]);
        // (Its triggers have ten bits.)
        [10, 12].into_iter().for_each(|high| report[high] &= 3);
        // (Any profile but the first has the paddles.)
        [35, 19, 17].into_iter().find(|at| LENGTH > 17 && *at < LENGTH - usize::from(LENGTH == 20)).into_iter().for_each(|at| report[at] &= 1);
        report
    }
    fn guide_apart<const LENGTH: usize>(dice: &mut Dice) -> Vec<u8> {
        match dice.roll() % 8 {
            0 => anyhow(dice, 2, &[2]),
            1 => anyhow(dice, 2, &[4]),
            _ => report::<LENGTH>(dice),
        }
    }
    /// Now and then its guide button, in a report of its own.
    fn described<const LENGTH: usize>(dice: &mut Dice) -> Vec<u8> {
        if dice.roll() % 8 == 0 { anyhow(dice, 2, &[2]) } else { anyhow(dice, LENGTH, &[1]) }
    }
    // (SDL takes its triggers' ten bits for 1024ths, all but the last.)
    let case = |what, product, report| Case { triggers: 32, ..Case::new(what, (VENDOR_MICROSOFT, product), true, report) };
    let has = |what, product, report, parts: &[&[Part]]| {
        let mut case = case(what, product, report);
        case.info.descriptor = xbox_ones(parts);
        case
    };
    vec![
        has("Xbox One S, described", PRODUCT_XBOX_ONE_S_REV2_BLUETOOTH, described::<17>, &[&OTHER_STICK, &PEDALS, &[AROUND, FIFTEEN, (12, 0x224, 1, 1, 7)]]),
        has("Xbox Series X, described", PRODUCT_XBOX_SERIES_X_BLE, described::<17>, &[&OTHER_STICK, &PEDALS, &[AROUND, FIFTEEN, (12, 0xb2, 1, 1, 7)]]),
        has("Xbox One S, described with twelve", PRODUCT_XBOX_ONE_S_REV1_BLUETOOTH, described::<16>, &[
            &[(1, 0x33, 16, 2, 0), (1, 0x32, 10, 1, 6), (1, 0x35, 10, 1, 6), AROUND, (9, 1, 1, 12, 4)],
        ]),
        has("Xbox Elite 2, described", PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLE, described::<18>, &[
            &OTHER_STICK,
            &PEDALS,
            &[AROUND, FIFTEEN, (12, 0x85, 1, 1, 7), (12, 0x81, 4, 1, 4)],
        ]),
        case("Xbox One S, first", PRODUCT_XBOX_ONE_S_REV1_BLUETOOTH, guide_apart::<16>),
        case("Xbox One S", PRODUCT_XBOX_ONE_S_REV2_BLUETOOTH, report::<17>),
        case("Xbox One S, guide apart", PRODUCT_XBOX_ONE_S_REV2_BLUETOOTH, guide_apart::<17>),
        case("Xbox One S, low energy", PRODUCT_XBOX_ONE_S_REV2_BLE, report::<17>),
        case("Xbox Series X", PRODUCT_XBOX_SERIES_X_BLE, report::<17>),
        case("Xbox Elite 2, first", PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLUETOOTH, report::<55>),
        case("Xbox Elite 2, second", PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLUETOOTH, report::<39>),
        case("Xbox Elite 2, third", PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLE, report::<20>),
    ]
}

fn gip() -> Vec<Case> {
    /// A report, or now and then another message.
    fn report<const LENGTH: usize>(dice: &mut Dice) -> Vec<u8> {
        let number = dice.roll() as u8;
        match dice.roll() % 16 {
            0 => packet(7, 0x30, number, &[dice.roll() as u8, 0x5b]),
            1 => packet(3, 0x20, number, &[dice.roll() as u8, 0, 0, 0]),
            2 => packet(0x21, 0x10, number, &dice.bytes(8)),
            _ => {
                let mut report = dice.bytes(LENGTH);
                // (Its triggers have ten bits.)
                [3, 5].into_iter().for_each(|high| report[high] &= 3);
                packet(0x20, 0, number, &report)
            }
        }
    }
    /// The first Elite's. SDL lets its paddles go when the byte they are in is the same as before, so it never is.
    fn elites(dice: &mut Dice) -> Vec<u8> {
        static ODD: AtomicBool = AtomicBool::new(false);
        let mut report = report::<33>(dice);
        if let [0x20, _, _, _, report @ ..] = &mut report[..] {
            report[28] = report[28] & 0x7f | u8::from(ODD.fetch_not(Ordering::Relaxed)) << 7;
        }
        report
    }
    let guitars: Report = |dice| {
        let mut report = report::<14>(dice);
        // (It has five pickups.)
        if report[0] == 0x20 {
            report[8] %= 0x50;
        }
        report
    };
    // (SDL lets these paddles go with each report of the usual kind, and takes them again from the next of their own.)
    let paddles_apart: Report = |dice| packet(0x0c, 0, 1, &dice.bytes(20));
    const ELITE_2: UsbId = (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_2);
    let silent = |what, id, report| Case { triggers: 32, ..Case::new(what, id, false, report).raw(CLASS) };
    let says = |what, id, firmware, name: &str, can: &[u128], report| {
        let mut case = silent(what, id, report);
        case.hello = Some(hello(firmware));
        case.script.answers = says_it_is(name, can);
        case
    };
    const GAMEPAD: &str = "Windows.Xbox.Input.Gamepad";
    // (SDL takes it that all but the oldest have a share button, whatever they say themselves.)
    const NO_SHARE: &[(usize, &str, &str)] = &[(12, "ffff", "7fff")];
    let mut elite_2 = silent("Xbox Elite 2, USB, no hello", ELITE_2, report::<44>);
    elite_2.script.answers.push(("0c20".into(), packet(0x0c, 0x20, 1, &[1, 0, 0, 0, 0, 0, 5, 0, 21, 0, 0, 0, 0, 0])));
    let mut rock_candy = silent("PDP's Rock Candy, USB", (VENDOR_PDP, PRODUCT_PDP_ROCK_CANDY), report::<14>);
    rock_candy.script.answers = says_it_is(GAMEPAD, &[]);
    vec![
        says("Xbox One, USB", (VENDOR_MICROSOFT, 0x02dd), [1, 2], GAMEPAD, &[], report::<14>),
        silent("Xbox One, USB, no hello", (VENDOR_MICROSOFT, 0x02dd), report::<14>),
        says("Xbox Series X, USB", (VENDOR_MICROSOFT, PRODUCT_XBOX_SERIES_X), [5, 9], GAMEPAD, &[CAN_SHARE], report::<44>),
        silent("Xbox Series X, USB, no hello", (VENDOR_MICROSOFT, PRODUCT_XBOX_SERIES_X), report::<44>),
        says("Another's for Series X, USB", (VENDOR_PDP, 0xfff0), [1, 0], GAMEPAD, &[CAN_SHARE], report::<32>),
        says("Another's for Series X that says when, USB", (VENDOR_PDP, 0xfff0), [1, 0], GAMEPAD, &[CAN_SHARE, CAN_SAY_WHEN], report::<44>),
        says("Another's with no share button, USB", (VENDOR_PDP, 0xfff0), [1, 0], GAMEPAD, &[], report::<32>).knows(NO_SHARE),
        says("Xbox Elite, USB", (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_1), [1, 2], GAMEPAD, &[], elites),
        says("Xbox Elite 2, USB, firmware 4", ELITE_2, [4, 8], GAMEPAD, &[CAN_SHARE], report::<18>),
        says("Xbox Elite 2, USB, firmware 5.21", ELITE_2, [5, 21], GAMEPAD, &[CAN_SHARE], report::<44>),
        says("Xbox Elite 2, USB, firmware 5.13", ELITE_2, [5, 13], GAMEPAD, &[CAN_SHARE], paddles_apart)
            // (SDL asks for its paddles once more at first.)
            .tidy(|report| report[2] = 0),
        elite_2,
        rock_candy,
        says("Xbox One arcade stick", (VENDOR_HORI, 0xfff0), [1, 0], "Windows.Xbox.Input.ArcadeStick", &[], report::<30>).knows(NO_SHARE),
        silent("Razer's Atrox", (VENDOR_RAZER, PRODUCT_RAZER_ATROX), report::<14>),
        says("Xbox One flight stick", (VENDOR_HORI, 0xfff0), [1, 0], "Microsoft.Xbox.Input.FlightStick", &[], report::<20>).knows(NO_SHARE).without(&[Axis::RightY, Axis::TriggerRight]),
        silent("Thrustmaster's HOTAS One", (VENDOR_THRUSTMASTER, PRODUCT_THRUSTMASTER_T_FLIGHT_HOTAS_ONE), report::<22>),
        says("PDP's guitar, Xbox One", (VENDOR_PDP, 0x0170), [1, 0], "PDP.Xbox.Guitar.Jaguar", &[], guitars).knows(NO_SHARE),
        says("Mad Catz's drums, Xbox One", (VENDOR_MADCATZ, 0x4262), [1, 0], "MadCatz.Xbox.Drums.Glam", &[], report::<6>).knows(NO_SHARE).without(&AXES),
    ]
}

fn flydigi() -> Vec<Case> {
    const FIRST: UsbId = (VENDOR_FLYDIGI_V1, PRODUCT_FLYDIGI_V1_GAMEPAD);
    let first = |what, model: u8| {
        let mut case = Case::new(what, FIRST, false, |dice| anyhow(dice, 32, &[0x04, 0xfe])).interface(2);
        let mut answer = vec![0; 32];
        (answer[3], answer[15]) = (model, 0xec);
        case.script.answers.push(("05ec".into(), answer));
        case
    };
    // Its own reports, and now and then one that it may be read, or not, or that this has changed.
    let second: Report = |dice| match dice.roll() % 128 {
        0 => anyhow(dice, 32, &[3, 0x5a, 0xa5, 0x10, 0, 0, 0, 0, 0, 0, 0]),
        1 => anyhow(dice, 32, &[3, 0x5a, 0xa5, 0x1c, 0, 0, 0, 0]),
        2..=4 => anyhow(dice, 32, &[3, 0x5a, 0xa5, 0x11]),
        5..=10 => anyhow(dice, 32, &[3, 0x5a, 0xa5, 0x01]),
        _ => anyhow(dice, 32, &[3, 0x5a, 0xa5, 0xef]),
    };
    let takes = |what, product, number: &str, model: u8| {
        let mut case = Case::new(what, (VENDOR_FLYDIGI_V2, product), false, second);
        let answers: [(&str, &[(usize, u8)]); 3] = [("01", &[(5, model), (15, 0x72)]), ("10", &[(9, 1)]), ("1c", &[(5, 1)])];
        for (command, set) in answers {
            let mut answer = vec![0; 32];
            answer[..3].copy_from_slice(&[0x5a, 0xa5, u8::from_str_radix(command, 16).unwrap()]);
            set.iter().for_each(|(at, byte)| answer[*at] = *byte);
            case.script.answers.push((format!("{number}5aa5{command}"), answer));
        }
        case
    };
    let mut cases = vec![
        first("Flydigi Apex 4", 84),
        first("Flydigi Vader 4 Pro", 85),
        first("Flydigi Vader 3, by its name", 1).named("VADER3"),
        takes("Flydigi Apex 5", PRODUCT_FLYDIGI_V2_APEX, "03", 128),
        takes("Flydigi Vader 5 Pro", PRODUCT_FLYDIGI_V2_VADER, "00", 130),
    ];
    // (Their own interface says it is their own. Only that one is read.)
    cases.iter_mut().for_each(|case| case.info.usages = vec![(USAGEPAGE_VENDOR_FLYDIGI, 1)]);
    cases
}

fn sinput() -> Vec<Case> {
    // By what it says it has, its type and labels, its buttons, and its touchpads with their fingers.
    let case = |what, product, has: [u8; 2], is: [u8; 2], buttons: [u8; 4], touchpads: [u8; 2]| {
        let mut answer = vec![0; 64];
        (answer[0], answer[1], answer[20]) = (2, 2, 1);
        answer[4..6].copy_from_slice(&has);
        answer[6..8].copy_from_slice(&is);
        // (4000 µs between its reports, 8 g and 2000 degrees a second at most.)
        answer[8..14].copy_from_slice(&[0xa0, 0x0f, 8, 0, 0xd0, 0x07]);
        answer[14..18].copy_from_slice(&buttons);
        answer[18..20].copy_from_slice(&touchpads);
        let mut case = Case::new(what, (VENDOR_RASPBERRYPI, product), false, |dice| anyhow(dice, 64, &[1]));
        case.script.answers.push(("0302".into(), answer));
        // (SDL has what its parts are for its version. Its id has that here too.)
        case.knows(&[(4, "*", "100")])
    };
    vec![
        case("SInput, GameCube", PRODUCT_HANDHELDLEGEND_GCULTIMATE, [0xfd, 0], [11, 0x41], [0xff, 0x3f, 0x0f, 0], [0, 0]),
        case("SInput, ProGCC", PRODUCT_HANDHELDLEGEND_PROGCC, [0x3d, 0], [7, 0x61], [0xff, 0xff, 0x0f, 0], [0, 0]),
        case("SInput, all there is", PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC, [0xff, 3], [5, 0x80], [0xff, 0xff, 0xff, 0x0f], [1, 2]),
        case("SInput, two touchpads", PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC, [0xd0, 1], [1, 0], [0xff, 0x0d, 0xf4, 0x03], [2, 2]),
        case("SInput, small", PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC, [0, 0], [1, 0x20], [0xff, 0x38, 0x02, 0x05], [1, 1]),
        case("SInput, right stick", PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC, [0x24, 1], [2, 0], [0xff, 0x4c, 0x41, 0x01], [1, 1]),
        case("SInput, gyroscope", PRODUCT_BONZIRICHANNEL_FIREBIRD, [0xfa, 2], [5, 0xa0], [0xff, 0xff, 0, 0], [0, 0]),
    ]
}

fn valve() -> Vec<Case> {
    const DONGLE: UsbId = (VENDOR_VALVE, PRODUCT_VALVE_STEAM_CONTROLLER_DONGLE);
    const SECOND_DONGLE: UsbId = (VENDOR_VALVE, PRODUCT_VALVE_STEAM_PROTEUS_DONGLE);
    // (The triggers' numbers have 15 bits.)
    fn small(mut report: Vec<u8>, highs: [usize; 2]) -> Vec<u8> {
        highs.into_iter().for_each(|high| report[high] &= 0x7f);
        report
    }
    // (It says how long it is from one report to the next.)
    let mut attributes = [0; 65];
    attributes[1..13].copy_from_slice(&[0x83, 10, 4, 1, 2, 3, 4, 11, 0x88, 0x13, 0, 0]);
    let first: Report = |dice| anyhow(dice, 64, &[1, 0, 1, 60]);
    let second: Report = |dice| match dice.roll() % 16 {
        0 => {
            let mut battery = anyhow(dice, 15, &[0x43]);
            (battery[1], battery[2]) = (battery[1] % 5, battery[2] % 101);
            battery
        }
        kind => small(anyhow(dice, 54, &[if kind % 2 == 0 { 0x42 } else { 0x45 }]), [7, 9]),
    };
    let mut pieces = [0; 21];
    pieces[..10].copy_from_slice(&[3, 3, 0xc0, 0x83, 5, 11, 0x98, 0x3a, 0, 0]);
    let firsts = |mut case: Case| {
        case.lengths = 65..=65;
        case
    };
    let seconds = |mut case: Case| {
        // (The motors are told again and again.)
        case.lengths = 64..=64;
        case.again = Some(|report| report[0] == 0x80);
        case
    };
    let mut deck = Case::new("Steam Deck", (VENDOR_VALVE, 0x1205), false, |dice| small(anyhow(dice, 64, &[1, 0, 9, 64]), [45, 47]));
    // (It is told not to be a mouse every so often, which SDL counts by how often it looks.)
    deck.tidy = |report| {
        if matches!(report[..], [0, 0x81 | 0x87, ..]) {
            report.clear();
        }
    };
    let mut newer = Case::new("Steam Controller 2, newer", (VENDOR_VALVE, 0x1302), false, |dice| small(anyhow(dice, 54, &[0x47]), [7, 9]));
    newer.leap = ((1 << 32) - (1 << 21)) * 1000;
    let mut second_dongle = Case::new("Steam Controller 2's dongle", SECOND_DONGLE, false, |dice| match dice.roll() % 16 {
        0 => vec![0x79, 1],
        1 => vec![0x46, 2],
        _ => small(anyhow(dice, 46, &[0x42]), [7, 9]),
    })
    .interface(2);
    // (SDL doesn't tell a controller that has come within three seconds of the last not to be a mouse, and goes on shaking
    // it if it shook the last. This does neither.)
    second_dongle.tidy = |report| {
        if report.starts_with(&[1, 0x87, 3, 9]) || report[0] == 0x80 {
            report.clear();
        }
    };
    vec![
        firsts(Case::new("Steam Controller", (VENDOR_VALVE, 0x1102), false, first).interface(2).has(&attributes)),
        firsts(
            Case::new("Steam Controller's dongle", DONGLE, false, |dice| match dice.roll() % 16 {
                0 => vec![1, 0, 3, 1, 1],
                1 => vec![1, 0, 3, 1, 2],
                _ => anyhow(dice, 64, &[1, 0, 1, 60]),
            })
            .interface(1)
            .has(&attributes)
            // (SDL takes the first report only for whether there is a controller, and ours has its state too.)
            .quiet(),
        ),
        firsts(
            Case::new("Steam Controller, Bluetooth", (VENDOR_VALVE, 0x1106), true, |dice| {
                let which = [0xc0, 0xc0, 0xc0, 0xc0, 0x80, 0xc1, 0x00, 0xc2][dice.roll() as usize % 8];
                let mut report = anyhow(dice, 20, &[3, which]);
                // (What it has fits in one, or in two if this is the first of them.)
                let (has, mut room) = (dice.roll(), if which == 0x80 { 34 } else { 16 });
                (report[2], report[3]) = (4, 0);
                for (byte, bit, length) in [(2, 0x10, 3), (2, 0x20, 2), (2, 0x40, 3), (2, 0x80, 4), (3, 0x01, 4), (3, 0x02, 4), (3, 0x04, 6), (3, 0x08, 6)] {
                    if has >> (byte * 8) & bit != 0 && length <= room {
                        report[byte] |= bit as u8;
                        room -= length;
                    }
                }
                report
            })
            .has(&pieces),
        ),
        deck,
        seconds(Case::new("Steam Controller 2", (VENDOR_VALVE, 0x1302), false, second)),
        seconds(newer),
        seconds(second_dongle),
    ]
}

fn gamecube() -> Vec<Case> {
    const ADAPTER: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER);
    const EVORETRO: UsbId = (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER1);
    // (SDL doesn't look at a controller's first report, and so not at how far its sticks and triggers go there.)
    // (Some have an axis the other way around.)
    fn near(places: &mut [u8]) {
        places.iter_mut().for_each(|place| *place = (*place).clamp(40, 215));
    }
    fn adapters(dice: &mut Dice, there: u8, near_by: bool) -> Vec<u8> {
        let first = dice.reports == 0;
        let mut report = anyhow(dice, 37, &[0x21, there]);
        if first || near_by {
            near(&mut report[4..10]);
        }
        [10, 19, 28].into_iter().for_each(|slot| report[slot] &= !0x30);
        report
    }
    fn evoretros(dice: &mut Dice, length: usize) -> Vec<u8> {
        let first = dice.reports == 0;
        let slot = 1 + (dice.roll() % 4 == 0) as u8;
        let mut report = if length == 10 { anyhow(dice, 10, &[slot]) } else { anyhow(dice, length, &[]) };
        if first {
            near(&mut report[length - 7..length - 1]);
        }
        report
    }
    vec![
        Case::new("GameCube adapter", ADAPTER, false, |dice| adapters(dice, 0x14, false)).quiet(),
        Case::new("GameCube adapter, coming and going", ADAPTER, false, |dice| {
            let there = if dice.roll() % 8 == 0 { 0 } else { 0x20 };
            adapters(dice, there, true)
        })
        .quiet(),
        Case::new("EVORETRO's GameCube adapter", EVORETRO, false, |dice| evoretros(dice, 10)).quiet(),
        // (It tells its version by its first report.)
        Case { again: Some(|report| report[0] == 0), ..Case::new("EVORETRO's GameCube adapter, version 7", EVORETRO, false, |dice| evoretros(dice, 9)) },
    ]
}

fn switch_2() -> Vec<Case> {
    const PRO: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_PRO);
    const GAMECUBE: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_GAMECUBE_CONTROLLER);
    const LEFT: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_LEFT);
    const RIGHT: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_RIGHT);
    /// With blocks in its memory, by where they are and what is how far in each.
    fn remembers(mut case: Case, blocks: &[(u32, usize, Vec<u8>)]) -> Case {
        for (at, place, what) in blocks {
            let mut answer = vec![0; 0x50];
            answer[0x10 + place..][..what.len()].copy_from_slice(what);
            case.script.commands.push((format!("0291000100080000{}{}", "0".repeat(8), hex(&at.to_le_bytes())), answer));
        }
        case
    }
    let makers = |at, numbers| (at, 0x28, pack(numbers));
    let owners = |at, numbers| (at, 0, [vec![0xb2, 0xa1], pack(numbers)].concat());
    let left = || makers(0x13080, [2000, 2100, 1500, 1400, 1300, 1600]);
    let right = || makers(0x130c0, [2100, 1900, 1200, 1450, 1500, 1350]);
    /// With what its clock says, which counts so many in the 4 ms between two reports.
    fn ticking(dice: &Dice, mut report: Vec<u8>, every: u32) -> Vec<u8> {
        report[0x2b..0x2f].copy_from_slice(&(70_000 + dice.reports * every).to_le_bytes());
        report
    }
    let any: Report = |dice| {
        let report = anyhow(dice, 64, &[5]);
        ticking(dice, report, 4000)
    };
    let other: Report = |dice| {
        let report = anyhow(dice, 64, &[5]);
        ticking(dice, report, 2500)
    };
    // (SDL doesn't have the rails' buttons of one in a pair, or the grip's of one alone.)
    let paired: Report = |dice| {
        let mut report = anyhow(dice, 64, &[5]);
        [5, 7].into_iter().for_each(|byte| report[byte] &= !0x30);
        ticking(dice, report, 4000)
    };
    let alone: Report = |dice| {
        let mut report = anyhow(dice, 64, &[5]);
        report[8] = 0;
        ticking(dice, report, 4000)
    };
    let turns = || (0x13040, 4, [0.25f32, -0.5, 1.0].iter().flat_map(|turns| turns.to_le_bytes()).collect());
    let serial = || (0x13000, 2, b"HEW10012345678".to_vec());
    let cases = [
        remembers(Case::new("Switch 2 Pro", PRO, false, any), &[left(), right(), turns(), serial()]),
        remembers(Case::new("Switch 2 Pro, another clock", PRO, false, other), &[left(), right(), turns()]),
        remembers(Case::new("Switch 2 Pro, set by its owner", PRO, false, any), &[left(), right(), owners(0x1f_c080, [2048, 2047, 1700, 1650, 1600, 1550])]),
        remembers(Case::new("Switch 2 Pro, forgetful", PRO, false, any), &[(0x13140, 0, vec![0])]),
        remembers(Case::new("Switch 2's GameCube", GAMECUBE, false, any), &[left(), right(), (0x13140, 0, vec![30, 36])]),
        remembers(Case::new("Joy-Con 2, left", LEFT, false, alone), &[left()]),
        remembers(Case::new("Joy-Con 2, right", RIGHT, false, alone), &[left()]),
        remembers(Case::new("Joy-Con 2, left, upright", LEFT, false, paired), &[left()]).upright(),
        remembers(Case::new("Joy-Con 2, right, upright", RIGHT, false, paired), &[left()]).upright(),
    ];
    // (SDL leaves out what one says before a game has opened it, which counts for how its clock goes.)
    cases.map(Case::quiet).into()
}

fn others() -> Vec<Case> {
    const SHIELD: [UsbId; 2] = [(VENDOR_NVIDIA, PRODUCT_NVIDIA_SHIELD_CONTROLLER_V103), (VENDOR_NVIDIA, PRODUCT_NVIDIA_SHIELD_CONTROLLER_V104)];
    let whole_8bitdo: Report = |dice| around::<1>(dice, 34, &[4]);
    let receiver: Report = |dice| match dice.roll() % 16 {
        0 => vec![8, if dice.roll() % 4 == 0 { 0 } else { 0x80 }],
        _ => anyhow(dice, 29, &[0]),
    };
    let address_8bitdo = [6, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 0, 0, 0xaa];
    let eight_bit_do = |what, product, report| Case::new(what, (VENDOR_8BITDO, product), false, report).has(&address_8bitdo);
    vec![
        Case::new("Stadia", (VENDOR_GOOGLE, PRODUCT_GOOGLE_STADIA_CONTROLLER), false, |dice| {
            let mut report = around::<1>(dice, 11, &[3]);
            // (Its sticks go from 1.)
            report[4..8].iter_mut().for_each(|place| *place = (*place).max(1));
            report
        }),
        Case::new("Luna, USB", (VENDOR_AMAZON, PRODUCT_AMAZON_LUNA_CONTROLLER), false, |dice| around::<3>(dice, 10, &[])),
        Case::new("Luna, Bluetooth", (BLUETOOTH_VENDOR_AMAZON, BLUETOOTH_PRODUCT_LUNA_CONTROLLER), true, |dice| match dice.roll() % 8 {
            0 | 1 => anyhow(dice, 2, &[2]),
            2 => anyhow(dice, 2, &[4]),
            _ => around::<13>(dice, 17, &[1]),
        }),
        Case::new("SHIELD, first", SHIELD[0], false, |dice| match dice.roll() % 4 {
            0 => anyhow(dice, 8, &[2]),
            _ => around::<3>(dice, 16, &[1]),
        }),
        Case::new("SHIELD, second", SHIELD[1], false, |dice| around::<2>(dice, 25, &[1])).tidy(|report| report[2] = 0),
        Case::new("HORI's for Steam, USB", (VENDOR_HORI, PRODUCT_HORI_STEAM_CONTROLLER), false, |dice| {
            let mut report = around::<5>(dice, 64, &[7]);
            report[38..44].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
            report
        }),
        Case::new("HORI's for Steam, Bluetooth", (VENDOR_HORI, PRODUCT_HORI_STEAM_CONTROLLER_BT), true, |dice| around::<5>(dice, 25, &[0])),
        Case::new("ZUIKI's Mascon", (VENDOR_ZUIKI, PRODUCT_ZUIKI_MASCON_PRO), false, |dice| around::<2>(dice, 8, &[])),
        Case::new("ZUIKI's Evotop, Bluetooth", (VENDOR_ZUIKI, PRODUCT_ZUIKI_EVOTOP_PC_BT), true, |dice| {
            let mut report = around::<13>(dice, 29, &[]);
            // (Its triggers have ten bits.)
            [10, 12].into_iter().for_each(|high| report[high] &= 3);
            report
        }),
        eight_bit_do("8BitDo SN30 Pro", PRODUCT_8BITDO_SN30_PRO, whole_8bitdo),
        Case::new("8BitDo SN30 Pro, old", (VENDOR_8BITDO, PRODUCT_8BITDO_SN30_PRO), false, |dice| around::<2>(dice, 9, &[])),
        eight_bit_do("8BitDo SF30 Pro", PRODUCT_8BITDO_SF30_PRO, whole_8bitdo),
        eight_bit_do("8BitDo Pro 2", PRODUCT_8BITDO_PRO_2, whole_8bitdo),
        eight_bit_do("8BitDo Pro 3", PRODUCT_8BITDO_PRO_3, whole_8bitdo),
        Case::new("8BitDo Ultimate 2", (VENDOR_8BITDO, PRODUCT_8BITDO_ULTIMATE2_WIRELESS), false, whole_8bitdo),
        Case::new("8BitDo Ultimate 3", (VENDOR_8BITDO, PRODUCT_8BITDO_ULTIMATE3), false, whole_8bitdo),
        Case::new("Xbox 360, wired", (VENDOR_ASTRO, PRODUCT_ASTRO_C40_XBOX360), false, |dice| anyhow(dice, 20, &[0, 20]))
            // (SDL says it has a touchpad, which is never pressed.)
            .knows(&[(12, "107fff", "7fff")]),
        Case::new("Steam's, in front of a DualSense", (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), false, |dice| anyhow(dice, 20, &[0, 20])).steams(1),
        Case::new("Steam's, in front of a Switch Pro", (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), false, |dice| anyhow(dice, 20, &[0, 20])).steams(2),
        Case::new("Steam's, in front of an Xbox's", (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), false, |dice| anyhow(dice, 20, &[0, 20])).steams(3),
        Case::new("Steam's, in front of two halves", (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), false, |dice| anyhow(dice, 20, &[0, 20])).steams(4),
        Case::new("Steam's, in front of nothing", (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), false, |dice| anyhow(dice, 20, &[0, 20])).steams(5),
        Case::new("Xbox 360, raw USB", (0x0e6f, 0xfff0), false, |dice| anyhow(dice, 20, &[0, 20])).raw((0xff, 93, 1)),
        Case::new("Xbox 360, receiver, raw USB", (VENDOR_MICROSOFT, 0xfff0), false, receiver).raw((0xff, 93, 129)),
        Case::new("Xbox 360, receiver", (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRELESS_RECEIVER), false, receiver),
    ]
}

/// SDL, with the device of a case that has sent these reports.
fn sdl(program: &str, case: &Case, first: &[Vec<u8>], mappings: &str) -> Oracle {
    let info = &case.info;
    let mut command = Command::new(program);
    command
        .args([info.id.0, info.id.1, info.version].map(|id| format!("{id:x}")))
        .arg(u8::from(info.bluetooth).to_string())
        .args(info.usages.first().map_or([0, 0], |usage| [usage.0, usage.1]).map(|usage| format!("{usage:x}")))
        .args([&info.serial, &info.maker, &info.product])
        .arg(info.interface.map_or("-1".into(), |interface| interface.to_string()))
        .args([info.class.0, info.class.1, info.class.2].map(|part| part.to_string()))
        .args(case.script.features.values().map(|report| format!("f{}", hex(report))))
        .args(case.script.answers.iter().map(|(asked, said)| format!("a{asked}={}", hex(said))))
        .args(case.script.commands.iter().map(|(asked, said)| format!("c{asked}={}", hex(said))))
        .args((!info.descriptor.is_empty()).then(|| format!("d{}", hex(&info.descriptor))))
        .args(first.iter().map(|report| format!("r{}", hex(report))))
        .env("SDL_JOYSTICK_HIDAPI_VERTICAL_JOY_CONS", u8::from(case.upright).to_string())
        .env("SDL_GAMECONTROLLERCONFIG", mappings);
    if case.steams {
        command.env("SteamVirtualGamepadInfo", steams_file()).env("SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD", "1");
    }
    Oracle::new(&mut command)
}

/// What it is, held so.
fn is(bench: &Bench, upright: bool) -> Info {
    match &bench.found {
        Some((_, Some(half))) if !upright => half.alone(&bench.info),
        _ => bench.info.clone(),
    }
}

/// What this library's holds, and has felt since the last.
fn holds(bench: &mut Bench, upright: bool) -> (Option<Pad>, State) {
    let mut felt = std::mem::take(&mut bench.sensed);
    let Some(mut pad) = bench.pad else { return (None, None) };
    if let (Some((_, Some(half))), false) = (&bench.found, upright) {
        pad = half.sideways(&pad);
    }
    // (SDL has what a Switch 2's sensors feel as if it were held on its side even when it isn't.)
    if let Some((_, Some(half))) = &bench.found
        && (!upright || matches!(bench.info.product, PRODUCT_NINTENDO_SWITCH2_JOYCON_LEFT | PRODUCT_NINTENDO_SWITCH2_JOYCON_RIGHT))
    {
        felt.iter_mut().for_each(|sensed| *sensed = half.felt_sideways(*sensed));
    }
    (Some(pad), Some(Held { felt, ..state(&pad) }))
}

/// A controller with a mapping of a player's own.
struct Moved {
    line: String,
    mapping: Mapping,
    /// What it makes of what the driver says, and of each axis a little lower, a little higher and in the very middle if it
    /// is near that. Where one thing becomes another SDL may have the other: it rounds an axis, and leaves it where it
    /// started till it has moved some way. The last has a stick that is all the way down all the way up: SDL turns some
    /// around, and their lowest number has no other side.
    moved: [Renumbered; 5],
    /// How far SDL may be from that.
    near: i32,
    /// What it has that has no number.
    missing: Vec<String>,
}

impl Moved {
    /// One for a controller like this, with all that it turns out to have.
    fn of(mut bench: Bench, case: &Case) -> Moved {
        let mut dice = Dice::NEW;
        dice.reports = case.talks.into();
        for _ in 0..10 {
            bench.wait(APART);
            bench.says(&(case.report)(&mut dice));
            dice.reports += 1;
        }
        let info = is(&bench, case.upright);
        let has = |output: &Output| match output {
            Output::Press(button) => info.buttons.contains(button),
            Output::Move(axis, _) => info.axes.contains(axis) && !case.lacks.contains(axis),
        };
        let numbers = numbers(&info);
        let is_numbered = |is: &dyn Fn(&Output) -> bool| numbers.iter().any(|(output, _)| is(output));
        let buttons = info.buttons.iter().filter(|button| !is_numbered(&|output| *output == Output::Press(**button))).map(|button| format!("{button:?}"));
        let axes = info.axes.iter().filter(|axis| !is_numbered(&|output| matches!(output, Output::Move(of, _) if of == *axis))).map(|axis| format!("{axis:?}"));
        let missing: Vec<_> = buttons.chain(axes).collect();
        let (mut axes, mut others) = (Vec::new(), Vec::new());
        for (_, input) in numbers.iter().filter(|(output, _)| has(output)) {
            match input {
                Input::Button(number) => others.push(format!("b{number}")),
                Input::Hat(hat, direction) => others.push(format!("h{hat}.{direction}")),
                Input::Axis(number, _) | Input::Flipped(number, _) => axes.push(usize::from(*number)),
            }
        }
        let line = players_of(info.guid, axes, others, &mut dice);
        let mapping = Mapping::parse(&line).unwrap();
        // (Half an axis may be a whole one, and a trigger all of one.)
        Moved { moved: [(); 5].map(|()| Renumbered::new(&info, &mapping)), near: case.triggers as i32 * 4 + 4, line, mapping, missing }
    }

    fn holds(&mut self, info: &Info, pad: &Pad) -> [Held; 5] {
        let little = (32767 / 80 + self.near) as f32 / 32767.0;
        let mut which = 0..;
        self.moved.each_mut().map(|moved| {
            let (mut pad, which) = (*pad, which.next().unwrap());
            for axis in AXES {
                let (low, middle) = if matches!(axis, Axis::TriggerLeft | Axis::TriggerRight) { (0.0, 0.5) } else { (-1.0, 0.0) };
                let at = match (which, pad.axis(axis)) {
                    (1, at) => at - little,
                    (2, at) => at + little,
                    (3, at) if (at - middle).abs() <= little => middle,
                    (4, 1.0) if matches!(axis, Axis::LeftY | Axis::RightY) => -1.0,
                    (_, at) => at,
                };
                pad.set_axis(axis, at.clamp(low, 1.0));
            }
            moved.is(info);
            state(&moved.pad(&pad))
        })
    }

    /// Whether SDL's has the same buttons held, and the same axes where one of these has them.
    fn are(&self, sdl: &Held, ours: &[Held; 5]) -> bool {
        let buttons = BUTTONS.iter().all(|button| ours.iter().any(|ours| ours.buttons.contains(button) == sdl.buttons.contains(button)));
        let axes = (0..).zip(AXES).zip(sdl.axes).all(|((number, axis), sdl): ((usize, Axis), i32)| {
            let ours = ours.each_ref().map(|ours| ours.axes[number]);
            let (low, high) = (ours.iter().min().unwrap() - self.near, ours.iter().max().unwrap() + self.near);
            // (A button that is all of a stick's axis is at the low end by SDL's events when it is let go, as it is here.
            // Asked where the axis is, SDL says in the middle.)
            let is_button = || self.mapping.binds.iter().any(|bind| matches!(bind, (Output::Move(of, Span::Whole), Input::Button(_)) if *of == axis));
            // (In the middle, an axis whose halves are for two things is both by SDL when asked. By its events it is the first,
            // as it is here.)
            let is_second = || {
                let binds = &self.mapping.binds;
                let half = |input: &Input| match input {
                    Input::Axis(number, part) | Input::Flipped(number, part) if *part != Span::Whole => Some(*number),
                    _ => None,
                };
                let at = binds.iter().position(|(output, input)| matches!(output, Output::Move(of, _) if *of == axis) && half(input).is_some());
                at.is_some_and(|at| binds[..at].iter().any(|(_, input)| half(input) == half(&binds[at].1)))
            };
            (low..=high).contains(&sdl) || (sdl == 0 && ours == [-32767; 5] && is_button()) || (sdl == -32768 && ours[3] == 0 && is_second())
        });
        buttons && axes
    }
}

/// How long it is between two reports.
const APART: Duration = Duration::from_millis(150);

/// Something to ask of a gamepad, as SDL is asked and as ours is. `player` is whose it is, and isn't asked again. A report
/// of a game's own is so long.
fn asks(dice: &mut Dice, player: &mut Option<u8>, lengths: &RangeInclusive<usize>) -> (String, Ask) {
    let [a, b, c, ..] = std::array::from_fn::<_, 3, _>(|_| dice.roll() as u16);
    // (SDL doesn't ask again for one that has no end, which a controller may end by itself. This does. None ends just
    // as a step does.)
    let length = [105, 605, 1105, 2705, 6305, 60_005][dice.below(6)];
    let lasts = Duration::from_millis(length);
    // (Now and then they are told to stop.)
    let motors = if dice.roll() % 4 == 0 { [0; 2] } else { [a, b] };
    match dice.below(8) {
        0 => {
            let to = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6), Some(7), Some(8)];
            *player = to.into_iter().cycle().skip(dice.below(10)).find(|to| to != player).unwrap();
            (format!("p{}", player.map_or(-1, i32::from)), Ask::Player(*player))
        }
        1..=2 => (format!("m{} {} {length}", motors[0], motors[1]), Ask::Rumble(motors, lasts)),
        3..=4 => (format!("t{} {} {length}", motors[0], motors[1]), Ask::RumbleTriggers(motors, lasts)),
        5 => {
            let color = [a, b, c].map(|part| part as u8);
            (format!("c{} {} {}", color[0], color[1], color[2]), Ask::Light(color))
        }
        6 => {
            let on = dice.roll() % 4 != 0;
            (format!("s{}", u8::from(on)), Ask::Sensors(on))
        }
        _ => {
            let length = lengths.start() + dice.below(1 + lengths.end() - lengths.start());
            let report = dice.bytes(length);
            (format!("e{}", hex(&report)), Ask::Send(report))
        }
    }
}

/// What one of the two has sent its controller and the other hasn't yet, with how many steps ago that was.
#[derive(Default)]
struct Sent {
    sdl: Vec<(u32, String)>,
    ours: Vec<(u32, String)>,
    /// What each was last sent of what is sent again and again, by the reports' first byte.
    again: [BTreeMap<u8, Vec<u8>>; 2],
}

impl Sent {
    /// Take what each has sent now, and leave what both have. What one has only is said a step later: where a step ends
    /// is nothing that either knows.
    fn differ(&mut self, sdl: &str, bench: &mut Bench, tidy: fn(&mut Vec<u8>), again: Option<fn(&[u8]) -> bool>) -> Option<String> {
        let words = |kind: char, sent: Vec<Vec<u8>>| sent.into_iter().map(move |report| (kind, report));
        let ours: Vec<_> = words('w', std::mem::take(&mut bench.written)).chain(words('f', std::mem::take(&mut bench.set))).collect();
        let sdl = sdl.split_whitespace().map(|word| {
            let mut report: Vec<u8> = word.as_bytes()[1..].chunks(2).map(|two| u8::from_str_radix(str::from_utf8(two).unwrap(), 16).unwrap()).collect();
            // (What this has its hidapi send a report as it is by.)
            if let Some(rest) = report.strip_prefix(b"MAGIC0") {
                report = [&[0], rest].concat();
            }
            (word.chars().next().unwrap(), report)
        });
        let tidied = |last: &mut BTreeMap<u8, Vec<u8>>, (kind, mut report): (char, Vec<u8>)| {
            tidy(&mut report);
            if report.is_empty() {
                return None;
            }
            let is_again = again.is_some_and(|again| again(&report)) && last.insert(report[0], report.clone()).as_ref() == Some(&report);
            (!is_again).then(|| (0, format!("{kind}{}", hex(&report))))
        };
        let [last, our_last] = &mut self.again;
        // (One that comes twice is as good as one: a rumble that is asked for again just as its time has come.)
        let mut sdl: Vec<_> = sdl.filter_map(|sent| tidied(last, sent)).collect();
        let mut ours: Vec<_> = ours.into_iter().filter_map(|sent| tidied(our_last, sent)).collect();
        sdl.dedup();
        ours.dedup();
        self.sdl.extend(sdl);
        self.ours.extend(ours);
        self.sdl.retain(|(_, sent)| self.ours.iter().position(|(_, ours)| ours == sent).map(|at| self.ours.remove(at)).is_none());
        let late = |sent: &mut Vec<(u32, String)>| {
            sent.iter_mut().for_each(|(age, _)| *age += 1);
            sent.extract_if(.., |(age, _)| *age > 1).map(|(_, report)| report).collect::<Vec<_>>()
        };
        let (sdl, ours) = (late(&mut self.sdl), late(&mut self.ours));
        (!sdl.is_empty() || !ours.is_empty()).then(|| format!("    SDL  sent {sdl:?}\n    ours sent {ours:?}"))
    }
}

/// What differs of one case, and what was compared. It may have a mapping of a player's `own`, which is any.
fn compare(program: &str, case: Case, own: bool) -> (String, bool) {
    let mut dice = Dice::NEW;
    let first: Vec<_> = case.hello.clone().into_iter().chain(case.talks.then(|| (case.report)(&mut dice))).collect();
    dice.reports = case.talks.into();
    let steam = if case.steams { Steam { gives_its_own: true, behind: Some(steams_file()), ..Steam::default() } } else { Steam::default() };
    let bench = || Bench::under(steam.clone(), case.info.clone(), case.script.clone(), &first);
    let mut own = own.then(|| Moved::of(bench(), &case));
    let mut bench = bench();
    if bench.found.is_none() {
        return (format!("{}: no driver", case.what), false);
    }
    let mut oracle = sdl(program, &case, &first, own.as_ref().map_or("", |own| &own.line));
    let Case { what, upright, triggers, report, tidy, again, knows, lengths, settles, leap, .. } = case;

    let mut differ: Vec<_> = own.iter().filter(|own| !own.missing.is_empty()).map(|own| format!("  without a number: {}", own.missing.join(", "))).collect();
    let (mut states, mut sents, mut abouts, mut felts) = (0, 0, 0, 0);
    // How many steps SDL has had its gamepad for, and where each axis started if it has hardly moved since.
    let (mut age, mut start) = (0, [Some(0); 6]);
    // How many reports SDL has left out since then, and what ours held before.
    let (mut left_out, mut held_before) = (0, None);
    // How far SDL's clock for each that its sensors feel at once is from ours, since they were asked for.
    let mut clocks = BTreeMap::new();
    let mut sent = Sent::default();
    // (To look at what each is sent in some steps, as in ANYPAD_TRACE=30-40.)
    let trace = std::env::var("ANYPAD_TRACE").ok().and_then(|steps| {
        let (from, to) = steps.split_once('-')?;
        Some(from.parse::<i32>().ok()?..=to.parse().ok()?)
    });
    let (mut player, mut passed, mut which) = (None, 0, String::new());
    // As much time has to pass for ours as has for SDL, which may have waited for its controller. With it comes which
    // gamepad SDL has.
    let catch_up = |oracle: &mut Oracle, bench: &mut Bench, passed: &mut u64| {
        let says = oracle.say("n");
        let (now, gamepad) = says.split_once(' ').map(|(now, gamepad)| (now.parse::<u64>().unwrap(), gamepad.to_string())).unwrap();
        // (SDL's clock starts later than ours.)
        bench.wait(Duration::from_millis(now - if *passed == 0 { now } else { *passed }));
        *passed = now;
        (now, gamepad)
    };
    for round in 0..=2000 {
        let mut step = String::new();
        let mut sdl = None;
        if round == 0 {
            sdl = Some(oracle.answer());
            step = "at first".into();
        } else if age > 12 && dice.roll() % 4 == 0 {
            let (line, ask) = asks(&mut dice, &mut player, &lengths);
            if let Ask::Sensors(_) = ask {
                clocks.clear();
            }
            step = format!("{}, ", line.trim_start());
            let _ = oracle.ask(&line);
            if let (Some(_), Ask::Rumble(..)) = (again, &ask) {
                // (When SDL asks for the last one again, it loses another that comes just then.)
                let _ = oracle.ask("x");
            }
            bench.asks(ask);
            let _ = catch_up(&mut oracle, &mut bench, &mut passed);
        }
        if round % 100 == 99 {
            // It says nothing for longer than a controller does.
            (0..3).for_each(|_| sdl = Some(oracle.ask("w250")));
            step += "quiet";
        }
        let says = sdl.is_none().then(|| report(&mut dice));
        dice.reports += u32::from(says.is_some());
        if let Some(says) = &says {
            sdl = Some(oracle.ask(&format!("r{}", hex(says))));
            step += &hex(says);
        }
        if let Some(says) = &says {
            // (It comes once that has passed, and what is done about it may take longer.)
            bench.wait(APART);
            passed += APART.as_millis() as u64;
            bench.says(says);
        }
        let (now, gamepad) = catch_up(&mut oracle, &mut bench, &mut passed);
        let (sdl, (pad, ours)) = (sdl.flatten(), holds(&mut bench, upright));
        let moved = own.as_mut().zip(pad).map(|(own, pad)| own.holds(&is(&bench, upright), &pad));

        // (It may have gone and come back at once.)
        let is_new = gamepad != std::mem::replace(&mut which, gamepad.clone());
        let was = if is_new { 0 } else { age };
        age = if sdl.is_some() { was + 1 } else { 0 };
        let ours_held = ours.as_ref().map(|held| Held { felt: Vec::new(), ..held.clone() });
        left_out = if age <= 1 { 1 } else { left_out + u32::from(ours_held != held_before) };
        held_before = ours_held;
        let same = match (&sdl, &ours) {
            // SDL leaves out up to three reports once a controller has come. They are there for it all the same.
            // (At rest, an axis it turns around is at -1, and a trigger that isn't there is half pressed.)
            (Some(held), Some(_)) if left_out <= 3 && (moved.is_some() || held.buttons.is_empty() && held.axes.iter().all(|at| matches!(at, -1 | 0 | 16383))) => {
                start = [None; 6];
                true
            }
            (Some(held), Some(our_held)) => {
                states += 1;
                let axes = held.axes.iter().zip(&our_held.axes).zip(&mut start).zip([2, 2, 2, 2, triggers, triggers]).all(|(((sdl, ours), start), near)| {
                    // (SDL leaves an axis where it started till it has moved some way from there, and what it cuts off
                    // here is rounded.)
                    let still = *start.get_or_insert(*sdl) == *sdl;
                    if !still {
                        *start = Some(i32::MAX);
                    }
                    // (The lowest number there is, the other way around, is one too many for SDL, and stays what it is.)
                    matches!((*sdl, *ours), (16383, 0) | (-32768, 32767)) || sdl.abs_diff(*ours) <= if still { 32767 / 80 + near } else { near }
                });
                felts += held.felt.len();
                let felt = held.felt.len() == our_held.felt.len()
                    && held.felt.iter().zip(&our_held.felt).enumerate().all(|(nth, (sdl, ours))| {
                        let [theirs, at] = [sdl.at, ours.at].map(|at| at.as_nanos() as i128);
                        let apart = *clocks.entry(nth).or_insert(theirs - at);
                        sdl.sensor == ours.sensor && near(sdl.felt, ours.felt) && (theirs - at - apart + 2000).rem_euclid(leap) <= 4000
                    });
                let same = match &moved {
                    Some(moved) => own.as_ref().unwrap().are(held, moved),
                    None => held.buttons == our_held.buttons && axes,
                };
                same && felt && held.same_besides(our_held)
            }
            (None, None) => true,
            _ => false,
        };
        if !same {
            let ours = moved.as_ref().map_or(ours, |moved| Some(moved[0].clone()));
            differ.push(format!("  {round}: {step}\n    SDL  {sdl:?}\n    ours {ours:?}"));
        }

        let reports = oracle.say("l");
        if trace.as_ref().is_some_and(|steps| steps.contains(&round)) {
            let ours: Vec<_> = bench.written.iter().chain(&bench.set).map(|sent| hex(sent)).collect();
            println!("{what}, {round} at {now}: {step}\n    SDL  {}\n    ours {}", reports.replace(' ', "\n         "), ours.join("\n         "));
        }
        if (was == 0) != (age == 0) || age <= 4 {
            // It has come or gone: each sets it up as it does. From then on it is the first player's, or whose Steam says.
            if was == 0 && age == 1 {
                player = bench.info.player.or(Some(0));
                bench.asks(Ask::Player(player));
                bench.wait(settles);
                clocks.clear();
            }
            // (By now they have seen all there is to know of it.)
            if age == 4 {
                let (sdl, ours) = (oracle.say("i"), in_words(&own.as_ref().map_or_else(|| is(&bench, upright), |own| own.moved[0].info(is(&bench, upright)))));
                abouts += 1;
                let mut pairs = sdl.split('\t').zip(ours.split('\t')).enumerate();
                if !pairs.all(|(at, (sdl, ours))| sdl == ours || knows.iter().any(|(of, theirs, better)| *of == at && ["*", sdl].contains(theirs) && *better == ours)) {
                    differ.push(format!("  {round}: it is\n    SDL  {sdl}\n    ours {ours}"));
                }
            }
            sent = Sent::default();
            let ours = (std::mem::take(&mut bench.written), std::mem::take(&mut bench.set));
            // (To look at what each starts with, which isn't compared.)
            if std::env::var("ANYPAD_START").is_ok() {
                let ours = [ours.0, ours.1].map(|sent| sent.iter().map(|sent| hex(sent)).collect::<Vec<_>>().join(" "));
                println!("{what}, {round}:\n    SDL  {reports}\n    ours {}, features {}", ours[0], ours[1]);
            }
        } else {
            sents += reports.split_whitespace().count();
            if let Some(how) = sent.differ(&reports, &mut bench, tidy, again) {
                differ.push(format!("  by {round}: {step}\n{how}"));
            }
        }
    }
    let how = own.iter().filter(|_| !differ.is_empty()).map(|own| format!("  {}", own.line)).chain(differ.iter().take(4).cloned()).map(|step| format!("\n{step}")).collect::<String>();
    let said = format!("{what}: {states} states, {felts} feelings, {sents} reports sent and {abouts} gamepads compared, {} differ{how}", differ.len());
    (said, differ.is_empty())
}

#[test]
#[ignore = "needs SDL: tools/against-sdl/build.sh"]
fn against_sdl() {
    compare_all(false);
}

/// The same controllers, each with a mapping of a player's own. (One half of a pair has none.)
#[test]
#[ignore = "needs SDL: tools/against-sdl/build.sh"]
fn with_players_mappings() {
    compare_all(true);
}

/// Some can be chosen by what is in their names, or one by its whole name: ANYPAD_CASES="Xbox, Luna".
fn compare_all(own: bool) {
    let program = std::env::var("ANYPAD_ORACLE").expect("ANYPAD_ORACLE is the program tools/against-sdl/build.sh made");
    let chosen = std::env::var("ANYPAD_CASES").unwrap_or_default();
    let all = [playstation(), playstation_3(), switch(), xbox_one(), gip(), flydigi(), sinput(), valve(), gamecube(), switch_2(), others()];
    let all: Vec<_> = all.into_iter().flatten().collect();
    let is_one = all.iter().any(|case| case.what == chosen);
    let is_chosen = |case: &Case| if is_one { case.what == chosen } else { chosen.split(", ").any(|part| case.what.contains(part)) };
    let cases: Vec<_> = all.into_iter().filter(is_chosen).filter(|case| !(own && case.upright)).map(|case| Mutex::new(Some(case))).collect();
    let (next, results) = (AtomicUsize::new(0), Mutex::new(BTreeMap::new()));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(case) = cases.get(next.load(Ordering::Relaxed)).and(Some(next.fetch_add(1, Ordering::Relaxed))) {
                    if let Some(taken) = cases.get(case).and_then(|case| case.lock().unwrap().take()) {
                        let result = compare(&program, taken, own);
                        results.lock().unwrap().insert(case, result);
                    }
                }
            });
        }
    });
    let results = results.into_inner().unwrap();
    results.values().for_each(|(said, _)| println!("{said}"));
    println!("{} of {} controllers match{}", results.values().filter(|(_, same)| *same).count(), cases.len(), if own { ", with mappings of a player's own" } else { "" });
    assert!(results.len() == cases.len() && results.values().all(|(_, same)| *same), "a driver differs from SDL's");
}
