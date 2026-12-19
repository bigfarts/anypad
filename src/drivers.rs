//! The drivers for controllers, which Windows, macOS and Linux read through, and what runs them. (Ported from SDL's
//! joystick layer: LICENSE-SDL.txt.)
//!
//! What a controller says over HID is the same on all of them, so each kind's driver is here once, in [`hid`]. A
//! system's own module lists and opens its HID devices, and reads the interfaces of its own it has for joysticks, whose
//! numbers a [`mapping`] makes a gamepad's ([`numbered`]). What is no HID device to a system is read over raw USB, in
//! [`usb`]. Each device has a thread, which tells of it ([`reader`]), and [`roster`] makes gamepads of what they tell and
//! numbers them, for those that have lights to show whose they are.

pub mod hid;
mod makers;
pub mod reader;
pub mod roster;
pub mod steam;
pub mod usb;

use crate::platform::Backend;
use crate::{Error, Event};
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
    /// Those the system's own part hands the reader, with `watch`.
    pub fn open(watch: impl FnOnce(Arc<Reader>) -> io::Result<()>) -> Result<Gamepads, Error> {
        let (reader, told, wanting) = Reader::new(Steam::here());
        watch(Arc::new(reader)).map_err(|why| Error(format!("watching for gamepads: {why}")))?;
        Ok(Gamepads { roster: Roster::default(), told, wanting: Some(wanting) })
    }
}

impl Backend for Gamepads {
    fn poll(&mut self) -> Vec<Event> {
        let told = self.told.take();
        if !told.is_empty() {
            told.into_iter().for_each(|sent| self.roster.take(sent));
            self.told.set_players(self.roster.players());
        }
        self.roster.events()
    }
}

/// How long the program may be kept for its controllers to be put back as they were. (One that is on says something
/// every 15 ms at most, and its thread sees then that nobody wants it.)
const PUTS_BACK: Duration = Duration::from_millis(100);

impl Drop for Gamepads {
    fn drop(&mut self) {
        self.wanting = None;
        self.told.wait_till_put_back(PUTS_BACK);
    }
}
