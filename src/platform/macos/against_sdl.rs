//! This against SDL's own reading of the same devices: one for every mapping there is, and more of no known kind. They
//! are made up on both sides, as a program may not make a HID device for itself here.
//!
//! `tools/against-sdl/build-systems.sh` makes the SDL this asks.

use super::force_feedback::{Motors, has_motors};
use super::iokit::{Element, Elements, NACON_UNLIMITED, mapping};
use super::mappings::IOKIT;
use crate::gamepad::{Ask, Sensor};
use crate::platform::apple::Reading;
use crate::platform::apple::mappings::GAME_CONTROLLER;
use crate::devices::{Kind, kind};
use crate::drivers::hid::Listed;
use crate::devices::ids::*;
use crate::mapping::numbered::Numbered;
use crate::mapping::own::Own;
use crate::mapping::guid::{Guid, bus};
use crate::oracle::{Dice, Differ, Oracle, in_words, named, near, needs, players, state};
use crate::drivers::reader::Reader;
use crate::drivers::steam::Steam;
use objc2::rc::Retained;
use objc2_game_controller::GCController;
use std::collections::HashSet;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A HID device: what it is, and each element's type, ends and value, and which it is a child of.
#[derive(Clone, Debug, Default)]
struct Hid {
    info: Listed,
    first: u16,
    motors: bool,
    elements: Vec<Made>,
}

#[derive(Clone, Copy, Debug)]
struct Made {
    page: u32,
    usage: u32,
    kind: u32,
    low: i64,
    high: i64,
    at: i64,
    parent: i32,
}

const COLLECTION: u32 = 513;

impl Made {
    fn new(page: u32, usage: u32, low: i64, high: i64, at: i64) -> Made {
        Made { page, usage, kind: 1, low, high, at, parent: -1 }
    }

    fn button(usage: u32) -> Made {
        Made { kind: 2, ..Made::new(9, usage, 0, 1, 0) }
    }

    fn hat(dice: &mut Dice) -> Made {
        let (low, high) = dice.one(&[(0, 7), (0, 7), (1, 8), (0, 3), (1, 4), (0, 15)]);
        Made::new(1, 0x39, low, high, high + 1)
    }

    fn axis(page: u32, usage: u32, dice: &mut Dice) -> Made {
        let (low, high) = dice.one(&[(0, 255), (0, 255), (-128, 127), (-127, 127), (0, 1023), (0, 65535), (-32768, 32767), (0, 0), (1, 15)]);
        let made = Made::new(page, usage, low, high, 0);
        Made { at: made.somewhere(dice).clamp(low, high), ..made }
    }

    fn is_axis(&self) -> bool {
        matches!((self.page, self.usage), (1, 0x30..=0x38) | (2, _))
    }

    /// What it may say. Some say more than their ends are.
    fn somewhere(&self, dice: &mut Dice) -> i64 {
        let (low, high) = (self.low, self.high);
        let any = low + dice.below((high - low) as usize + 1) as i64;
        match (self.page, self.usage) {
            (1, 0x39) => dice.one(&[any, any, any, high + 1, 15]),
            (1, 0x30..=0x38) | (2, _) => dice.one(&[low, high, (low + high) / 2, (low + high) / 2 + (high - low) / 100, any, any, any, high + (high - low) / 20]),
            _ => dice.below(2) as i64,
        }
    }
}

impl Hid {
    fn line(&self) -> String {
        let Hid { info, first, motors, elements } = self;
        let has = u8::from(info.version == 0) | u8::from(*motors) << 1;
        let mut line = format!("hid\t{}\t{}\t{}\t{first}\t{has}\t{}\t{}", info.id.0, info.id.1, info.version, info.maker, info.product);
        for Made { page, usage, kind, low, high, at, parent } in elements {
            line += &format!("\t{page},{usage},{kind},{low},{high},{at},{parent}");
        }
        line
    }

    fn values(&self) -> String {
        self.elements.iter().fold("set".into(), |line, element| format!("{line}\t{}", element.at))
    }

    /// What IOKit lists: each where it is, and again below what it is a child of. Each counts once.
    fn listed(&self) -> Vec<Element<usize>> {
        fn add(hid: &Hid, number: usize, seen: &mut Vec<usize>) {
            if hid.elements[number].kind == COLLECTION {
                (0..hid.elements.len()).filter(|child| hid.elements[*child].parent == number as i32).for_each(|child| add(hid, child, seen));
            } else if hid.elements[number].kind <= 3 && !seen.contains(&number) {
                seen.push(number);
            }
        }
        let mut seen = Vec::new();
        (0..self.elements.len()).for_each(|number| add(self, number, &mut seen));
        let element = |number: usize| {
            let Made { page, usage, low, high, .. } = self.elements[number];
            Element { page, usage, low: low as i32, high: high as i32, element: number }
        };
        seen.into_iter().map(element).collect()
    }
}

/// One a mapping is for, with as much as that asks for.
fn of_mapping(mapping: &crate::mapping::Mapping, dice: &mut Dice) -> Hid {
    let info = mapping.id.info();
    let [buttons, axes, hats] = needs(mapping);
    let mut elements: Vec<Made> = (1..=buttons.max(1) as u32).map(Made::button).collect();
    elements.extend((0..axes.max(2) as u32).map(|axis| if axis < 9 { Made::axis(1, 0x30 + axis, dice) } else { Made::axis(2, [0xba, 0xbb, 0xc4, 0xc5][axis as usize - 9], dice) }));
    elements.extend((0..hats).map(|_| Made::hat(dice)));
    let product = mapping.crc.map_or("A Pad".into(), named);
    Hid { info: Listed { id: (info.vendor, info.product), version: info.version, product, ..Listed::default() }, first: 5, motors: false, elements }
}

/// One whose elements are in any order, and below one another. (Only one with a mapping is a gamepad.)
fn jumbled(like: &Hid, dice: &mut Dice) -> Hid {
    let mut elements = vec![Made { kind: COLLECTION, ..Made::new(1, 5, 0, 0, 0) }, Made { kind: COLLECTION, ..Made::new(1, 1, 0, 0, 0) }];
    let mut rest = like.elements.clone();
    // Other things a gamepad says, and some that aren't for this at all.
    let more = [(1, 0x3d), (1, 0x3e), (1, 0x85), (1, 0x90), (1, 0x91), (1, 0x92), (1, 0x93), (0x0c, 0x40), (0x0c, 0x223), (9, 1), (9, 3), (6, 0x20), (0xff00, 1), (1, 0x3a)];
    rest.extend(more.iter().filter(|_| dice.below(4) == 0).map(|(page, usage)| Made::new(*page, *usage, 0, 1, 0)).collect::<Vec<_>>());
    for (page, usage) in [(1, 0x30), (1, 0x35), (1, 0x36), (1, 0x38), (2, 0xba), (2, 0xc5), (2, 0xc8)] {
        if dice.below(6) == 0 {
            rest.push(Made::axis(page, usage, dice));
        }
    }
    while !rest.is_empty() {
        let mut next = rest.swap_remove(dice.below(rest.len()));
        next.kind = if dice.below(30) == 0 { 129 } else { dice.one(&[1, 2, 3]) };
        next.parent = dice.one(&[-1, 0, 0, 1]);
        elements.push(next);
    }
    elements[1].parent = 0;
    let first = dice.one(&[4, 5, 5, 8, 5, 6]);
    Hid { elements, first, ..like.clone() }
}

#[test]
#[ignore = "needs SDL: tools/against-sdl/build-systems.sh"]
fn joysticks() {
    let (mut oracle, mut dice) = (Oracle::given(), Dice::NEW);
    let mut known: Vec<Hid> = IOKIT.iter().map(|mapping| of_mapping(mapping, &mut dice)).collect();
    // (With a maker's name its own is another name, so it has any mapping of its id that asks for none.)
    let mut unlimited = known[0].clone();
    (unlimited.info.id, unlimited.info.version) = (NACON_UNLIMITED, 1);
    known.push(unlimited);
    known.iter_mut().enumerate().filter(|(number, _)| number % 5 == 4).for_each(|(_, hid)| hid.info.maker = "A Maker".into());
    let others = known.iter().map(|hid| jumbled(hid, &mut dice)).collect();
    for (what, devices) in [("joysticks of a mapping", known), ("that have more, in any order", others)] {
        let mut differ = Differ::new(what);
        for mut hid in devices {
            differ.devices += 1;
            let goes_beyond = differ.devices % 2 == 0;
            // Some have a mapping of their player's own, and some of those are for any device.
            let (own, is_any) = (differ.devices % 8 == 0, differ.devices % 24 == 0);
            if is_any {
                (hid.info.id, hid.info.version) = ((0x1234, 0x4321), 1);
            }
            let mut elements = Elements::of(hid.listed());
            let guid = Guid::new(bus::USB, (hid.info.id.0, hid.info.id.1, hid.info.version), Some(&hid.info.maker), Some(&hid.info.product), 0, 0);
            let line = if own { players(guid, elements.counts(), &mut dice) } else { String::new() };
            let line = if is_any { format!("default{}", &line[32..]) } else { line };
            let mut its = own.then(|| Oracle::with(&line));
            let oracle = its.as_mut().unwrap_or(&mut oracle);
            let (reader, ..) = Reader::new(Steam::default(), Own::here(&line, None).into());
            let ours = mapping(&reader, &hid.info, (1, hid.first));
            let rests = Numbered::rests(hid.info.id, elements.axes.len());
            // (Those known to rest in the middle do. SDL doesn't say if they are elsewhere at first.)
            if !rests.is_empty() {
                hid.elements.iter_mut().filter(|made| made.is_axis()).for_each(|made| made.at = (made.low + made.high) / 2);
            }
            let mut ours = ours.map(|(_, mapping, _)| Numbered::new(&mapping, elements.counts(), &rests));
            let is_unlimited = hid.info.id == NACON_UNLIMITED;
            let mut read = |hid: &Hid| {
                let numbered = ours.as_mut()?;
                let at = |number: &usize| Some(hid.elements[*number].at as i32);
                elements.turn_axes(numbered, is_unlimited, at);
                elements.press(numbered, at);
                Some(state(&numbered.pad()))
            };
            let mut sdl = oracle.ask(&hid.line());
            let is_there = sdl.is_some();
            differ.there += usize::from(is_there);
            // (SDL has asked it more than once by now.)
            read(&hid);
            let mut now = read(&hid);
            // (SDL has one that goes beyond its ends on the other side for a moment, so that one has moved. All have
            // here.)
            if goes_beyond && is_there {
                for end in [|made: &Made| made.low, |made: &Made| made.high] {
                    hid.elements.iter_mut().filter(|made| made.is_axis()).for_each(|made| made.at = end(made));
                    (sdl, now) = (oracle.ask(&hid.values()), read(&hid));
                }
            }
            for round in 0..60 {
                if !differ.same(|| format!("{round}: {:04x?}, {:?}, {:x?}", hid.info.id, hid.info.product, hid.elements), sdl, now) || !is_there {
                    break;
                }
                let one = dice.below(hid.elements.len());
                let made = &mut hid.elements[one];
                made.at = made.somewhere(&mut dice);
                if made.is_axis() && !goes_beyond {
                    made.at = made.at.clamp(made.low, made.high);
                }
                (sdl, now) = (oracle.ask(&hid.values()), read(&hid));
            }
            assert_eq!(oracle.ask("gone"), None);
        }
        differ.done();
    }
    assert_eq!(kind((VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_S)), Kind::XboxOne);
}

/// The names the framework has for elements, and some it doesn't.
const AXES: [&str; 10] = [
    "Left Thumbstick X Axis", "Left Thumbstick Y Axis", "Right Thumbstick X Axis", "Right Thumbstick Y Axis", "Direction Pad X Axis", "Direction Pad Y Axis",
    "Cardinal Direction Pad X Axis", "Cardinal Direction Pad Y Axis", "Touchpad 1 X Axis", "Touchpad 2 Y Axis",
];
const ENDS: [&str; 18] = [
    "Left Thumbstick Left", "Left Thumbstick Right", "Left Thumbstick Up", "Left Thumbstick Down", "Right Thumbstick Left", "Right Thumbstick Right", "Right Thumbstick Up",
    "Right Thumbstick Down", "Direction Pad Left", "Direction Pad Right", "Direction Pad Up", "Direction Pad Down", "Cardinal Direction Pad Left", "Cardinal Direction Pad Right",
    "Cardinal Direction Pad Up", "Cardinal Direction Pad Down", "Touchpad 1 Left", "Touchpad 2 Up",
];
const BUTTONS: [&str; 24] = [
    "Button A", "Button B", "Button X", "Button Y", "Left Shoulder", "Right Shoulder", "Left Trigger", "Right Trigger", "Left Thumbstick Button", "Right Thumbstick Button",
    "Button Menu", "Button Options", "Button Home", "Button Share", "Paddle 1", "Paddle 2", "Paddle 3", "Paddle 4", "Touchpad Button", "Button Center", "Back Left Button 0",
    "button lower", "Another", "Left Bumper",
];
const PADS: [&str; 4] = ["Direction Pad", "Left Thumbstick", "Right Thumbstick", "Touchpad 1"];
const CATEGORIES: [&str; 14] = [
    "Xbox One", "DualShock 4", "DualSense", "Switch Pro Controller", "Nintendo Switch Joy-Con (L)", "Nintendo Switch Joy-Con (R)", "Nintendo Switch Joy-Con (L/R)", "MFi", "HID",
    "Siri Remote", "Siri Remote (1st Generation)", "Siri Remote (2nd Generation)", "Siri Remote (3rd Generation)", "",
];
const NAMES: [&str; 12] = [
    "Controller", "Xbox Wireless Controller", "GamePad-1", "NVIDIA Controller v01.04", "Stadia1234", "Backbone One", "8BitDo Pro 2", "8Bitdo SN30 Pro", "  Two  spaces ", "",
    "A, Pad", "Nintendo GameCube Controller Adapter",
];

/// What of the framework's the oracle makes up (tools/against-sdl/macos/made-up.h), for this too.
struct MadeUp {
    controller: unsafe extern "C" fn(*const c_char) -> *mut GCController,
    set: unsafe extern "C" fn(*const c_char),
    did: unsafe extern "C" fn() -> *const c_char,
    stop: unsafe extern "C" fn(),
    /// There is one of each.
    _only: MutexGuard<'static, ()>,
}

impl MadeUp {
    fn given() -> MadeUp {
        static ONE: Mutex<()> = Mutex::new(());
        unsafe extern "C" {
            fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        // (That is the one for any library that is loaded.)
        let of = |name: &CStr| {
            // SAFETY: a name that ends in a zero.
            let of = unsafe { dlsym(std::ptr::without_provenance_mut(-2_isize as usize), name.as_ptr()) };
            assert!(!of.is_null(), "DYLD_INSERT_LIBRARIES is the library made beside the program with SDL");
            of
        };
        // SAFETY: functions of these types, by their names.
        unsafe {
            MadeUp {
                controller: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_char) -> *mut GCController>(of(c"made_up_controller")),
                set: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_char)>(of(c"made_up_set")),
                did: std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> *const c_char>(of(c"made_up_did")),
                stop: std::mem::transmute::<*mut c_void, unsafe extern "C" fn()>(of(c"made_up_stop")),
                _only: ONE.lock().unwrap_or_else(PoisonError::into_inner),
            }
        }
    }

    fn controller(&self, line: &str) -> Retained<GCController> {
        let line = CString::new(line).unwrap();
        // SAFETY: a controller that isn't the caller's to let go of, so it is held here too.
        unsafe { Retained::retain((self.controller)(line.as_ptr())) }.unwrap()
    }

    fn set(&self, line: &str) {
        let line = CString::new(line).unwrap();
        // SAFETY: a line that ends in a zero.
        unsafe { (self.set)(line.as_ptr()) };
    }

    fn did(&self) -> String {
        // SAFETY: text that ends in a zero, and is there till the next call.
        unsafe { CStr::from_ptr((self.did)()) }.to_str().unwrap().into()
    }
}

/// What else a controller may have, each with one number. A finger is in two places, and a sensor says three.
const MORE: [&[&str]; 7] =
    [&["f1x", "f1y"], &["f2x", "f2y"], &["rx", "ry", "rz"], &["gx", "gy", "gz"], &["plevel", "pstate"], &["c"], &["hHandles", "hTriggers", "hDefault"]];

#[test]
#[ignore = "needs SDL: tools/against-sdl/build-systems.sh"]
fn game_controllers() {
    let (mut main, made_up, mut dice) = (Oracle::given(), MadeUp::given(), Dice::NEW);
    let (mut differ, mut seen, start) = (Differ::new("of the framework's"), HashSet::new(), Instant::now());
    let (mut asked, mut felt) = (0, 0);
    for number in 0..3000 {
        differ.devices += 1;
        // Mostly what the framework has for all of them, and sometimes anything.
        let often = dice.one(&[0, 0, 0, 1, 2]);
        let mut pick = |names: &[&'static str], of: usize| names.iter().copied().filter(|_| often == 0 || dice.below(of) != 0).collect::<Vec<_>>();
        let (axes, ends, pads) = (pick(&AXES, 3), pick(&ENDS, 3), pick(&PADS, 2));
        let mut buttons = pick(&BUTTONS[..14], 4);
        buttons.extend(BUTTONS[14..].iter().filter(|_| dice.below(4) == 0));
        // (A letter for what each is comes first, in capitals if it is analog.)
        let kind = |kind: char, analog: bool| if analog { kind.to_ascii_uppercase() } else { kind };
        let mut parts: Vec<String> = axes.into_iter().map(|name| format!("{}{name}", kind('a', dice.below(20) != 0))).collect();
        parts.extend(ends.into_iter().map(|name| format!("{}{name}", kind('b', name.contains("Thumbstick") || dice.below(20) == 0))));
        parts.extend(buttons.into_iter().map(|name| format!("{}{name}", kind('b', name.contains("Trigger") != (dice.below(20) == 0)))));
        parts.extend(pads.into_iter().map(|name| format!("o{name}")));
        parts.extend(MORE.into_iter().filter(|_| dice.below(3) != 0).flatten().map(|part| (*part).into()));
        // (The Backbone One is no pair of Joy-Cons.)
        let (category, name) = match (dice.one(&CATEGORIES), dice.one(&NAMES)) {
            (category, "Backbone One") if category.contains("Switch") => ("MFi", "Backbone One"),
            both => both,
        };
        let line = format!("gc\t{category}\t{name}\t{}", parts.join("\t"));
        let controller = made_up.controller(&line);
        let mut ours = Reading::of(&controller, &Own::default());
        // Some have a mapping of their player's own.
        let mut its = None;
        if number % 50 == 49
            && let Some((_, layout)) = &ours
        {
            let line = players(layout.guid, [layout.axes.len(), layout.buttons.len(), 0], &mut dice);
            its = Some(Oracle::with(&line));
            // (The first one's gestures are the system's again before there is another.)
            drop(ours.take());
            ours = Reading::of(&controller, &Own::here(&line, None));
            // (SDL reads one twice as it opens it, and takes a trigger to have moved then that isn't where one rests.)
            if let Some((ours, _)) = &mut ours {
                ours.pad();
            }
        }
        let oracle = its.as_mut().unwrap_or(&mut main);
        // (SDL keeps the mapping it makes, and uses it for another that has the same id by chance.)
        if ours.as_ref().is_some_and(|(_, layout)| !seen.insert(layout.mapping.id.with_crc(0).0)) {
            continue;
        }
        let mut sdl = oracle.ask(&line);
        let is_there = sdl.is_some();
        differ.there += usize::from(is_there);
        if let Some((ours, layout)) = &mut ours {
            ours.does(Ask::Player(Some(0)));
            // (SDL's version is what its parts' names come to, which its id has here too. And no name has a comma there.)
            let says = oracle.say("i");
            let mut says: Vec<&str> = says.split('\t').collect();
            says[4] = "0";
            if !differ.also(|| format!("{number}: {line}"), says.join("\t"), in_words(&ours.info(layout)).replacen(',', " ", 1)) {
                assert_eq!(oracle.ask("gone"), None);
                continue;
            }
        }
        let mut values = vec![0.0_f32; parts.len()];
        let mut last = [None; 2];
        for round in 0..40 {
            let when = || format!("{number}, {round}: {line} at {values:?}");
            let now = ours.as_mut().map(|(ours, _)| state(&ours.pad()));
            // (SDL says what it feels every time, and this only what has changed.)
            let says = [Sensor::Gyroscope, Sensor::Accelerometer].map(|sensor| sdl.as_ref()?.felt.iter().rfind(|felt| felt.sensor == sensor).map(|felt| felt.felt));
            for sensed in ours.iter_mut().flat_map(|(ours, _)| ours.felt(start.elapsed())) {
                last[usize::from(sensed.sensor == Sensor::Accelerometer)] = Some(sensed.felt);
                felt += 1;
            }
            let feel_same = says.iter().zip(&last).all(|(sdl, ours)| match (sdl, ours) {
                (Some(sdl), Some(ours)) => near(*sdl, *ours),
                (None, None) => true,
                _ => false,
            });
            if !differ.same(when, sdl.clone(), now) || !differ.also(when, says, if feel_same { says } else { last }) || !is_there {
                break;
            }
            if dice.below(4) == 0 {
                let mut strength = || dice.one(&[0, 1, 0x3fff, 0x8000, 0xffff]);
                let two = [strength(), strength()];
                let color = [0; 3].map(|_| dice.roll() as u8);
                let (line, ask) = match dice.below(5) {
                    0 => (format!("m {} {} 60000", two[0], two[1]), Ask::Rumble(two, Duration::from_mins(1))),
                    // (SDL forgets that they shake, so it doesn't stop them.)
                    1 if two == [0; 2] => continue,
                    1 => (format!("t {} {} 60000", two[0], two[1]), Ask::RumbleTriggers(two, Duration::from_mins(1))),
                    2 => (format!("c {} {} {}", color[0], color[1], color[2]), Ask::Light(color)),
                    3 => {
                        let on = dice.below(3) != 0;
                        if !on {
                            last = [None; 2];
                        }
                        (format!("s {}", u8::from(on)), Ask::Sensors(on))
                    }
                    _ => {
                        let player = dice.below(4) as u8;
                        (format!("p {player}"), Ask::Player(Some(player)))
                    }
                };
                sdl = oracle.ask(&line);
                ours.as_mut().unwrap().0.does(ask);
                asked += 1;
                if !differ.also(|| format!("{number}, {round}: {line}"), oracle.say("did"), made_up.did()) {
                    break;
                }
                continue;
            }
            let one = dice.below(parts.len());
            let any = dice.below(2001) as f32 / 1000.0 - 1.0;
            values[one] = match parts[one].split_at(1) {
                ("a" | "A" | "f", _) => dice.one(&[-1.0, 0.0, 1.0, any, any]),
                ("B", _) => dice.one(&[0.0, 1.0, any.abs()]),
                ("r" | "g", _) => any * 4.0,
                ("p", "level") => any.abs(),
                ("p", _) => dice.one(&[-1.0, 0.0, 1.0, 2.0]),
                _ => dice.below(2) as f32,
            };
            let said = values.iter().fold("set".into(), |line, value| format!("{line}\t{value}"));
            made_up.set(&said);
            sdl = oracle.ask(&said);
        }
        assert_eq!(oracle.ask("gone"), None);
        // It shakes again if the system has stopped it (SDL's doesn't), and is as it was once nobody reads it.
        let Some((mut ours, _)) = ours else { continue };
        let shakes = || made_up.did().contains("HapticContinuous");
        ours.does(Ask::Rumble([1, 0], Duration::MAX));
        let does = shakes();
        // SAFETY: a function of no arguments.
        unsafe { (made_up.stop)() };
        assert!(!shakes());
        ours.does(Ask::Rumble([1, 0], Duration::MAX));
        assert_eq!(shakes(), does);
        drop(ours);
        let gestures = parts.iter().filter(|part| part.eq_ignore_ascii_case("bButton Home") || part.eq_ignore_ascii_case("bButton Share")).count();
        let left = made_up.did();
        assert!(left.starts_with("player -1, ") && left.ends_with(&format!("sensors 0, gestures {gestures}")), "{left}");
    }
    differ.done();
    println!("  and {asked} things asked of them, and {felt} felt");
    // (None of the others can be had since macOS 11. What an id says one has is of the framework before that.)
    assert_eq!(GAME_CONTROLLER.iter().filter(|mapping| mapping.id.driver() == b'm' && mapping.id.0[15] == 4).count(), 6);
}

/// The motors of a joystick that the ForceFeedback framework has.
#[test]
#[ignore = "needs SDL: tools/against-sdl/build-systems.sh"]
fn motors() {
    /// The service that has some (tools/against-sdl/macos/made-up.h).
    const WITH_MOTORS: u32 = 77;
    let (mut oracle, made_up, mut dice) = (Oracle::given(), MadeUp::given(), Dice::NEW);
    let mut hid = of_mapping(&IOKIT[0], &mut dice);
    for has in [true, false] {
        hid.motors = has;
        assert!(oracle.ask(&hid.line()).is_some());
        assert_eq!(oracle.say("i").split('\t').nth(9), Some(if has { "10000" } else { "00000" }));
        let service = if has { WITH_MOTORS } else { 0 };
        assert_eq!(has_motors(service), has);
        let mut ours = has.then(|| Motors::new(service).unwrap());
        let mut last = [0; 2];
        for _ in 0..300 {
            let strengths = [0; 2].map(|_: u16| dice.one(&[0, 1, 2, 3, 0x3fff, 0x8000, 0xffff, 777]));
            if std::mem::replace(&mut last, strengths) == strengths {
                continue;
            }
            oracle.ask(&format!("m {} {} 60000", strengths[0], strengths[1]));
            if let Some(ours) = &mut ours {
                ours.shake(strengths).unwrap();
                let wave = |did: String| did.split_once("sine").map(|(_, wave)| wave.to_owned());
                assert_eq!(wave(oracle.say("did")), wave(made_up.did()));
            }
        }
        drop(ours);
        assert!(!made_up.did().contains("sine"));
        assert_eq!(oracle.ask("gone"), None);
    }
}
