//! What every system's module shares: each pad's state as last seen, and the events of what changed since. However a
//! module reads its pads, it says what one holds now ([`Pads::update`]), and this says what that changed.

use crate::{Axis, Button, Event, EventKind, Id};
use std::collections::HashMap;

/// Every button, in the order their changes are emitted: [`Button`]'s own order, so a button's place here is its
/// discriminant (`tests`).
pub(crate) const BUTTONS: [Button; 26] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::Back,
    Button::Start,
    Button::Guide,
    Button::LeftStick,
    Button::RightStick,
    Button::LeftShoulder,
    Button::RightShoulder,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
    Button::Misc1,
    Button::Misc2,
    Button::Misc3,
    Button::Misc4,
    Button::Misc5,
    Button::Misc6,
    Button::RightPaddle1,
    Button::LeftPaddle1,
    Button::RightPaddle2,
    Button::LeftPaddle2,
    Button::Touchpad,
];

/// Every axis, in [`Axis`]'s own order.
pub(crate) const AXES: [Axis; 6] = [Axis::LeftX, Axis::LeftY, Axis::RightX, Axis::RightY, Axis::TriggerLeft, Axis::TriggerRight];

/// How much an axis must move before it counts as motion: a resting stick jitters in the last digits (the browser
/// backend's threshold). Coming to rest, or to an end, always counts.
const AXIS_EPSILON: f32 = 1.0 / 512.0;

/// One pad's state: the buttons held, and each axis's value (sticks in `[-1, 1]` with up and left negative,
/// triggers in `[0, 1]`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Pad {
    held: [bool; BUTTONS.len()],
    axes: [f32; AXES.len()],
}

impl Pad {
    pub fn held(&self, button: Button) -> bool {
        self.held[button as usize]
    }

    pub fn set(&mut self, button: Button, held: bool) {
        self.held[button as usize] = held;
    }

    pub fn axis(&self, axis: Axis) -> f32 {
        self.axes[axis as usize]
    }

    /// An axis's value, held to its range.
    pub fn set_axis(&mut self, axis: Axis, value: f32) {
        let low = if matches!(axis, Axis::TriggerLeft | Axis::TriggerRight) { 0.0 } else { -1.0 };
        self.axes[axis as usize] = value.clamp(low, 1.0);
    }

    /// What two halves hold together, each having nothing in the other's places.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub fn join(&self, other: &Pad) -> Pad {
        Pad {
            held: std::array::from_fn(|at| self.held[at] || other.held[at]),
            axes: std::array::from_fn(|at| if self.axes[at] == 0.0 { other.axes[at] } else { self.axes[at] }),
        }
    }
}

/// The pads known, by the backend's own key for each (a controller's address, a device's id), with their [`Id`]s
/// and state, and the events not handed out yet.
pub(crate) struct Pads<K> {
    known: HashMap<K, Known>,
    next_id: u32,
    queue: Vec<Event>,
}

struct Known {
    id: Id,
    /// Which player's it is, from 0: the lowest number that was free when it came.
    player: u8,
    pad: Pad,
}

impl<K> Default for Pads<K> {
    fn default() -> Self {
        Pads { known: HashMap::new(), next_id: 0, queue: Vec::new() }
    }
}

impl<K: std::hash::Hash + Eq + Clone> Pads<K> {
    /// The pad `key` is there: `Connected` if it is new, with an [`Id`] never given before and its state at rest.
    pub fn connect(&mut self, key: &K) -> Id {
        if let Some(known) = self.known.get(key) {
            return known.id;
        }
        let id = Id(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        let player = (0..u8::MAX).find(|player| self.known.values().all(|known| known.player != *player)).unwrap_or(u8::MAX);
        self.known.insert(key.clone(), Known { id, player, pad: Pad::default() });
        self.queue.push(Event { pad: id, kind: EventKind::Connected });
        id
    }

    /// The pad `key` is gone: `Disconnected`, if it was known.
    pub fn disconnect(&mut self, key: &K) {
        if let Some(Known { id, .. }) = self.known.remove(key) {
            self.queue.push(Event { pad: id, kind: EventKind::Disconnected });
        }
    }

    /// Every pad but those to keep is gone, the first that came first.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub fn retain(&mut self, keep: impl Fn(&K) -> bool) {
        let mut gone: Vec<(Id, K)> = self.known.iter().filter(|(key, _)| !keep(key)).map(|(key, known)| (known.id, key.clone())).collect();
        gone.sort_by_key(|(id, _)| id.0);
        gone.iter().for_each(|(_, key)| self.disconnect(key));
    }

    /// The state of the pad `key` as last seen (at rest for one not known).
    #[cfg_attr(not(any(android, test)), allow(dead_code))]
    pub fn state(&self, key: &K) -> Pad {
        self.known.get(key).map(|known| known.pad).unwrap_or_default()
    }

    /// Which player's each pad is, from 0. (A browser's and Android's can't be told.)
    #[cfg_attr(not(any(desktop, target_vendor = "apple")), allow(dead_code))]
    pub fn players(&self) -> impl Iterator<Item = (&K, u8)> {
        self.known.iter().map(|(key, known)| (key, known.player))
    }

    /// The pad `key` holds `now` (connected first if new): an event for each button and axis that changed.
    pub fn update(&mut self, key: &K, now: Pad) {
        let id = self.connect(key);
        let Some(Known { pad: was, .. }) = self.known.get_mut(key) else { return };
        for button in BUTTONS {
            if now.held(button) != was.held(button) {
                let kind = if now.held(button) { EventKind::Pressed(button) } else { EventKind::Released(button) };
                self.queue.push(Event { pad: id, kind });
                was.set(button, now.held(button));
            }
        }
        for axis in AXES {
            let (value, before) = (now.axis(axis), was.axis(axis));
            let settled = value != before && (value == 0.0 || value.abs() == 1.0);
            if (value - before).abs() >= AXIS_EPSILON || settled {
                self.queue.push(Event { pad: id, kind: EventKind::Moved(axis, value) });
                was.set_axis(axis, value);
            }
        }
    }

    /// The events not taken yet.
    pub fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.queue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(pads: &mut Pads<u32>) -> Vec<Event> {
        pads.take()
    }

    /// A button's and an axis's place in the arrays is their discriminant.
    #[test]
    fn the_orders_are_the_enums() {
        assert!(BUTTONS.iter().enumerate().all(|(at, b)| *b as usize == at));
        assert!(AXES.iter().enumerate().all(|(at, a)| *a as usize == at));
    }

    /// A new pad has the lowest number that is free, and keeps it.
    #[test]
    fn players_have_the_lowest_numbers() {
        let mut pads = Pads::<u32>::default();
        let mut numbers = |gone: &[u32], come: &[u32]| {
            gone.iter().for_each(|key| pads.disconnect(key));
            come.iter().for_each(|key| pads.update(key, Pad::default()));
            let mut numbers: Vec<(u32, u8)> = pads.players().map(|(key, player)| (*key, player)).collect();
            numbers.sort_unstable();
            numbers
        };
        assert_eq!(numbers(&[], &[5, 6, 7]), [(5, 0), (6, 1), (7, 2)]);
        assert_eq!(numbers(&[5, 6], &[]), [(7, 2)]);
        assert_eq!(numbers(&[], &[8, 9, 10]), [(7, 2), (8, 0), (9, 1), (10, 3)]);
    }

    /// A new pad is connected before its first change; each change is one edge; jitter under the threshold is no
    /// motion, but coming to rest is; a pad gone is disconnected, and one found again has a new id.
    #[test]
    fn changes_are_edges() {
        let mut pads = Pads::<u32>::default();
        let mut pad = Pad::default();
        pad.set(Button::South, true);
        pad.set_axis(Axis::LeftX, 0.5);
        pads.update(&7, pad);
        let kinds: Vec<EventKind> = drain(&mut pads).into_iter().map(|e| e.kind).collect();
        assert!(matches!(kinds[..], [EventKind::Connected, EventKind::Pressed(Button::South), EventKind::Moved(Axis::LeftX, value)] if value == 0.5));

        pads.update(&7, pad);
        assert!(drain(&mut pads).is_empty(), "nothing changed");

        pad.set_axis(Axis::LeftX, 0.5 + AXIS_EPSILON / 2.0);
        pads.update(&7, pad);
        assert!(drain(&mut pads).is_empty(), "jitter");

        pad.set(Button::South, false);
        pad.set_axis(Axis::LeftX, 0.0);
        pads.update(&7, pad);
        let kinds: Vec<EventKind> = drain(&mut pads).into_iter().map(|e| e.kind).collect();
        assert!(matches!(kinds[..], [EventKind::Released(Button::South), EventKind::Moved(Axis::LeftX, value)] if value == 0.0));
        assert_eq!(pads.state(&7), pad);

        pads.disconnect(&7);
        pads.update(&7, Pad::default());
        let seen: Vec<(Id, bool)> = drain(&mut pads).into_iter().map(|e| (e.pad, matches!(e.kind, EventKind::Connected))).collect();
        assert_eq!(seen, [(Id(0), false), (Id(1), true)], "disconnected, then connected anew");
    }

    /// Triggers stay in `[0, 1]`, sticks in `[-1, 1]`.
    #[test]
    fn axes_are_held_to_their_ranges() {
        let mut pad = Pad::default();
        pad.set_axis(Axis::TriggerLeft, -0.5);
        pad.set_axis(Axis::RightY, 2.0);
        assert_eq!((pad.axis(Axis::TriggerLeft), pad.axis(Axis::RightY)), (0.0, 1.0));
    }
}
