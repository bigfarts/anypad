//! The rumbles that go on. Each is over after a while, and is asked for again and again till then, as some controllers
//! stop it by themselves.

use crate::gamepad::Ask;
use std::collections::BTreeMap;
use std::time::Duration;

/// By their gamepads, and whether each is the one in the triggers. The times are by any clock that only goes on.
pub(crate) struct Rumbles<K>(BTreeMap<(K, bool), Rumble>);

struct Rumble {
    motors: [u16; 2],
    over: Duration,
    again: Duration,
}

/// How often one that goes on is asked for again.
const AGAIN: Duration = Duration::from_secs(2);

impl<K> Default for Rumbles<K> {
    fn default() -> Self {
        Rumbles(BTreeMap::new())
    }
}

impl<K: Clone + Ord> Rumbles<K> {
    /// What to do at once about what is asked of a gamepad. (There is nothing to do if it shakes like that already.)
    pub fn ask(&mut self, of: K, ask: Ask, now: Duration) -> Option<Ask> {
        let (motors, length, triggers) = match ask {
            Ask::Rumble(motors, length) => (motors, length, false),
            Ask::RumbleTriggers(motors, length) => (motors, length, true),
            _ => return Some(ask),
        };
        let of = (of, triggers);
        let mut rumble = self.0.remove(&of).unwrap_or(Rumble { motors: [0; 2], over: now, again: now + AGAIN });
        let is_new = std::mem::replace(&mut rumble.motors, motors) != motors;
        if is_new {
            rumble.again = now + AGAIN;
        }
        rumble.over = now.saturating_add(length);
        let ask = rumble.ask(triggers, now);
        if motors != [0; 2] {
            self.0.insert(of, rumble);
        }
        is_new.then_some(ask)
    }

    /// What it is time to ask of one.
    pub fn next(&mut self, now: Duration) -> Option<(K, Ask)> {
        let (of, rumble) = self.0.iter_mut().find(|(_, rumble)| now >= rumble.over || now >= rumble.again)?;
        let (gamepad, triggers) = of.clone();
        if now >= rumble.over {
            return self.stop(&(gamepad, triggers));
        }
        rumble.again = now + AGAIN;
        let ask = rumble.ask(triggers, now);
        Some((gamepad, ask))
    }

    /// Stop the first that goes on. (iOS's stop as they are let go of.)
    #[cfg_attr(target_os = "ios", allow(dead_code))]
    pub fn stop_one(&mut self) -> Option<(K, Ask)> {
        let of = self.0.keys().next()?.clone();
        self.stop(&of)
    }

    fn stop(&mut self, of: &(K, bool)) -> Option<(K, Ask)> {
        let rumble = self.0.remove(of)?;
        Some((of.0.clone(), Rumble { motors: [0; 2], ..rumble }.ask(of.1, rumble.over)))
    }

    /// When there is something to ask by itself.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub fn due(&self) -> Option<Duration> {
        self.0.values().map(|rumble| rumble.again.min(rumble.over)).min()
    }

    /// A gamepad has gone.
    pub fn forget(&mut self, gamepad: &K) {
        self.0.retain(|(of, _), _| of != gamepad);
    }
}

impl Rumble {
    fn ask(&self, triggers: bool, now: Duration) -> Ask {
        let left = self.over.saturating_sub(now);
        if triggers { Ask::RumbleTriggers(self.motors, left) } else { Ask::Rumble(self.motors, left) }
    }
}
