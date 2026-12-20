//! What Linux's own drivers make of the controllers they know, and of every joystick: `/dev/input/event*`. Each has
//! keys and axes with codes for what they are, which are numbered here as they are for the mappings. What feels how a
//! controller is moved is a device of its own, which has the same serial number.

#[cfg(test)]
mod against_sdl;

use super::mappings::EVDEV;
use super::{Ask as Control, Ringer};
use crate::devices::{self, UsbId};
use crate::drivers::roster::Twins;
use crate::mapping::guid::Guid;
use crate::devices::ids::*;
use crate::mapping::{DOWN, Input, LEFT, Mapping, Output, RIGHT, Span, UP};
use crate::mapping::numbered::{HIGH, LOW, Numbered};
use crate::drivers::hid::LONGEST;
use crate::drivers::reader::{Asked, Bell, Line, News, Reader};
use crate::drivers::steam::{Front, leading_number};
use crate::gamepad::{Ask, GRAVITY, Info, Sensed, Sensor, SensorInfo};
use crate::{Axis, Button};
use rustix::fs::{major, minor};
use rustix::io::Errno;
use rustix::ioctl::{Direction, ioctl};
use std::ffi::{OsStr, OsString, c_ulong};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

// Kinds of events.
const SYN: u16 = 0;
const KEY: u16 = 1;
const ABS: u16 = 3;
const MSC: u16 = 4;
const FF: u16 = 0x15;

// What ends a packet, and what says some were lost.
const REPORT: u16 = 0;
const DROPPED: u16 = 3;

/// What has the time by a device's own clock, in microseconds.
const TIMESTAMP: u16 = 5;

// What a device's motors may do: shake it with two of them, or in a wave.
const RUMBLE: u16 = 0x50;
const PERIODIC: u16 = 0x51;
const SINE: u16 = 0x5a;

/// An event: when, which takes as long as the system's own words are, its kind, its code and its value.
const WHEN: usize = 2 * size_of::<c_ulong>();
const EVENT: usize = WHEN + 8;

// Codes of axes.
const X: u16 = 0x00;
const Y: u16 = 0x01;
const Z: u16 = 0x02;
const RX: u16 = 0x03;
const RY: u16 = 0x04;
const RZ: u16 = 0x05;
const THROTTLE: u16 = 0x06;
const RUDDER: u16 = 0x07;
const WHEEL: u16 = 0x08;
const GAS: u16 = 0x09;
const BRAKE: u16 = 0x0a;
/// The first of four hats' axes, across and down.
const HATS: u16 = 0x10;
const HATS_END: u16 = 0x18;
/// Beyond the last axis.
const AXES_END: u16 = 0x3f;

// Codes of keys and buttons.
const RECORD: u16 = 0x0a7;
const NUMBER_1: u16 = 0x101;
/// The first of a joystick's buttons, before which are a keyboard's keys.
const TRIGGER: u16 = 0x120;
const SOUTH: u16 = 0x130;
const EAST: u16 = 0x131;
const NORTH: u16 = 0x133;
const WEST: u16 = 0x134;
const SHOULDERS: [u16; 2] = [0x136, 0x137];
const TRIGGERS: [u16; 2] = [0x138, 0x139];
const SELECT: u16 = 0x13a;
const START: u16 = 0x13b;
const MODE: u16 = 0x13c;
const STICKS: [u16; 2] = [0x13d, 0x13e];
/// Up, down, left and right.
const DPAD: [u16; 4] = [0x220, 0x221, 0x222, 0x223];
/// The right and the left one, and the right and the left one below.
const GRIPS: [u16; 4] = [0x225, 0x224, 0x227, 0x226];
/// The first of those that are for anything.
const HAPPY: u16 = 0x2c0;
/// Beyond the last key.
const KEYS_END: u16 = 0x2ff;

/// The joysticks that are read, and what each is still missing.
#[derive(Default)]
pub(super) struct Joysticks(Vec<Unfelt>);

/// One whose sensors haven't been found, if it has any.
struct Unfelt {
    serial: String,
    thread: Sender<Senses>,
    bell: Bell,
}

impl Joysticks {
    /// Hand `reader` the joysticks among these nodes of `/dev/input`, in the order their system has them, and those that
    /// are there what feels how they are moved. The nodes that can't be opened yet are returned, and sensors of what isn't
    /// there.
    pub fn attach(&mut self, reader: &Reader, names: Vec<OsString>) -> Vec<OsString> {
        let (mut found, mut sensors, mut again) = (Vec::new(), Vec::new(), Vec::new());
        for name in names {
            let path = Path::new("/dev/input").join(&name);
            let Ok(device) = File::open(&path) else {
                again.push(name);
                continue;
            };
            let what = said_by_udev(&device).map_or_else(|| Kind::of(&device), Ok).and_then(|kind| {
                match kind {
                    Kind::Joystick => found.push((About::of(&device, &name)?, path.clone())),
                    Kind::Sensors => sensors.extend(Senses::of(&device, path.clone())?.map(|(serial, senses)| (name, serial, senses))),
                    Kind::Other => {}
                }
                Ok(())
            });
            if let Err(why) = what {
                log::debug!("gamepad: {}: {why}", path.display());
            }
        }
        found.sort_by_key(|(about, _)| about.place);
        for (about, path) in found {
            let senses = sensors.iter().position(|(_, serial, _)| *serial == about.serial).map(|at| sensors.remove(at).2);
            match about.attach(reader, &path, senses) {
                Ok(unfelt) => self.0.extend(unfelt),
                Err(why) => log::warn!("gamepad: {}: {why}", about.name),
            }
        }
        for (name, serial, senses) in sensors {
            let of = self.0.iter().position(|unfelt| unfelt.serial == serial).map(|at| self.0.remove(at));
            // (What is there no more doesn't take it.)
            match of.map(|unfelt| (unfelt.thread.send(senses), unfelt.bell)) {
                Some((Ok(()), bell)) => bell(),
                _ => again.push(name),
            }
        }
        again
    }
}

/// What a joystick is.
#[derive(Debug)]
struct About {
    bus: u16,
    id: UsbId,
    version: u16,
    name: String,
    /// Which of Steam's own it is.
    slot: Option<u32>,
    /// Steam's own come first, then those that programs older than this interface have too.
    place: (u8, u32),
    /// The kernel's driver for it, if it says so.
    driver: Option<OsString>,
    /// The controller's own, which its sensors have too.
    serial: String,
    /// What udev says it is.
    udev_serial: Option<String>,
}

impl About {
    fn of(device: &File, node: &OsStr) -> io::Result<About> {
        let [bus, vendor, product, version] = id(device)?;
        let name = text(device, 0x06)?;
        let slot = if (vendor, product) == (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD) {
            name.split_once("pad ").and_then(|(_, rest)| leading_number(rest))
        } else {
            None
        };
        let node = node.to_string_lossy();
        let here = PathBuf::from(format!("/sys/class/input/{node}/device"));
        let older = fs::read_dir(&here).into_iter().flatten().flatten();
        let older = older.filter_map(|entry| leading_number(entry.file_name().to_str()?.strip_prefix("js")?)).max();
        let place = match (slot, older) {
            (Some(slot), _) => (0, slot),
            (_, Some(number)) => (1, number),
            _ => (2, leading_number(node.trim_start_matches(char::is_alphabetic)).unwrap_or(u32::MAX)),
        };
        let driver = fs::read_link(here.join("device/driver")).ok().and_then(|driver| driver.file_name().map(OsStr::to_os_string));
        let (serial, udev_serial) = (serial(device), udev(device).and_then(|about| about.says("ID_SERIAL_SHORT")));
        Ok(About { bus, id: (vendor, product), version, name, slot, place, driver, serial, udev_serial })
    }

    /// Have it read, if it is a gamepad. If it may have sensors and they aren't there yet, that is returned.
    fn attach(&self, reader: &Reader, path: &Path, senses: Option<Senses>) -> io::Result<Option<Unfelt>> {
        // (To shake it, it has to be written to.)
        let (device, writes) = match File::options().read(true).write(true).open(path) {
            Ok(device) => (device, true),
            Err(_) => (File::open(path)?, false),
        };
        let name = &*devices::full_name(self.id, "", &self.name);
        log::debug!("gamepad: a joystick: {name}, {:04x}:{:04x}", self.id.0, self.id.1);
        let keys = Bits::of(&device, KEY)?;
        let version = match self.id {
            // (An Xbox Elite 2 whose first firmware has every button twice.)
            (0x045e, 0x0b05) if self.version == 0x0903 && keys.has(HAPPY) => 0x0902,
            // (Atari's say which firmware they have, and are mapped the same for all.)
            (0x3250, 0x1001 | 0x1002) => 0,
            _ => self.version,
        };
        if reader.leaves(self.id, version, name) {
            return Ok(None);
        }
        let mut joystick = Joystick::new(device, &keys)?;
        joystick.motors = if writes { Motors::of(&joystick.device) } else { None };
        let guid = Guid::new(self.bus, (self.id.0, self.id.1, version), None, Some(&self.name), 0, 0);
        let automatic = || joystick.mapping(self.id.0, self.driver.as_deref() == Some(OsStr::new("xpad")));
        let Some(mapping) = reader.own.find(EVDEV, guid).cloned().or_else(automatic).or_else(|| reader.own.any().cloned()) else {
            log::debug!("gamepad: {name} has no mapping: {guid:02x?}");
            return Ok(None);
        };
        let axes = joystick.axes.len();
        let counts = [axes, joystick.keys.len(), joystick.hats.len()];
        let numbered = Numbered::new(&mapping, counts, &Numbered::rests(self.id, axes));
        let line = reader.line();
        // (The program `xow` reads a controller over raw USB, and this is what it makes of it.)
        let is_xows = self.id == (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_S) && version == 0 && self.name == "Xbox One S Controller";
        let mut info = Info { rumble: joystick.motors.is_some(), serial: self.udev_serial.clone(), ..Info::mapped(name, guid, &mapping) };
        info.sensors = senses.as_ref().map(Senses::info).unwrap_or_default();
        let (slot, mut front) = (self.slot, Front::of(&reader.steam));
        front.look(Instant::now(), || slot);
        line.tell(0, News::BySystem { info: front.info(&info, Some(&mapping)).into(), twins: if is_xows { Twins::None } else { Twins::OfId(self.id) } });
        let ringer = Ringer::new()?;
        line.ring_with(ringer.bell());
        let (thread, comes) = channel();
        let unfelt = (senses.is_none() && !self.serial.is_empty()).then(|| Unfelt { serial: self.serial.clone(), thread, bell: ringer.bell() });
        joystick.senses = senses;
        line.thread(move |line| {
            if let Err(why) = joystick.read(numbered, (info, mapping), &line, &ringer, &comes, (front, slot)) {
                log::debug!("gamepad: a joystick is gone: {why}");
            }
        });
        Ok(unfelt)
    }
}

/// Ask a device for something, whose number is this: `EVIOCG...`.
fn ask(device: &File, number: u8, place: &mut [u8]) -> rustix::io::Result<usize> {
    // SAFETY: what an event device's node takes.
    unsafe { ioctl(device, Control { direction: Direction::Read, group: b'E', number, place }) }
}

/// Its bus, vendor, product and version.
fn id(device: &File) -> rustix::io::Result<[u16; 4]> {
    let mut id = [0; 8];
    ask(device, 0x02, &mut id)?;
    Ok(std::array::from_fn(|at| u16::from_ne_bytes([id[at * 2], id[at * 2 + 1]])))
}

fn text(device: &File, number: u8) -> rustix::io::Result<String> {
    let mut text = [0; 128];
    ask(device, number, &mut text)?;
    Ok(String::from_utf8_lossy(text.split(|byte| *byte == 0).next().unwrap_or_default()).into_owned())
}

/// What tells it from any other, or nothing if its driver doesn't say.
fn serial(device: &File) -> String {
    text(device, 0x08).unwrap_or_default()
}

/// The codes a device has of a kind, or other facts about it: a bit for each.
struct Bits([u8; 0x300 / 8]);

impl Bits {
    fn of(device: &File, kind: u16) -> rustix::io::Result<Bits> {
        Bits::asked(device, 0x20 + kind as u8)
    }

    fn asked(device: &File, number: u8) -> rustix::io::Result<Bits> {
        let mut bits = Bits([0; _]);
        ask(device, number, &mut bits.0)?;
        Ok(bits)
    }

    fn has(&self, code: u16) -> bool {
        // (They are in words, which have their bytes in the system's order.)
        const WORD: usize = size_of::<c_ulong>();
        let (word, bit) = (usize::from(code) / (WORD * 8), usize::from(code) % (WORD * 8));
        self.0.as_chunks::<WORD>().0.get(word).is_some_and(|word| c_ulong::from_ne_bytes(*word) >> bit & 1 != 0)
    }

    fn has_any(&self, codes: &[u16]) -> bool {
        codes.iter().any(|code| self.has(*code))
    }

    fn has_all(&self, codes: &[u16]) -> bool {
        codes.iter().all(|code| self.has(*code))
    }
}

/// What udev has written down of a device.
struct Udev(String);

fn udev(device: &File) -> Option<Udev> {
    let node = device.metadata().ok()?.rdev();
    fs::read_to_string(format!("/run/udev/data/c{}:{}", major(node), minor(node))).ok().map(Udev)
}

impl Udev {
    fn says(&self, what: &str) -> Option<String> {
        self.0.lines().find_map(|line| line.strip_prefix("E:")?.strip_prefix(what)?.strip_prefix('=')).map(str::to_string)
    }
}

/// What a device is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Joystick,
    /// What feels how something is moved.
    Sensors,
    Other,
}

/// What a device is by udev, if that says it.
fn said_by_udev(device: &File) -> Option<Kind> {
    let about = udev(device)?;
    let is = |what: &str| about.says(what).as_deref() == Some("1");
    if is("ID_INPUT_JOYSTICK") {
        Some(Kind::Joystick)
    } else if is("ID_INPUT_ACCELEROMETER") {
        Some(Kind::Sensors)
    } else if ["MOUSE", "TOUCHSCREEN", "KEY", "KEYBOARD"].iter().any(|kind| is(&format!("ID_INPUT_{kind}"))) {
        Some(Kind::Other)
    } else {
        about.says("ID_CLASS").map(|class| if class == "joystick" { Kind::Joystick } else { Kind::Other })
    }
}

impl Kind {
    /// What a device is by what it has.
    fn of(device: &File) -> io::Result<Kind> {
        let [kinds, keys, axes] = [Bits::of(device, 0)?, Bits::of(device, KEY)?, Bits::of(device, ABS)?];
        let facts = Bits::asked(device, 0x09).ok();
        let is = |facts_of: &[u16]| facts.as_ref().is_some_and(|facts| facts.has_any(facts_of));
        let is_one = keys.has_any(&[TRIGGER, SOUTH, NUMBER_1]) || axes.has_any(&[RX, RY, RZ, THROTTLE, RUDDER, WHEEL, GAS, BRAKE]);
        // (A pointing stick and three kinds of touchpads say so, and so may what measures how it is held.)
        Ok(if is(&[6]) {
            Kind::Sensors
        } else if is(&[2, 3, 4, 5]) || !kinds.has(ABS) {
            Kind::Other
        } else if !kinds.has(KEY) && (axes.has_all(&[X, Y, Z]) || axes.has_all(&[RX, RY, RZ])) {
            Kind::Sensors
        } else if axes.has_all(&[X, Y]) && is_one {
            Kind::Joystick
        } else {
            Kind::Other
        })
    }
}

/// What a device says of an axis.
#[derive(Clone, Copy, Debug)]
struct Range {
    at: i32,
    low: i32,
    high: i32,
    /// How far off it may be, how far it may be off its middle, and what its numbers measure.
    other: [i32; 3],
}

impl Range {
    fn of(device: &File, axis: u16) -> rustix::io::Result<Range> {
        let mut said = [0; 24];
        ask(device, 0x40 + axis as u8, &mut said)?;
        let [at, low, high, other @ ..]: [i32; 6] = std::array::from_fn(|word| i32::from_ne_bytes(std::array::from_fn(|byte| said[word * 4 + byte])));
        Ok(Range { at, low, high, other })
    }

    /// Where it is, as all axes are numbered.
    fn place(&self, at: i32) -> i32 {
        if self.low == self.high {
            return at.clamp(LOW, HIGH);
        }
        let scale = (HIGH - LOW) as f32 / self.high.wrapping_sub(self.low) as f32;
        ((at.wrapping_sub(self.low) as f32 * scale + LOW as f32 + 0.5).floor() as i32).clamp(LOW, HIGH)
    }
}

/// A hat, whose two axes each have three places.
#[derive(Debug)]
struct Hat {
    /// Its axes' codes are this and the next.
    code: u16,
    /// As far as each of its axes goes, either way.
    ends: [(i32, i32); 2],
    /// -1, 0 or 1.
    at: [i8; 2],
}

impl Hat {
    /// One of a device's, if it has it, and it isn't two axes that go all the way.
    fn of(device: &File, axes: &Bits, code: u16) -> Option<Hat> {
        let ranges = [code, code + 1].map(|code| if axes.has(code) { Range::of(device, code).ok() } else { None });
        let both = |is: fn(&Range) -> bool| ranges.iter().flatten().all(is);
        let is_hat = both(|range| (range.low, range.high) == (-1, 1)) || both(|range| range.other == [0; 3]);
        let ends = ranges.map(|range| range.map_or((-1, 1), |range| (range.low, range.high)));
        (is_hat && ranges.iter().any(Option::is_some)).then_some(Hat { code, ends, at: [0; 2] })
    }

    /// Put one of its axes somewhere, and say which directions that makes.
    fn turn(&mut self, axis: usize, at: i32) -> u8 {
        let (low, high) = &mut self.ends[axis];
        // (Where one goes all the way after all, its middle is left alone.)
        self.at[axis] = if at < 0 && (at <= *low || at < *low / 3) {
            *low = at.min(*low);
            -1
        } else if at > 0 && (at >= *high || at > *high / 3) {
            *high = at.max(*high);
            1
        } else {
            0
        };
        let across = [LEFT, 0, RIGHT][(self.at[0] + 1) as usize];
        let down = [UP, 0, DOWN][(self.at[1] + 1) as usize];
        across | down
    }
}

/// A joystick opened, and what each of its numbers is: the code of each button, axis and hat in their order.
struct Joystick {
    device: File,
    keys: Vec<u16>,
    axes: Vec<(u16, Range)>,
    hats: Vec<Hat>,
    motors: Option<Motors>,
    senses: Option<Senses>,
}

impl Joystick {
    fn new(device: File, keys: &Bits) -> io::Result<Joystick> {
        let has = Bits::of(&device, ABS)?;
        let keys = (TRIGGER..KEYS_END).chain(0..TRIGGER).filter(|code| keys.has(*code)).collect();
        let hats: Vec<Hat> = (HATS..HATS_END).step_by(2).filter_map(|code| Hat::of(&device, &has, code)).collect();
        let is_hats = |code: u16| hats.iter().any(|hat| hat.code == code & !1);
        let axes = (0..AXES_END).filter(|code| has.has(*code) && !is_hats(*code));
        let axes = axes.filter_map(|code| Some((code, Range::of(&device, code).ok()?))).collect();
        Ok(Joystick { device, keys, axes, hats, motors: None, senses: None })
    }

    /// Where everything is by its codes, for one that isn't known. It has to say it is a gamepad.
    fn mapping(&self, vendor: u16, is_xpads: bool) -> Option<Mapping> {
        let number = |at: Option<usize>| at.and_then(|at| u8::try_from(at).ok());
        let key = |code: u16| number(self.keys.iter().position(|key| *key == code)).map(Input::Button);
        let axis = |code: u16, span| number(self.axes.iter().position(|(axis, _)| *axis == code)).map(|axis| Input::Axis(axis, span));
        let hat = |which: u16, direction| number(self.hats.iter().position(|hat| hat.code == HATS + which * 2)).map(|hat| Input::Hat(hat, direction));
        let whole = |code| axis(code, Span::Whole);
        let all = |codes: [u16; 4]| codes.map(key).iter().all(Option::is_some).then(|| codes.map(key));
        key(SOUTH)?;

        let (west, north) = if vendor == VENDOR_SONY { (WEST, NORTH) } else { (NORTH, WEST) };
        // Which is which of these, there is more than one way of.
        let mut shoulders = SHOULDERS.map(key);
        if shoulders.contains(&None) && hat(1, DOWN).is_some() {
            shoulders = [hat(1, DOWN), hat(1, RIGHT)];
        }
        let shoulders = [shoulders[0].or_else(|| whole(HATS + 3)), shoulders[1].or_else(|| whole(HATS + 2))];
        let mut triggers = [[HATS + 5, BRAKE, Z], [HATS + 4, GAS, RZ]].map(|codes| codes.into_iter().find_map(whole));
        if triggers.contains(&None) && hat(2, DOWN).is_some() {
            triggers = [hat(2, DOWN), hat(2, RIGHT)];
        }
        let triggers = [triggers[0].or_else(|| key(TRIGGERS[0])), triggers[1].or_else(|| key(TRIGGERS[1]))];
        let mut dpad = DPAD.map(key);
        if dpad.contains(&None) {
            // (SDL has either way of an axis be all of it, so that up is held at rest.)
            let axes = [axis(HATS + 1, Span::Lower), axis(HATS + 1, Span::Upper), axis(HATS, Span::Lower), axis(HATS, Span::Upper)];
            if hat(0, UP).is_some() {
                dpad = [UP, DOWN, LEFT, RIGHT].map(|direction| hat(0, direction));
            } else if !axes.contains(&None) {
                dpad = axes;
            } else if is_xpads && let Some(buttons) = all([HAPPY + 2, HAPPY + 3, HAPPY, HAPPY + 1]) {
                dpad = buttons;
            }
        }
        let mut paddles = GRIPS.map(key);
        if paddles.contains(&None) && vendor == VENDOR_MICROSOFT && let Some(buttons) = all([HAPPY + 4, HAPPY + 6, HAPPY + 5, HAPPY + 7]) {
            paddles = buttons;
        }
        let both = |across, down| whole(across).zip(whole(down)).map_or([None; 2], |(across, down)| [Some(across), Some(down)]);
        let left = both(X, Y);
        let right = if both(RX, RY) == [None; 2] { both(Z, RZ) } else { both(RX, RY) };

        let presses = [
            (Button::South, key(SOUTH)),
            (Button::East, key(EAST)),
            (Button::West, key(west)),
            (Button::North, key(north)),
            (Button::Back, key(SELECT)),
            (Button::Guide, key(MODE)),
            (Button::Start, key(START)),
            (Button::LeftStick, key(STICKS[0])),
            (Button::RightStick, key(STICKS[1])),
            (Button::LeftShoulder, shoulders[0]),
            (Button::RightShoulder, shoulders[1]),
            (Button::DPadUp, dpad[0]),
            (Button::DPadDown, dpad[1]),
            (Button::DPadLeft, dpad[2]),
            (Button::DPadRight, dpad[3]),
            (Button::Misc1, key(RECORD)),
            (Button::RightPaddle1, paddles[0]),
            (Button::LeftPaddle1, paddles[1]),
            (Button::RightPaddle2, paddles[2]),
            (Button::LeftPaddle2, paddles[3]),
        ];
        let moves = [
            (Axis::LeftX, Span::Whole, left[0]),
            (Axis::LeftY, Span::Whole, left[1]),
            (Axis::RightX, Span::Whole, right[0]),
            (Axis::RightY, Span::Whole, right[1]),
            (Axis::LeftTrigger, Span::Upper, triggers[0]),
            (Axis::RightTrigger, Span::Upper, triggers[1]),
        ];
        let presses = presses.into_iter().map(|(button, input)| (Output::Press(button), input));
        let moves = moves.into_iter().map(|(axis, span, input)| (Output::Move(axis, span), input));
        let binds: Vec<_> = presses.chain(moves).filter_map(|(output, input)| Some((output, input?))).collect();
        Some(Mapping::made(Guid::default(), binds))
    }

    /// Read it till it is gone, or not wanted. Its sensors may come later, and it may be a `front` of Steam's, with the
    /// number it has there.
    fn read(mut self, mut numbered: Numbered, (mut info, mapping): (Info, Mapping), line: &Line, ringer: &Ringer, comes: &Receiver<Senses>, (mut front, slot): (Front, Option<u32>)) -> io::Result<()> {
        numbered.by_label = front.by_label();
        self.ask_all(&mut numbered)?;
        let mut held = numbered.pad();
        line.tell(0, News::Holds(held));
        let (mut lost, mut asked, mut feels) = (false, Asked::default(), false);
        while line.wanted() {
            while let Some((_, what)) = asked.next(line, Instant::now()) {
                match what {
                    Ask::Rumble(strengths, _) => {
                        if let Some(Err(why)) = self.motors.as_mut().map(|motors| motors.shake(&mut self.device, strengths)) {
                            log::debug!("gamepad: shaking {}: {why}", info.name);
                        }
                    }
                    Ask::Sensors(wanted) => feels = wanted,
                    Ask::Player(_) | Ask::RumbleTriggers(..) | Ask::Light(_) | Ask::Send(_) => {}
                }
            }
            let senses = comes.try_recv().ok();
            let has_come = senses.is_some();
            if let Some(senses) = senses {
                info.sensors = senses.info();
                self.senses = Some(senses);
            }
            if front.look(Instant::now(), || slot) || has_come {
                numbered.by_label = front.by_label();
                line.tell(0, News::Is(front.info(&info, Some(&mapping)).into()));
            }
            let sensors = self.senses.as_mut().and_then(|senses| senses.opened(feels));
            let due = [asked.due(), front.due()].into_iter().flatten().min();
            let wait = due.map_or(LONGEST, |due| due.saturating_duration_since(Instant::now()).min(LONGEST));
            // (Where there are no sensors, it is looked at twice.)
            let [says, has_felt] = ringer.wait_for_two([&self.device, sensors.unwrap_or(&self.device)], wait)?;
            if has_felt && feels && let Some(senses) = &mut self.senses {
                senses.read(line)?;
            }
            if !says {
                continue;
            }
            for what in events(&mut self.device, &mut lost)? {
                match what {
                    Said::Is(KEY, code, at) => self.press(&mut numbered, code, at != 0),
                    Said::Is(ABS, code, at) => self.turn(&mut numbered, code, at),
                    Said::Is(..) => {}
                    Said::Lost => self.ask_all(&mut numbered)?,
                    Said::All => {
                        if held != numbered.pad() {
                            held = numbered.pad();
                            line.tell(0, News::Holds(held));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Ask where everything is.
    fn ask_all(&mut self, numbered: &mut Numbered) -> io::Result<()> {
        for number in 0..self.axes.len() {
            if let Ok(range) = Range::of(&self.device, self.axes[number].0) {
                self.turn(numbered, self.axes[number].0, range.at);
            }
        }
        for code in self.hats.iter().flat_map(|hat| [hat.code, hat.code + 1]).collect::<Vec<_>>() {
            if let Ok(range) = Range::of(&self.device, code) {
                self.turn(numbered, code, range.at);
            }
        }
        match Bits::asked(&self.device, 0x18) {
            Ok(held) => (0..self.keys.len()).for_each(|number| self.press(numbered, self.keys[number], held.has(self.keys[number]))),
            Err(Errno::NODEV) => return Err(Errno::NODEV.into()),
            Err(_) => {}
        }
        Ok(())
    }

    fn press(&self, numbered: &mut Numbered, code: u16, held: bool) {
        if let Some(number) = self.keys.iter().position(|key| *key == code) {
            numbered.button(number, held);
        }
    }

    fn turn(&mut self, numbered: &mut Numbered, code: u16, at: i32) {
        if let Some((number, hat)) = self.hats.iter_mut().enumerate().find(|(_, hat)| hat.code == code & !1) {
            numbered.hat(number, hat.turn(usize::from(code & 1), at));
        } else if let Some(number) = self.axes.iter().position(|(axis, _)| *axis == code) {
            numbered.axis(number, self.axes[number].1.place(at));
        }
    }
}

/// What a device says.
enum Said {
    /// Something of a kind, with its code and its value.
    Is(u16, u16, i32),
    /// There was more than it keeps, and what it is like now has to be asked for.
    Lost,
    /// That was all that belongs together.
    All,
}

/// Read what there is of what a device says. `lost` is whether some of what comes next belongs to what was lost.
fn events(device: &mut File, lost: &mut bool) -> io::Result<Vec<Said>> {
    let (mut events, mut said) = ([0; EVENT * 64], Vec::new());
    let length = device.read(&mut events)?;
    for event in events[..length].as_chunks::<EVENT>().0 {
        let word = |at: usize| u16::from_ne_bytes([event[WHEN + at], event[WHEN + at + 1]]);
        match (word(0), word(2)) {
            (SYN, DROPPED) => *lost = true,
            (SYN, REPORT) if std::mem::take(lost) => {
                said.extend([Said::Lost, Said::All]);
                // (The others read at once are from before it is asked.)
                break;
            }
            (SYN, REPORT) => said.push(Said::All),
            _ if *lost => {}
            (kind, code) => said.push(Said::Is(kind, code, i32::from_ne_bytes(std::array::from_fn(|byte| event[WHEN + 4 + byte])))),
        }
    }
    Ok(said)
}

/// What shakes a device.
#[derive(Clone, Copy, Debug)]
struct Motors {
    /// It has no two motors, or doesn't say so, and can be shaken in a wave.
    wave: bool,
    /// What its driver calls what is done with them, once it knows of it.
    effect: i16,
}

/// What the kernel is told of what to do with motors (`struct ff_effect`).
const EFFECT: usize = 40 + size_of::<usize>();

impl Motors {
    fn of(device: &File) -> Option<Motors> {
        let does = Bits::of(device, FF).ok()?;
        does.has_any(&[RUMBLE, SINE]).then(|| Motors { wave: !does.has(RUMBLE), effect: -1 })
    }

    /// Have them go on so strongly: the one for low sounds, and the one for high ones.
    fn shake(&mut self, device: &mut File, strengths: [u16; 2]) -> io::Result<()> {
        if self.tell(device, strengths).is_err() {
            // (It may have forgotten it.)
            self.effect = -1;
            self.tell(device, strengths)?;
        }
        let mut event = [0; EVENT];
        event[WHEN..][..2].copy_from_slice(&FF.to_ne_bytes());
        event[WHEN + 2..][..2].copy_from_slice(&self.effect.to_ne_bytes());
        event[WHEN + 4..].copy_from_slice(&1i32.to_ne_bytes());
        device.write_all(&event)
    }

    /// Say what to do with them, which isn't done yet.
    fn tell(&mut self, device: &File, [low, high]: [u16; 2]) -> rustix::io::Result<()> {
        let mut effect = [0; EFFECT];
        let mut put = |at: usize, words: &[u16]| effect[at..].as_chunks_mut::<2>().0.iter_mut().zip(words).for_each(|(place, word)| *place = word.to_ne_bytes());
        put(0, &[if self.wave { PERIODIC } else { RUMBLE }, self.effect.cast_unsigned()]);
        // For as long as can be said.
        put(10, &[0xffff]);
        if self.wave {
            // (How long one wave is, SDL doesn't say either.)
            put(16, &[SINE, 0, (low / 2 + high / 2) / 2]);
        } else {
            put(16, &[low, high]);
        }
        // SAFETY: `EVIOCSFF`, whose structure this is. Nothing in it is a pointer.
        unsafe { ioctl(device, Control { direction: Direction::Write, group: b'E', number: 0x80, place: &mut effect }) }?;
        self.effect = i16::from_ne_bytes([effect[2], effect[3]]);
        Ok(())
    }
}

/// The device that feels how a controller is moved.
#[derive(Debug)]
struct Senses {
    path: PathBuf,
    /// It is open while somebody wants to know.
    device: Option<File>,
    has: Vec<Sense>,
    lost: bool,
    /// What its clock said last, and how many microseconds there were in all.
    tick: u32,
    ticks: u64,
    is_nintendos: bool,
}

/// One of its sensors.
#[derive(Debug)]
struct Sense {
    sensor: Sensor,
    /// The code of its first axis. The others follow.
    first: u16,
    /// How much one is of each axis.
    ones: [f32; 3],
    felt: [f32; 3],
}

impl Senses {
    /// And the serial number of what it is in. Nothing, if it doesn't say that, or isn't a controller's.
    fn of(device: &File, path: PathBuf) -> io::Result<Option<(String, Senses)>> {
        let ([_, vendor, product, _], serial, axes) = (id(device)?, serial(device), Bits::of(device, ABS)?);
        let sense = |sensor, first: u16, unit: f32| {
            let codes: [u16; 3] = std::array::from_fn(|nth| first + nth as u16);
            let many = codes.map(|code| Range::of(device, code).map_or(0, |range| range.other[2]));
            (axes.has_all(&codes) && !many.contains(&0)).then(|| Sense { sensor, first, ones: many.map(|many| unit / many as f32), felt: [0.0; 3] })
        };
        let has: Vec<_> = [sense(Sensor::Gyroscope, RX, 1f32.to_radians()), sense(Sensor::Accelerometer, X, GRAVITY)].into_iter().flatten().collect();
        // (A Wii Remote may have three, each for a part of it.)
        let is_one = !serial.is_empty() && !has.is_empty() && (vendor, product) != (VENDOR_NINTENDO, PRODUCT_NINTENDO_WII_REMOTE);
        Ok(is_one.then(|| (serial, Senses { path, device: None, has, lost: false, tick: 0, ticks: 0, is_nintendos: vendor == VENDOR_NINTENDO })))
    }

    fn info(&self) -> Vec<SensorInfo> {
        self.has.iter().map(|sense| SensorInfo { sensor: sense.sensor, rate: 0.0 }).collect()
    }

    /// Its device, if that is wanted.
    fn opened(&mut self, wanted: bool) -> Option<&File> {
        if !wanted {
            self.device = None;
        } else if self.device.is_none() {
            self.device = File::open(&self.path).inspect_err(|why| log::debug!("gamepad: {}: {why}", self.path.display())).ok();
            // (It only says what changes from now on.)
            self.ask_all();
        }
        self.device.as_ref()
    }

    fn ask_all(&mut self) {
        let Some(device) = &self.device else { return };
        for sense in &mut self.has {
            for (code, (felt, one)) in (sense.first..).zip(sense.felt.iter_mut().zip(sense.ones)) {
                if let Ok(range) = Range::of(device, code) {
                    *felt = range.at as f32 * one;
                }
            }
        }
    }

    /// Tell what it has felt.
    fn read(&mut self, line: &Line) -> io::Result<()> {
        let Some(device) = &mut self.device else { return Ok(()) };
        for what in events(device, &mut self.lost)? {
            match what {
                Said::Is(ABS, code, at) => {
                    if let Some(sense) = self.has.iter_mut().find(|sense| (sense.first..sense.first + 3).contains(&code)) {
                        let axis = usize::from(code - sense.first);
                        sense.felt[axis] = at as f32 * sense.ones[axis];
                    }
                }
                Said::Is(MSC, TIMESTAMP, tick) => {
                    let tick = tick.cast_unsigned();
                    self.ticks += u64::from(tick.wrapping_sub(std::mem::replace(&mut self.tick, tick)));
                }
                Said::Is(..) => {}
                Said::Lost => self.ask_all(),
                Said::All => {
                    for Sense { sensor, felt: [x, y, z], .. } in &self.has {
                        // (Nintendo's driver has them as the console does.)
                        let felt = if self.is_nintendos { [-y, *z, -x] } else { [*x, *y, *z] };
                        line.tell(0, News::Sensed(Sensed { sensor: *sensor, felt, at: Duration::from_micros(self.ticks) }));
                    }
                }
            }
        }
        Ok(())
    }
}
