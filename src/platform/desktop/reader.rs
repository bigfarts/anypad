//! What the threads that read the controllers have in common: what they need to know, and their line to
//! [`super::Gamepads`], which takes what they tell whenever the game polls, and tells them whose each controller is.

use crate::devices::{self, PadType, System, UsbId};
use crate::platform::desktop::roster::Twins;
use super::hid::Half;
use crate::platform::desktop::steam::Steam;
use crate::pads::Pad;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::Duration;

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
    BySystem { twins: Twins },
    /// The controller is there, and this is what it holds.
    Holds(Pad),
    /// The controller has gone, and the device it was on hasn't.
    Away,
    /// The device has gone, and every controller on it.
    Gone,
}

/// What the threads and [`super::Gamepads`] tell each other.
#[derive(Debug, Default)]
pub(super) struct Told {
    /// What hasn't been taken yet, in order.
    news: Mutex<Vec<Sent>>,
    /// Which player's each controller is, from 0.
    players: Mutex<Vec<(Key, u8)>>,
    /// How many controllers have to be put back as they were when nobody wants them any more.
    changed: Mutex<usize>,
    put_back: Condvar,
}

/// How much is kept if nobody takes it. Of what comes after that, only what each controller held last is.
const KEPT: usize = 4096;

impl Told {
    pub fn take(&self) -> Vec<Sent> {
        std::mem::take(&mut self.news.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Have the controllers with lights show whose they are.
    pub fn set_players(&self, players: Vec<(Key, u8)>) {
        *self.players.lock().unwrap_or_else(PoisonError::into_inner) = players;
    }

    /// Wait till every controller that was changed is as it was, for so long at most.
    pub fn wait_till_put_back(&self, most: Duration) {
        let changed = self.changed.lock().unwrap_or_else(PoisonError::into_inner);
        drop(self.put_back.wait_timeout_while(changed, most, |changed| *changed > 0));
    }

    fn add(&self, sent: Sent) {
        let mut told = self.news.lock().unwrap_or_else(PoisonError::into_inner);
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
    /// Whether a device is one to pass over, whatever it says it is.
    pub fn leaves(&self, id: UsbId, version: u16, name: &str) -> bool {
        devices::ignored(System::HERE, id, name) || self.steam.keeps(System::HERE, id, version)
    }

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

    /// Which player's one of its controllers is, from 0, if that has been said.
    pub fn player(&self, which: u8) -> Option<u8> {
        let players = self.told.players.lock().unwrap_or_else(PoisonError::into_inner);
        players.iter().find(|(key, _)| *key == (self.key, which)).map(|(_, player)| *player)
    }

    /// Its controller is changed in a way that others who read it would mind. It is put back when nobody wants it any
    /// more, by the time this is dropped.
    pub fn changed(&self) -> Changed {
        *self.told.changed.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        Changed(self.told.clone())
    }

    /// Have a thread of its own do the rest.
    pub fn thread(self, rest: impl FnOnce(Line) + Send + 'static) {
        let thread = std::thread::Builder::new().name("anypad controller".into()).spawn(move || rest(self));
        if let Err(why) = thread {
            log::error!("gamepad: a thread for a controller: {why}");
        }
    }
}

/// See [`Line::changed`].
pub(super) struct Changed(Arc<Told>);

impl Drop for Changed {
    fn drop(&mut self) {
        *self.0.changed.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        self.0.put_back.notify_all();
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
