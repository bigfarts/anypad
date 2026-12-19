//! Windows, macOS and Linux, one backend for the three. (Ported from SDL's joystick layer: LICENSE-SDL.txt.)
//!
//! What a controller says over HID is the same on all of them, so each kind's driver is here once, in [`hid`]. A
//! system's own module lists and opens its HID devices, and reads the interfaces of its own it has for joysticks, whose
//! numbers a [`mapping`] makes a gamepad's ([`numbered`]). What is no HID device to a system is read over raw USB, in
//! [`usb`]. Each device has a thread, which tells of it ([`reader`]), and [`roster`] makes gamepads of what they tell and
//! numbers them, for those that have lights to show whose they are.

mod devices;
#[cfg(all(test, target_os = "linux"))]
mod emulated;
mod guid;
mod hid;
#[rustfmt::skip]
mod ids;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod mapping;
mod numbered;
#[cfg(test)]
mod oracle;
mod reader;
mod roster;
mod steam;
mod usb;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
#[cfg(windows)]
use windows as system;

use super::Backend;
use crate::{Error, Event};
use reader::{Reader, Told};
use roster::Roster;
use std::sync::Arc;
use std::time::Duration;
use steam::Steam;

pub struct Gamepads {
    roster: Roster,
    told: Arc<Told>,
    /// What keeps the threads reading, till this is dropped.
    wanting: Option<Arc<()>>,
}

impl Backend for Gamepads {
    fn open() -> Result<Self, Error> {
        let (reader, told, wanting) = Reader::new(Steam::here());
        let reader = Arc::new(reader);
        system::watch(reader.clone()).and_then(|()| usb::watch(reader)).map_err(|why| Error(format!("watching for gamepads: {why}")))?;
        Ok(Gamepads { roster: Roster::default(), told, wanting: Some(wanting) })
    }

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
