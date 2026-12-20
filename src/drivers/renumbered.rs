//! What a mapping of a player's own makes of a controller that a driver here reads.
//!
//! A driver has every button in its place, so it needs none. But such a controller may be given one all the same, to
//! have its buttons elsewhere, and that goes by the numbers SDL has for what the driver reads: they are given back to it
//! here.

use super::hid;
use crate::devices::ids::*;
use crate::devices::{self, Kind, PadType, UsbId, lists};
use crate::gamepad::Info;
use crate::mapping::numbered::{HIGH, LOW, Numbered};
use crate::mapping::{DOWN, Input, LEFT, Mapping, Output, RIGHT, Span, UP};
use crate::pads::{AXES, Pad};
use crate::{Axis, Button};
use Button::*;

pub struct Renumbered {
    mapping: Mapping,
    /// What has which number.
    numbers: Vec<(Output, Input)>,
    numbered: Numbered,
}

/// How many buttons one may have.
const MOST: usize = 32;

impl Renumbered {
    /// For one that its driver says is this.
    pub fn new(info: &Info, mapping: &Mapping) -> Renumbered {
        let mut mapping = mapping.clone();
        bring_up_to_date(&mut mapping);
        let numbered = Numbered::new(&mapping, [AXES.len(), MOST, 1], &[0, 0, 0, 0, LOW, LOW]).sure();
        Renumbered { numbers: numbers(info), numbered, mapping }
    }

    /// Its driver knows more of it now.
    pub fn is(&mut self, info: &Info) {
        self.numbers = numbers(info);
    }

    /// What a game is told that the controller is, by what its driver says.
    pub fn info(&self, info: Info) -> Info {
        let Info { name, pad_type, buttons, axes, labels, .. } = Info::mapped(&info.name, info.guid, &self.mapping);
        // (Steam knows best what is behind one of its own.)
        let name = if info.steam_handle.is_some() { info.name } else { name };
        let pad_type = if info.is_steams || self.mapping.pad_type.is_none() { info.pad_type } else { pad_type };
        Info { name, pad_type, buttons, axes, labels, ..info }
    }

    /// What it holds, by what its driver says.
    pub fn pad(&mut self, pad: &Pad) -> Pad {
        let mut hat = 0;
        for (output, input) in &self.numbers {
            let (held, at) = match *output {
                Output::Press(button) => (pad.held(button), if pad.held(button) { HIGH } else { LOW }),
                Output::Move(axis @ (Axis::TriggerLeft | Axis::TriggerRight), _) => {
                    (pad.axis(axis) > 0.5, LOW + (pad.axis(axis) * (HIGH - LOW) as f32).round() as i32)
                }
                Output::Move(axis, _) => (false, (pad.axis(axis) * HIGH as f32).round() as i32),
            };
            match *input {
                Input::Button(number) => self.numbered.button(number.into(), held),
                Input::Hat(_, direction) => hat |= if held { direction } else { 0 },
                Input::Axis(number, _) => self.numbered.axis(number.into(), at),
                Input::Flipped(number, _) => self.numbered.axis(number.into(), -at),
            }
        }
        self.numbered.hat(0, hat);
        self.numbered.pad().besides(pad)
    }
}

/// Most have their first buttons in this order.
const FIRST: [Button; 11] = [South, East, West, North, Back, Guide, Start, LeftStick, RightStick, LeftShoulder, RightShoulder];
const HAT: [(Button, u8); 4] = [(DPadUp, UP), (DPadDown, DOWN), (DPadLeft, LEFT), (DPadRight, RIGHT)];

const fn axis(axis: Axis) -> Output {
    Output::Move(axis, Span::Whole)
}

/// Which of a gamepad's buttons and axes has which number on a controller, as SDL's drivers have them.
pub(super) fn numbers(info: &Info) -> Vec<(Output, Input)> {
    let device = info.guid.info();
    let id = (device.vendor, device.product);
    // (What a Switch's or one of SInput's says it is, which has a place of its own in its id.)
    let says = info.guid.0[15];
    let buttons = |from: u8, buttons: &[Button]| buttons.iter().zip(from..).map(|(button, number)| (Output::Press(*button), Input::Button(number))).collect::<Vec<_>>();
    let axes = |axes: &[Axis]| axes.iter().zip(0..).map(|(which, number)| (axis(*which), Input::Axis(number, Span::Whole))).collect::<Vec<_>>();
    let hat = HAT.map(|(button, direction)| (Output::Press(button), Input::Hat(0, direction)));
    match id {
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER)
        | (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER1 | PRODUCT_EVORETRO_GAMECUBE_ADAPTER2 | PRODUCT_EVORETRO_GAMECUBE_ADAPTER3) => {
            let mut all = [buttons(0, &[South, West, East, North, DPadLeft, DPadRight, DPadDown, DPadUp, Start, RightShoulder, Misc4, Misc3]), axes(&AXES)].concat();
            // (Its sticks' up is their high end.)
            for (output, input) in &mut all {
                if let (Output::Move(Axis::LeftY | Axis::RightY, _), Input::Axis(number, span)) = (output, *input) {
                    *input = Input::Flipped(number, span);
                }
            }
            all
        }
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_GAMECUBE_CONTROLLER) => {
            let all = [West, South, North, East, Guide, Start, LeftShoulder, RightShoulder, Misc1, Misc2, Misc3, Misc4];
            [buttons(0, &all), hat.into(), axes(&AXES)].concat()
        }
        (VENDOR_RASPBERRYPI | VENDOR_ANDGAMER, _) => {
            let (has, moves) = hid::sinputs_numbers(device.version);
            [has.into_iter().zip(0..).filter_map(|(output, number)| Some((output?, Input::Button(number)))).collect(), hat.into(), axes(&moves)].concat()
        }
        // (An N64's has a trigger that is a button, and a button that is an axis.)
        (VENDOR_NINTENDO, _) if says == 12 => {
            let odd = [
                (axis(Axis::TriggerRight), Input::Button(7)),
                (axis(Axis::TriggerLeft), Input::Axis(4, Span::Whole)),
                (Output::Press(West), Input::Axis(5, Span::Whole)),
            ];
            let first = buttons(0, &[South, East, North, Back, Misc2, Guide, Start]);
            [first, buttons(9, &[LeftShoulder, RightShoulder, Misc1]), hat.into(), axes(&AXES[..4]), odd.into()].concat()
        }
        _ => {
            let (face, from, more) = others(info, id, says);
            [buttons(0, &face), buttons(4, &FIRST[4..]), buttons(from, more), hat.into(), axes(&AXES)].concat()
        }
    }
}

/// The first four buttons of one that has all of the usual ones, and which it has beside those, with the first one's
/// number.
fn others(info: &Info, id: UsbId, says: u8) -> ([Button; 4], u8, &'static [Button]) {
    const USUAL: [Button; 4] = [South, East, West, North];
    const PAIRS: &[Button] = &[RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2];
    const SWAPPED: &[Button] = &[LeftPaddle1, RightPaddle1, LeftPaddle2, RightPaddle2];
    const JOY_CONS: &[Button] = &[Misc1, RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2];
    const SWITCH_2: &[Button] = &[Misc1, Misc2, RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2];
    const FLYDIGIS: &[Button] = &[RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2, Misc2, Misc3, Misc4, Misc5, Misc6];
    const VALVES: &[Button] = &[Misc1, RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2, Misc2, Touchpad, Misc4, Misc3, Misc6, Misc5];
    const ELITES: &[Button] = &[RightPaddle1, RightPaddle2, LeftPaddle1, LeftPaddle2, Misc1];
    const EDGES: &[Button] = &[Touchpad, Misc1, LeftPaddle2, RightPaddle2, LeftPaddle1, RightPaddle1];
    match id {
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_LEFT) => ([North, South, East, West], 11, SWITCH_2),
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_RIGHT) => ([West, South, North, East], 11, SWITCH_2),
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_PRO | PRODUCT_NINTENDO_SWITCH2_JOYCON_PAIR) => (USUAL, 11, SWITCH_2),
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_PAIR) => (USUAL, 11, JOY_CONS),
        // (The number that a Switch's says it has: a Joy-Con's are 1 and 2, and older consoles' from 7 on.)
        (VENDOR_NINTENDO, _) if matches!(says, 1 | 2 | 7..=13) => (USUAL, 11, JOY_CONS),
        (VENDOR_8BITDO, PRODUCT_8BITDO_PRO_2 | PRODUCT_8BITDO_PRO_2_BT) => ([East, South, North, West], 13, SWAPPED),
        (VENDOR_8BITDO, PRODUCT_8BITDO_PRO_3) => ([East, South, North, West], 11, SWAPPED),
        (VENDOR_8BITDO, PRODUCT_8BITDO_SF30_PRO | PRODUCT_8BITDO_SF30_PRO_BT | PRODUCT_8BITDO_SN30_PRO | PRODUCT_8BITDO_SN30_PRO_BT) => ([East, South, North, West], 11, &[]),
        (VENDOR_8BITDO, PRODUCT_8BITDO_ULTIMATE2_WIRELESS) => (USUAL, 11, SWAPPED),
        (VENDOR_AMAZON, PRODUCT_AMAZON_LUNA_CONTROLLER) | (BLUETOOTH_VENDOR_AMAZON, BLUETOOTH_PRODUCT_LUNA_CONTROLLER) => (USUAL, 11, &[Misc1]),
        (VENDOR_GOOGLE, PRODUCT_GOOGLE_STADIA_CONTROLLER) => (USUAL, 11, &[Misc1, Misc2]),
        (VENDOR_NVIDIA, PRODUCT_NVIDIA_SHIELD_CONTROLLER_V103 | PRODUCT_NVIDIA_SHIELD_CONTROLLER_V104) => (USUAL, 11, &[Misc1, Touchpad, Misc2, Misc3]),
        (VENDOR_HORI, PRODUCT_HORI_STEAM_CONTROLLER | PRODUCT_HORI_STEAM_CONTROLLER_BT) => {
            (USUAL, 11, &[Misc1, LeftPaddle1, RightPaddle1, LeftPaddle2, RightPaddle2, Misc3, Misc4])
        }
        (VENDOR_FLYDIGI_V1 | VENDOR_FLYDIGI_V2, _) => (USUAL, 11, FLYDIGIS),
        _ if lists::GAMECUBE.contains(&id) => ([South, West, East, North], 11, &[Misc1]),
        _ => match devices::kind(id) {
            Kind::SteamController => (USUAL, 11, PAIRS),
            Kind::SteamDeck | Kind::SteamTriton => (USUAL, 11, VALVES),
            Kind::SwitchPro | Kind::SwitchInputOnly => (USUAL, 11, &[Misc1]),
            // (Its driver knows more than its id says.)
            _ => match info.pad_type {
                PadType::Ps4 => (USUAL, 11, &[Touchpad]),
                PadType::Ps5 => (USUAL, 11, EDGES),
                PadType::XboxOne if info.buttons.contains(&RightPaddle1) => (USUAL, 11, ELITES),
                PadType::XboxOne => (USUAL, 11, &[Misc1]),
                _ if id == (0, 0) => (USUAL, 11, &[Misc1]),
                _ => (USUAL, 11, &[]),
            },
        },
    }
}

/// SDL's buttons from the d-pad's up on, by its numbers for them.
const LATER: [Button; 15] = [
    DPadUp, DPadDown, DPadLeft, DPadRight, Misc1, RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2, Touchpad, Misc2, Misc3, Misc4, Misc5, Misc6,
];

/// A mapping may be from when the d-pad was four buttons to SDL's drivers, whose numbers came before the others'. It is
/// if the first button it has from those on is one by its own number.
fn bring_up_to_date(mapping: &mut Mapping) {
    let later = |output: &Output| match output {
        Output::Press(button) => LATER.iter().position(|later| later == button),
        Output::Move(..) => None,
    };
    let first = mapping.binds.iter().find_map(|(output, input)| Some((later(output)?, input)));
    if !matches!(first, Some((at, Input::Button(number))) if usize::from(*number) == at + 11) {
        return;
    }
    for (output, input) in mapping.binds.to_mut() {
        if let (Some(at), Input::Button(number)) = (later(output), &input) {
            *input = HAT.get(at).map_or(Input::Button(number.wrapping_sub(4)), |(_, direction)| Input::Hat(0, *direction));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::guid::Guid;

    fn of(guid: Guid) -> Info {
        let id = guid.info();
        Info { guid, pad_type: devices::pad_type((id.vendor, id.product), None, true), ..Info::default() }
    }

    fn renumbered(device: &str, binds: &str) -> Renumbered {
        Renumbered::new(&of(Guid::parse(device)), &Mapping::parse(&format!("{device},Mine,{binds}")).unwrap())
    }

    fn holding(buttons: &[Button]) -> Pad {
        let mut pad = Pad::default();
        buttons.iter().for_each(|button| pad.set(*button, true));
        pad
    }

    #[test]
    fn a_controllers_buttons_are_moved() {
        let mut mine = renumbered("030000004c050000e60c000011016800", "a:b1,b:b0,dpup:h0.4,misc1:b11,lefttrigger:b9,leftx:a4,rightx:a0~,");
        let moved = mine.pad(&holding(&[East, DPadDown, Touchpad, LeftShoulder]));
        assert!([South, DPadUp, Misc1].into_iter().all(|button| moved.held(button)) && !moved.held(East) && !moved.held(DPadDown));
        // (A trigger that isn't pressed is at an axis's low end.)
        assert_eq!([Axis::TriggerLeft, Axis::LeftX].map(|axis| moved.axis(axis)), [1.0, -1.0]);
        let mut pad = Pad::default();
        pad.set_axis(Axis::LeftX, 0.5);
        pad.set_axis(Axis::TriggerLeft, 1.0);
        let moved = mine.pad(&pad);
        assert!((moved.axis(Axis::RightX) + 0.5).abs() < 0.001 && moved.axis(Axis::LeftX) == 1.0);
        let info = mine.info(Info { name: "A Pad".into(), pad_type: PadType::Ps5, rumble: true, ..Info::default() });
        assert_eq!((&*info.name, info.pad_type, info.rumble), ("Mine", PadType::Ps5, true));
        assert_eq!(info.buttons, [South, East, DPadUp, Misc1]);
    }

    /// What a pad says of its battery and its touchpads is as it was.
    #[test]
    fn the_rest_stays() {
        use crate::gamepad::{Battery, Finger, Power};
        let mut pad = holding(&[South]);
        pad.set_battery(Battery { power: Power::Battery, percent: Some(30) });
        pad.touch(0, 1, Some(Finger { x: 0.5, y: 0.25, pressure: 1.0 }));
        let moved = renumbered("030000004c050000e60c000011016800", "b:b0,").pad(&pad);
        assert!(moved.held(East) && !moved.held(South));
        assert_eq!((moved.battery(), moved.finger(0, 1)), (pad.battery(), pad.finger(0, 1)));
    }

    #[test]
    fn an_older_mapping_has_the_d_pads_buttons() {
        let binds = |binds: &str| renumbered("030000004c050000e60c000011016800", binds).mapping.binds.into_owned();
        assert_eq!(binds("a:b0,dpup:b11,dpleft:b13,touchpad:b15,misc1:b16,"), binds("a:b0,dpup:h0.1,dpleft:h0.8,touchpad:b11,misc1:b12,"));
        assert_eq!(binds("misc1:b11,dpup:b11,")[1].1, Input::Button(11));
    }

    /// No controller has two things by one number, nor one thing twice.
    #[test]
    fn each_thing_has_a_number_of_its_own() {
        let id = |(vendor, product): UsbId, kind| Guid::new(3, (vendor, product, 0x100), None, None, b'h', kind);
        let mut all: Vec<_> = (0..14).map(|kind| id((VENDOR_NINTENDO, 0x2009), kind)).collect();
        all.extend([
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER),
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_GAMECUBE_CONTROLLER),
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_LEFT),
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_RIGHT),
            (VENDOR_VALVE, 0x1205),
            (VENDOR_SONY, PRODUCT_SONY_DS5_EDGE),
            (VENDOR_8BITDO, PRODUCT_8BITDO_PRO_2),
            (VENDOR_HORI, PRODUCT_HORI_STEAM_CONTROLLER),
        ].map(|of| id(of, 0)));
        for device in all {
            let numbers = numbers(&of(device));
            for (at, (output, input)) in numbers.iter().enumerate() {
                assert!(!numbers[..at].iter().any(|(other, number)| other == output || number == input), "{device:x?}: {output:?}, {input:?}");
            }
        }
    }
}
