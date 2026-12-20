//! The Xbox One's and Series X's controllers over Bluetooth. Over USB they don't speak HID ([`super::gip`]).

use super::controller::Said;
use super::descriptor::{Field, fields};
use super::plain::{Plain, run, wide, wide_triggers};
use super::{Controller, Kind, Listed, bytes, dpad, place, press, sticks};
use crate::{Axis, Button, Button::*};
use crate::devices::{PadType, UsbId, lists};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Info, Power};
use crate::pads::Pad;
use std::time::{Duration, Instant};

pub(super) const BLUETOOTH: Kind = Kind {
    may_be,
    run: |controller| {
        let id = controller.listed.id;
        let (elite, share) = (ELITE.contains(&id), !lists::OLD_XBOX_ONE.contains(&id));
        // (They have their reports as they do whatever system they talk to, but for Linux, which may put them together
        // anew, and says how.)
        let reports = match Described::new(fields(&controller.listed.descriptor), elite, share) {
            Some(described) => Reports::Described(described),
            None => Reports::Usual(Usual { elite, share, guide_apart: false }),
        };
        let more = [(elite, &PADDLES.map(|(_, button)| button)[..]), (share, &[Misc1])];
        let more: Vec<Button> = more.into_iter().filter(|(has, _)| *has).flat_map(|(_, buttons)| buttons).copied().collect();
        // (Other makers' triggers buzz at most.)
        let info = Info { rumble: true, trigger_rumble: id.0 == VENDOR_MICROSOFT, ..controller.info().with(&more) };
        run(controller, info, None, Bluetooth { reports, motors: Motors::new(Duration::from_millis(50)) })
    },
};

struct Bluetooth {
    reports: Reports,
    motors: Motors,
}

/// How its reports are read.
enum Reports {
    Usual(Usual),
    Described(Described),
}

impl Plain for Bluetooth {
    fn read(&mut self, report: &[u8], _: Duration, Said { pad, .. }: &mut Said) -> Option<()> {
        match &mut self.reports {
            Reports::Usual(reports) => reports.held(pad, report),
            Reports::Described(reports) => reports.held(pad, report),
        }
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        match ask {
            Ask::Rumble(..) => self.motors.take(&ask),
            Ask::RumbleTriggers(..) if controller.listed.id.0 == VENDOR_MICROSOFT => self.motors.take(&ask),
            _ => return,
        }
        self.wakes(controller);
    }

    fn wakes(&mut self, controller: &mut Controller) {
        if let Some([left, right, low, high]) = self.motors.next(controller) {
            // (For as long as it goes on, and so many times.)
            controller.send(&[0x03, 0x0f, left, right, low, high, 0xff, 0, 0xeb]);
        }
    }
}

/// A controller's four motors, which are told all at once, and not too often.
pub(super) struct Motors {
    /// The triggers', and then those for low and high sounds, in percent.
    strengths: [u8; 4],
    is_new: bool,
    /// How long they have to be left after they were told something, and till when that is.
    left_for: Duration,
    left_till: Option<Instant>,
}

impl Motors {
    pub fn new(left_for: Duration) -> Motors {
        Motors { strengths: [0; 4], is_new: false, left_for, left_till: None }
    }

    pub fn take(&mut self, ask: &Ask) {
        let (at, strengths) = match ask {
            Ask::RumbleTriggers(strengths, _) => (0, strengths),
            Ask::Rumble(strengths, _) => (2, strengths),
            _ => return,
        };
        self.strengths[at..at + 2].copy_from_slice(&strengths.map(|strength| (strength / 655) as u8));
        self.is_new = true;
    }

    /// What to tell them now, if it is new. If they have to be left yet, the controller wakes then.
    pub fn next(&mut self, controller: &mut Controller) -> Option<[u8; 4]> {
        if !self.is_new {
            return None;
        }
        let now = controller.now();
        if let Some(till) = self.left_till.filter(|till| now < *till) {
            controller.wakes = Some(till);
            return None;
        }
        (self.is_new, self.left_till) = (false, Some(now + self.left_for));
        Some(self.strengths)
    }
}

/// What its battery says of itself.
fn battery(said: u8) -> Battery {
    let power = if said & 0x0c == 0 { Power::Charging } else { Power::Battery };
    Battery { power, percent: Some([10, 40, 70, 100][usize::from(said & 3)]) }
}

const ELITE: [UsbId; 2] =
    [(VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLUETOOTH), (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLE)];

fn may_be(info: &Listed, pad_type: PadType) -> bool {
    // macOS's GameController has the others.
    let microsofts = matches!(
        info.id,
        (
            VENDOR_MICROSOFT,
            PRODUCT_XBOX_ONE_ADAPTIVE_BLUETOOTH
                | PRODUCT_XBOX_ONE_ADAPTIVE_BLE
                | PRODUCT_XBOX_ONE_S_REV1_BLUETOOTH
                | PRODUCT_XBOX_ONE_S_REV2_BLUETOOTH
                | PRODUCT_XBOX_ONE_S_REV2_BLE
                | PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLUETOOTH
                | PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLE
                | PRODUCT_XBOX_SERIES_X_BLE
        )
    );
    // (Windows has an interface of its own for them, however they are attached.)
    !cfg!(windows) && info.bluetooth && pad_type == PadType::XboxOne && (microsofts || !cfg!(target_os = "macos"))
}

const PADDLES: [(u8, Button); 4] = [(0x01, RightPaddle1), (0x02, RightPaddle2), (0x04, LeftPaddle1), (0x08, LeftPaddle2)];

struct Usual {
    /// Whether it has paddles.
    elite: bool,
    /// Whether it has a share button.
    share: bool,
    /// Whether it has said its guide button is in a report of its own.
    guide_apart: bool,
}

impl Usual {
    fn held(&mut self, pad: &mut Pad, report: &[u8]) -> Option<()> {
        if let [2, guide, ..] = report {
            self.guide_apart = true;
            press(pad, *guide, &[(0x01, Guide)]);
            return Some(());
        }
        if let [4, left, ..] = report {
            pad.set_battery(battery(*left));
            return Some(());
        }
        let [1, places @ .., around, first, second] = bytes::<16>(report, 0)? else { return None };
        sticks(pad, [0, 2, 4, 6].map(|at| wide([places[at], places[at + 1]])));
        wide_triggers(pad, [[places[8], places[9]], [places[10], places[11]]], 1023);
        // (It goes around from 1, and 0 is none.)
        dpad(pad, around.wrapping_sub(1));
        // The first Xbox One S's, whose guide button is always apart:
        let Some(&third) = report.get(16) else {
            press(pad, first, &[(0x01, South), (0x02, East), (0x04, West), (0x08, North)]);
            press(pad, first, &[(0x10, LeftShoulder), (0x20, RightShoulder), (0x40, Back), (0x80, Start)]);
            press(pad, second, &[(0x01, LeftStick), (0x02, RightStick)]);
            return Some(());
        };
        press(pad, first, &[(0x01, South), (0x02, East), (0x08, West), (0x10, North), (0x40, LeftShoulder), (0x80, RightShoulder)]);
        press(pad, second, &[(0x08, Start), (0x20, LeftStick), (0x40, RightStick)]);
        if !self.guide_apart {
            press(pad, second, &[(0x10, Guide)]);
        }
        // (Where one with a share button has that, one without may have its back button.)
        pad.set(Back, second & 0x04 != 0 || (!self.share && third & 0x01 != 0));
        pad.set(Misc1, self.share && third & 0x01 != 0);
        if self.elite {
            // Where the paddles are, and the profile in use, whose own buttons they are in any but the first.
            let (paddles, profile) = match report.len() {
                55 => (report[33], report[35]),
                39 => (report[17], report[19]),
                20 => (report[19], report[17]),
                _ => return Some(()),
            };
            let paddles = if profile == 0 { paddles } else { 0 };
            press(pad, paddles, &PADDLES);
        }
        Some(())
    }
}

/// What a field of a described report says.
#[derive(Clone, Copy)]
enum Says {
    Stick(Axis),
    Trigger(Axis),
    /// The d-pad, which goes around from 1.
    Around,
    Button(Button),
    /// One that also has a place among the buttons, which says nothing once this has.
    Apart(Button),
    /// Which profile is in use.
    Profile,
    Paddles,
    Battery,
}

/// Reports read by what their descriptor says they have.
struct Described {
    fields: Vec<(Field, Says)>,
    /// The buttons that have been pressed apart.
    apart: Vec<Button>,
    /// Whether the profile in use is the first, where the paddles are none of the other buttons.
    own: bool,
}

/// What the buttons are if there are twelve of them, or fifteen.
const TWELVE: [Option<Button>; 12] = [
    Some(South), Some(East), Some(West), Some(North), Some(LeftShoulder), Some(RightShoulder), Some(Back), Some(Start), Some(LeftStick),
    Some(RightStick), Some(Guide), None,
];
const FIFTEEN: [Option<Button>; 15] = [
    Some(South), Some(East), None, Some(West), Some(North), None, Some(LeftShoulder), Some(RightShoulder), None, None, Some(Back), Some(Start),
    Some(Guide), Some(LeftStick), Some(RightStick),
];

impl Described {
    /// Nothing if these aren't a gamepad's as these controllers have them.
    fn new(fields: Vec<Field>, elite: bool, share: bool) -> Option<Described> {
        use Axis::{LeftTrigger, LeftX, LeftY, RightTrigger, RightX, RightY};
        let first = fields.iter().position(|field| field.usage == (USAGEPAGE_BUTTON, 1))?;
        let follows = |(at, field): &(usize, &Field)| field.usage == (USAGEPAGE_BUTTON, *at as u16 + 1) && field.at == fields[first].at + at;
        let buttons: &[_] = match fields[first..].iter().enumerate().take_while(follows).count() {
            12 => &TWELVE,
            15 => &FIFTEEN,
            _ => return None,
        };
        let has = |usage| fields.iter().any(|field| field.usage == (USAGEPAGE_GENERIC_DESKTOP, usage));
        if !has(USAGE_GENERIC_X) || !has(USAGE_GENERIC_Y) {
            return None;
        }
        let says = |field: &Field| {
            Some(match (field.usage, field.bits) {
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_X), _) => Says::Stick(LeftX),
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_Y), _) => Says::Stick(LeftY),
                // (The right stick is either of these pairs, and the triggers are the other one or a car's pedals.)
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_Z), 16) | ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_RX), _) => Says::Stick(RightX),
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_RZ), 16) | ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_RY), _) => Says::Stick(RightY),
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_Z), 10) | ((USAGEPAGE_SIMULATION, USAGE_SIMULATION_BRAKE), _) => Says::Trigger(LeftTrigger),
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_RZ), 10) | ((USAGEPAGE_SIMULATION, USAGE_SIMULATION_ACCELERATOR), _) => Says::Trigger(RightTrigger),
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_HAT), _) => Says::Around,
                ((USAGEPAGE_BUTTON, number @ 1..), _) => Says::Button((*buttons.get(usize::from(number) - 1)?)?),
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_AC_BACK), _) => Says::Apart(Back),
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_AC_HOME), _) => Says::Apart(Guide),
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_RECORD), _) if share => Says::Button(Misc1),
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_ORDER_MOVIE), _) => Says::Profile,
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_ASSIGN_SELECTION), _) if elite => Says::Paddles,
                ((USAGEPAGE_DEVICE_CONTROLS, USAGE_DEVICE_CONTROLS_BATTERY_STRENGTH), _) => Says::Battery,
                _ => return None,
            })
        };
        let fields = fields.iter().filter_map(|field| Some((*field, says(field)?))).collect();
        Some(Described { fields, apart: Vec::new(), own: false })
    }

    fn held(&mut self, pad: &mut Pad, report: &[u8]) -> Option<()> {
        for (field, says) in &self.fields {
            let Some(said) = field.of(report) else { continue };
            match *says {
                Says::Stick(axis) => pad.set_axis(axis, place(said as i32 - 0x8000)),
                Says::Trigger(axis) => pad.set_axis(axis, said as f32 / 1023.0),
                Says::Around => dpad(pad, (said as u8).wrapping_sub(1)),
                Says::Button(button) if self.apart.contains(&button) => {}
                Says::Button(button) => pad.set(button, said != 0),
                Says::Apart(button) => {
                    if said != 0 && !self.apart.contains(&button) {
                        self.apart.push(button);
                    }
                    pad.set(button, said != 0);
                }
                Says::Profile => self.own = said == 0,
                Says::Battery => pad.set_battery(battery(said as u8)),
                Says::Paddles => press(pad, if self.own { said as u8 } else { 0 }, &PADDLES),
            }
        }
        Some(())
    }
}
