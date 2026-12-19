//! What the threads that read the controllers have in common: what they need to know, and their line to
//! [`super::Gamepads`], which takes what they tell whenever the game polls, and tells them whose each controller is.

use super::hid::Half;
use super::roster::Twins;
use super::steam::Steam;
use crate::devices::{self, PadType, System, UsbId};
use crate::gamepad::{Ask, Info, Sensed};
use crate::pads::Pad;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// Which controller it is: its device's number, which no other has, and which it is of the device's own.
pub type Key = (u64, u8);

/// What [`super::Gamepads`] is told of a controller.
#[derive(Debug)]
pub struct Sent {
    pub key: Key,
    pub news: News,
}

#[derive(Debug, PartialEq)]
pub enum News {
    /// A HID driver may be the one for this device, and is about to see.
    Tried { id: UsbId, pad_type: PadType },
    /// It is. The controller may not be there yet, if the device is a dongle. One with the same `serial` is the same
    /// controller, attached another way.
    Found { info: Box<Info>, bluetooth: bool, serial: String, half: Option<Half> },
    /// The system itself reads it as a joystick, and a HID driver here may read one of `twins` too, which is the same
    /// controller then. If a driver here was about to see, it is none of its.
    BySystem { info: Box<Info>, twins: Twins },
    /// More is known of what it is than when it was found.
    Is(Box<Info>),
    /// The controller is there, and this is what it holds.
    Holds(Pad),
    Sensed(Sensed),
    /// The controller has gone, and the device it was on hasn't.
    Away,
    /// The device has gone, and every controller on it.
    Gone,
}

/// What the threads and [`super::Gamepads`] tell each other.
#[derive(Debug, Default)]
pub struct Told {
    /// What hasn't been taken yet, in order.
    news: Mutex<Vec<Sent>>,
    /// What is asked of each device.
    desks: Mutex<HashMap<u64, Desk>>,
    /// How many controllers have to be put back as they were when nobody wants them any more.
    changed: Mutex<usize>,
    put_back: Condvar,
}

/// What is asked of a device's controllers and not done yet.
#[derive(Default)]
struct Desk {
    asked: Vec<(u8, Ask)>,
    /// What has its thread look here.
    bell: Option<Bell>,
}

impl std::fmt::Debug for Desk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Desk").field("asked", &self.asked).finish_non_exhaustive()
    }
}

/// What ends a thread's wait for its controller.
pub type Bell = Arc<dyn Fn() + Send + Sync>;

/// How much is kept if nobody takes it. Of what comes after that, only what each controller held last is.
const KEPT: usize = 4096;

impl Told {
    pub fn take(&self) -> Vec<Sent> {
        std::mem::take(&mut self.news.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn desks(&self) -> MutexGuard<'_, HashMap<u64, Desk>> {
        self.desks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ask something of a controller, if it is still there. What was asked of the same kind before and isn't done yet is
    /// left.
    pub fn ask(&self, (device, which): Key, ask: Ask) {
        let mut desks = self.desks();
        let Some(Desk { asked, bell }) = desks.get_mut(&device) else { return };
        if !matches!(ask, Ask::Send(_)) {
            let kind = std::mem::discriminant(&ask);
            asked.retain(|(other, before)| *other != which || std::mem::discriminant(before) != kind);
        }
        asked.push((which, ask));
        let bell = bell.clone();
        drop(desks);
        bell.inspect(|bell| bell());
    }

    /// Have every thread look if it is still wanted.
    pub fn ring(&self) {
        let bells: Vec<Bell> = self.desks().values().filter_map(|desk| desk.bell.clone()).collect();
        bells.iter().for_each(|bell| bell());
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
pub struct Reader {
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
        let key = self.devices.fetch_add(1, Ordering::Relaxed);
        self.told.desks().insert(key, Desk::default());
        Line { key, told: self.told.clone(), wanted: self.wanted.clone() }
    }
}

/// What a device's thread tells by. The device has gone when this is dropped.
pub struct Line {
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

    /// What ends its thread's wait, when something is asked of it or nobody wants it any more.
    pub fn ring_with(&self, bell: Bell) {
        if let Some(desk) = self.told.desks().get_mut(&self.key) {
            desk.bell = Some(bell);
        }
    }

    /// Take the first thing asked of its controllers, and of which.
    fn asked(&self) -> Option<(u8, Ask)> {
        let mut desks = self.told.desks();
        let asked = &mut desks.get_mut(&self.key)?.asked;
        (!asked.is_empty()).then(|| asked.remove(0))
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

/// What is asked of a device's controllers, when it is time for it: a rumble is over after a while, and one that goes on
/// is asked for again and again, as some controllers stop it by themselves.
#[derive(Default)]
pub struct Asked {
    rumbles: Vec<Rumble>,
}

struct Rumble {
    which: u8,
    /// Whether it is the one in the triggers.
    triggers: bool,
    motors: [u16; 2],
    over: Option<Instant>,
    again: Instant,
}

/// How often a rumble that goes on is asked for again.
const AGAIN: Duration = Duration::from_secs(2);

impl Asked {
    /// What to do now. Once nobody wants the controllers any more, that is to stop what goes on.
    pub fn next(&mut self, line: &Line, now: Instant) -> Option<(u8, Ask)> {
        if !line.wanted() {
            let rumble = Rumble { motors: [0; 2], ..self.rumbles.pop()? };
            return Some((rumble.which, rumble.ask()));
        }
        while let Some((which, ask)) = line.asked() {
            let (motors, length, triggers) = match ask {
                Ask::Rumble(motors, length) => (motors, length, false),
                Ask::RumbleTriggers(motors, length) => (motors, length, true),
                _ => return Some((which, ask)),
            };
            let at = self.rumbles.iter().position(|rumble| (rumble.which, rumble.triggers) == (which, triggers));
            let mut rumble = at.map_or(Rumble { which, triggers, motors: [0; 2], over: None, again: now + AGAIN }, |at| self.rumbles.remove(at));
            let is_new = std::mem::replace(&mut rumble.motors, motors) != motors;
            if is_new {
                rumble.again = now + AGAIN;
            }
            rumble.over = now.checked_add(length);
            let ask = rumble.ask();
            if motors != [0; 2] {
                self.rumbles.push(rumble);
            }
            if is_new {
                return Some((which, ask));
            }
        }
        if let Some(at) = self.rumbles.iter().position(|rumble| rumble.over.is_some_and(|over| now >= over)) {
            let rumble = Rumble { motors: [0; 2], ..self.rumbles.remove(at) };
            return Some((rumble.which, rumble.ask()));
        }
        let rumble = self.rumbles.iter_mut().find(|rumble| now >= rumble.again)?;
        rumble.again = now + AGAIN;
        Some((rumble.which, rumble.ask()))
    }

    /// When there is something to do by itself.
    pub fn due(&self) -> Option<Instant> {
        self.rumbles.iter().flat_map(|rumble| [Some(rumble.again), rumble.over]).flatten().min()
    }

    /// One of the controllers has gone, and what was asked of it is no longer wanted.
    pub fn forget(&mut self, line: &Line, which: u8) {
        self.rumbles.retain(|rumble| rumble.which != which);
        if let Some(desk) = line.told.desks().get_mut(&line.key) {
            desk.asked.retain(|(of, _)| *of != which);
        }
    }
}

impl Rumble {
    fn ask(&self) -> Ask {
        let length = self.over.map_or(Duration::MAX, |over| over.saturating_duration_since(self.again - AGAIN));
        if self.triggers { Ask::RumbleTriggers(self.motors, length) } else { Ask::Rumble(self.motors, length) }
    }
}

/// See [`Line::changed`].
pub struct Changed(Arc<Told>);

impl Drop for Changed {
    fn drop(&mut self) {
        *self.0.changed.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        self.0.put_back.notify_all();
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.told.desks().remove(&self.key);
        self.tell(0, News::Gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;

    /// A rumble ends by itself, one that goes on is asked for again, and the last that is asked for counts.
    #[test]
    fn a_rumble_is_over_in_time() {
        let (reader, told, wanting) = Reader::new(Steam::default());
        let (line, mut asked, start) = (reader.line(), Asked::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        let rumble = |low, ms| told.ask((0, 0), Ask::Rumble([low, 0], Duration::from_millis(ms)));
        let mut next = |ms| match asked.next(&line, at(ms)) {
            Some((0, Ask::Rumble([low, 0], _))) => Some(low),
            None => None,
            other => panic!("{other:?}"),
        };
        rumble(1, 50);
        rumble(2, 2500);
        assert_eq!([next(0), next(0), next(1999), next(2000), next(2001)], [Some(2), None, None, Some(2), None]);
        rumble(2, 100);
        assert_eq!([next(2050), next(2149), next(2150), next(9000)], [None, None, Some(0), None]);
        rumble(3, 10_000);
        assert_eq!(next(9000), Some(3));
        assert_eq!(asked.due(), Some(at(11_000)));
        drop(wanting);
        let mut rest = || asked.next(&line, at(9001));
        assert_eq!([rest(), rest()].map(|ask| ask.is_some()), [true, false], "it is stopped");
    }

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
