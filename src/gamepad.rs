//! What is known of a gamepad, and what it holds.

use crate::devices;
use crate::mapping::guid::crc16;
use crate::mapping::{Mapping, Output};
use crate::pads::{AXES, BUTTONS, Pad};
use crate::{Axis, Button, Id};
use std::time::Duration;

pub use crate::devices::PadType;
pub use crate::mapping::guid::Guid;

/// A gamepad that is attached, as of the last [`Gamepads::poll`](crate::Gamepads::poll).
#[derive(Clone, Debug)]
pub struct Gamepad {
    pub(crate) id: Id,
    pub(crate) player: Option<u8>,
    pub(crate) info: Info,
    pub(crate) pad: Pad,
}

impl Gamepad {
    pub fn id(&self) -> Id {
        self.id
    }

    /// What it is, and what it has.
    pub fn info(&self) -> &Info {
        &self.info
    }

    /// Which player's it is, from 0: the one its system or its adapter had it for when it came, or else the lowest number
    /// that was free, unless [`Gamepads::set_player`](crate::Gamepads::set_player) said otherwise.
    pub fn player(&self) -> Option<u8> {
        self.player
    }

    /// Whether a button is held.
    pub fn held(&self, button: Button) -> bool {
        self.pad.held(button)
    }

    /// Where an axis is: a stick from -1 to 1, left and up negative; a trigger from 0 to 1.
    pub fn axis(&self, axis: Axis) -> f32 {
        self.pad.axis(axis)
    }

    /// Where a finger is on a touchpad, if it is on it.
    pub fn finger(&self, touchpad: u8, finger: u8) -> Option<Finger> {
        self.pad.finger(touchpad, finger)
    }

    pub fn battery(&self) -> Battery {
        self.pad.battery()
    }

    /// What is printed on one of the four buttons [`Button::South`] to [`Button::North`].
    pub fn label(&self, button: Button) -> Option<Label> {
        self.info.label(button)
    }
}

/// What a gamepad is, and what it has.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Info {
    pub name: String,
    pub pad_type: PadType,
    /// Its maker's USB id, or 0 if that isn't known. The same goes for the next ones.
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
    /// The version of its own program.
    pub firmware: u16,
    /// The number that only it has.
    pub serial: Option<String>,
    pub connection: Connection,
    /// The id by which [`Gamepads::with_mappings`](crate::Gamepads::with_mappings) knows it, which SDL has for it too.
    pub guid: Guid,
    pub buttons: Vec<Button>,
    pub axes: Vec<Axis>,
    /// How many fingers each of its touchpads can tell apart.
    pub touchpads: Vec<u8>,
    pub sensors: Vec<SensorInfo>,
    /// Whether [`Gamepads::rumble`](crate::Gamepads::rumble) shakes it.
    pub rumble: bool,
    /// Whether [`Gamepads::rumble_triggers`](crate::Gamepads::rumble_triggers) shakes its triggers.
    pub trigger_rumble: bool,
    /// The light that [`Gamepads::set_light`](crate::Gamepads::set_light) sets.
    pub light: Light,
    /// Whether it shows which player's it is.
    pub player_light: bool,
    pub(crate) labels: Labels,
    /// Which player's its system or its adapter has it for, from 0, if any does.
    pub(crate) player: Option<u8>,
}

impl Info {
    /// One that is read by a mapping, which says what it has.
    pub(crate) fn mapped(name: &str, guid: Guid, mapping: &Mapping) -> Info {
        let has = |wanted: &dyn Fn(&Output) -> bool| mapping.binds.iter().any(|(output, _)| wanted(output));
        let id = guid.info();
        let pad_type = mapping.pad_type.unwrap_or_else(|| devices::pad_type((id.vendor, id.product), Some(name), true));
        Info {
            name: mapping.name.as_deref().unwrap_or(name).into(),
            pad_type,
            vendor: id.vendor,
            product: id.product,
            version: id.version,
            guid,
            buttons: BUTTONS.into_iter().filter(|button| has(&|output| *output == Output::Press(*button))).collect(),
            axes: AXES.into_iter().filter(|axis| has(&|output| matches!(output, Output::Move(moved, _) if moved == axis))).collect(),
            labels: mapping.labels.unwrap_or_else(|| Labels::of(pad_type)),
            ..Info::default()
        }
    }

    /// A name its driver knows better than its system does. (Its id has it, if it isn't the same.)
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub(crate) fn named(mut self, name: &str) -> Info {
        if self.name != name {
            self.guid = self.guid.with_crc(crc16(0, name.as_bytes()));
            self.name = name.into();
        }
        self
    }

    /// What type it is, if its id doesn't say.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub(crate) fn typed(mut self, pad_type: PadType) -> Info {
        if self.pad_type == PadType::Standard {
            (self.pad_type, self.labels) = (pad_type, Labels::of(pad_type));
        }
        self
    }

    /// With these buttons too.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub(crate) fn with(mut self, buttons: &[Button]) -> Info {
        self.buttons.extend(buttons);
        self.buttons.sort_by_key(|button| *button as usize);
        self
    }

    /// With a gyroscope and an accelerometer, which say something so many times a second.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub(crate) fn sensing(mut self, rate: f32) -> Info {
        self.sensors = [Sensor::Gyroscope, Sensor::Accelerometer].map(|sensor| SensorInfo { sensor, rate }).into();
        self
    }

    /// See [`Gamepad::label`].
    pub fn label(&self, button: Button) -> Option<Label> {
        use Label::*;
        let labels = match self.labels {
            Labels::Xbox => [A, B, X, Y],
            Labels::Nintendo => [B, A, Y, X],
            Labels::GameCube => [A, X, B, Y],
            Labels::PlayStation => [Cross, Circle, Square, Triangle],
        };
        labels.get(button as usize).copied()
    }
}

/// How a gamepad is attached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Connection {
    /// It doesn't say.
    #[default]
    Unknown,
    Wired,
    Wireless,
}

/// What powers a gamepad, and how much is left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Battery {
    pub power: Power,
    /// How full it is, in percent.
    pub percent: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Power {
    /// It doesn't say.
    #[default]
    Unknown,
    /// It is running down.
    Battery,
    Charging,
    Charged,
    /// It has no battery.
    Wired,
}

/// A light of a game's choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Light {
    #[default]
    None,
    /// One whose color is always the same, and is only brighter or darker.
    White,
    Color,
}

/// Where a finger is on a touchpad: each from 0 to 1, from the top left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Finger {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}

/// The pull of the earth, in m/s².
#[cfg_attr(not(any(desktop, target_vendor = "apple")), allow(dead_code))]
pub(crate) const GRAVITY: f32 = 9.806_65;

/// What feels how a gamepad is moved.
///
/// Held in front of you, its x is to the right, its y up, and its z toward you.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sensor {
    /// How fast it speeds up, in m/s², gravity too: one that lies still says 9.8 up.
    Accelerometer,
    /// How fast it turns around each, in radians a second, counterclockwise if you look from its positive end.
    Gyroscope,
    /// Those of the left half of a pair of Joy-Cons.
    LeftAccelerometer,
    LeftGyroscope,
    /// And of the right one.
    RightAccelerometer,
    RightGyroscope,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SensorInfo {
    pub sensor: Sensor,
    /// How often it says something in a second, or 0 if that isn't known.
    pub rate: f32,
}

/// What a sensor felt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sensed {
    pub sensor: Sensor,
    pub felt: [f32; 3],
    /// When that was, by a clock of the gamepad's own.
    pub at: Duration,
}

/// What is printed on a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Label {
    A,
    B,
    X,
    Y,
    Cross,
    Circle,
    Square,
    Triangle,
}

/// Which labels the four buttons have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Labels {
    #[default]
    Xbox,
    Nintendo,
    GameCube,
    PlayStation,
}

impl Labels {
    /// Those that gamepads of a type have.
    pub fn of(pad_type: PadType) -> Labels {
        match pad_type {
            PadType::Ps3 | PadType::Ps4 | PadType::Ps5 => Labels::PlayStation,
            PadType::SwitchPro | PadType::JoyConLeft | PadType::JoyConRight | PadType::JoyConPair => Labels::Nintendo,
            PadType::GameCube => Labels::GameCube,
            PadType::Standard | PadType::Xbox360 | PadType::XboxOne => Labels::Xbox,
        }
    }
}

/// What a game, or its player, wants of a gamepad.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ask {
    /// It is this player's.
    Player(Option<u8>),
    /// Shake it, with the motor for low sounds and the one for high ones.
    Rumble([u16; 2], Duration),
    RumbleTriggers([u16; 2], Duration),
    Light([u8; 3]),
    /// Whether to say what its sensors feel.
    Sensors(bool),
    /// A report of its own kind.
    Send(Vec<u8>),
}
