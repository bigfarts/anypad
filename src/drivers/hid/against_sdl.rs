//! The drivers against SDL's own: both are given the same reports, and must have the same gamepad after each.
//!
//! `tools/against-sdl/build.sh` makes the SDL this asks, and says how to run it.

use super::controller::bench::{Bench, Script, hex};
use super::gip::tests::{CAN_SAY_WHEN, CAN_SHARE, CLASS, hello, packet, says_it_is};
use super::switch::tests::{answers, owners, pack};
use super::*;
use crate::gamepad::Ask;
use crate::oracle::{Dice, Oracle, State, state};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

type Report = fn(&mut Dice) -> Vec<u8>;

/// A controller, and how it reports.
struct Case {
    what: &'static str,
    info: Listed,
    script: Script,
    /// Whether it is a Joy-Con held as one of a pair.
    upright: bool,
    /// How far its triggers may be from SDL's, in 32767ths.
    triggers: u32,
    /// What it says before its reports.
    hello: Option<Vec<u8>>,
    /// Whether it reports as soon as it is there.
    talks: bool,
    report: Report,
}

impl Case {
    fn new(what: &'static str, id: UsbId, bluetooth: bool, report: Report) -> Case {
        let info = Listed { id, bluetooth, version: 0x100, usages: vec![(1, 5)], product: "Controller".into(), ..Listed::default() };
        Case { what, info, script: Script::default(), upright: false, triggers: 2, hello: None, talks: true, report }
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
    let says = |mark, kind, parts| {
        let mut answer = vec![0; 48];
        // (The 0x40 is a touchpad, which SDL has no button for otherwise.)
        (answer[0], answer[2], answer[4], answer[5], answer[24]) = (3, mark, 0x40, kind, parts);
        answer
    };
    // With these lights too.
    let shows = |mark, light: u8, player_lights| {
        let mut answer: Vec<u8> = says(mark, 0, 0);
        (answer[4], answer[20]) = (0x40 | light, player_lights);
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
    vec![
        Case::new("DualShock 4, USB", (VENDOR_SONY, 0x09cc), false, dualshock),
        Case::new("DualShock 4, Bluetooth", (VENDOR_SONY, 0x09cc), true, |dice| signed(dice, 78, &[0x11, 0xc0])),
        Case::new("DualShock 4, Bluetooth, short", (VENDOR_SONY, 0x09cc), true, |dice| anyhow(dice, 10, &[1])),
        Case::new("DualShock 4's dongle", (VENDOR_SONY, PRODUCT_SONY_DS4_DONGLE), false, dualshock).has(&[0x12, 1, 2, 3, 4, 5, 6]),
        Case::new("DualShock 4's dongle, empty", (VENDOR_SONY, PRODUCT_SONY_DS4_DONGLE), false, dualshock),
        Case::new("Nacon's PS4 dongle", (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS4_WIRELESS), false, nacons).has(&says(0x27, 0, 0)),
        Case::new("PS4 guitar", (VENDOR_CRKD, 0xfff0), false, ps4_guitar).has(&says(0x27, 1, 7)),
        Case::new("PS4 pad with a light", (VENDOR_HORI, 0xfff0), false, dualshock).has(&shows(0x27, 4, 0)),
        Case::new("PDP's Victrix, PS4", (VENDOR_PDP, PRODUCT_VICTRIX_FS_PRO_V2), false, dualshock).has(&shows(0x27, 4, 0)),
        Case::new("DualSense, USB", (VENDOR_SONY, 0x0ce6), false, dualsense),
        Case::new("DualSense, Bluetooth", (VENDOR_SONY, 0x0ce6), true, |dice| signed(dice, 78, &[0x31])),
        Case::new("DualSense, Bluetooth, short", (VENDOR_SONY, 0x0ce6), true, |dice| anyhow(dice, 10, &[1])),
        Case::new("DualSense Edge", (VENDOR_SONY, PRODUCT_SONY_DS5_EDGE), false, dualsense),
        Case::new("Razer's PS5 dongle", (VENDOR_RAZER, PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRELESS), false, dualsense),
        Case::new("PS5 guitar", (VENDOR_CRKD, 0xfff0), false, ps5_guitar).has(&says(0x28, 1, 7)),
        Case::new("PS5 pad", (VENDOR_HORI, 0xfff0), false, dualsense).has(&says(0x28, 0, 0)),
        Case::new("PS5 pad with a light", (VENDOR_HORI, 0xfff0), false, dualsense).has(&shows(0x28, 4, 0)),
        Case::new("PS5 pad with five", (VENDOR_HORI, 0xfff0), false, dualsense).has(&shows(0x28, 0, 0x80)),
    ]
}

fn switch() -> Vec<Case> {
    const PRO: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_PRO);
    const LEFT: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT);
    const RIGHT: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT);
    const GRIP: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP);
    let wired: Report = |dice| anyhow(dice, 64, &[0x30]);
    let whole: Report = |dice| anyhow(dice, 49, &[0x30]);
    let simple: Report = |dice| around::<3>(dice, 12, &[0x3f]);
    let input_only: Report = |dice| around::<2>(dice, 7, &[]);
    let mut set = Case::new("Switch Pro, set by its owner", PRO, true, whole);
    set.script.answers.push(owners(true));
    vec![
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
    ]
}

fn playstation_3() -> Vec<Case> {
    const DUALSHOCK: UsbId = (VENDOR_SONY, PRODUCT_SONY_DS3);
    const CHILLSTREAM: UsbId = (VENDOR_LOGITECH, PRODUCT_LOGITECH_CHILLSTREAM);
    const CYBORG: UsbId = (VENDOR_SAITEK, PRODUCT_SAITEK_CYBORG_V3);
    let sonys: Report = |dice| anyhow(dice, 49, &[1]);
    let others: Report = |dice| around::<2>(dice, 27, &[]);
    let usb = |case: Case| case.has(&[0xf2; 17]).has(&[0xf5; 8]);
    let says = [3, 0, 0x26, 0, 0, 0, 0, 0];
    vec![
        usb(Case::new("DualShock 3, USB", DUALSHOCK, false, sonys)),
        Case::new("DualShock 3, Bluetooth", DUALSHOCK, true, sonys),
        usb(Case::new("PlayStation 2's converter", (VENDOR_SHANWAN, PRODUCT_SHANWAN_DS3), false, |dice| around::<4>(dice, 7, &[]))),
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
        says("Another's with no share button, USB", (VENDOR_PDP, 0xfff0), [1, 0], GAMEPAD, &[], report::<32>),
        says("Xbox Elite, USB", (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_1), [1, 2], GAMEPAD, &[], elites),
        says("Xbox Elite 2, USB, firmware 4", ELITE_2, [4, 8], GAMEPAD, &[CAN_SHARE], report::<18>),
        says("Xbox Elite 2, USB, firmware 5.21", ELITE_2, [5, 21], GAMEPAD, &[CAN_SHARE], report::<44>),
        says("Xbox Elite 2, USB, firmware 5.13", ELITE_2, [5, 13], GAMEPAD, &[CAN_SHARE], paddles_apart),
        elite_2,
        rock_candy,
        says("Xbox One arcade stick", (VENDOR_HORI, 0xfff0), [1, 0], "Windows.Xbox.Input.ArcadeStick", &[], report::<30>),
        silent("Razer's Atrox", (VENDOR_RAZER, PRODUCT_RAZER_ATROX), report::<14>),
        says("Xbox One flight stick", (VENDOR_HORI, 0xfff0), [1, 0], "Microsoft.Xbox.Input.FlightStick", &[], report::<20>),
        silent("Thrustmaster's HOTAS One", (VENDOR_THRUSTMASTER, PRODUCT_THRUSTMASTER_T_FLIGHT_HOTAS_ONE), report::<22>),
        says("PDP's guitar, Xbox One", (VENDOR_PDP, 0x0170), [1, 0], "PDP.Xbox.Guitar.Jaguar", &[], guitars),
        says("Mad Catz's drums, Xbox One", (VENDOR_MADCATZ, 0x4262), [1, 0], "MadCatz.Xbox.Drums.Glam", &[], report::<6>),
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
    let second: Report = |dice| match dice.roll() % 32 {
        0 => anyhow(dice, 32, &[3, 0x5a, 0xa5, 0x10, 0, 0, 0, 0, 0, 0, 0]),
        1 => anyhow(dice, 32, &[3, 0x5a, 0xa5, 0x1c, 0, 0, 0, 0]),
        2..=4 => anyhow(dice, 32, &[3, 0x5a, 0xa5, 0x11]),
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
    // By what it says it has: its sticks and triggers, and its buttons.
    let case = |what, product, has: u8, buttons: [u8; 4]| {
        let mut answer = vec![0; 64];
        (answer[0], answer[1], answer[4], answer[20]) = (2, 2, has, 1);
        answer[14..18].copy_from_slice(&buttons);
        let mut case = Case::new(what, (VENDOR_RASPBERRYPI, product), false, |dice| anyhow(dice, 64, &[1]));
        case.script.answers.push(("0302".into(), answer));
        case
    };
    vec![
        case("SInput, GameCube", PRODUCT_HANDHELDLEGEND_GCULTIMATE, 0xf0, [0xff, 0x3f, 0x0f, 0]),
        case("SInput, ProGCC", PRODUCT_HANDHELDLEGEND_PROGCC, 0x30, [0xff, 0xff, 0x0f, 0]),
        case("SInput, all there is", PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC, 0xf2, [0xff, 0xff, 0xff, 0x0f]),
        case("SInput, two touchpads", PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC, 0xd0, [0xff, 0x0d, 0xf4, 0x03]),
        case("SInput, small", PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC, 0, [0xff, 0x38, 0x02, 0x05]),
        case("SInput, right stick", PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC, 0x20, [0xff, 0x4c, 0x41, 0x01]),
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
    let mut attributes = [0; 65];
    attributes[1] = 0x83;
    let first: Report = |dice| anyhow(dice, 64, &[1, 0, 1, 60]);
    let second: Report = |dice| {
        let number = [0x42, 0x45, 0x47][dice.roll() as usize % 3];
        small(anyhow(dice, 54, &[number]), [7, 9])
    };
    let mut pieces = [0; 21];
    pieces[..4].copy_from_slice(&[3, 3, 0xc0, 0x83]);
    vec![
        Case::new("Steam Controller", (VENDOR_VALVE, 0x1102), false, first).interface(2).has(&attributes),
        Case::new("Steam Controller's dongle", DONGLE, false, |dice| match dice.roll() % 16 {
            0 => vec![1, 0, 3, 1, 1],
            1 => vec![1, 0, 3, 1, 2],
            _ => anyhow(dice, 64, &[1, 0, 1, 60]),
        })
        .interface(1)
        .has(&attributes)
        // (SDL takes the first report only for whether there is a controller, and ours has its state too.)
        .quiet(),
        Case::new("Steam Controller, Bluetooth", (VENDOR_VALVE, 0x1106), true, |dice| {
            let which = [0xc0, 0xc0, 0xc0, 0xc0, 0x80, 0xc1, 0x00, 0xc2][dice.roll() as usize % 8];
            let mut report = anyhow(dice, 20, &[3, which]);
            // (Only as much as fits in one.)
            (report[2], report[3]) = (report[2] & 0xb0 | 4, report[3] & 0xfe);
            report
        })
        .has(&pieces),
        Case::new("Steam Deck", (VENDOR_VALVE, 0x1205), false, |dice| small(anyhow(dice, 64, &[1, 0, 9, 64]), [45, 47])),
        Case::new("Steam Controller 2", (VENDOR_VALVE, 0x1302), false, second),
        Case::new("Steam Controller 2's dongle", SECOND_DONGLE, false, |dice| match dice.roll() % 16 {
            0 => vec![0x79, 1],
            1 => vec![0x46, 2],
            _ => small(anyhow(dice, 46, &[0x42]), [7, 9]),
        })
        .interface(2),
    ]
}

fn gamecube() -> Vec<Case> {
    const ADAPTER: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER);
    const EVORETRO: UsbId = (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER1);
    // (SDL doesn't look at a controller's first report, and so not at how far its sticks and triggers go there.)
    fn near(places: &mut [u8]) {
        places.iter_mut().for_each(|place| *place = (*place).clamp(40, 216));
    }
    fn adapters(dice: &mut Dice, there: u8, near_by: bool) -> Vec<u8> {
        let first = *dice == Dice::NEW;
        let mut report = anyhow(dice, 37, &[0x21, there]);
        if first || near_by {
            near(&mut report[4..10]);
        }
        [10, 19, 28].into_iter().for_each(|slot| report[slot] &= !0x30);
        report
    }
    fn evoretros(dice: &mut Dice, length: usize) -> Vec<u8> {
        let slot = 1 + (dice.roll() % 4 == 0) as u8;
        if length == 10 { anyhow(dice, 10, &[slot]) } else { anyhow(dice, length, &[]) }
    }
    vec![
        Case::new("GameCube adapter", ADAPTER, false, |dice| adapters(dice, 0x14, false)).quiet(),
        Case::new("GameCube adapter, coming and going", ADAPTER, false, |dice| {
            let there = if dice.roll() % 8 == 0 { 0 } else { 0x20 };
            adapters(dice, there, true)
        })
        .quiet(),
        Case::new("EVORETRO's GameCube adapter", EVORETRO, false, |dice| evoretros(dice, 10)).quiet(),
        Case::new("EVORETRO's GameCube adapter, version 7", EVORETRO, false, |dice| evoretros(dice, 9)).quiet(),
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
    let any: Report = |dice| anyhow(dice, 64, &[5]);
    // (SDL doesn't have the rails' buttons of one in a pair, or the grip's of one alone.)
    let paired: Report = |dice| {
        let mut report = anyhow(dice, 64, &[5]);
        [5, 7].into_iter().for_each(|byte| report[byte] &= !0x30);
        report
    };
    let alone: Report = |dice| {
        let mut report = anyhow(dice, 64, &[5]);
        report[8] = 0;
        report
    };
    vec![
        remembers(Case::new("Switch 2 Pro", PRO, false, any), &[left(), right()]),
        remembers(Case::new("Switch 2 Pro, set by its owner", PRO, false, any), &[left(), right(), owners(0x1f_c080, [2048, 2047, 1700, 1650, 1600, 1550])]),
        remembers(Case::new("Switch 2 Pro, forgetful", PRO, false, any), &[(0x13140, 0, vec![0])]),
        remembers(Case::new("Switch 2's GameCube", GAMECUBE, false, any), &[left(), right(), (0x13140, 0, vec![30, 36])]),
        remembers(Case::new("Joy-Con 2, left", LEFT, false, alone), &[left()]),
        remembers(Case::new("Joy-Con 2, right", RIGHT, false, alone), &[left()]),
        remembers(Case::new("Joy-Con 2, left, upright", LEFT, false, paired), &[left()]).upright(),
        remembers(Case::new("Joy-Con 2, right, upright", RIGHT, false, paired), &[left()]).upright(),
    ]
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
        Case::new("SHIELD, second", SHIELD[1], false, |dice| around::<2>(dice, 25, &[1])),
        Case::new("HORI's for Steam, USB", (VENDOR_HORI, PRODUCT_HORI_STEAM_CONTROLLER), false, |dice| around::<5>(dice, 64, &[7])),
        Case::new("HORI's for Steam, Bluetooth", (VENDOR_HORI, PRODUCT_HORI_STEAM_CONTROLLER_BT), true, |dice| around::<5>(dice, 20, &[0])),
        Case::new("ZUIKI's Mascon", (VENDOR_ZUIKI, PRODUCT_ZUIKI_MASCON_PRO), false, |dice| around::<2>(dice, 8, &[])),
        Case::new("ZUIKI's Evotop, Bluetooth", (VENDOR_ZUIKI, PRODUCT_ZUIKI_EVOTOP_PC_BT), true, |dice| {
            let mut report = around::<13>(dice, 17, &[]);
            // (Its triggers have ten bits.)
            [10, 12].into_iter().for_each(|high| report[high] &= 3);
            report
        }),
        eight_bit_do("8BitDo SN30 Pro", PRODUCT_8BITDO_SN30_PRO, whole_8bitdo),
        Case::new("8BitDo SN30 Pro, old", (VENDOR_8BITDO, PRODUCT_8BITDO_SN30_PRO), false, |dice| around::<2>(dice, 9, &[])),
        eight_bit_do("8BitDo Pro 2", PRODUCT_8BITDO_PRO_2, whole_8bitdo),
        eight_bit_do("8BitDo Pro 3", PRODUCT_8BITDO_PRO_3, whole_8bitdo),
        Case::new("8BitDo Ultimate 2", (VENDOR_8BITDO, PRODUCT_8BITDO_ULTIMATE2_WIRELESS), false, whole_8bitdo),
        Case::new("8BitDo Ultimate 3", (VENDOR_8BITDO, PRODUCT_8BITDO_ULTIMATE3), false, whole_8bitdo),
        Case::new("Xbox 360, wired", (VENDOR_ASTRO, PRODUCT_ASTRO_C40_XBOX360), false, |dice| anyhow(dice, 20, &[0, 20])),
        Case::new("Xbox 360, raw USB", (0x0e6f, 0xfff0), false, |dice| anyhow(dice, 20, &[0, 20])).raw((0xff, 93, 1)),
        Case::new("Xbox 360, receiver, raw USB", (VENDOR_MICROSOFT, 0xfff0), false, receiver).raw((0xff, 93, 129)),
        Case::new("Xbox 360, receiver", (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRELESS_RECEIVER), false, receiver),
    ]
}

/// SDL, with the device of a case that has sent these reports.
fn sdl(program: &str, case: &Case, first: &[Vec<u8>]) -> Oracle {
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
        .env("SDL_JOYSTICK_HIDAPI_VERTICAL_JOY_CONS", u8::from(case.upright).to_string());
    Oracle::new(&mut command)
}

/// The same of this library's.
fn holds(bench: &Bench, upright: bool) -> State {
    let mut pad = bench.pad?;
    if let (Some((_, Some(half))), false) = (&bench.found, upright) {
        pad = half.sideways(&pad);
    }
    Some(state(&pad))
}

#[test]
#[ignore = "needs SDL: tools/against-sdl/build.sh"]
fn against_sdl() {
    let program = std::env::var("ANYPAD_ORACLE").expect("ANYPAD_ORACLE is the program tools/against-sdl/build.sh made");
    let mut failed = false;
    for case in [playstation(), playstation_3(), switch(), xbox_one(), gip(), flydigi(), sinput(), valve(), gamecube(), switch_2(), others()].into_iter().flatten() {
        let mut dice = Dice::NEW;
        let first: Vec<_> = case.hello.clone().into_iter().chain(case.talks.then(|| (case.report)(&mut dice))).collect();
        let mut oracle = sdl(&program, &case, &first);
        let Case { what, info, script, upright, triggers, report, .. } = case;
        let id = info.id;
        let mut bench = Bench::new(info, script, &first);
        assert!(bench.found.is_some(), "{what}: no driver");

        let (mut compared, mut differ) = (0, Vec::new());
        // How many steps SDL has had its gamepad for, and where each axis started if it has hardly moved since.
        let (mut age, mut start) = (0, [Some(0); 6]);
        let mut compare = |step: String, sdl: State, ours: State| {
            age = if sdl.is_some() { age + 1 } else { 0 };
            let same = match (&sdl, &ours) {
                // SDL leaves out up to three reports once a controller has come. They are there for it all the same.
                // (At rest, an axis it turns around is at -1, and a trigger that isn't there is half pressed.)
                (Some((held, axes)), Some(_)) if age <= 3 && held.is_empty() && axes.iter().all(|at| matches!(at, -1 | 0 | 16383)) => {
                    start = [None; 6];
                    true
                }
                (Some((held, axes)), Some((our_held, our_axes))) => {
                    compared += 1;
                    held == our_held
                        && axes.iter().zip(our_axes).zip(&mut start).zip([2, 2, 2, 2, triggers, triggers]).all(|(((sdl, ours), start), near)| {
                            // (SDL leaves an axis where it started till it has moved some way from there, and what it
                            // cuts off here is rounded.)
                            let still = *start.get_or_insert(*sdl) == *sdl;
                            if !still {
                                *start = Some(i32::MAX);
                            }
                            (*sdl, *ours) == (16383, 0) || sdl.abs_diff(*ours) <= if still { 32767 / 80 + near } else { near }
                        })
                }
                (None, None) => true,
                _ => false,
            };
            if !same {
                differ.push(format!("  {step}\n    SDL  {sdl:?}\n    ours {ours:?}"));
            }
        };
        compare("at first".into(), oracle.answer(), holds(&bench, upright));
        for round in 0..2000 {
            let (step, sdl) = if round % 100 == 99 {
                // It says nothing for longer than a controller does.
                bench.wait(Duration::from_millis(600));
                ("quiet".into(), oracle.ask("w600"))
            } else {
                let step = report(&mut dice);
                bench.wait(Duration::from_millis(300));
                bench.says(&step);
                (hex(&step), oracle.ask(&format!("r{}", hex(&step))))
            };
            compare(format!("{round}: {step}"), sdl, holds(&bench, upright));
        }
        // Whose it is, which some show.
        let mut lit = 0;
        for player in 1..=8 {
            // What lights it was last sent, but for a count and the rumble beside a Switch's.
            let last = |sent: Vec<Vec<u8>>| {
                // (Nor what keeps it talking, when the dice have it say nothing that is whole for a while.)
                let nudges = |report: &[u8]| report[..2] == [0x80, 0x04] || report[2..].iter().all(|byte| *byte == 0);
                let mut last = sent.into_iter().rfind(|report| !nudges(report))?;
                if id.0 == VENDOR_NINTENDO && last[0] == 0x01 {
                    last[1..10].fill(0);
                }
                Some(hex(&last))
            };
            drop((oracle.sent(), std::mem::take(&mut bench.written)));
            let mut stays = oracle.ask(&format!("p{player}")).is_some();
            bench.asks(Ask::Player(Some(player)));
            if id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP) {
                // (It is asked twenty times for an answer, for which SDL has the clock wait.)
                bench.wait(Duration::from_secs(3));
            }
            for _ in 0..4 {
                let step = report(&mut dice);
                bench.wait(Duration::from_millis(300));
                bench.says(&step);
                stays &= oracle.ask(&format!("r{}", hex(&step))).is_some();
            }
            let (sdl, ours) = (last(oracle.sent()), last(std::mem::take(&mut bench.written)));
            // (SDL takes one that comes back for the first player's again.)
            if !stays {
                continue;
            }
            lit += usize::from(sdl.is_some());
            if sdl != ours {
                differ.push(format!("  player {player}\n    SDL  {sdl:?}\n    ours {ours:?}"));
            }
        }
        println!("{what}: {compared} states and {lit} lights compared, {} of 2009 steps differ", differ.len());
        differ.iter().take(3).for_each(|step| println!("{step}"));
        failed |= !differ.is_empty();
    }
    assert!(!failed, "a driver differs from SDL's");
}
