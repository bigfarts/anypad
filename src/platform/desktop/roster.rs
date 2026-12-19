//! Which gamepads there are, by what the threads tell of the controllers. Mostly one is the other, but a controller
//! attached twice is one gamepad, and so are two halves. One that the system reads as a joystick of its own is left to
//! the HID driver it has here, if it has one.

use crate::devices::{PadType, UsbId};
use super::hid::Half;
use crate::devices::ids::*;
use super::reader::{Key, News, Sent};
use crate::Event;
use crate::pads::{Pad, Pads};

#[derive(Default)]
pub(super) struct Roster {
    pads: Pads<Made>,
    /// Every controller with a driver, in the order they came.
    controllers: Vec<Controller>,
    /// The HID devices with a driver that may be the one for them, and whether it is.
    tried: Vec<(u64, (UsbId, PadType), bool)>,
}

/// What a gamepad is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Made {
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
    pub fn take(&mut self, Sent { key, news }: Sent) {
        let controller = Controller { key, bluetooth: false, serial: String::new(), half: None, pad: None, partner: None, by_system: None, was_twin: false };
        match news {
            News::Tried { id, pad_type } => self.tried.push((key.0, (id, pad_type), false)),
            News::BySystem { twins } => {
                self.tried.retain(|(tried, ..)| *tried != key.0);
                self.controllers.push(Controller { by_system: Some(twins), ..controller });
            }
            News::Found { bluetooth, serial, half } => {
                self.tried.iter_mut().filter(|(tried, ..)| *tried == key.0).for_each(|(.., found)| *found = true);
                if !bluetooth {
                    self.controllers.iter_mut().filter(|other| other.bluetooth && other.is(&serial)).for_each(|other| other.pad = None);
                }
                self.controllers.push(Controller { bluetooth, serial, half, ..controller });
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

    /// What has changed since the last time.
    pub fn events(&mut self) -> Vec<Event> {
        self.pads.take()
    }

    /// Which player's each controller is that a gamepad is made of.
    pub fn players(&self) -> Vec<(Key, u8)> {
        let of = |made: &Made, player| match *made {
            Made::Of(key) => [Some((key, player)), None],
            Made::OfTwo(left, right) => [Some((left, player)), Some((right, player))],
        };
        self.pads.players().flat_map(|(made, player)| of(made, player)).flatten().collect()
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

    /// Bring the gamepads up to date with the controllers.
    fn show(&mut self) {
        let gamepad = |controller: &Controller| {
            let pad = controller.pad.filter(|_| !controller.was_twin && !self.is_tried(controller))?;
            match (controller.half, controller.partner.and_then(|partner| self.here(partner))) {
                (Some(Half::Left), Some(right)) => Some((Made::OfTwo(controller.key, right.key), pad.join(&right.pad?))),
                (Some(Half::Right), Some(_)) => None,
                (Some(half), None) => Some((Made::Of(controller.key), half.sideways(&pad))),
                (None, _) => Some((Made::Of(controller.key), pad)),
            }
        };
        let gamepads: Vec<(Made, Pad)> = self.controllers.iter().filter_map(gamepad).collect();
        self.pads.retain(|key| gamepads.iter().any(|(one, _)| one == key));
        gamepads.iter().for_each(|(key, pad)| self.pads.update(key, *pad));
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
    use crate::{Button, EventKind, EventKind::*};

    fn pressed(button: Button) -> Pad {
        let mut pad = Pad::default();
        pad.set(button, true);
        pad
    }

    fn found(bluetooth: bool, serial: &str, half: Option<Half>) -> News {
        News::Found { bluetooth, serial: serial.into(), half }
    }

    /// A controller plugged in while it is on Bluetooth is one gamepad, read over USB till it is unplugged.
    #[test]
    fn a_controller_attached_twice_is_one() {
        let mut roster = Roster::default();
        let mut take = |key, news| {
            roster.take(Sent { key: (key, 0), news });
            roster.events().into_iter().map(|event| event.kind).collect::<Vec<_>>()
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
            roster.events().into_iter().map(|event| (event.pad.0, event.kind)).collect::<Vec<(u32, EventKind)>>()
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
            let mut players: Vec<(u64, u8)> = roster.players().into_iter().map(|(key, player)| (key.0, player)).collect();
            players.sort_unstable();
            players
        };
        assert_eq!(players(1, None, true), [(1, 0)]);
        assert_eq!(players(2, Some(Half::Left), true), [(1, 0), (2, 1)]);
        assert_eq!(players(3, None, false), [(1, 0), (2, 1)]);
        assert_eq!(players(4, Some(Half::Right), true), [(1, 0), (2, 1), (4, 1)]);
    }

    /// What the system reads as a joystick of its own is left to a HID driver, from before it has looked at it. It comes
    /// back if it is none of that driver's, and not while its device goes.
    #[test]
    fn a_joystick_is_left_to_its_driver() {
        let mut roster = Roster::default();
        let mut take = |key, news| {
            roster.take(Sent { key: (key, 0), news });
            roster.events().into_iter().map(|event| event.kind).collect::<Vec<_>>()
        };
        let holds = || News::Holds(Pad::default());
        let (id, pad_type) = ((0x054c, 0x0ce6), PadType::Ps5);
        assert_eq!([take(1, News::BySystem { twins: Twins::OfId(id) }), take(1, holds())], [vec![], vec![Connected]]);
        assert_eq!(take(2, News::Tried { id: (0x054c, 0x05c4), pad_type }), [], "another device");
        assert_eq!(take(3, News::Tried { id, pad_type }), [Disconnected]);
        assert_eq!(take(1, News::Holds(pressed(Button::South))), []);
        assert_eq!(take(3, News::Gone), [Connected, Pressed(Button::South)]);
        take(4, News::Tried { id, pad_type });
        assert_eq!([take(4, found(false, "", None)), take(4, holds())], [vec![], vec![Connected]]);
        assert_eq!([take(5, News::BySystem { twins: Twins::OfId(id) }), take(5, holds())], [[], []], "one that came later");
        assert_eq!(take(4, News::Gone), [Disconnected]);
        assert_eq!([take(1, News::Gone), take(5, News::Gone)], [[], []]);
        assert_eq!([take(6, News::BySystem { twins: Twins::OfId(id) }), take(6, holds())], [vec![], vec![Connected]], "attached again, where it can't be opened");
    }

    /// Each controller of a device comes and goes by itself, and all go with it.
    #[test]
    fn several_are_on_one_device() {
        let mut roster = Roster::default();
        let mut take = |which, news| {
            roster.take(Sent { key: (1, which), news });
            roster.events().into_iter().map(|event| (event.pad.0, event.kind)).collect::<Vec<(u32, EventKind)>>()
        };
        (0..4).for_each(|which| assert_eq!(take(which, found(false, "", None)), []));
        assert_eq!(take(2, News::Holds(Pad::default())), [(0, Connected)]);
        assert_eq!(take(1, News::Holds(pressed(Button::South))), [(1, Connected), (1, Pressed(Button::South))]);
        assert_eq!(take(2, News::Away), [(0, Disconnected)]);
        assert_eq!(take(2, News::Holds(Pad::default())), [(2, Connected)]);
        assert_eq!(take(0, News::Gone), [(1, Disconnected), (2, Disconnected)]);
    }
}
