//! This against SDL's own reading of the same devices: one for every mapping there is, and more of no known kind. They
//! are made up on both sides, as a program may not make a HID device for itself here.
//!
//! `tools/against-sdl/build-systems.sh` makes the SDL this asks.

use super::game_controller::{Element as GcElement, Layout, place};
use super::joystick::{Element, Elements, NACON_UNLIMITED, mapping};
use super::mappings::{GAME_CONTROLLER, IOKIT};
use crate::platform::desktop::devices::{Kind, kind};
use crate::platform::desktop::hid::Info;
use crate::platform::desktop::ids::*;
use crate::platform::desktop::numbered::Numbered;
use crate::platform::desktop::oracle::{Dice, Oracle, State, named, needs, same, state};
use crate::platform::desktop::reader::Reader;
use crate::platform::desktop::steam::Steam;
use std::collections::HashSet;
use std::process::Command;

fn oracle() -> Oracle {
    Oracle::new(&mut Command::new(std::env::var("ANYPAD_ORACLE").expect("ANYPAD_ORACLE is the program with SDL")))
}

/// What differs of one kind of devices.
struct Differ {
    what: &'static str,
    devices: usize,
    there: usize,
    states: usize,
    found: Vec<String>,
}

impl Differ {
    fn new(what: &'static str) -> Differ {
        Differ { what, devices: 0, there: 0, states: 0, found: Vec::new() }
    }

    fn same(&mut self, when: impl FnOnce() -> String, sdl: State, ours: State) -> bool {
        self.states += 1;
        let same = same(&sdl, &ours);
        if !same {
            self.found.push(format!("  {}\n    SDL  {sdl:?}\n    ours {ours:?}", when()));
        }
        same
    }

    fn done(self) {
        println!("{} {}, {} of them gamepads: {} states compared, {} differ", self.devices, self.what, self.there, self.states, self.found.len());
        self.found.iter().take(8).for_each(|how| println!("{how}"));
        assert!(self.found.is_empty() && self.there > 0, "this differs from SDL");
    }
}

/// A HID device: what it is, and each element's type, ends and value, and which it is a child of.
#[derive(Clone, Debug, Default)]
struct Hid {
    info: Info,
    first: u16,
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
        let Hid { info, first, elements } = self;
        let mut line = format!("hid\t{}\t{}\t{}\t{first}\t{}\t{}\t{}", info.id.0, info.id.1, info.version, u8::from(info.version == 0), info.maker, info.product);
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
fn of_mapping(mapping: &crate::platform::desktop::mapping::Mapping, dice: &mut Dice) -> Hid {
    let info = mapping.id.info();
    let [buttons, axes, hats] = needs(mapping);
    let mut elements: Vec<Made> = (1..=buttons.max(1) as u32).map(Made::button).collect();
    elements.extend((0..axes.max(2) as u32).map(|axis| if axis < 9 { Made::axis(1, 0x30 + axis, dice) } else { Made::axis(2, [0xba, 0xbb, 0xc4, 0xc5][axis as usize - 9], dice) }));
    elements.extend((0..hats).map(|_| Made::hat(dice)));
    let product = mapping.crc.map_or("A Pad".into(), named);
    Hid { info: Info { id: (info.vendor, info.product), version: info.version, product, ..Info::default() }, first: 5, elements }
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
    let (mut oracle, mut dice) = (oracle(), Dice::NEW);
    let (reader, ..) = Reader::new(Steam { gives_its_own: false, ..Steam::default() });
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
            let ours = mapping(&reader, &hid.info, (1, hid.first));
            let mut elements = Elements::of(hid.listed());
            let rests = Numbered::rests(hid.info.id, elements.axes.len());
            // (Those known to rest in the middle do. SDL doesn't say if they are elsewhere at first.)
            if !rests.is_empty() {
                hid.elements.iter_mut().filter(|made| made.is_axis()).for_each(|made| made.at = (made.low + made.high) / 2);
            }
            let mut ours = ours.map(|(mapping, _)| Numbered::new(&mapping, elements.counts(), &rests));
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

#[test]
#[ignore = "needs SDL: tools/against-sdl/build-systems.sh"]
fn game_controllers() {
    let (mut oracle, mut dice) = (oracle(), Dice::NEW);
    let (mut differ, steam, mut seen) = (Differ::new("of the framework's"), Steam::default(), HashSet::new());
    for number in 0..3000 {
        differ.devices += 1;
        // Mostly what the framework has for all of them, and sometimes anything.
        let often = dice.one(&[0, 0, 0, 1, 2]);
        let mut pick = |names: &[&'static str], of: usize| names.iter().copied().filter(|_| often == 0 || dice.below(of) != 0).collect::<Vec<_>>();
        let (axes, ends, pads) = (pick(&AXES, 3), pick(&ENDS, 3), pick(&PADS, 2));
        let mut buttons = pick(&BUTTONS[..14], 4);
        buttons.extend(BUTTONS[14..].iter().filter(|_| dice.below(4) == 0));
        let mut elements: Vec<(&str, GcElement)> = axes.into_iter().map(|name| (name, GcElement::Axis { analog: dice.below(20) != 0 })).collect();
        elements.extend(ends.into_iter().map(|name| (name, GcElement::Button { analog: name.contains("Thumbstick") || dice.below(20) == 0 })));
        elements.extend(buttons.into_iter().map(|name| (name, GcElement::Button { analog: name.contains("Trigger") != (dice.below(20) == 0) })));
        elements.extend(pads.into_iter().map(|name| (name, GcElement::Other)));
        // (The Backbone One is no pair of Joy-Cons.)
        let (category, name) = match (dice.one(&CATEGORIES), dice.one(&NAMES)) {
            (category, "Backbone One") if category.contains("Switch") => ("MFi", "Backbone One"),
            both => both,
        };
        let layout = Layout::of((!name.is_empty()).then_some(name), Some(category), &elements, &steam);
        // (SDL keeps the mapping it makes, and uses it for another that has the same id by chance.)
        if layout.as_ref().is_some_and(|layout| !seen.insert(layout.mapping.id.with_crc(0).0)) {
            continue;
        }
        let kinds = elements.iter().map(|(name, kind)| {
            let letter = match kind {
                GcElement::Axis { analog: true } => 'A',
                GcElement::Axis { .. } => 'a',
                GcElement::Button { analog: true } => 'B',
                GcElement::Button { .. } => 'b',
                GcElement::Other => 'o',
            };
            format!("\t{letter}{name}")
        });
        let mut sdl = oracle.ask(&format!("gc\t{category}\t{name}{}", kinds.collect::<String>()));
        let is_there = sdl.is_some();
        differ.there += usize::from(is_there);
        let mut ours = layout.as_ref().map(Layout::numbered);
        let mut values = vec![0.0_f32; elements.len()];
        let mut read = |values: &[f32]| {
            let (layout, numbered) = (layout.as_ref()?, ours.as_mut()?);
            let value = |name: &String| values[elements.iter().position(|(element, _)| element == name).unwrap()];
            layout.axes.iter().enumerate().for_each(|(number, name)| numbered.axis(number, place(value(name))));
            layout.buttons.iter().enumerate().for_each(|(number, name)| numbered.button(number, value(name) > 0.0));
            Some(state(&numbered.pad()))
        };
        let mut now = read(&values);
        for round in 0..40 {
            if !differ.same(|| format!("{number}, {round}: {category}, {name}: {elements:?} at {values:?}"), sdl, now) || !is_there {
                break;
            }
            let one = dice.below(elements.len());
            let any = dice.below(2001) as f32 / 1000.0 - 1.0;
            values[one] = match elements[one].1 {
                GcElement::Axis { .. } => dice.one(&[-1.0, 0.0, 1.0, any, any]),
                GcElement::Button { analog: true } => dice.one(&[0.0, 1.0, any.abs()]),
                _ => dice.below(2) as f32,
            };
            let said: String = values.iter().map(|value| format!("\t{value}")).collect();
            (sdl, now) = (oracle.ask(&format!("set{said}")), read(&values));
        }
        assert_eq!(oracle.ask("gone"), None);
    }
    differ.done();
    // (None of the others can be had since macOS 11. What an id says one has is of the framework before that.)
    assert_eq!(GAME_CONTROLLER.iter().filter(|mapping| mapping.id.driver() == b'm' && mapping.id.0[15] == 4).count(), 6);
}
