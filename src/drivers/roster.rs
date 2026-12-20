//! Which gamepads there are, by what the threads tell of the controllers. Mostly one is the other, but a controller
//! attached twice is one gamepad, and so are two halves. One that the system reads as a joystick of its own is left to
//! the HID driver it has here, if it has one.

use super::hid::Half;
use super::reader::{Key, News, Sent};
use super::renumbered::Renumbered;
use crate::Id;
use crate::devices::ids::*;
use crate::devices::{PadType, UsbId};
use crate::gamepad::{Ask, Info};
use crate::mapping::Mapping;
use crate::mapping::own::Own;
use crate::pads::{Pad, Pads};
use std::sync::Arc;

#[derive(Default)]
pub struct Roster {
    pub pads: Pads<Made>,
    /// Every controller with a driver, in the order they came.
    controllers: Vec<Controller>,
    /// The HID devices with a driver that may be the one for them, and whether it is.
    tried: Vec<(u64, (UsbId, PadType), bool)>,
    /// The game's and its players' own mappings, and the system's.
    own: Arc<Own>,
    known: &'static [Mapping],
    /// The gamepads read by a driver here that have one all the same.
    renumbered: Vec<(Made, Renumbered)>,
}

/// What a gamepad is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Of(Key),
    /// The left and the right one.
    OfTwo(Key, Key),
}

/// Which HID devices may be the same controller as one the system reads itself.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Twins {
    None,
    /// One with the id the system has for it.
    OfId(UsbId),
    /// Any of some types.
    OfTypes(&'static [PadType]),
    /// Any with one of these ids.
    OfIds(&'static [UsbId]),
}

impl Twins {
    pub fn have(self, (hid, pad_type): (UsbId, PadType)) -> bool {
        match self {
            Twins::None => false,
            Twins::OfTypes(types) => types.contains(&pad_type),
            Twins::OfIds(ids) => ids.contains(&hid),
            // (A system's driver may have an id of its own for all it drives, or for a controller on a receiver.)
            Twins::OfId((VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_XBOXGIP_CONTROLLER)) if pad_type == PadType::XboxOne => true,
            Twins::OfId((VENDOR_MICROSOFT, PRODUCT_XBOX360_XUSB_CONTROLLER))
                if hid.1 == PRODUCT_XBOX360_WIRELESS_RECEIVER || matches!(pad_type, PadType::Xbox360 | PadType::XboxOne) =>
            {
                true
            }
            Twins::OfId(id) => id == hid,
        }
    }
}

struct Controller {
    key: Key,
    info: Info,
    bluetooth: bool,
    serial: String,
    half: Option<Half>,
    /// What it holds, if it is there and is read here.
    pad: Option<Pad>,
    /// The other half, if it has one.
    partner: Option<Key>,
    /// Which HID devices it may be, if it is the system that reads it.
    by_system: Option<Twins>,
    /// Whether it was read here too, over HID. It is about to go as that has.
    was_twin: bool,
}

impl Roster {
    pub fn new(own: Arc<Own>, known: &'static [Mapping]) -> Roster {
        Roster { own, known, ..Roster::default() }
    }

    pub fn take(&mut self, Sent { key, news }: Sent) {
        let controller = |info: Box<Info>| Controller { key, info: *info, bluetooth: false, serial: String::new(), half: None, pad: None, partner: None, by_system: None, was_twin: false };
        match news {
            News::Tried { id, pad_type } => self.tried.push((key.0, (id, pad_type), false)),
            News::BySystem { info, twins } => {
                self.tried.retain(|(tried, ..)| *tried != key.0);
                self.controllers.push(Controller { by_system: Some(twins), ..controller(info) });
            }
            News::Found { info, bluetooth, serial, half } => {
                self.tried.iter_mut().filter(|(tried, ..)| *tried == key.0).for_each(|(.., found)| *found = true);
                if !bluetooth {
                    self.controllers.iter_mut().filter(|other| other.bluetooth && other.is(&serial)).for_each(|other| other.pad = None);
                }
                self.controllers.push(Controller { bluetooth, serial, half, ..controller(info) });
            }
            News::Is(info) => {
                if let Some(at) = self.controllers.iter().position(|controller| controller.key == key) {
                    self.controllers[at].info = *info;
                    for (made, _) in self.gamepads().iter().filter(|(made, _)| made.has(key)) {
                        let info = self.read(*made);
                        self.renumbered.iter_mut().filter(|(of, _)| of == made).for_each(|(_, renumbered)| renumbered.is(&info));
                        self.pads.set_info(made, self.info(*made));
                    }
                }
            }
            News::Sensed(sensed) => {
                if let Some((made, _)) = self.gamepads().iter().find(|(made, _)| made.has(key))
                    && let Some(controller) = self.here(key)
                {
                    let felt = match controller.half {
                        Some(half) if matches!(made, Made::Of(_)) => vec![half.felt_sideways(sensed)],
                        Some(half) => half.felt_of_two(sensed),
                        None => vec![sensed],
                    };
                    felt.into_iter().for_each(|sensed| self.pads.sense(made, sensed));
                }
                return;
            }
            News::Holds(pad) => {
                if let Some(at) = self.controllers.iter().position(|controller| controller.key == key)
                    && !self.is_twice(&self.controllers[at])
                {
                    self.controllers[at].pad = Some(pad);
                }
            }
            News::Away => self.controllers.iter_mut().filter(|controller| controller.key == key).for_each(|controller| controller.pad = None),
            News::Gone => {
                if let Some(at) = self.tried.iter().position(|(tried, ..)| *tried == key.0) {
                    let found = self.tried[at].2;
                    for at in 0..self.controllers.len() {
                        self.controllers[at].was_twin |= found && self.is_tried(&self.controllers[at]);
                    }
                    self.tried.remove(at);
                }
                self.controllers.retain(|controller| controller.key.0 != key.0);
            }
        }
        self.pair();
        self.show();
    }

    /// What something asked of a gamepad asks of each controller it is made of.
    pub fn asks(&self, pad: Id, what: Ask) -> Vec<(Key, Ask)> {
        match (self.pads.key(pad), what) {
            (None, _) => Vec::new(),
            (Some(Made::Of(key)), what) => vec![(*key, what)],
            // (The left one is the motor for low sounds, and the right one that for high ones.)
            (Some(Made::OfTwo(left, right)), Ask::Rumble([low, high], length)) => {
                vec![(*left, Ask::Rumble([low, 0], length)), (*right, Ask::Rumble([0, high], length))]
            }
            (Some(Made::OfTwo(..)), Ask::Send(_)) => Vec::new(),
            (Some(Made::OfTwo(left, right)), what) => vec![(*left, what.clone()), (*right, what)],
        }
    }

    /// Whose each controller is now, for those that haven't been told.
    pub fn new_players(&mut self) -> Vec<(Key, Option<u8>)> {
        let of = |(made, player)| match made {
            Made::Of(key) => [Some((key, player)), None],
            Made::OfTwo(left, right) => [Some((left, player)), Some((right, player))],
        };
        self.pads.new_players().into_iter().flat_map(of).flatten().collect()
    }

    /// What the controller holds, if there is one and no other.
    #[cfg(all(test, target_os = "linux"))]
    pub fn only(&self) -> Option<Pad> {
        let mut here = self.controllers.iter().filter_map(|controller| controller.pad);
        here.next().filter(|_| here.next().is_none())
    }

    /// How many the system reads itself, shown or not.
    #[cfg(all(test, target_os = "linux"))]
    pub fn by_system(&self) -> usize {
        self.controllers.iter().filter(|controller| controller.by_system.is_some()).count()
    }

    /// Whether a controller on Bluetooth is plugged in too. It is there twice then, and is read over USB.
    fn is_twice(&self, controller: &Controller) -> bool {
        controller.bluetooth && self.controllers.iter().any(|other| !other.bluetooth && other.is(&controller.serial))
    }

    /// Whether a driver here reads what the system reads as a joystick, or is about to see whether it does.
    fn is_tried(&self, controller: &Controller) -> bool {
        let Some(twins) = controller.by_system else { return false };
        self.tried.iter().any(|(key, hid, found)| {
            // (Flydigi's are read over HID only while their own program lets them, and are Xbox 360 controllers else.)
            let reads = || hid.0.0 != VENDOR_FLYDIGI_V2 || self.controllers.iter().any(|other| other.key.0 == *key && other.pad.is_some());
            twins.have(*hid) && (!found || reads())
        })
    }

    fn here(&self, key: Key) -> Option<&Controller> {
        self.controllers.iter().find(|controller| controller.key == key && controller.pad.is_some())
    }

    /// Part the halves that have lost their other one, and pair those that have none, the first that came first.
    fn pair(&mut self) {
        let alone: Vec<Key> = self.controllers.iter().filter(|c| c.pad.is_none() || c.partner.is_some_and(|other| self.here(other).is_none())).map(|c| c.key).collect();
        self.controllers.iter_mut().filter(|controller| alone.contains(&controller.key)).for_each(|controller| controller.partner = None);
        let free = |roster: &Roster, half| roster.controllers.iter().position(|c| c.half == Some(half) && c.partner.is_none() && c.pad.is_some());
        while let (Some(left), Some(right)) = (free(self, Half::Left), free(self, Half::Right)) {
            self.controllers[left].partner = Some(self.controllers[right].key);
            self.controllers[right].partner = Some(self.controllers[left].key);
        }
    }

    /// What the gamepads are made of, and what each holds.
    fn gamepads(&self) -> Vec<(Made, Pad)> {
        let gamepad = |controller: &Controller| {
            let pad = controller.pad.filter(|_| !controller.was_twin && !self.is_tried(controller))?;
            match (controller.half, controller.partner.and_then(|partner| self.here(partner))) {
                (Some(Half::Left), Some(right)) => Some((Made::OfTwo(controller.key, right.key), pad.join(&right.pad?))),
                (Some(Half::Right), Some(_)) => None,
                (Some(half), None) => Some((Made::Of(controller.key), half.sideways(&pad))),
                (None, _) => Some((Made::Of(controller.key), pad)),
            }
        };
        self.controllers.iter().filter_map(gamepad).collect()
    }

    /// What a gamepad is.
    fn info(&self, made: Made) -> Info {
        let info = self.read(made);
        match self.renumbered.iter().find(|(of, _)| *of == made) {
            Some((_, renumbered)) => renumbered.info(info),
            None => info,
        }
    }

    /// The same, without what a mapping makes of it.
    fn read(&self, made: Made) -> Info {
        let info = |key| self.here(key).map(|controller| (controller.half, &controller.info));
        match made {
            Made::Of(key) => match info(key) {
                Some((Some(half), info)) => half.alone(info),
                Some((None, info)) => info.clone(),
                None => Info::default(),
            },
            Made::OfTwo(left, right) => info(left).zip(info(right)).map(|((_, left), (_, right))| Half::both(left, right)).unwrap_or_default(),
        }
    }

    /// Bring the gamepads up to date with the controllers.
    fn show(&mut self) {
        let gamepads = self.gamepads();
        self.pads.retain(|key| gamepads.iter().any(|(one, _)| one == key));
        self.renumbered.retain(|(key, _)| gamepads.iter().any(|(one, _)| one == key));
        for (made, pad) in gamepads {
            if !self.pads.has(&made) {
                let info = self.read(made);
                // (The system's own joysticks have had theirs already.)
                if let Some(mapping) = self.own.find(self.known, info.guid).filter(|_| info.guid.driver() == b'h') {
                    self.renumbered.push((made, Renumbered::new(&info, mapping)));
                }
                self.pads.connect(&made, self.info(made));
            }
            let pad = match self.renumbered.iter_mut().find(|(of, _)| *of == made) {
                Some((_, renumbered)) => renumbered.pad(&pad),
                None => pad,
            };
            self.pads.update(&made, pad);
        }
    }
}

impl Made {
    fn has(self, controller: Key) -> bool {
        match self {
            Made::Of(key) => key == controller,
            Made::OfTwo(left, right) => left == controller || right == controller,
        }
    }
}

impl Controller {
    /// Whether it is the one with a serial number.
    fn is(&self, serial: &str) -> bool {
        !serial.is_empty() && self.serial == serial
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Button, EventKind, EventKind::*, Sensed, Sensor};

    fn pressed(button: Button) -> Pad {
        let mut pad = Pad::default();
        pad.set(button, true);
        pad
    }

    fn found(bluetooth: bool, serial: &str, half: Option<Half>) -> News {
        News::Found { info: Box::default(), bluetooth, serial: serial.into(), half }
    }

    fn by_system(id: UsbId) -> News {
        News::BySystem { info: Box::default(), twins: Twins::OfId(id) }
    }

    /// What was told, by the events.
    fn events(roster: &mut Roster) -> Vec<crate::Event> {
        roster.pads.take()
    }

    /// A controller plugged in while it is on Bluetooth is one gamepad, read over USB till it is unplugged.
    #[test]
    fn a_controller_attached_twice_is_one() {
        let mut roster = Roster::default();
        let mut take = |key, news| {
            roster.take(Sent { key: (key, 0), news });
            events(&mut roster).into_iter().map(|event| event.kind).collect::<Vec<_>>()
        };
        let holds = News::Holds;
        assert_eq!([take(1, found(true, "0102", None)), take(1, holds(Pad::default()))], [vec![], vec![Connected]]);
        assert_eq!([take(2, found(false, "0102", None)), take(2, holds(Pad::default()))], [[Disconnected], [Connected]]);
        assert_eq!(take(1, holds(pressed(Button::South))), []);
        assert_eq!(take(2, holds(pressed(Button::South))), [Pressed(Button::South)]);
        assert_eq!(take(2, News::Gone), [Disconnected]);
        assert_eq!(take(1, holds(Pad::default())), [Connected]);
    }

    /// Two Joy-Cons are one gamepad while both are there, and one is a gamepad held sideways.
    #[test]
    fn joy_cons_pair() {
        let mut roster = Roster::default();
        let mut take = |key, news| {
            roster.take(Sent { key: (key, 0), news });
            events(&mut roster).into_iter().map(|event| (event.pad.0, event.kind)).collect::<Vec<(u32, EventKind)>>()
        };
        for (key, half) in [(1, Half::Left), (2, Half::Left), (3, Half::Right)] {
            assert_eq!(take(key, found(true, "", Some(half))), []);
        }
        assert_eq!(take(1, News::Holds(pressed(Button::DPadLeft))), [(0, Connected), (0, Pressed(Button::South))]);
        assert_eq!(take(2, News::Holds(Pad::default())), [(1, Connected)]);
        assert_eq!(take(3, News::Holds(pressed(Button::East))), [(0, Disconnected), (2, Connected), (2, Pressed(Button::East)), (2, Pressed(Button::DPadLeft))]);
        // The first goes, so the second is the right one's.
        assert_eq!(take(1, News::Gone), [(1, Disconnected), (2, Disconnected), (3, Connected), (3, Pressed(Button::East))]);
        assert_eq!(take(2, News::Away), [(3, Disconnected), (4, Connected), (4, Pressed(Button::South))]);
    }

    /// Both halves of a gamepad are the same player's, and a controller that isn't shown is nobody's.
    #[test]
    fn players_are_the_gamepads() {
        let mut roster = Roster::default();
        let mut players = |key, half, holds| {
            roster.take(Sent { key: (key, 0), news: found(true, "", half) });
            if holds {
                roster.take(Sent { key: (key, 0), news: News::Holds(Pad::default()) });
            }
            roster.new_players().into_iter().map(|(key, player)| (key.0, player)).collect::<Vec<_>>()
        };
        assert_eq!(players(1, None, true), [(1, Some(0))]);
        assert_eq!(players(2, Some(Half::Left), true), [(2, Some(1))]);
        assert_eq!(players(3, None, false), []);
        assert_eq!(players(4, Some(Half::Right), true), [(2, Some(1)), (4, Some(1))]);
    }

    /// What the system reads as a joystick of its own is left to a HID driver, from before it has looked at it. It comes
    /// back if it is none of that driver's, and not while its device goes.
    #[test]
    fn a_joystick_is_left_to_its_driver() {
        let mut roster = Roster::default();
        let mut take = |key, news| {
            roster.take(Sent { key: (key, 0), news });
            events(&mut roster).into_iter().map(|event| event.kind).collect::<Vec<_>>()
        };
        let holds = || News::Holds(Pad::default());
        let (id, pad_type) = ((0x054c, 0x0ce6), PadType::Ps5);
        assert_eq!([take(1, by_system(id)), take(1, holds())], [vec![], vec![Connected]]);
        assert_eq!(take(2, News::Tried { id: (0x054c, 0x05c4), pad_type }), [], "another device");
        assert_eq!(take(3, News::Tried { id, pad_type }), [Disconnected]);
        assert_eq!(take(1, News::Holds(pressed(Button::South))), []);
        assert_eq!(take(3, News::Gone), [Connected, Pressed(Button::South)]);
        take(4, News::Tried { id, pad_type });
        assert_eq!([take(4, found(false, "", None)), take(4, holds())], [vec![], vec![Connected]]);
        assert_eq!([take(5, by_system(id)), take(5, holds())], [[], []], "one that came later");
        assert_eq!(take(4, News::Gone), [Disconnected]);
        assert_eq!([take(1, News::Gone), take(5, News::Gone)], [[], []]);
        assert_eq!([take(6, by_system(id)), take(6, holds())], [vec![], vec![Connected]], "attached again, where it can't be opened");
    }

    /// Each half of a pair does its part of a rumble, and feels for both.
    #[test]
    fn halves_do_their_part() {
        let mut roster = Roster::default();
        for (key, half) in [(1, Half::Left), (2, Half::Right)] {
            roster.take(Sent { key: (key, 0), news: found(true, "", Some(half)) });
            roster.take(Sent { key: (key, 0), news: News::Holds(Pad::default()) });
        }
        let pad = events(&mut roster).last().unwrap().pad;
        let length = std::time::Duration::from_secs(1);
        let asks = roster.asks(pad, Ask::Rumble([1, 2], length));
        assert_eq!(asks, [((1, 0), Ask::Rumble([1, 0], length)), ((2, 0), Ask::Rumble([0, 2], length))]);
        assert_eq!(roster.asks(Id(0), Ask::Sensors(true)), [], "it is gone");
        let felt = Sensed { sensor: Sensor::Gyroscope, felt: [1.0; 3], at: length };
        roster.take(Sent { key: (2, 0), news: News::Sensed(felt) });
        let sensors = |roster: &mut Roster| events(roster).into_iter().map(|event| event.kind).collect::<Vec<_>>();
        assert_eq!(sensors(&mut roster), [Sensed(felt), Sensed(crate::Sensed { sensor: Sensor::RightGyroscope, ..felt })]);
        roster.take(Sent { key: (1, 0), news: News::Sensed(felt) });
        assert_eq!(sensors(&mut roster), [Sensed(crate::Sensed { sensor: Sensor::LeftGyroscope, ..felt })]);
    }

    /// Each controller of a device comes and goes by itself, and all go with it.
    #[test]
    fn several_are_on_one_device() {
        let mut roster = Roster::default();
        let mut take = |which, news| {
            roster.take(Sent { key: (1, which), news });
            events(&mut roster).into_iter().map(|event| (event.pad.0, event.kind)).collect::<Vec<(u32, EventKind)>>()
        };
        (0..4).for_each(|which| assert_eq!(take(which, found(false, "", None)), []));
        assert_eq!(take(2, News::Holds(Pad::default())), [(0, Connected)]);
        assert_eq!(take(1, News::Holds(pressed(Button::South))), [(1, Connected), (1, Pressed(Button::South))]);
        assert_eq!(take(2, News::Away), [(0, Disconnected)]);
        assert_eq!(take(2, News::Holds(Pad::default())), [(2, Connected)]);
        assert_eq!(take(0, News::Gone), [(1, Disconnected), (2, Disconnected)]);
    }
}
