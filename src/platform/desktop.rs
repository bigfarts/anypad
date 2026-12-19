//! Windows, macOS and Linux, one backend for the three. (Ported from SDL's joystick layer: LICENSE-SDL.txt.)
//!
//! What a controller says over HID is the same on all of them, so each kind's driver is here once, in [`hid`]. A
//! system's own module lists and opens its HID devices, and reads the interfaces of its own it has for joysticks, whose
//! numbers a [`mapping`] makes a gamepad's ([`numbered`]). What is no HID device to a system is read over raw USB, in
//! [`usb`]. Each device has a thread, which tells of it ([`reader`]), and [`roster`] makes gamepads of what they tell.
//! (Linux's two ways are in, and macOS's HID devices. Its other joysticks are still to come, and all of Windows's.)

mod devices;
#[cfg(all(test, target_os = "linux"))]
mod emulated;
mod guid;
#[cfg_attr(windows, allow(dead_code))]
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
use steam::Steam;

pub struct Gamepads {
    roster: Roster,
    told: Arc<Told>,
    /// What keeps the threads reading.
    _wanting: Arc<()>,
}

impl Backend for Gamepads {
    fn open() -> Result<Self, Error> {
        let (reader, told, wanting) = Reader::new(Steam::here());
        let reader = Arc::new(reader);
        system::watch(reader.clone()).and_then(|()| usb::watch(reader)).map_err(|why| Error(format!("watching for gamepads: {why}")))?;
        Ok(Gamepads { roster: Roster::default(), told, _wanting: wanting })
    }

    fn poll(&mut self) -> Vec<Event> {
        self.told.take().into_iter().for_each(|sent| self.roster.take(sent));
        self.roster.events()
    }
}
