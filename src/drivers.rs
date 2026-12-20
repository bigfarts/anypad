//! The drivers for controllers, which Windows, macOS and Linux read through, and what runs them. (Ported from SDL's
//! joystick layer: LICENSE-SDL.txt.)
//!
//! What a controller says over HID is the same on all of them, so each kind's driver is here once, in [`hid`]. A
//! system's own module lists and opens its HID devices, and reads the interfaces of its own it has for joysticks, whose
//! numbers a [`mapping`] makes a gamepad's ([`numbered`]). What is no HID device to a system is read over raw USB, in
//! [`usb`]. Each device has a thread, which tells of it ([`reader`]), and [`roster`] makes gamepads of what they tell and
//! numbers them, for those that have lights to show whose they are. One that a driver reads may have a mapping of a
//! player's own all the same ([`renumbered`]).

pub mod hid;
mod makers;
pub mod reader;
mod renumbered;
pub mod roster;
pub mod steam;
pub mod usb;

use crate::gamepad::{Ask, Gamepad};
use crate::mapping::Mapping;
use crate::mapping::own::Own;
use crate::platform::Backend;
use crate::{Error, Event, Id};
use reader::{Reader, Told};
use roster::Roster;
use std::io;
use std::sync::Arc;
use std::time::Duration;
use steam::Steam;

pub struct Gamepads {
    pub roster: Roster,
    told: Arc<Told>,
    /// What keeps the threads reading, till this is dropped.
    wanting: Option<Arc<()>>,
}

impl Gamepads {
    /// Those the system's own part hands the reader, with `watch`. `known` are the mappings it has that may be for what
    /// the drivers here read, and `mappings` the game's own.
    pub fn open(mappings: &str, known: &'static [Mapping], watch: impl FnOnce(Arc<Reader>) -> io::Result<()>) -> Result<Gamepads, Error> {
        let own = Arc::new(Own::here(mappings, None));
        let (reader, told, wanting) = Reader::new(Steam::here(), own.clone());
        watch(Arc::new(reader)).map_err(|why| Error(format!("watching for gamepads: {why}")))?;
        Ok(Gamepads { roster: Roster::new(own, known), told, wanting: Some(wanting) })
    }
}

impl Backend for Gamepads {
    fn poll(&mut self) -> Vec<Event> {
        self.told.take().into_iter().for_each(|sent| self.roster.take(sent));
        self.show_players();
        self.roster.pads.take()
    }

    fn gamepads(&self) -> impl Iterator<Item = &Gamepad> {
        self.roster.pads.iter()
    }

    fn gamepads_mut(&mut self) -> impl Iterator<Item = &mut Gamepad> {
        self.roster.pads.iter_mut()
    }

    fn ask(&mut self, pad: Id, what: Ask) {
        if let Ask::Player(player) = what {
            self.roster.pads.set_player(pad, player);
            self.show_players();
        } else {
            self.roster.asks(pad, what).into_iter().for_each(|(key, what)| self.told.ask(key, what));
        }
    }
}

impl Gamepads {
    /// Have the controllers with lights show whose they are.
    fn show_players(&mut self) {
        self.roster.new_players().into_iter().for_each(|(key, player)| self.told.ask(key, Ask::Player(player)));
    }
}

/// How long the program may be kept for its controllers to be put back as they were.
const PUTS_BACK: Duration = Duration::from_millis(100);

impl Drop for Gamepads {
    fn drop(&mut self) {
        self.wanting = None;
        self.told.ring();
        self.told.wait_till_put_back(PUTS_BACK);
    }
}
