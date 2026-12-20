//! How a device with no driver of its own is laid out: which of its numbered buttons, axes and hats is which of a
//! gamepad's.
//!
//! Each system's module has the ones known for it. One can come as a line of text too, which is how a game and Steam give
//! those of their own ([`own`]): the device's [`Guid`], a name, and what gives what (`a:b0,dpup:h0.1,leftx:a0,`).

pub mod guid;
pub mod numbered;
pub mod own;

use crate::devices::{PadType, lists};
use crate::gamepad::Labels;
use crate::{Axis, Button};
use guid::Guid;
use std::borrow::Cow;

/// A hat's directions, which add up.
pub const UP: u8 = 1;
pub const RIGHT: u8 = 2;
pub const DOWN: u8 = 4;
pub const LEFT: u8 = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Mapping {
    /// The device's. (One without has its own.)
    pub name: Option<Cow<'static, str>>,
    pub id: Guid,
    /// The CRC-16 of the device's name, where several devices share the id.
    pub crc: Option<u16>,
    /// What type it is, if its id doesn't say that.
    pub pad_type: Option<PadType>,
    /// What is on its first four buttons, if its type doesn't say that.
    pub labels: Option<Labels>,
    pub binds: Cow<'static, [(Output, Input)]>,
}

/// What a gamepad has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Output {
    Press(Button),
    Move(Axis, Span),
}

/// What a device has, by number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Button(u8),
    /// A hat, in one of its directions.
    Hat(u8, u8),
    Axis(u8, Span),
    /// An axis the wrong way around.
    Flipped(u8, Span),
}

/// The part of an axis's travel that counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Span {
    Whole,
    /// From the middle to its high end.
    Upper,
    /// From the middle to its low end.
    Lower,
}

impl Mapping {
    /// A known device's.
    pub const fn of(name: &'static str, id: u128, binds: &'static [(Output, Input)]) -> Mapping {
        Mapping { name: Some(Cow::Borrowed(name)), id: Guid::hex(id), crc: None, pad_type: None, labels: None, binds: Cow::Borrowed(binds) }
    }

    /// One for devices that each have a name of their own. (Not every system has one.)
    #[allow(dead_code)]
    pub const fn nameless(id: u128, binds: &'static [(Output, Input)]) -> Mapping {
        Mapping { name: None, id: Guid::hex(id), crc: None, pad_type: None, labels: None, binds: Cow::Borrowed(binds) }
    }

    /// One made for a device. (Windows has none without a mapping.)
    #[allow(dead_code)]
    pub fn made(id: Guid, binds: Vec<(Output, Input)>) -> Mapping {
        Mapping { name: None, id, crc: None, pad_type: None, labels: None, binds: Cow::Owned(binds) }
    }

    /// Only for those of its devices whose name has this CRC.
    pub const fn named(mut self, crc: u16) -> Mapping {
        self.crc = Some(crc);
        self
    }

    pub const fn labeled(mut self, labels: Labels) -> Mapping {
        self.labels = Some(labels);
        self
    }

    #[cfg(test)]
    pub fn parse(line: &str) -> Option<Mapping> {
        Mapping::read(line, |_| {})
    }

    /// Read a line of text. What it says that isn't known is passed over, and `unknown` is told of it.
    pub fn read(line: &str, mut unknown: impl FnMut(&str)) -> Option<Mapping> {
        let (id, rest) = line.trim().split_once(',')?;
        let (name, rest) = rest.split_once(',')?;
        let id = Guid::parse(id.get(..32).filter(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))?);
        let line = rest.replace(' ', "");
        let info = id.info();
        const GAMECUBES: [Button; 4] = [Button::South, Button::West, Button::East, Button::North];
        // (A GameCube controller's is by its labels unless it is said.)
        let says = |labels| line.contains(labels);
        let gamecubes = !says("USE_GAMECUBE_LABELS") && lists::GAMECUBE.contains(&(info.vendor, info.product));
        let (mut crc, mut binds, mut swapped) = ((info.crc != 0).then_some(info.crc), Vec::new(), Vec::new());
        let (mut pad_type, mut face) = (None, None);
        let hinted = match () {
            _ if gamecubes || says("USE_GAMECUBE_LABELS") => Some(Labels::GameCube),
            _ if says("USE_BUTTON_LABELS") => Some(Labels::Nintendo),
            _ => None,
        };
        for field in line.split(',').filter(|field| !field.is_empty()) {
            let Some((what, value)) = field.split_once(':') else {
                unknown(field);
                continue;
            };
            match (what, value) {
                // (Some tools have what there isn't all the same.)
                (_, "") => {}
                ("crc", crc16) => crc = crc.or(u16::from_str_radix(crc16, 16).ok()),
                ("type", name) if PadType::parse(name).is_some() => pad_type = PadType::parse(name),
                ("face", "abxy") => face = Some(Labels::Xbox),
                ("face", "axby") => face = Some(Labels::GameCube),
                ("face", "bayx") => face = Some(Labels::Nintendo),
                ("face", "sony") => face = Some(Labels::PlayStation),
                // (With a `!` before them these say the mapping is by place already.)
                ("hint", "SDL_GAMECONTROLLER_USE_BUTTON_LABELS:=1") => swapped.push([Button::East, Button::South, Button::North, Button::West]),
                ("hint", "SDL_GAMECONTROLLER_USE_GAMECUBE_LABELS:=1") => swapped.push(GAMECUBES),
                // (What it is for is looked at by itself: `own`.)
                ("platform" | "hint" | "sdk>=" | "sdk<=", _) => {}
                _ => match Output::parse(what).zip(Input::parse(value)) {
                    Some(bind) => binds.push(bind),
                    None => unknown(field),
                },
            }
        }
        swapped.extend(gamecubes.then_some(GAMECUBES));
        for swapped in swapped {
            for (output, _) in &mut binds {
                if let Output::Press(button) = output
                    && let Some(face) = [Button::South, Button::East, Button::West, Button::North].iter().position(|b| b == button)
                {
                    *button = swapped[face];
                }
            }
        }
        let name = (name != "*").then(|| name.to_string().into());
        Some(Mapping { name, id: id.with_crc(0), crc, pad_type, labels: face.or(hinted), binds: binds.into() })
    }

    /// Whether another is for the same devices.
    pub fn is_for_the_same(&self, other: &Mapping) -> bool {
        (self.id, self.crc) == (other.id, other.crc)
    }

    /// The mapping for a device, whose id has its name's CRC in it. One for its own version goes before one for
    /// another, and one for its name before one for any.
    pub fn find<'a>(mappings: impl Iterator<Item = &'a Mapping> + Clone, device: Guid) -> Option<&'a Mapping> {
        let info = device.info();
        // (The GameController framework's ids have the buttons a pad has where others have a version.)
        let versions = info.vendor != 0 && info.product != 0 && device.driver() != b'm';
        let device = device.with_crc(0);
        [true, false].into_iter().filter(|same_version| *same_version || versions).find_map(|same_version| {
            let alike = |m: &&Mapping| if same_version { m.id == device } else { m.id.with_version(0) == device.with_version(0) };
            let mut alike = mappings.clone().filter(alike);
            let any_name = alike.clone().find(|m| m.crc.is_none());
            alike.find(|m| m.crc == Some(info.crc)).or(any_name)
        })
    }
}

impl Output {
    fn parse(text: &str) -> Option<Output> {
        let (span, name) = Span::parse(text);
        let name = name.to_ascii_lowercase();
        let axis = |axis| Some(Output::Move(axis, span));
        Some(Output::Press(match name.as_str() {
            "leftx" => return axis(Axis::LeftX),
            "lefty" => return axis(Axis::LeftY),
            "rightx" => return axis(Axis::RightX),
            "righty" => return axis(Axis::RightY),
            "lefttrigger" => return Some(Output::Move(Axis::LeftTrigger, Span::Upper)),
            "righttrigger" => return Some(Output::Move(Axis::RightTrigger, Span::Upper)),
            "a" => Button::South,
            "b" => Button::East,
            "x" => Button::West,
            "y" => Button::North,
            "back" => Button::Back,
            "guide" => Button::Guide,
            "start" => Button::Start,
            "leftstick" => Button::LeftStick,
            "rightstick" => Button::RightStick,
            "leftshoulder" => Button::LeftShoulder,
            "rightshoulder" => Button::RightShoulder,
            "dpup" => Button::DPadUp,
            "dpdown" => Button::DPadDown,
            "dpleft" => Button::DPadLeft,
            "dpright" => Button::DPadRight,
            "misc1" => Button::Misc1,
            "misc2" => Button::Misc2,
            "misc3" => Button::Misc3,
            "misc4" => Button::Misc4,
            "misc5" => Button::Misc5,
            "misc6" => Button::Misc6,
            "paddle1" => Button::RightPaddle1,
            "paddle2" => Button::LeftPaddle1,
            "paddle3" => Button::RightPaddle2,
            "paddle4" => Button::LeftPaddle2,
            "touchpad" => Button::Touchpad,
            _ => return None,
        }))
    }
}

impl Input {
    fn parse(text: &str) -> Option<Input> {
        let (span, text) = Span::parse(text);
        let (kind, number) = text.split_at_checked(1)?;
        match kind {
            "b" => Some(Input::Button(number.parse().ok()?)),
            "h" => {
                let (hat, direction) = number.split_once('.')?;
                Some(Input::Hat(hat.parse().ok()?, direction.parse().ok()?))
            }
            "a" => Some(match number.strip_suffix('~') {
                Some(number) => Input::Flipped(number.parse().ok()?, span),
                None => Input::Axis(number.parse().ok()?, span),
            }),
            _ => None,
        }
    }
}

impl Span {
    /// The part a `+` or a `-` before a name says, and the name.
    fn parse(text: &str) -> (Span, &str) {
        match (text.strip_prefix('+'), text.strip_prefix('-')) {
            (Some(name), _) => (Span::Upper, name),
            (_, Some(name)) => (Span::Lower, name),
            _ => (Span::Whole, text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "030000004c050000e60c000011010000";

    #[test]
    fn a_line_is_read() {
        let mapping = Mapping::parse(&format!("{ID},A Pad: 2,type:ps5,a:b1,-leftx:h0.8,righty:-a3~,lefttrigger:a4,crc:1a2b,guide:,nothing:b2,platform:Linux,")).unwrap();
        assert_eq!((mapping.name.as_deref(), mapping.id, mapping.crc), (Some("A Pad: 2"), Guid::parse(ID), Some(0x1a2b)));
        assert_eq!((mapping.pad_type, mapping.labels), (Some(PadType::Ps5), None));
        let binds = [
            (Output::Press(Button::South), Input::Button(1)),
            (Output::Move(Axis::LeftX, Span::Lower), Input::Hat(0, LEFT)),
            (Output::Move(Axis::RightY, Span::Whole), Input::Flipped(3, Span::Lower)),
            (Output::Move(Axis::LeftTrigger, Span::Upper), Input::Axis(4, Span::Whole)),
        ];
        assert_eq!(*mapping.binds, binds);
        assert_eq!(Mapping::parse("xinput,A Pad,a:b0,"), None);
    }

    #[test]
    fn a_mapping_by_label_is_turned_to_places() {
        let south = |hint: &str| Mapping::parse(&format!("{ID},A Pad,a:b0,hint:{hint}:=1,")).unwrap().binds[0].0;
        assert_eq!(south("SDL_GAMECONTROLLER_USE_BUTTON_LABELS"), Output::Press(Button::East));
        assert_eq!(south("!SDL_GAMECONTROLLER_USE_BUTTON_LABELS"), Output::Press(Button::South));
        let gamecubes = |hint: &str| Mapping::parse(&format!("03000000790000004318000010010000,A Pad,b:b2,{hint}")).unwrap().binds[0].0;
        assert_eq!(gamecubes(""), Output::Press(Button::West));
        assert_eq!(gamecubes("hint:!SDL_GAMECONTROLLER_USE_GAMECUBE_LABELS:=1,"), Output::Press(Button::East));
        let labels = |rest: &str| Mapping::parse(&format!("{ID},*,a:b0,{rest}")).map(|mapping| (mapping.name, mapping.labels)).unwrap();
        assert_eq!(labels(""), (None, None));
        assert_eq!(labels("hint:!SDL_GAMECONTROLLER_USE_BUTTON_LABELS:=1,"), (None, Some(Labels::Nintendo)));
        assert_eq!(labels("hint:SDL_GAMECONTROLLER_USE_BUTTON_LABELS:=1,face:sony,"), (None, Some(Labels::PlayStation)));
    }

    /// The name's CRC may be in the id.
    #[test]
    fn an_id_may_have_a_name() {
        let mapping = Mapping::parse("050067007e0500000620000001800000,A Pad,crc:0067,a:b9,").unwrap();
        assert_eq!((mapping.id, mapping.crc), (Guid::parse("050000007e0500000620000001800000"), Some(0x67)));
    }

    /// Its own version and name, then its version, then its name, then neither; and nothing for another device.
    #[test]
    fn the_nearest_mapping_is_found() {
        let device = Guid::parse(ID);
        let mapping = |version, crc| Mapping { crc, ..Mapping::made(device.with_version(version), Vec::new()) };
        let version = device.info().version;
        let nearest = [mapping(version, Some(7)), mapping(version, None), mapping(9, Some(7)), mapping(9, None)];
        for from in 0..nearest.len() {
            let found = Mapping::find(nearest[from..].iter().rev(), device.with_crc(7));
            assert_eq!(found, Some(&nearest[from]));
        }
        assert_eq!(Mapping::find([mapping(version, Some(8))].iter(), device.with_crc(7)), None);
        assert_eq!(Mapping::find(nearest.iter(), Guid::parse("030000004c050000c40500000001000000")), None);
    }
}
