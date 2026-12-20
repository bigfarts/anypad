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
//! A gamepad has a player's number: the lowest that no other has, unless Steam or its system has one for it. It keeps that
//! till it is gone, and a controller with lights for it shows it. It can be asked to rumble and more
//! ([`Gamepad::rumble`]), which is done with the next poll.
//!
//! | system | read through |
//! | --- | --- |
//! | Windows, macOS, Linux | the controllers themselves over HID, and the system's own interfaces for the rest |
//! | a browser | the Gamepad API |
//! | iOS | the GameController framework |
//! | Android | the activity's key and motion events, which `android/anypad/Gamepads.kt` hands over |
//!
//! A browser and iOS have no more buttons than [`Button::Guide`] and those before it and the d-pad's.

#[cfg(desktop)]
mod drivers;
// (A browser and a phone use less of these.)
#[cfg_attr(not(desktop), allow(dead_code))]
mod devices;
mod gamepad;
#[cfg_attr(not(desktop), allow(dead_code))]
mod mapping;
#[cfg(test)]
mod oracle;
mod pads;
mod platform;
mod rumbles;

pub use gamepad::{Battery, Connection, Finger, Gamepad, Guid, Info, Label, Light, PadType, Power, Sensed, Sensor, SensorInfo};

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
        platform::open("").map(Gamepads)
    }

    /// The same, with mappings of the game's own, a line for each as SDL and its tools have them, such as the whole of
    /// [a list that many games share](https://github.com/mdqinc/SDL_GameControllerDB). Those for other systems are left.
    ///
    /// They go before the ones known here, and those that Steam or a player gives in the environment before them. What
    /// can't be read of them is handed back, and the rest is taken all the same.
    ///
    /// ```no_run
    /// # fn main() -> Result<(), anypad::Error> {
    /// let list = std::fs::read_to_string("gamecontrollerdb.txt").unwrap_or_default();
    /// let (gamepads, errors) = anypad::Gamepads::with_mappings(&list)?;
    /// for error in errors {
    ///     eprintln!("gamecontrollerdb.txt: {error}");
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn with_mappings(mappings: &str) -> Result<(Gamepads, Vec<MappingError>), Error> {
        Ok((Gamepads(platform::open(mappings)?), mapping::own::unread(mappings)))
    }

    /// What happened since the last poll, in order. Every pad says [`EventKind::Connected`] before anything else,
    /// one attached all along too. (A browser hides a pad until something is pressed on it.)
    ///
    /// What was asked of the gamepads since then is done first.
    pub fn poll(&mut self) -> Vec<Event> {
        let asked: Vec<_> = self.iter_mut().flat_map(|gamepad| std::mem::take(&mut gamepad.asked).into_iter().map(|what| (gamepad.id, what))).collect();
        asked.into_iter().for_each(|(pad, what)| self.0.ask(pad, what));
        self.0.poll()
    }

    /// Those that are attached, as of the last poll, the first that came first.
    pub fn iter(&self) -> impl Iterator<Item = &Gamepad> {
        self.0.gamepads()
    }

    /// The same, to have them do something.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Gamepad> {
        self.0.gamepads_mut()
    }

    /// One of them, if it is still there.
    pub fn get(&self, pad: Id) -> Option<&Gamepad> {
        self.iter().find(|gamepad| gamepad.id == pad)
    }

    /// The same, to have it do something.
    ///
    /// ```no_run
    /// # fn shake(gamepads: &mut anypad::Gamepads, event: anypad::Event) {
    /// if let Some(gamepad) = gamepads.get_mut(event.pad) {
    ///     gamepad.rumble(1.0, 0.5, std::time::Duration::from_millis(300));
    /// }
    /// # }
    /// ```
    pub fn get_mut(&mut self, pad: Id) -> Option<&mut Gamepad> {
        self.iter_mut().find(|gamepad| gamepad.id == pad)
    }
}

/// Why the system's gamepads can't be read.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A desktop's system doesn't say which controllers come and go.
    #[error("can't watch for gamepads")]
    Watch(#[source] std::io::Error),
    /// A browser has gamepads only for a page, and not for a worker.
    #[error("there is no window here to read gamepads through")]
    NoWindow,
}

/// What can't be read of the mappings a game has ([`Gamepads::with_mappings`]). Lines are numbered from 1.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum MappingError {
    /// The whole line is left out.
    #[error("line {line} doesn't start with a controller's id and a name")]
    Line { line: usize },
    /// One thing a line says. The rest of it is taken.
    #[error("line {line} has {field:?}, which isn't known")]
    Field { line: usize, field: String },
}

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
    /// A finger was put on a touchpad, or moved there.
    Touched { touchpad: u8, finger: u8, at: Finger },
    /// And was taken off.
    Lifted { touchpad: u8, finger: u8 },
    /// A sensor felt something. (Only after [`Gamepad::set_sensors`].)
    Sensed(Sensed),
    Battery(Battery),
}

/// A gamepad, from its [`EventKind::Connected`] to its [`EventKind::Disconnected`]. One attached again has a new id.
/// (The number means nothing. A game's own tests can make one up.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u32);

/// A button, by where it is. (The triggers are axes: [`Axis::LeftTrigger`] and [`Axis::RightTrigger`].)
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
    LeftTrigger,
    RightTrigger,
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;
    use crate::drivers::reader::{News, Sent};
    use crate::pads::Pad;
    use std::time::Duration;

    /// What is asked of them is done with the next poll, in the order they are in.
    #[test]
    fn what_is_asked_waits_for_the_poll() {
        let mut gamepads = Gamepads(platform::Gamepads::open("", &[], |_| Ok(())).unwrap());
        for key in [(1000, 0), (1001, 0)] {
            let found = News::Found { info: Box::default(), bluetooth: false, serial: String::new(), half: None };
            [found, News::Holds(Pad::default())].into_iter().for_each(|news| gamepads.0.roster.take(Sent { key, news }));
        }
        let players = |gamepads: &Gamepads| gamepads.iter().map(Gamepad::player).collect::<Vec<_>>();
        assert_eq!(players(&gamepads), [Some(0), Some(1)]);
        for (gamepad, player) in gamepads.iter_mut().zip([1, 0]) {
            gamepad.set_player(Some(player));
            gamepad.rumble(1.0, 0.5, Duration::from_millis(1));
        }
        assert_eq!(players(&gamepads), [Some(0), Some(1)]);
        gamepads.poll();
        assert_eq!(players(&gamepads), [Some(1), Some(0)]);
        assert!(gamepads.iter().all(|gamepad| gamepad.asked.is_empty()));
        let first = gamepads.iter().next().unwrap().id();
        gamepads.0.roster.take(Sent { key: (1000, 0), news: News::Gone });
        assert!(gamepads.get_mut(first).is_none() && gamepads.iter().count() == 1);
    }
}
