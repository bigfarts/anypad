//! How a device with no driver of its own is laid out: which of its numbered buttons, axes and hats is which of a
//! gamepad's.
//!
//! Each system's module has the ones known for it. One can come as a line of text too, which is how Steam gives a game
//! its players' own: the device's [`Guid`], a name, and what gives what (`a:b0,dpup:h0.1,leftx:a0,`).

use super::devices::lists;
use super::guid::Guid;
use crate::{Axis, Button};
use std::borrow::Cow;

/// A hat's directions, which add up.
pub(super) const UP: u8 = 1;
pub(super) const RIGHT: u8 = 2;
pub(super) const DOWN: u8 = 4;
pub(super) const LEFT: u8 = 8;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mapping {
    pub id: Guid,
    /// The CRC-16 of the device's name, where several devices share the id.
    pub crc: Option<u16>,
    pub binds: Cow<'static, [(Output, Input)]>,
}

/// What a gamepad has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Output {
    Press(Button),
    Move(Axis, Span),
}

/// What a device has, by number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Input {
    Button(u8),
    /// A hat, in one of its directions.
    Hat(u8, u8),
    Axis(u8, Span),
    /// An axis the wrong way around.
    Flipped(u8, Span),
}

/// The part of an axis's travel that counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Span {
    Whole,
    /// From the middle to its high end.
    Upper,
    /// From the middle to its low end.
    Lower,
}

impl Mapping {
    /// Read a line of text. What it says that isn't known is passed over.
    pub fn parse(line: &str) -> Option<Mapping> {
        let line = line.replace(' ', "");
        let mut fields = line.trim().split(',');
        let id = fields.next()?.get(..32).filter(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))?;
        let _name = fields.next()?;
        let id = Guid::parse(id);
        let info = id.info();
        const GAMECUBES: [Button; 4] = [Button::South, Button::West, Button::East, Button::North];
        // (A GameCube controller's is by its labels unless it is said.)
        let gamecubes = !line.contains(",hint:") && lists::GAMECUBE.contains(&(info.vendor, info.product));
        let (mut crc, mut binds, mut swapped) = ((info.crc != 0).then_some(info.crc), Vec::new(), gamecubes.then_some(GAMECUBES));
        for (what, value) in fields.filter_map(|field| field.split_once(':')) {
            match (what, value) {
                ("crc", crc16) => crc = crc.or(u16::from_str_radix(crc16, 16).ok()),
                // (With a `!` before them these say the mapping is by place already.)
                ("hint", "SDL_GAMECONTROLLER_USE_BUTTON_LABELS:=1") => swapped = Some([Button::East, Button::South, Button::North, Button::West]),
                ("hint", "SDL_GAMECONTROLLER_USE_GAMECUBE_LABELS:=1") => swapped = Some(GAMECUBES),
                _ => binds.extend(Output::parse(what).zip(Input::parse(value))),
            }
        }
        if let Some(swapped) = swapped {
            for (output, _) in &mut binds {
                if let Output::Press(button) = output
                    && let Some(face) = [Button::South, Button::East, Button::West, Button::North].iter().position(|b| b == button)
                {
                    *button = swapped[face];
                }
            }
        }
        Some(Mapping { id: id.with_crc(0), crc, binds: binds.into() })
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
            "lefttrigger" => return Some(Output::Move(Axis::TriggerLeft, Span::Upper)),
            "righttrigger" => return Some(Output::Move(Axis::TriggerRight, Span::Upper)),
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
        let mapping = Mapping::parse(&format!("{ID},A Pad: 2,a:b1,-leftx:h0.8,righty:-a3~,lefttrigger:a4,crc:1a2b,guide:,nothing:b2,platform:Linux,")).unwrap();
        assert_eq!((mapping.id, mapping.crc), (Guid::parse(ID), Some(0x1a2b)));
        let binds = [
            (Output::Press(Button::South), Input::Button(1)),
            (Output::Move(Axis::LeftX, Span::Lower), Input::Hat(0, LEFT)),
            (Output::Move(Axis::RightY, Span::Whole), Input::Flipped(3, Span::Lower)),
            (Output::Move(Axis::TriggerLeft, Span::Upper), Input::Axis(4, Span::Whole)),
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
        let mapping = |version, crc| Mapping { id: device.with_version(version), crc, binds: Vec::new().into() };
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
