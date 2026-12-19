//! Windows, macOS and Linux, one backend for the three. (Ported from SDL's joystick layer: LICENSE-SDL.txt.)
//!
//! What a controller says over HID is the same on all of them, so each kind's driver is here once, in [`hid`]. A
//! system's own module lists and opens its HID devices, and reads the interfaces of its own it has for joysticks.
//! (macOS's HID devices are in, with the PlayStation 4's and 5's controllers. The rest are still to come.)

mod devices;
mod guid;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod hid;
#[rustfmt::skip]
mod ids;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod mapping;
mod steam;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
#[cfg(windows)]
use windows as system;

use super::Backend;
use super::pads::Pads;
use crate::{Error, Event};
use hid::{Change, News, Reader, Sent};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use steam::Steam;

pub struct Gamepads {
    /// The gamepads, by their devices' keys.
    pads: Pads<u64>,
    controllers: HashMap<u64, Controller>,
    sent: Receiver<Sent>,
    /// What keeps the threads reading.
    _wanting: Arc<()>,
}

/// A controller with a thread reading it, whether it is a gamepad now or not.
struct Controller {
    bluetooth: bool,
    serial: String,
}

impl Backend for Gamepads {
    fn open() -> Result<Self, Error> {
        let (reader, sent, wanting) = Reader::new(Arc::new(Steam::here()));
        system::watch(reader).map_err(|why| Error(format!("watching for gamepads: {why}")))?;
        Ok(Gamepads { pads: Pads::default(), controllers: HashMap::new(), sent, _wanting: wanting })
    }

    fn poll(&mut self) -> Vec<Event> {
        while let Ok(sent) = self.sent.try_recv() {
            self.take(sent);
        }
        self.pads.take()
    }
}

impl Gamepads {
    fn take(&mut self, Sent { key, news }: Sent) {
        match news {
            News::Found { bluetooth, serial, here } => {
                if !bluetooth {
                    self.same(&serial, true).into_iter().for_each(|other| self.pads.disconnect(&other));
                }
                let twice = bluetooth && !self.same(&serial, false).is_empty();
                self.controllers.insert(key, Controller { bluetooth, serial });
                if here && !twice {
                    self.pads.connect(&key);
                }
            }
            News::Changed(Change::Holds(pad)) => {
                let twice = self.controllers.get(&key).is_some_and(|c| c.bluetooth && !self.same(&c.serial, false).is_empty());
                if !twice {
                    self.pads.update(&key, pad);
                }
            }
            News::Changed(Change::Away) => self.pads.disconnect(&key),
            News::Gone => {
                self.controllers.remove(&key);
                self.pads.disconnect(&key);
            }
        }
    }

    /// The devices that are the controller with a serial number over Bluetooth, or over USB. One plugged in while it
    /// is on Bluetooth is there twice, and is read over USB.
    fn same(&self, serial: &str, bluetooth: bool) -> Vec<u64> {
        let same = |c: &Controller| !serial.is_empty() && c.serial == serial && c.bluetooth == bluetooth;
        self.controllers.iter().filter(|(_, c)| same(c)).map(|(key, _)| *key).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::pads::Pad;
    use super::*;
    use crate::{Button, EventKind};

    /// A controller plugged in while it is on Bluetooth is one gamepad, read over USB till it is unplugged.
    #[test]
    fn a_controller_attached_twice_is_one() {
        let (_, sent, wanting) = Reader::new(Arc::default());
        let mut gamepads = Gamepads { pads: Pads::default(), controllers: HashMap::new(), sent, _wanting: wanting };
        let mut pressed = Pad::default();
        pressed.set(Button::South, true);
        let mut take = |key, news| {
            gamepads.take(Sent { key, news });
            gamepads.pads.take().into_iter().map(|event| event.kind).collect::<Vec<_>>()
        };
        let found = |bluetooth| News::Found { bluetooth, serial: "0102".into(), here: true };
        let holds = |pad| News::Changed(Change::Holds(pad));
        assert_eq!(take(1, found(true)), [EventKind::Connected]);
        assert_eq!(take(2, found(false)), [EventKind::Disconnected, EventKind::Connected]);
        assert_eq!(take(1, holds(pressed)), []);
        assert_eq!(take(2, holds(pressed)), [EventKind::Pressed(Button::South)]);
        assert_eq!(take(2, News::Gone), [EventKind::Disconnected]);
        assert_eq!(take(1, holds(Pad::default())), [EventKind::Connected]);
    }
}
