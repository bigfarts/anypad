//! What the threads that read the controllers have in common: what they need to know, and their line to
//! [`super::Gamepads`], which takes what they tell whenever the game polls.

use super::devices::{PadType, Twins, UsbId};
use super::hid::Half;
use super::steam::Steam;
use crate::platform::pads::Pad;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// Which controller it is: its device's number, which no other has, and which it is of the device's own.
pub(super) type Key = (u64, u8);

/// What [`super::Gamepads`] is told of a controller.
#[derive(Debug)]
pub(super) struct Sent {
    pub key: Key,
    pub news: News,
}

#[derive(Debug, PartialEq)]
pub(super) enum News {
    /// A HID driver may be the one for this device, and is about to see.
    Tried { id: UsbId, pad_type: PadType },
    /// It is. The controller may not be there yet, if the device is a dongle.
    Found { bluetooth: bool, serial: String, half: Option<Half> },
    /// The system itself reads it as a joystick, and a HID driver here may read one of `twins` too, which is the same
    /// controller then. If a driver here was about to see, it is none of its.
    Joystick { twins: Twins },
    /// The controller is there, and this is what it holds.
    Holds(Pad),
    /// The controller has gone, and the device it was on hasn't.
    Away,
    /// The device has gone, and every controller on it.
    Gone,
}

/// What has been told and not been taken, in order.
#[derive(Debug, Default)]
pub(super) struct Told(Mutex<Vec<Sent>>);

/// How much is kept if nobody takes it. Of what comes after that, only what each controller held last is.
const KEPT: usize = 4096;

impl Told {
    pub fn take(&self) -> Vec<Sent> {
        std::mem::take(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn add(&self, sent: Sent) {
        let mut told = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if told.len() >= KEPT
            && let News::Holds(now) = sent.news
            && let Some(last) = told.iter_mut().rev().find(|last| last.key == sent.key)
            && let News::Holds(held) = &mut last.news
        {
            *held = now;
        } else {
            told.push(sent);
        }
    }
}

/// What every device found is handed to.
pub(super) struct Reader {
    pub steam: Steam,
    told: Arc<Told>,
    wanted: Weak<()>,
    /// How many devices there have been.
    devices: AtomicU64,
}

impl Reader {
    /// One, what its threads tell, and what they go on for as long as it is kept.
    pub fn new(steam: Steam) -> (Reader, Arc<Told>, Arc<()>) {
        let (told, wanting) = (Arc::new(Told::default()), Arc::new(()));
        (Reader { steam, told: told.clone(), wanted: Arc::downgrade(&wanting), devices: AtomicU64::new(0) }, told, wanting)
    }

    pub fn wanted(&self) -> bool {
        self.wanted.strong_count() > 0
    }

    /// A line for another device.
    pub fn line(&self) -> Line {
        Line { key: self.devices.fetch_add(1, Ordering::Relaxed), told: self.told.clone(), wanted: self.wanted.clone() }
    }
}

/// What a device's thread tells by. The device has gone when this is dropped.
pub(super) struct Line {
    key: u64,
    told: Arc<Told>,
    wanted: Weak<()>,
}

impl Line {
    /// Whether anybody still wants to hear of it.
    pub fn wanted(&self) -> bool {
        self.wanted.strong_count() > 0
    }

    /// Tell something of one of its controllers.
    pub fn tell(&self, which: u8, news: News) {
        self.told.add(Sent { key: (self.key, which), news });
    }

    /// Have a thread of its own do the rest.
    pub fn thread(self, rest: impl FnOnce(Line) + Send + 'static) {
        let thread = std::thread::Builder::new().name("anypad controller".into()).spawn(move || rest(self));
        if let Err(why) = thread {
            log::error!("gamepad: a thread for a controller: {why}");
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.tell(0, News::Gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;

    /// What nobody takes doesn't pile up, and what each controller holds is right all the same.
    #[test]
    fn no_more_is_kept_than_needed() {
        let (reader, told, _wanting) = Reader::new(Steam::default());
        let lines = [reader.line(), reader.line()];
        let mut pad = Pad::default();
        for turn in 0..KEPT {
            pad.set(Button::South, turn % 2 == 0);
            lines.iter().for_each(|line| line.tell(0, News::Holds(pad)));
        }
        drop(lines);
        let told = told.take();
        assert_eq!(told.len(), KEPT + 2);
        for key in 0..2 {
            let last: Vec<&News> = told.iter().filter(|sent| sent.key.0 == key).map(|sent| &sent.news).rev().take(2).collect();
            assert_eq!(last, [&News::Gone, &News::Holds(pad)]);
        }
    }
}
