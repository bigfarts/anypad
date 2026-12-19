//! What Linux's own drivers make of the controllers they know, and of every joystick: `/dev/input/event*`. Each has
//! keys and axes with codes for what they are, which are numbered here as they are for the mappings.

#[cfg(test)]
mod against_sdl;

use super::mappings::EVDEV;
use super::{Ask, ready};
use crate::platform::desktop::devices::{self, System, UsbId};
use crate::platform::desktop::guid::Guid;
use crate::platform::desktop::ids::*;
use crate::platform::desktop::mapping::{DOWN, Input, LEFT, Mapping, Output, RIGHT, Span, UP};
use crate::platform::desktop::numbered::{HIGH, LOW, Numbered};
use crate::platform::desktop::reader::{Line, News, Reader};
use crate::{Axis, Button};
use rustix::fs::{major, minor};
use rustix::io::Errno;
use rustix::ioctl::{Direction, ioctl};
use std::ffi::{OsStr, OsString, c_ulong};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often a thread that waits looks whether it is still wanted.
const LOOKS: Duration = Duration::from_millis(500);

/// How often Steam may change what is behind one of its gamepads.
const STEAM_LOOKS: Duration = Duration::from_secs(3);

// Kinds of events.
const SYN: u16 = 0;
const KEY: u16 = 1;
const ABS: u16 = 3;

// What ends a packet, and what says some were lost.
const REPORT: u16 = 0;
const DROPPED: u16 = 3;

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

/// Hand `reader` the joysticks among these nodes of `/dev/input`, in the order their system has them. Those that can't
/// be opened yet are returned.
pub(super) fn attach(reader: &Reader, names: Vec<OsString>) -> Vec<OsString> {
    let (mut found, mut closed) = (Vec::new(), Vec::new());
    for name in names {
        let path = Path::new("/dev/input").join(&name);
        let device = match File::open(&path) {
            Ok(device) => device,
            Err(_) => {
                closed.push(name);
                continue;
            }
        };
        match About::of(&device, &name) {
            Ok(Some(about)) => found.push((about, device)),
            Ok(None) => {}
            Err(why) => log::debug!("gamepad: {}: {why}", path.display()),
        }
    }
    found.sort_by_key(|(about, _)| about.place);
    for (about, device) in found {
        if let Err(why) = about.attach(reader, device) {
            log::warn!("gamepad: {}: {why}", about.name);
        }
    }
    closed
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
}

impl About {
    /// Nothing, if it is no joystick.
    fn of(device: &File, node: &OsStr) -> io::Result<Option<About>> {
        if !said_by_udev(device).map_or_else(|| is_joystick(device), Ok)? {
            return Ok(None);
        }
        let mut id = [0; 8];
        ask(device, 0x02, &mut id)?;
        let [bus, vendor, product, version] = std::array::from_fn(|at| u16::from_ne_bytes([id[at * 2], id[at * 2 + 1]]));
        let mut name = [0; 128];
        ask(device, 0x06, &mut name)?;
        let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
        let name = String::from_utf8_lossy(name).into_owned();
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
        Ok(Some(About { bus, id: (vendor, product), version, name, slot, place, driver }))
    }

    /// Have it read, if it is a gamepad.
    fn attach(&self, reader: &Reader, device: File) -> io::Result<()> {
        let name = devices::name(self.id).unwrap_or(self.name.trim());
        log::debug!("gamepad: a joystick: {name}, {:04x}:{:04x}", self.id.0, self.id.1);
        let keys = Bits::of(&device, KEY)?;
        let version = match self.id {
            // (An Xbox Elite 2 whose first firmware has every button twice.)
            (0x045e, 0x0b05) if self.version == 0x0903 && keys.has(HAPPY) => 0x0902,
            // (Atari's say which firmware they have, and are mapped the same for all.)
            (0x3250, 0x1001 | 0x1002) => 0,
            _ => self.version,
        };
        if devices::ignored(System::Linux, &reader.steam, self.id, version, name) {
            return Ok(());
        }
        let joystick = Joystick::new(device, &keys)?;
        let guid = Guid::new(self.bus, (self.id.0, self.id.1, version), None, Some(&self.name), 0, 0);
        let automatic = || joystick.mapping(self.id.0, self.driver.as_deref() == Some(OsStr::new("xpad")));
        let Some(mapping) = Mapping::find(reader.steam.mappings.iter().chain(EVDEV), guid).cloned().or_else(automatic) else {
            log::debug!("gamepad: {name} has no mapping: {guid:02x?}");
            return Ok(());
        };
        let axes = joystick.axes.len();
        let counts = [axes, joystick.keys.len(), joystick.hats.len()];
        let numbered = Numbered::new(&mapping, counts, &Numbered::rests(self.id, axes));
        let line = reader.line();
        // (The program `xow` reads a controller over raw USB, and this is what it makes of it.)
        let is_xows = self.id == (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_S) && version == 0 && self.name == "Xbox One S Controller";
        line.tell(0, News::Joystick { id: if is_xows { (0, 0) } else { self.id } });
        let behind = self.slot.map(|slot| (reader.steam.behind.clone(), slot));
        line.thread(move |line| {
            let by_label = || behind.as_ref().is_some_and(|(behind, slot)| behind.is_by_label(*slot));
            if let Err(why) = joystick.read(numbered, &line, by_label) {
                log::debug!("gamepad: a joystick is gone: {why}");
            }
        });
        Ok(())
    }
}

fn leading_number(text: &str) -> Option<u32> {
    text[..text.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(text.len())].parse().ok()
}

/// Ask a device for something, whose number is this: `EVIOCG...`.
fn ask(device: &File, number: u8, place: &mut [u8]) -> rustix::io::Result<usize> {
    // SAFETY: what an event device's node takes.
    unsafe { ioctl(device, Ask { direction: Direction::Read, group: b'E', number, place }) }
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
        self.0.chunks_exact(WORD).nth(word).is_some_and(|word| c_ulong::from_ne_bytes(std::array::from_fn(|at| word[at])) >> bit & 1 != 0)
    }

    fn has_any(&self, codes: &[u16]) -> bool {
        codes.iter().any(|code| self.has(*code))
    }

    fn has_all(&self, codes: &[u16]) -> bool {
        codes.iter().all(|code| self.has(*code))
    }
}

/// Whether a device is a joystick by what udev has written down of it, if it has.
fn said_by_udev(device: &File) -> Option<bool> {
    let node = device.metadata().ok()?.rdev();
    let about = fs::read_to_string(format!("/run/udev/data/c{}:{}", major(node), minor(node))).ok()?;
    let says = |what: &str| about.lines().find_map(|line| line.strip_prefix("E:")?.strip_prefix(what)?.strip_prefix('='));
    let is = |what: &str| says(what) == Some("1");
    if is("ID_INPUT_JOYSTICK") {
        Some(true)
    } else if ["ACCELEROMETER", "MOUSE", "TOUCHSCREEN", "KEY", "KEYBOARD"].iter().any(|kind| is(&format!("ID_INPUT_{kind}"))) {
        Some(false)
    } else {
        says("ID_CLASS").map(|class| class == "joystick")
    }
}

/// Whether a device is a joystick by what it has.
fn is_joystick(device: &File) -> io::Result<bool> {
    let [kinds, keys, axes] = [Bits::of(device, 0)?, Bits::of(device, KEY)?, Bits::of(device, ABS)?];
    // (A pointing stick, three kinds of touchpads, and something that measures how it is held.)
    let is_other = Bits::asked(device, 0x09).is_ok_and(|facts| facts.has_any(&[2, 3, 4, 5, 6]));
    let is_sensor = !kinds.has(KEY) && (axes.has_all(&[X, Y, Z]) || axes.has_all(&[RX, RY, RZ]));
    let is_one = keys.has_any(&[TRIGGER, SOUTH, NUMBER_1]) || axes.has_any(&[RX, RY, RZ, THROTTLE, RUDDER, WHEEL, GAS, BRAKE]);
    Ok(kinds.has(ABS) && axes.has_all(&[X, Y]) && is_one && !is_other && !is_sensor)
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
}

impl Joystick {
    fn new(device: File, keys: &Bits) -> io::Result<Joystick> {
        let has = Bits::of(&device, ABS)?;
        let keys = (TRIGGER..KEYS_END).chain(0..TRIGGER).filter(|code| keys.has(*code)).collect();
        let hats: Vec<Hat> = (HATS..HATS_END).step_by(2).filter_map(|code| Hat::of(&device, &has, code)).collect();
        let is_hats = |code: u16| hats.iter().any(|hat| hat.code == code & !1);
        let axes = (0..AXES_END).filter(|code| has.has(*code) && !is_hats(*code));
        let axes = axes.filter_map(|code| Some((code, Range::of(&device, code).ok()?))).collect();
        Ok(Joystick { device, keys, axes, hats })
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
            (Axis::TriggerLeft, Span::Upper, triggers[0]),
            (Axis::TriggerRight, Span::Upper, triggers[1]),
        ];
        let presses = presses.into_iter().map(|(button, input)| (Output::Press(button), input));
        let moves = moves.into_iter().map(|(axis, span, input)| (Output::Move(axis, span), input));
        let binds: Vec<_> = presses.chain(moves).filter_map(|(output, input)| Some((output, input?))).collect();
        Some(Mapping { id: Guid::default(), crc: None, binds: binds.into() })
    }

    /// Read it till it is gone, or not wanted. `by_label` says whether Steam has its face buttons by label.
    fn read(mut self, mut numbered: Numbered, line: &Line, by_label: impl Fn() -> bool) -> io::Result<()> {
        numbered.by_label = by_label();
        self.ask_all(&mut numbered)?;
        let mut held = numbered.pad();
        line.tell(0, News::Holds(held));
        let (mut lost, mut looked, mut events) = (false, Instant::now(), [0; EVENT * 64]);
        while line.wanted() {
            if looked.elapsed() >= STEAM_LOOKS {
                (numbered.by_label, looked) = (by_label(), Instant::now());
            }
            if !ready(&self.device, LOOKS)? {
                continue;
            }
            let length = self.device.read(&mut events)?;
            for event in events[..length].chunks_exact(EVENT) {
                let word = |at: usize| u16::from_ne_bytes([event[WHEN + at], event[WHEN + at + 1]]);
                let at = i32::from_ne_bytes(std::array::from_fn(|byte| event[WHEN + 4 + byte]));
                match (word(0), word(2)) {
                    (SYN, DROPPED) => lost = true,
                    (SYN, REPORT) => {
                        let asks = std::mem::take(&mut lost);
                        if asks {
                            self.ask_all(&mut numbered)?;
                        }
                        if held != numbered.pad() {
                            held = numbered.pad();
                            line.tell(0, News::Holds(held));
                        }
                        // (The others read at once are from before it was asked.)
                        if asks {
                            break;
                        }
                    }
                    _ if lost => {}
                    (KEY, code) => self.press(&mut numbered, code, at != 0),
                    (ABS, code) => self.turn(&mut numbered, code, at),
                    _ => {}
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
