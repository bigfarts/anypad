//! How Android's gamepads are read, apart from Java so that it is tested anywhere. (Ported from SDL's
//! `SDLControllerManager` and its joystick driver for Android: LICENSE-SDL.txt.)
//!
//! A gamepad's keys have codes, which are the same for all that follow Android's layout. Its axes are in an order of
//! their own, by which a mapping numbers them.

use super::mappings::{ANDROID, ANDROID_TO_28};
use crate::devices::ids::*;
use crate::devices::{self, System, UsbId};
use crate::gamepad::{Info, Light, Sensor, SensorInfo};
use crate::mapping::guid::{Guid, bus};
use crate::mapping::numbered::Numbered;
use crate::mapping::own::Own;
use crate::mapping::{Input, Mapping, Output, Span};
use crate::pads::Pad;
use crate::{Axis, Button};
use std::borrow::Cow;

/// The keys a gamepad may have (`KeyEvent.KEYCODE_*`), and each one's number as a button.
pub const KEYS: [(i32, u8); 38] = [
    (96, 0),   // BUTTON_A
    (97, 1),   // BUTTON_B
    (99, 2),   // BUTTON_X
    (100, 3),  // BUTTON_Y
    (4, 4),    // BACK
    (82, 6),   // MENU
    (110, 5),  // BUTTON_MODE
    (108, 6),  // BUTTON_START
    (106, 7),  // BUTTON_THUMBL
    (107, 8),  // BUTTON_THUMBR
    (102, 9),  // BUTTON_L1
    (103, 10), // BUTTON_R1
    (19, 11),  // DPAD_UP
    (20, 12),  // DPAD_DOWN
    (21, 13),  // DPAD_LEFT
    (22, 14),  // DPAD_RIGHT
    (109, 4),  // BUTTON_SELECT
    (23, 0),   // DPAD_CENTER
    (104, 15), // BUTTON_L2
    (105, 16), // BUTTON_R2
    (98, 17),  // BUTTON_C
    (101, 18), // BUTTON_Z
    (188, 20), // BUTTON_1, and on to BUTTON_16
    (189, 21),
    (190, 22),
    (191, 23),
    (192, 24),
    (193, 25),
    (194, 26),
    (195, 27),
    (196, 28),
    (197, 29),
    (198, 30),
    (199, 31),
    (200, 32),
    (201, 33),
    (202, 34),
    (203, 35),
];

/// How many buttons there may be.
const BUTTONS: usize = 36;

/// The d-pad's buttons: up, down, left and right.
const DPAD: [u8; 4] = [11, 12, 13, 14];

/// Axes (`MotionEvent.AXIS_*`).
mod axis {
    pub const Z: i32 = 11;
    pub const RZ: i32 = 14;
    pub const HAT_X: i32 = 15;
    pub const HAT_Y: i32 = 16;
    pub const GAS: i32 = 22;
    pub const BRAKE: i32 = 23;
}

/// The number of a key as a button, if it is one of a gamepad's.
pub fn number(code: i32, scan: i32) -> Option<u8> {
    const MEDIA_RECORD: i32 = 130;
    let known = KEYS.iter().find(|(key, _)| *key == code).map(|(_, number)| *number);
    known.or((code == MEDIA_RECORD).then_some(15)).or(match scan {
        // (The left Joy-Con's d-pad has no codes of Android's, but Linux's.)
        0x220..=0x223 => Some(DPAD[scan as usize - 0x220]),
        _ => None,
    })
}

/// What Android says of an input device.
#[derive(Clone, Debug, Default)]
pub struct Device {
    pub name: String,
    /// What it is known by, which is some digits.
    pub descriptor: String,
    pub id: UsbId,
    /// `InputDevice.SOURCE_*`.
    pub sources: i32,
    /// Whether it has letters to type with.
    pub is_keyboard: bool,
    /// Which of the [`KEYS`] it has.
    pub has: Vec<bool>,
    pub ranges: Vec<Range>,
    pub motors: usize,
    /// Whether it has a light of any color.
    pub light: bool,
    pub sensors: Vec<Sensor>,
}

/// One of a device's axes, and from where to where it goes.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub axis: i32,
    pub source: i32,
    pub least: f32,
    pub length: f32,
}

/// A sensor by its type (`Sensor.TYPE_*`), if it is one of a gamepad's.
pub fn sensor(of: i32) -> Option<Sensor> {
    match of {
        1 => Some(Sensor::Accelerometer),
        4 => Some(Sensor::Gyroscope),
        _ => None,
    }
}

/// A gamepad as it is read.
pub struct Reading {
    numbered: Numbered,
    axes: Vec<Range>,
    /// The first hat's two axes.
    hat: Option<[i32; 2]>,
    /// Which of the d-pad's buttons the hat has down.
    dpad: [bool; 4],
    motors: usize,
}

impl Reading {
    /// How a device is read, and what it is, if it is a gamepad. `version` is Android's.
    pub fn of(device: &Device, version: i32, own: &Own) -> Option<(Reading, Info)> {
        const DPAD_SOURCE: i32 = 0x201;
        const GAMEPAD: i32 = 0x401;
        const JOYSTICK_CLASS: i32 = 0x10;
        let is = |source: i32| device.sources & source == source;
        // A keyboard's arrows are a d-pad to Android. They stay a keyboard's here, unlike in SDL.
        let may_be = is(JOYSTICK_CLASS) || is(GAMEPAD) || (is(DPAD_SOURCE) && !device.is_keyboard);
        let (vendor, product) = device.id;
        if !may_be || devices::ignored(System::Android, device.id, &device.name) || device.id == (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD) {
            return None;
        }

        let (mut axes, mut hats): (Vec<Range>, Vec<i32>) = Default::default();
        let mut ranges = device.ranges.clone();
        ranges.sort_by_key(|range| place(range.axis));
        for range in ranges.into_iter().filter(|range| range.source & JOYSTICK_CLASS != 0) {
            match range.axis {
                axis::HAT_X | axis::HAT_Y if !hats.contains(&range.axis) => hats.push(range.axis),
                axis::HAT_X | axis::HAT_Y => {}
                axis if axes.iter().all(|other| other.axis != axis) => axes.push(range),
                _ => {}
            }
        }
        let hat = <[i32; 2]>::try_from(hats).ok();

        let mut buttons = KEYS.iter().zip(&device.has).filter(|(_, has)| **has).fold(0u64, |all, ((_, number), _)| all | 1 << number);
        if hat.is_some() || device.id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT) {
            buttons |= DPAD.iter().fold(0, |all, number| all | 1 << number);
        }
        // (There is no room to say which of the last four it has, so it has all there are.)
        let count = if buttons >> 32 != 0 { BUTTONS } else { (u64::BITS - buttons.leading_zeros()) as usize };
        let buttons = if buttons >> 32 != 0 { u16::MAX } else { buttons as u16 };

        let name = devices::full_name(device.id, "", &device.name);
        let descriptor = if device.descriptor.is_empty() { &device.name } else { &device.descriptor };
        let mut guid = Guid::new(bus::BLUETOOTH, (vendor, product, 0), None, Some(descriptor), 0, 0).with_version(buttons);
        guid.0[14..].copy_from_slice(&marks(&axes).to_le_bytes());

        let older = if version <= 28 { ANDROID_TO_28 } else { &[] };
        let automatic = || automatic(device.id, buttons, marks(&axes), version).map(|binds| Mapping { name: joy_con(device.id), ..Mapping::made(guid, binds) });
        let mapping = own.find(older.iter().chain(ANDROID), guid).cloned().or_else(automatic).or_else(|| own.any().cloned())?;
        let numbered = Numbered::new(&mapping, [axes.len(), count, 0], &Numbered::rests(device.id, axes.len())).unasked();
        let info = Info {
            // (Its id has what it has in its version's place.)
            version: 0,
            rumble: device.motors > 0,
            light: if device.light { Light::Color } else { Light::None },
            sensors: device.sensors.iter().map(|sensor| SensorInfo { sensor: *sensor, rate: 0.0 }).collect(),
            ..Info::mapped(&name, guid, &mapping)
        };
        Some((Reading { numbered, axes, hat, dpad: [false; 4], motors: device.motors }, info))
    }

    /// A key went down or up.
    pub fn key(&mut self, number: u8, down: bool) {
        self.numbered.button(number.into(), down);
    }

    /// Where its axes are now, by their own numbers.
    pub fn motion(&mut self, at: impl Fn(i32) -> f32) {
        for (number, range) in self.axes.iter().enumerate() {
            let at = (at(range.axis) - range.least) / range.length * 2.0 - 1.0;
            self.numbered.axis(number, (32767.0 * f64::from(at)) as i32);
        }
        let Some(hat) = self.hat else { return };
        // (Java rounds a half up.)
        let [x, y] = hat.map(|axis| (at(axis) + 0.5).floor());
        if [x, y].iter().all(|at| (-1.0..=1.0).contains(at)) {
            let dpad = [y < 0.0, y > 0.0, x < 0.0, x > 0.0];
            for (number, (was, now)) in DPAD.into_iter().zip(self.dpad.into_iter().zip(dpad)) {
                if was != now {
                    self.numbered.button(number.into(), now);
                }
            }
            self.dpad = dpad;
        }
    }

    /// How strongly each of its motors is to shake, from 0 to 255. (One that is alone shakes for both.)
    pub fn strengths(&self, strengths: [u16; 2]) -> Vec<i32> {
        let [low, high] = strengths.map(|strength| f32::from(strength) / f32::from(u16::MAX));
        let each: &[f32] = match self.motors {
            0 => &[],
            1 => &[low * 0.6 + high * 0.4],
            _ => &[low, high],
        };
        each.iter().map(|strength| (strength * 255.0).round() as i32).collect()
    }

    /// What it holds.
    pub fn pad(&self) -> Pad {
        self.numbered.pad()
    }
}

/// Where an axis comes among a device's. The right trigger, the gas, is after the left one, the brake. Z is next to RZ,
/// with which it is a stick or the triggers.
fn place(axis: i32) -> i32 {
    match axis {
        axis::GAS => axis::BRAKE,
        axis::BRAKE => axis::GAS,
        axis::Z => axis::RZ - 1,
        axis if axis > axis::Z && axis < axis::RZ => axis - 1,
        _ => axis,
    }
}

/// What a gamepad's id says of its axes: whether there are two, four and six, and whether Z is where it wouldn't have
/// been by its number, which some mappings are too old to know.
fn marks(axes: &[Range]) -> u16 {
    let has = |least: usize, mark: u16| if axes.len() >= least { mark } else { 0 };
    let moved = axes.iter().any(|range| range.axis == axis::Z) && axes.iter().any(|range| range.axis > axis::Z && range.axis < axis::RZ);
    has(2, 0x3) | has(4, 0xc) | has(6, 0x30) | if moved { 0x8000 } else { 0 }
}

/// What a Joy-Con is called, if it is one.
fn joy_con(id: UsbId) -> Option<Cow<'static, str>> {
    match id {
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT) => Some("Nintendo Switch Joy-Con (L)".into()),
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT) => Some("Nintendo Switch Joy-Con (R)".into()),
        _ => None,
    }
}

/// The mapping for a device that has none, by the buttons and axes it has.
fn automatic(id: UsbId, buttons: u16, axes: u16, version: i32) -> Option<Vec<(Output, Input)>> {
    use Output::{Move, Press};
    let whole = |axis| Input::Axis(axis, Span::Whole);
    let has = |button: u8| buttons >> button & 1 != 0;
    match id {
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT) => {
            let buttons = [
                (Button::South, 13),
                (Button::East, 12),
                (Button::Guide, 18),
                (Button::LeftStick, 7),
                (Button::Start, 4),
                (Button::West, 11),
                (Button::North, 14),
                (Button::LeftPaddle1, 9),
                (Button::LeftPaddle2, 15),
            ];
            let stick = [(Move(Axis::LeftX, Span::Whole), whole(1)), (Move(Axis::LeftY, Span::Whole), Input::Flipped(0, Span::Whole))];
            return Some(buttons.map(|(button, number)| (Press(button), Input::Button(number))).into_iter().chain(stick).collect());
        }
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT) => {
            let buttons = [
                (Button::South, 1),
                (Button::East, 2),
                (Button::Guide, 5),
                (Button::LeftStick, 8),
                (Button::Start, 6),
                (Button::West, 0),
                (Button::North, 3),
                (Button::RightPaddle1, 10),
                (Button::RightPaddle2, 16),
            ];
            let stick = [(Move(Axis::LeftX, Span::Whole), Input::Flipped(1, Span::Whole)), (Move(Axis::LeftY, Span::Whole), whole(0))];
            return Some(buttons.map(|(button, number)| (Press(button), Input::Button(number))).into_iter().chain(stick).collect());
        }
        // (Every other one of Nintendo's is one there is a mapping for, or isn't known.)
        (VENDOR_NINTENDO, _) => return None,
        _ if buttons & 0xf == 0 => return None,
        _ => {}
    }
    // (A television's remote has no B, and its back button is in B's place.)
    let back_is_east = !has(1) && has(4);
    // (Before Android 11 the guide button is the system's on most.)
    let guide = has(5) && version >= 30;
    let presses = [
        (Button::South, 0, has(0)),
        (Button::East, 1, has(1)),
        (Button::East, 4, back_is_east),
        (Button::West, 2, has(2)),
        (Button::North, 3, has(3)),
        (Button::Back, 4, has(4) && !back_is_east),
        (Button::Guide, 5, guide),
        (Button::Start, 6, has(6)),
        (Button::LeftStick, 7, has(7)),
        (Button::RightStick, 8, has(8)),
        (Button::LeftShoulder, 9, has(9)),
        (Button::RightShoulder, 10, has(10)),
        (Button::DPadUp, 11, has(11)),
        (Button::DPadDown, 12, has(12)),
        (Button::DPadLeft, 13, has(13)),
        (Button::DPadRight, 14, has(14)),
    ];
    let moves = [
        Move(Axis::LeftX, Span::Whole),
        Move(Axis::LeftY, Span::Whole),
        Move(Axis::RightX, Span::Whole),
        Move(Axis::RightY, Span::Whole),
        Move(Axis::TriggerLeft, Span::Upper),
        Move(Axis::TriggerRight, Span::Upper),
    ];
    let presses = presses.into_iter().filter(|(.., has)| *has).map(|(button, number, _)| (Press(button), Input::Button(number)));
    let moves = (0..6).zip(moves).filter(|(axis, _)| axes >> axis & 1 != 0).map(|(axis, output)| (output, whole(axis)));
    Some(presses.chain(moves).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCES: i32 = 0x0100_0511;

    fn gamepad() -> Device {
        let range = |axis, least: f32| Range { axis, source: 0x0100_0010, least, length: 1.0 - least };
        let sticks = [0, 1, axis::Z, axis::RZ, axis::HAT_X, axis::HAT_Y].map(|axis| range(axis, -1.0));
        let ranges = sticks.into_iter().chain([range(axis::GAS, 0.0), range(axis::BRAKE, 0.0)]).collect();
        let has = KEYS.map(|(key, _)| (96..=110).contains(&key)).to_vec();
        Device { name: "Gamepad".into(), id: (0x1234, 0x5678), sources: SOURCES, has, ranges, ..Device::default() }
    }

    #[test]
    fn a_gamepad_of_no_known_kind_is_read() {
        let (mut reading, about) = Reading::of(&gamepad(), 35, &Own::default()).unwrap();
        assert_eq!(about.name, "Gamepad");
        reading.motion(|axis| if axis == axis::BRAKE { 0.0 } else { 0.1 });
        reading.motion(|axis| match axis {
            0 => -1.0,
            axis::BRAKE => 1.0,
            axis::HAT_Y => -1.0,
            _ => 0.1,
        });
        reading.key(number(97, 0).unwrap(), true);
        let pad = reading.pad();
        assert!(pad.held(Button::East) && pad.held(Button::DPadUp) && !pad.held(Button::DPadDown));
        assert_eq!((pad.axis(Axis::LeftX), pad.axis(Axis::TriggerLeft), pad.axis(Axis::TriggerRight)), (-1.0, 1.0, 0.0));
    }

    /// One with only one of the two sensors has that one. One motor shakes for both.
    #[test]
    fn it_has_what_android_says() {
        let device = Device { motors: 1, sensors: vec![Sensor::Accelerometer], ..gamepad() };
        let (reading, about) = Reading::of(&device, 35, &Own::default()).unwrap();
        assert!(about.rumble && about.light == Light::None);
        assert_eq!(about.sensors.iter().map(|sensor| sensor.sensor).collect::<Vec<_>>(), [Sensor::Accelerometer]);
        assert_eq!((reading.strengths([u16::MAX, 0]), reading.strengths([u16::MAX; 2])), (vec![153], vec![255]));
    }

    #[test]
    fn a_keyboard_is_none() {
        let keyboard = Device { sources: 0x301, is_keyboard: true, ..gamepad() };
        assert!(Reading::of(&keyboard, 35, &Own::default()).is_none());
        assert!(Reading::of(&Device { sources: SOURCES, ..keyboard }, 35, &Own::default()).is_some(), "a gamepad with letters of its own is one");
    }
}
