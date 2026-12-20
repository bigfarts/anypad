//! What every system's module shares: each pad's state as last seen, and the events of what changed since. However a
//! module reads its pads, it says what one holds now ([`Pads::update`]), and this says what that changed.

use crate::gamepad::{Battery, Finger, Gamepad, Info, Sensed};
use crate::{Axis, Button, Event, EventKind, Id};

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

/// How many touchpads a pad may have, and how many fingers each may tell apart.
const TOUCHPADS: usize = 2;
const FINGERS: usize = 2;

/// One pad's state: the buttons held, each axis's value (sticks in `[-1, 1]` with up and left negative, triggers in
/// `[0, 1]`), the fingers on its touchpads, and its battery.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Pad {
    held: [bool; BUTTONS.len()],
    axes: [f32; AXES.len()],
    fingers: [[Option<Finger>; FINGERS]; TOUCHPADS],
    battery: Battery,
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

    pub fn finger(&self, touchpad: u8, finger: u8) -> Option<Finger> {
        *self.fingers.get(usize::from(touchpad))?.get(usize::from(finger))?
    }

    /// Put a finger on a touchpad, or take it off.
    #[cfg_attr(not(any(desktop, target_vendor = "apple")), allow(dead_code))]
    pub fn touch(&mut self, touchpad: usize, finger: usize, to: Option<Finger>) {
        self.fingers[touchpad][finger] = to.map(|at| Finger { x: at.x.clamp(0.0, 1.0), y: at.y.clamp(0.0, 1.0), pressure: at.pressure.clamp(0.0, 1.0) });
    }

    pub fn battery(&self) -> Battery {
        self.battery
    }

    #[cfg_attr(not(any(desktop, target_vendor = "apple")), allow(dead_code))]
    pub fn set_battery(&mut self, battery: Battery) {
        self.battery = battery;
    }

    /// This one's buttons and axes, with another's battery and the fingers on its touchpads.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub fn besides(self, other: &Pad) -> Pad {
        Pad { fingers: other.fingers, battery: other.battery, ..self }
    }

    /// What two halves hold together, each having nothing in the other's places. (The battery is the emptier one.)
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub fn join(&self, other: &Pad) -> Pad {
        Pad {
            held: std::array::from_fn(|at| self.held[at] || other.held[at]),
            axes: std::array::from_fn(|at| if self.axes[at] == 0.0 { other.axes[at] } else { self.axes[at] }),
            fingers: self.fingers,
            battery: if other.battery.percent < self.battery.percent { other.battery } else { self.battery },
        }
    }
}

/// The gamepads known, by the backend's own key for each (a controller's address, a device's id), the first that came
/// first, and the events not handed out yet.
pub(crate) struct Pads<K> {
    known: Vec<(K, Gamepad)>,
    next_id: u32,
    queue: Vec<Event>,
    /// Which of them have to be told whose they are.
    new_players: Vec<Id>,
}

impl<K> Default for Pads<K> {
    fn default() -> Self {
        Pads { known: Vec::new(), next_id: 0, queue: Vec::new(), new_players: Vec::new() }
    }
}

impl<K: Eq + Clone> Pads<K> {
    /// A gamepad that may be new: `Connected` if it is, with an [`Id`] never given before and its state at rest.
    pub fn connect(&mut self, key: &K, info: Info) -> Id {
        if let Some((_, known)) = self.known.iter().find(|(known, _)| known == key) {
            return known.id;
        }
        let id = Id(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        let player = info.player.or_else(|| self.free_player());
        self.known.push((key.clone(), Gamepad { id, player: None, info, pad: Pad::default(), asked: Vec::new() }));
        self.set_player(id, player);
        self.queue.push(Event { pad: id, kind: EventKind::Connected });
        id
    }

    /// The pad `key` is gone: `Disconnected`, if it was known.
    #[cfg_attr(not(phone), allow(dead_code))]
    pub fn disconnect(&mut self, key: &K) {
        self.retain(|known| known != key);
    }

    /// Every pad but those to keep is gone, the first that came first.
    pub fn retain(&mut self, keep: impl Fn(&K) -> bool) {
        let gone = self.known.extract_if(.., |(key, _)| !keep(key));
        self.queue.extend(gone.map(|(_, known)| Event { pad: known.id, kind: EventKind::Disconnected }));
    }

    #[cfg_attr(not(desktop), allow(dead_code))]
    pub fn has(&self, key: &K) -> bool {
        self.known.iter().any(|(known, _)| known == key)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Gamepad> {
        self.known.iter().map(|(_, known)| known)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Gamepad> {
        self.known.iter_mut().map(|(_, known)| known)
    }

    /// The keys there are.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.known.iter().map(|(key, _)| key)
    }

    /// The key of the one with an id.
    pub fn key(&self, id: Id) -> Option<&K> {
        self.known.iter().find(|(_, known)| known.id == id).map(|(key, _)| key)
    }

    /// The lowest number that no gamepad has.
    fn free_player(&self) -> Option<u8> {
        (0..u8::MAX).find(|player| self.known.iter().all(|(_, known)| known.player != Some(*player)))
    }

    /// Say whose one is. Another that was this player's has the lowest number that is free then.
    pub fn set_player(&mut self, id: Id, player: Option<u8>) {
        let at = |wanted: &dyn Fn(&Gamepad) -> bool| self.known.iter().position(|(_, known)| wanted(known));
        let Some(this) = at(&|known| known.id == id && known.player != player) else { return };
        let other = at(&|known| player.is_some() && known.player == player);
        self.known[this].1.player = player;
        self.new_players.push(id);
        if let Some(other) = other {
            self.known[other].1.player = None;
            self.known[other].1.player = self.free_player();
            self.new_players.push(self.known[other].1.id);
        }
    }

    /// Those that have to be told whose they are now. (A browser's and Android's can't be.)
    #[cfg_attr(not(any(desktop, target_vendor = "apple")), allow(dead_code))]
    pub fn new_players(&mut self) -> Vec<(K, Option<u8>)> {
        let new = std::mem::take(&mut self.new_players);
        self.known.iter().filter(|(_, known)| new.contains(&known.id)).map(|(key, known)| (key.clone(), known.player)).collect()
    }

    /// What a gamepad is has changed.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub fn set_info(&mut self, key: &K, info: Info) {
        self.known.iter_mut().filter(|(known, _)| known == key).for_each(|(_, known)| known.info = info.clone());
    }

    /// What one of a gamepad's sensors felt. (A browser has none.)
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    pub fn sense(&mut self, key: &K, sensed: Sensed) {
        if let Some((_, known)) = self.known.iter().find(|(known, _)| known == key) {
            self.queue.push(Event { pad: known.id, kind: EventKind::Sensed(sensed) });
        }
    }

    /// The pad `key` holds `now`: an event for each thing that changed.
    pub fn update(&mut self, key: &K, now: Pad) {
        let Some((_, Gamepad { id, pad: was, .. })) = self.known.iter_mut().find(|(known, _)| known == key) else { return };
        let mut say = |kind| self.queue.push(Event { pad: *id, kind });
        for button in BUTTONS {
            if now.held(button) != was.held(button) {
                say(if now.held(button) { EventKind::Pressed(button) } else { EventKind::Released(button) });
                was.set(button, now.held(button));
            }
        }
        for axis in AXES {
            let (value, before) = (now.axis(axis), was.axis(axis));
            let settled = value != before && (value == 0.0 || value.abs() == 1.0);
            if (value - before).abs() >= AXIS_EPSILON || settled {
                say(EventKind::Moved(axis, value));
                was.set_axis(axis, value);
            }
        }
        for (touchpad, (fingers, before)) in (0..).zip(now.fingers.iter().zip(&was.fingers)) {
            for (finger, (at, before)) in (0..).zip(fingers.iter().zip(before)) {
                match *at {
                    _ if at == before => {}
                    Some(at) => say(EventKind::Touched { touchpad, finger, at }),
                    None => say(EventKind::Lifted { touchpad, finger }),
                }
            }
        }
        was.fingers = now.fingers;
        if now.battery != was.battery {
            say(EventKind::Battery(now.battery));
            was.battery = now.battery;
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
            for key in come {
                pads.connect(key, Info::default());
            }
            assert_eq!(pads.new_players().len(), come.len());
            let mut numbers: Vec<(u32, u8)> = pads.known.iter().map(|(key, known)| (*key, known.player.unwrap())).collect();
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
        pads.connect(&7, Info::default());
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
        assert_eq!(pads.iter().next().unwrap().pad, pad);

        pads.disconnect(&7);
        pads.connect(&7, Info::default());
        let seen: Vec<(Id, bool)> = drain(&mut pads).into_iter().map(|e| (e.pad, matches!(e.kind, EventKind::Connected))).collect();
        assert_eq!(seen, [(Id(0), false), (Id(1), true)], "disconnected, then connected anew");
    }

    /// A game may say whose a gamepad is, and one it was another's moves on.
    #[test]
    fn a_player_has_one_gamepad() {
        let mut pads = Pads::<u32>::default();
        let ids = [5, 6].map(|key| pads.connect(&key, Info::default()));
        pads.new_players();
        pads.set_player(ids[0], Some(1));
        assert_eq!(pads.new_players(), [(5, Some(1)), (6, Some(0))]);
        pads.set_player(ids[0], Some(1));
        assert_eq!(pads.new_players(), []);
        pads.connect(&7, Info::default());
        assert_eq!(pads.new_players(), [(7, Some(2))]);
        pads.set_player(ids[1], None);
        assert_eq!(pads.new_players(), [(6, None)]);
    }

    #[test]
    fn fingers_come_and_go() {
        let mut pads = Pads::<u32>::default();
        pads.connect(&7, Info::default());
        pads.take();
        let mut pad = Pad::default();
        pad.touch(0, 1, Some(Finger { x: 0.5, y: 2.0, pressure: 1.0 }));
        let at = Finger { x: 0.5, y: 1.0, pressure: 1.0 };
        let mut kinds = |pad| {
            pads.update(&7, pad);
            pads.take().into_iter().map(|event| event.kind).collect::<Vec<_>>()
        };
        assert_eq!(kinds(pad), [EventKind::Touched { touchpad: 0, finger: 1, at }]);
        assert_eq!(kinds(pad), []);
        assert_eq!(kinds(Pad::default()), [EventKind::Lifted { touchpad: 0, finger: 1 }]);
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
