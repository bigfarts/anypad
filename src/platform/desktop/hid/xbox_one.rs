//! The Xbox One's and Series X's controllers over Bluetooth. Over USB they don't speak HID ([`super::gip`]).

use super::plain::{run, wide, wide_triggers};
use super::descriptor::{Field, fields};
use super::{Info, Kind, bytes, dpad, place, press, sticks};
use crate::{Axis, Button, Button::*};
use crate::platform::desktop::devices::{PadType, UsbId, lists};
use crate::platform::desktop::ids::*;
use crate::platform::pads::Pad;

pub(super) const BLUETOOTH: Kind = Kind {
    may_be,
    run: |controller| {
        let id = controller.info.id;
        let (elite, share) = (ELITE.contains(&id), !lists::OLD_XBOX_ONE.contains(&id));
        // (They have their reports as they do whatever system they talk to, but for Linux, which may put them together
        // anew, and says how.)
        if let Some(mut described) = Described::new(fields(&controller.info.descriptor), elite, share) {
            return run(controller, None, None, |pad, report| described.held(pad, report));
        }
        let mut reports = Reports { elite, share, guide_apart: false };
        run(controller, None, None, |pad, report| reports.held(pad, report))
    },
};

const ELITE: [UsbId; 2] =
    [(VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLUETOOTH), (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLE)];

fn may_be(info: &Info, pad_type: PadType) -> bool {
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

struct Reports {
    /// Whether it has paddles.
    elite: bool,
    /// Whether it has a share button.
    share: bool,
    /// Whether it has said its guide button is in a report of its own.
    guide_apart: bool,
}

impl Reports {
    fn held(&mut self, pad: &mut Pad, report: &[u8]) -> Option<()> {
        if let [2, guide, ..] = report {
            self.guide_apart = true;
            press(pad, *guide, &[(0x01, Guide)]);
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
        use Axis::{LeftX, LeftY, RightX, RightY, TriggerLeft, TriggerRight};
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
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_Z), 10) | ((USAGEPAGE_SIMULATION, USAGE_SIMULATION_BRAKE), _) => Says::Trigger(TriggerLeft),
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_RZ), 10) | ((USAGEPAGE_SIMULATION, USAGE_SIMULATION_ACCELERATOR), _) => Says::Trigger(TriggerRight),
                ((USAGEPAGE_GENERIC_DESKTOP, USAGE_GENERIC_HAT), _) => Says::Around,
                ((USAGEPAGE_BUTTON, number @ 1..), _) => Says::Button((*buttons.get(usize::from(number) - 1)?)?),
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_AC_BACK), _) => Says::Apart(Back),
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_AC_HOME), _) => Says::Apart(Guide),
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_RECORD), _) if share => Says::Button(Misc1),
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_ORDER_MOVIE), _) => Says::Profile,
                ((USAGEPAGE_CONSUMER, USAGE_CONSUMER_ASSIGN_SELECTION), _) if elite => Says::Paddles,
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
                Says::Paddles => press(pad, if self.own { said as u8 } else { 0 }, &PADDLES),
            }
        }
        Some(())
    }
}
