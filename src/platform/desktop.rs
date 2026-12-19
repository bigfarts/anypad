//! Windows, macOS and Linux, one backend for the three. (Ported from SDL's joystick layer: LICENSE-SDL.txt.)
//!
//! What a controller says over HID is the same on all of them, so each kind's driver is here once, in [`hid`]. A
//! system's own module lists and opens its HID devices, and reads the interfaces of its own it has for joysticks.
//! What is no HID device to a system is read over raw USB, in [`usb`].
//! (macOS's and Linux's HID devices are in. Windows's are still to come, and so are the interfaces of their own.)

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
use hid::{Reader, Sent};
use roster::Roster;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use steam::Steam;

pub struct Gamepads {
    roster: Roster,
    sent: Receiver<Sent>,
    /// What keeps the threads reading.
    _wanting: Arc<()>,
}

impl Backend for Gamepads {
    fn open() -> Result<Self, Error> {
        let (reader, sent, wanting) = Reader::new(Steam::here());
        let reader = Arc::new(reader);
        system::watch(reader.clone()).and_then(|()| usb::watch(reader)).map_err(|why| Error(format!("watching for gamepads: {why}")))?;
        Ok(Gamepads { roster: Roster::default(), sent, _wanting: wanting })
    }

    fn poll(&mut self) -> Vec<Event> {
        self.sent.try_iter().for_each(|sent| self.roster.take(sent));
        self.roster.events()
    }
}
