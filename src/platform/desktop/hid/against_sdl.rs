//! The drivers against SDL's own: both are given the same reports, and must have the same gamepad after each.
//!
//! `tools/against-sdl/build.sh` makes the SDL this asks, and says how to run it.

use super::tests::Scripted;
use super::*;
use crate::platform::pads::AXES;
use crate::{Axis, Button};
use std::io::{BufRead, BufReader, Lines, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// SDL's buttons, in its order.
const BUTTONS: [Button; 26] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::Back,
    Button::Guide,
    Button::Start,
    Button::LeftStick,
    Button::RightStick,
    Button::LeftShoulder,
    Button::RightShoulder,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
    Button::Misc1,
    Button::RightPaddle1,
    Button::LeftPaddle1,
    Button::RightPaddle2,
    Button::LeftPaddle2,
    Button::Touchpad,
    Button::Misc2,
    Button::Misc3,
    Button::Misc4,
    Button::Misc5,
    Button::Misc6,
];

/// Numbers that are the same every time (xorshift).
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 8
    }

    fn bytes(&mut self, length: usize) -> Vec<u8> {
        (0..length).map(|_| self.roll() as u8).collect()
    }
}

/// A controller, and how it reports.
struct Case {
    what: &'static str,
    info: Info,
    features: Vec<Vec<u8>>,
    /// Whether it has sent a report by the time it is opened.
    first: bool,
    report: fn(&mut Dice) -> Vec<u8>,
}

impl Case {
    fn new(what: &'static str, id: UsbId, bluetooth: bool, report: fn(&mut Dice) -> Vec<u8>) -> Case {
        let info = Info { id, bluetooth, version: 0x100, usage: (1, 5), product: "Controller".into(), ..Info::default() };
        Case { what, info, features: Vec::new(), first: true, report }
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

fn cases() -> Vec<Case> {
    let says = |mark, kind, parts| {
        let mut answer = vec![0; 48];
        // (The 0x40 is a touchpad, which SDL has no button for otherwise.)
        (answer[0], answer[2], answer[4], answer[5], answer[24]) = (3, mark, 0x40, kind, parts);
        vec![answer]
    };
    let dualshock: fn(&mut Dice) -> Vec<u8> = |dice| {
        let mut report = anyhow(dice, 64, &[1]);
        // (SDL takes a zero here for nothing new in a controller's first report, and so misses the d-pad's up.)
        report[5] = report[5].max(1);
        report
    };
    // (SDL leaves out the first report once it has opened this one, so with another left out it would seem gone.)
    let nacons: fn(&mut Dice) -> Vec<u8> = |dice| {
        let mut report = anyhow(dice, 64, &[1]);
        report[5] = report[5].max(1);
        report[31] &= !4;
        report
    };
    let dualsense: fn(&mut Dice) -> Vec<u8> = |dice| anyhow(dice, 64, &[1]);
    // (The pickups are few, so most bytes would be none of them.)
    let ps4_guitar: fn(&mut Dice) -> Vec<u8> = |dice| {
        let mut report = anyhow(dice, 64, &[1]);
        report[43] %= 8;
        report
    };
    let ps5_guitar: fn(&mut Dice) -> Vec<u8> = |dice| {
        let mut report = anyhow(dice, 64, &[1]);
        report[40] %= 8;
        report
    };
    vec![
        Case::new("DualShock 4, USB", (VENDOR_SONY, 0x09cc), false, dualshock),
        Case::new("DualShock 4, Bluetooth", (VENDOR_SONY, 0x09cc), true, |dice| signed(dice, 78, &[0x11, 0xc0])),
        Case::new("DualShock 4, Bluetooth, short", (VENDOR_SONY, 0x09cc), true, |dice| anyhow(dice, 10, &[1])),
        Case { features: vec![vec![0x12, 1, 2, 3, 4, 5, 6]], ..Case::new("DualShock 4's dongle", (VENDOR_SONY, PRODUCT_SONY_DS4_DONGLE), false, dualshock) },
        Case::new("DualShock 4's dongle, empty", (VENDOR_SONY, PRODUCT_SONY_DS4_DONGLE), false, dualshock),
        Case { features: says(0x27, 0, 0), ..Case::new("Nacon's PS4 dongle", (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS4_WIRELESS), false, nacons) },
        Case { features: says(0x27, 1, 7), ..Case::new("PS4 guitar", (VENDOR_CRKD, 0xfff0), false, ps4_guitar) },
        Case::new("DualSense, USB", (VENDOR_SONY, 0x0ce6), false, dualsense),
        Case::new("DualSense, Bluetooth", (VENDOR_SONY, 0x0ce6), true, |dice| signed(dice, 78, &[0x31])),
        Case::new("DualSense, Bluetooth, short", (VENDOR_SONY, 0x0ce6), true, |dice| anyhow(dice, 10, &[1])),
        Case::new("DualSense Edge", (VENDOR_SONY, PRODUCT_SONY_DS5_EDGE), false, dualsense),
        Case::new("Razer's PS5 dongle", (VENDOR_RAZER, PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRELESS), false, dualsense),
        Case { features: says(0x28, 1, 7), ..Case::new("PS5 guitar", (VENDOR_CRKD, 0xfff0), false, ps5_guitar) },
        Case { features: says(0x28, 0, 0), ..Case::new("PS5 pad", (VENDOR_HORI, 0xfff0), false, dualsense) },
    ]
}

struct Oracle {
    child: Child,
    ask: ChildStdin,
    answers: Lines<BufReader<ChildStdout>>,
}

fn hex(kind: char, report: &[u8]) -> String {
    std::iter::once(kind.to_string()).chain(report.iter().map(|byte| format!("{byte:02x}"))).collect()
}

impl Oracle {
    fn new(program: &str, case: &Case, first: &[Vec<u8>]) -> Oracle {
        let info = &case.info;
        let mut child = Command::new(program)
            .args([info.id.0, info.id.1, info.version].map(|id| format!("{id:x}")))
            .arg(u8::from(info.bluetooth).to_string())
            .args([info.usage.0, info.usage.1].map(|usage| format!("{usage:x}")))
            .args([&info.serial, &info.maker, &info.product])
            .args(case.features.iter().map(|report| hex('f', report)))
            .args(first.iter().map(|report| hex('r', report)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (ask, answers) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        Oracle { child, ask, answers: BufReader::new(answers).lines() }
    }

    /// The buttons and axes SDL has now, if it has the gamepad.
    fn answer(&mut self) -> Option<(Vec<Button>, [i32; 6])> {
        let line = self.answers.next().expect("the oracle has stopped").unwrap();
        let mut words = line.split(' ');
        let held = u32::from_str_radix(words.next().filter(|held| *held != "-")?, 16).unwrap();
        let held = BUTTONS.into_iter().enumerate().filter(|(bit, _)| held >> bit & 1 != 0).map(|(_, button)| button).collect();
        Some((held, std::array::from_fn(|_| words.next().unwrap().parse().unwrap())))
    }

    fn ask(&mut self, line: &str) -> Option<(Vec<Button>, [i32; 6])> {
        writeln!(self.ask, "{line}").unwrap();
        self.answer()
    }
}

/// The controller as this library reads it.
struct Ours {
    driver: Box<dyn Driver>,
    device: Scripted,
    pad: Option<Pad>,
    /// For how long it has said nothing.
    silent: Duration,
}

impl Ours {
    /// Go on as [`Reader::read`] does: time passes, with a report or without.
    fn step(&mut self, passed: Duration, report: Option<&[u8]>) {
        self.silent += passed;
        let mut change = report.and_then(|report| self.driver.report(report));
        if change.is_some() {
            self.silent = Duration::ZERO;
        } else if self.silent >= QUIET {
            self.silent = Duration::ZERO;
            change = self.driver.quiet(&mut self.device);
        }
        match change {
            Some(Change::Holds(pad)) => self.pad = Some(pad),
            Some(Change::Away) => self.pad = None,
            None => {}
        }
    }

    fn holds(&self) -> Option<(Vec<Button>, [i32; 6])> {
        let pad = self.pad.as_ref()?;
        let held = BUTTONS.into_iter().filter(|button| pad.held(*button)).collect();
        Some((held, AXES.map(|axis: Axis| (pad.axis(axis) * 32767.0).round() as i32)))
    }
}

#[test]
#[ignore = "needs SDL: tools/against-sdl/build.sh"]
fn against_sdl() {
    let program = std::env::var("ANYPAD_ORACLE").expect("ANYPAD_ORACLE is the program tools/against-sdl/build.sh made");
    let mut failed = false;
    for case in cases() {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
        let first: Vec<Vec<u8>> = case.first.then(|| (case.report)(&mut dice)).into_iter().collect();
        let mut oracle = Oracle::new(&program, &case, &first);

        let features = case.features.iter().map(|report| (report[0], report.clone())).collect();
        let mut device = Scripted { reports: first.into(), features, ..Scripted::default() };
        let pad_type = devices::pad_type(case.info.id, Some(&case.info.name()), false);
        let opened = DRIVERS.iter().filter(|kind| (kind.may_be)(&case.info, pad_type)).find_map(|kind| (kind.open)(&case.info, pad_type, &mut device));
        let Opened { driver, here, .. } = opened.unwrap_or_else(|| panic!("{}: no driver", case.what));
        // (SDL takes a controller for silent till its first report.)
        let mut ours = Ours { driver, device, pad: here.then(Pad::default), silent: QUIET };

        let (mut compared, mut differ) = (0, Vec::new());
        // How many steps SDL has had its gamepad for, and where each axis started if it has hardly moved since.
        let (mut age, mut start) = (0, [Some(0); 6]);
        let mut compare = |step: String, sdl: Option<(Vec<Button>, [i32; 6])>, ours: Option<(Vec<Button>, [i32; 6])>| {
            age = if sdl.is_some() { age + 1 } else { 0 };
            let same = match (&sdl, &ours) {
                // SDL leaves out up to three reports once a controller has come. They are there for it all the same.
                (Some((held, axes)), Some(_)) if age <= 3 && held.is_empty() && *axes == [0; 6] => {
                    start = [None; 6];
                    true
                }
                (Some((held, axes)), Some((our_held, our_axes))) => {
                    compared += 1;
                    held == our_held
                        && axes.iter().zip(our_axes).zip(&mut start).all(|((sdl, ours), start)| {
                            // (SDL leaves an axis where it started till it has moved some way from there.)
                            let still = *start.get_or_insert(*sdl) == *sdl;
                            if !still {
                                *start = Some(i32::MAX);
                            }
                            sdl.abs_diff(*ours) <= if still { 32767 / 80 + 1 } else { 1 }
                        })
                }
                (None, None) => true,
                _ => false,
            };
            if !same {
                differ.push(format!("  {step}\n    SDL  {sdl:?}\n    ours {ours:?}"));
            }
        };
        let sdl = oracle.answer();
        match ours.device.reports.pop_front() {
            Some(report) => ours.step(Duration::ZERO, Some(&report)),
            None => ours.step(Duration::ZERO, None),
        }
        compare("at first".into(), sdl, ours.holds());
        for round in 0..2000 {
            let (step, sdl) = if round % 100 == 99 {
                // It says nothing for longer than a controller does.
                ours.step(Duration::from_millis(600), None);
                ("quiet".into(), oracle.ask("w600"))
            } else {
                let report = (case.report)(&mut dice);
                ours.step(Duration::from_millis(300), Some(&report));
                (hex('r', &report), oracle.ask(&hex('r', &report)))
            };
            compare(format!("{round}: {step}"), sdl, ours.holds());
        }
        println!("{}: {compared} states compared, {} of 2001 steps differ", case.what, differ.len());
        differ.iter().take(3).for_each(|step| println!("{step}"));
        failed |= !differ.is_empty();
        drop(oracle.ask);
        oracle.child.wait().unwrap();
    }
    assert!(!failed, "a driver differs from SDL's");
}
