//! Gamepads in pure Rust, with one API on every system.
//!
//! ```no_run
//! use anypad::{EventKind, Gamepads};
//!
//! # fn main() -> Result<(), anypad::Error> {
//! let mut gamepads = Gamepads::new()?;
//! loop {
//!     for event in gamepads.poll() {
//!         if let EventKind::Pressed(button) = event.kind {
//!             println!("{button:?} on {:?}", event.pad);
//!         }
//!     }
//!     // ... and the rest of the frame.
//! }
//! # }
//! ```
//!
//! Each pad is its own: an [`Event`] says which it came from. Buttons are named by where they are, not by what is
//! printed on them, so [`Button::South`] is an Xbox pad's A, a PlayStation's cross and a Switch's B.
//!
//! A controller with lights for it shows which player's it is: the lowest number that no other has, which it keeps till
//! it is gone.
//!
//! | system | read through |
//! | --- | --- |
//! | Windows, macOS, Linux | the controllers themselves over HID, and the system's own interfaces for the rest |
//! | a browser | the Gamepad API |
//! | iOS | the GameController framework |
//! | Android | the activity's key and motion events, which `android/anypad/Gamepads.kt` hands over |
//!
//! A browser and a phone have no more buttons than [`Button::Guide`] and those before it and the d-pad's.

#[cfg(desktop)]
mod drivers;
// (A browser and a phone use less of these.)
#[cfg_attr(not(desktop), allow(dead_code))]
mod devices;
#[cfg_attr(not(desktop), allow(dead_code))]
mod mapping;
#[cfg(test)]
mod oracle;
mod pads;
mod platform;

use platform::Backend;

/// The gamepads attached, and what their players do with them.
///
/// On iOS, make it and poll it on the main thread. On macOS any thread will do, but the controllers that only the system
/// can read, such as some of Xbox's over USB, are there only while the main thread runs its run loop, as it does for a
/// window.
///
/// Some controllers on a desktop are changed to be read: one of Valve's stops being a mouse. Dropping this puts them
/// back, for which it may take a tenth of a second.
pub struct Gamepads(platform::Gamepads);

impl Gamepads {
    /// Start reading gamepads.
    pub fn new() -> Result<Gamepads, Error> {
        platform::open().map(Gamepads)
    }

    /// What happened since the last poll, in order. Every pad says [`EventKind::Connected`] before anything else,
    /// one attached all along too. (A browser hides a pad until something is pressed on it.)
    pub fn poll(&mut self) -> Vec<Event> {
        self.0.poll()
    }
}

/// Why the system's gamepads can't be read.
#[derive(Clone, Debug)]
pub struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Something that happened on a gamepad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub pad: Id,
    pub kind: EventKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    Connected,
    /// The pad is gone, and whatever was held on it with it.
    Disconnected,
    Pressed(Button),
    Released(Button),
    /// An axis is somewhere new: a stick from -1 to 1, left and up negative; a trigger from 0 to 1.
    Moved(Axis, f32),
}

/// A gamepad, from its [`EventKind::Connected`] to its [`EventKind::Disconnected`]. One attached again has a new id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(u32);

/// A button, by where it is. (The triggers are axes: [`Axis::TriggerLeft`] and [`Axis::TriggerRight`].)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    South, // A on Xbox, X on PS
    East,  // B on Xbox, Circle on PS
    West,  // X on Xbox, Square on PS
    North, // Y on Xbox, Triangle on PS
    Back,  // Select / Share
    Start,
    Guide, // Guide / PS button
    LeftStick,
    RightStick,
    LeftShoulder,
    RightShoulder,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    Misc1,
    Misc2,
    Misc3,
    Misc4,
    Misc5,
    Misc6,
    RightPaddle1,
    LeftPaddle1,
    RightPaddle2,
    LeftPaddle2,
    Touchpad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    TriggerLeft,
    TriggerRight,
}
