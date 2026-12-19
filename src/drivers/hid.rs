//! Controllers read over HID, each kind by a driver of its own, and each controller on a thread of its own
//! ([`controller`]).

#[cfg(test)]
mod against_sdl;
mod controller;
mod descriptor;
mod eight_bit_do;
mod flydigi;
mod gamecube;
mod gip;
mod hori;
mod plain;
mod playstation;
mod playstation3;
mod shield;
mod sinput;
mod steam_controller;
mod switch;
mod switch2;
mod xbox360;
mod xbox_one;
mod zuiki;

#[cfg(all(test, target_os = "linux"))]
pub use controller::bench::answer;
pub use controller::{Device, LONGEST};
#[cfg(not(target_os = "linux"))]
pub use controller::Otherwise;
#[cfg(target_os = "linux")]
pub use descriptor::usages;
pub use switch::Half;

use crate::devices::{self, PadType, UsbId};
use crate::devices::ids::*;
use crate::gamepad::{Connection, Info, Labels};
use crate::mapping::guid::{Guid, bus};
use crate::pads::{AXES, Pad};
use crate::{Axis, Button};
use controller::{Controller, Gone};
use descriptor::Usage;
use std::time::Duration;

/// Every kind of controller with a driver, in the order they are asked.
const DRIVERS: [&Kind; 23] = [
    &gamecube::ADAPTER,
    &gamecube::EVORETRO,
    &plain::LUNA,
    &shield::SHIELD,
    &playstation3::DUALSHOCK_3,
    &playstation3::OTHERS,
    &playstation::DUALSHOCK_4,
    &playstation::DUALSENSE,
    &plain::STADIA,
    &steam_controller::FIRST,
    &hori::HORI,
    &steam_controller::DECK,
    &steam_controller::SECOND,
    &switch::SWITCH,
    &switch2::SWITCH_2,
    &xbox360::WIRED,
    &xbox360::WIRELESS,
    &gip::GIP,
    &xbox_one::BLUETOOTH,
    &eight_bit_do::EIGHT_BIT_DO,
    &flydigi::FLYDIGI,
    &sinput::SINPUT,
    &zuiki::ZUIKI,
];

/// A kind of controller.
struct Kind {
    /// Whether a device may be one, before it is opened.
    may_be: fn(&Listed, PadType) -> bool,
    /// Its driver, which is through at once with a device that is none after all.
    run: fn(&mut Controller) -> Result<(), Gone>,
}

/// How long a controller just attached is left before it is opened: it may not answer yet.
const SETTLES: Duration = Duration::from_millis(10);

/// How long a controller that always has something to say may say nothing before it is looked after.
const QUIET: Duration = Duration::from_millis(500);

/// How long one that always has something to say may take to, at first.
const FIRST: Duration = Duration::from_millis(100);

/// The pull of the earth, in m/s².
const GRAVITY: f32 = 9.806_65;

/// A HID device, as its system lists it.
#[derive(Clone, Debug, Default)]
pub struct Listed {
    pub id: UsbId,
    pub version: u16,
    pub bluetooth: bool,
    /// Which of its USB device's interfaces it is, if the system knows.
    pub interface: Option<u8>,
    /// That interface's class, subclass and protocol; zeros if the system doesn't know.
    pub class: (u8, u8, u8),
    /// Whether the 360Controller driver has it, which turns its sticks' vertical axes around (macOS).
    pub driver_360: bool,
    /// What it says it is, which may be several things; nothing if the system doesn't know.
    pub usages: Vec<Usage>,
    /// What it says its reports have, if the system hands that over.
    pub descriptor: Vec<u8>,
    pub maker: String,
    pub product: String,
    pub serial: String,
}

impl Listed {
    pub fn name(&self) -> String {
        devices::full_name(self.id, &self.maker, &self.product)
    }

    /// What a gamepad is that a driver here reads, as far as its system says. It has at least the usual buttons.
    fn info(&self, pad_type: PadType) -> Info {
        use Button::*;
        let (name, (vendor, product)) = (self.name(), self.id);
        // (One that speaks another's protocol is what it looks like.)
        let pad_type = Some(devices::pad_type(self.id, Some(&name), true)).filter(|shown| *shown != PadType::Standard).unwrap_or(pad_type);
        let bus = if self.bluetooth { bus::BLUETOOTH } else { bus::USB };
        Info {
            pad_type,
            vendor,
            product,
            version: self.version,
            serial: (!self.serial.is_empty()).then(|| self.serial.clone()),
            connection: if self.bluetooth { Connection::Wireless } else { Connection::Wired },
            guid: Guid::new(bus, (vendor, product, self.version), Some(&self.maker), Some(&self.product), b'h', 0),
            buttons: vec![
                South, East, West, North, Back, Start, Guide, LeftStick, RightStick, LeftShoulder, RightShoulder, DPadUp, DPadDown, DPadLeft, DPadRight,
            ],
            axes: AXES.to_vec(),
            labels: Labels::of(pad_type),
            name,
            ..Info::default()
        }
    }

    fn pad_type(&self) -> PadType {
        pad_type_by_interface(self.id.0, self.interface, self.class).unwrap_or_else(|| devices::pad_type(self.id, Some(&self.name()), false))
    }

    /// Whether it says it is a joystick, which the system may read itself.
    #[cfg(windows)]
    pub fn is_joystick(&self) -> bool {
        self.usages.iter().any(|usage| is_joystick(*usage))
    }

    /// Whether it says it is something to play with that a driver may be for. Nothing else is opened: macOS asks its user
    /// before a program may read a keyboard.
    pub fn for_games(&self) -> bool {
        self.usages.is_empty() || self.usages.iter().any(|usage| self.is_for_games(*usage))
    }

    fn is_for_games(&self, (page, usage): Usage) -> bool {
        match self.id.0 {
            _ if page == 0 => matches!(usage, 0 | USAGE_GENERIC_JOYSTICK | USAGE_GENERIC_GAMEPAD | USAGE_GENERIC_MULTIAXISCONTROLLER),
            // (These say they are something of their own, beside their mouse and keyboard. Over Bluetooth it is all one.)
            VENDOR_VALVE => {
                let mouse = page == USAGEPAGE_GENERIC_DESKTOP && matches!(usage, USAGE_GENERIC_KEYBOARD | USAGE_GENERIC_MOUSE);
                !mouse || (self.bluetooth && !cfg!(windows))
            }
            VENDOR_FLYDIGI_V1 | VENDOR_FLYDIGI_V2 => page == USAGEPAGE_VENDOR_FLYDIGI,
            // (It says it is for games, and not what.)
            VENDOR_NINTENDO if self.id.1 == PRODUCT_NINTENDO_GAMECUBE_ADAPTER => true,
            _ => is_joystick((page, usage)),
        }
    }
}

/// A gamepad's type by its USB interface's class, subclass and protocol, which say so of one that speaks one of Xbox's
/// protocols. Its ids needn't be known then.
pub fn pad_type_by_interface(vendor: u16, interface: Option<u8>, class: (u8, u8, u8)) -> Option<PadType> {
    match class {
        (0xff, 93, 1 | 129) if super::makers::XBOX_360.contains(&vendor) => Some(PadType::Xbox360),
        (0xff, 71, 208) if interface == Some(0) && super::makers::XBOX_ONE.contains(&vendor) => Some(PadType::XboxOne),
        _ => None,
    }
}

pub fn is_joystick((page, usage): Usage) -> bool {
    page == USAGEPAGE_GENERIC_DESKTOP && matches!(usage, USAGE_GENERIC_JOYSTICK | USAGE_GENERIC_GAMEPAD | USAGE_GENERIC_MULTIAXISCONTROLLER)
}

/// `N` of a report's bytes, if it has them.
fn bytes<const N: usize>(report: &[u8], at: usize) -> Option<[u8; N]> {
    report.get(at..at + N)?.try_into().ok()
}

/// A number of two bytes, or 0 if there is none there.
fn number(report: &[u8], at: usize) -> f32 {
    bytes(report, at).map_or(0.0, |number| f32::from(i16::from_le_bytes(number)))
}

/// Strengths in a byte each.
fn coarse(motors: [u16; 2]) -> [u8; 2] {
    motors.map(|strength| (strength >> 8) as u8)
}

/// Numbers of 12 bits each, two in three bytes.
fn twelves<const N: usize>(packed: &[u8]) -> [u16; N] {
    std::array::from_fn(|at| {
        let [low, middle, high] = std::array::from_fn(|byte| u16::from(packed[at / 2 * 3 + byte]));
        if at % 2 == 0 { low | (middle & 0x0f) << 8 } else { middle >> 4 | high << 4 }
    })
}

/// Where a stick is that says so in a byte, whose middle is between 127 and 128.
fn stick(byte: u8) -> f32 {
    (f32::from(byte) * 257.0 - 32768.0) / 32767.0
}

/// CRC-32, as Bluetooth's reports end in.
fn crc32(data: impl IntoIterator<Item = u8>) -> u32 {
    !data.into_iter().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| if crc & 1 != 0 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 })
    })
}

/// Where a stick is, by how far it is from its middle in 32767ths.
fn place(from_middle: i32) -> f32 {
    from_middle as f32 / 32767.0
}

const STICKS: [Axis; 4] = [Axis::LeftX, Axis::LeftY, Axis::RightX, Axis::RightY];
const TRIGGERS: [Axis; 2] = [Axis::TriggerLeft, Axis::TriggerRight];

fn sticks(pad: &mut Pad, places: [f32; 4]) {
    STICKS.into_iter().zip(places).for_each(|(axis, place)| pad.set_axis(axis, place));
}

/// Triggers that say where they are in a byte.
fn triggers(pad: &mut Pad, places: [u8; 2]) {
    TRIGGERS.into_iter().zip(places).for_each(|(axis, place)| pad.set_axis(axis, f32::from(place) / 255.0));
}

/// Triggers that are only pressed or not.
fn trigger_buttons(pad: &mut Pad, pressed: [bool; 2]) {
    TRIGGERS.into_iter().zip(pressed).for_each(|(axis, pressed)| pad.set_axis(axis, f32::from(u8::from(pressed))));
}

/// Press the buttons whose bits a byte has.
fn press(pad: &mut Pad, byte: u8, buttons: &[(u8, Button)]) {
    buttons.iter().for_each(|(bit, button)| pad.set(*button, byte & bit != 0));
}

/// Press a d-pad that says which of eight ways it is pressed, around from up. Any other number is none.
fn dpad(pad: &mut Pad, around: u8) {
    pad.set(Button::DPadUp, matches!(around, 7 | 0 | 1));
    pad.set(Button::DPadRight, matches!(around, 1..=3));
    pad.set(Button::DPadDown, matches!(around, 3..=5));
    pad.set(Button::DPadLeft, matches!(around, 5..=7));
}

/// A number's hex digits.
fn digits(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A serial number that is an address's digits, with its dashes.
fn in_pairs(serial: &str) -> String {
    if serial.len() != 12 || !serial.is_ascii() {
        return serial.into();
    }
    serial.as_bytes().chunks(2).map(String::from_utf8_lossy).collect::<Vec<_>>().join("-")
}

/// An address as a serial number.
fn address(bytes: impl IntoIterator<Item = u8>) -> String {
    bytes.into_iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join("-")
}

/// An Xbox One controller's hello, and what it answers when it is asked what it is.
#[cfg(all(test, target_os = "linux"))]
pub fn gip_says() -> (Vec<u8>, Vec<(String, Vec<u8>)>) {
    (gip::tests::hello([1, 2]), gip::tests::says_it_is("Windows.Xbox.Input.Gamepad", &[]))
}

/// What Linux says the reports of one over Bluetooth have.
#[cfg(all(test, target_os = "linux"))]
pub fn described_xbox_one() -> Vec<u8> {
    against_sdl::described_xbox_one()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn buttons(pad: &Pad) -> Vec<Button> {
        crate::pads::BUTTONS.into_iter().filter(|button| pad.held(*button)).collect()
    }

    #[test]
    fn the_crc_is_the_usual_one() {
        assert_eq!(crc32(*b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn a_stick_goes_from_end_to_end() {
        assert_eq!((stick(0).max(-1.0), stick(255)), (-1.0, 1.0));
        assert!(stick(127) < 0.0 && stick(128) > 0.0 && stick(128) < 0.01);
    }

    #[test]
    fn the_dpad_goes_around() {
        use Button::{DPadDown as Down, DPadLeft as Left, DPadRight as Right, DPadUp as Up};
        let around: [&[Button]; 9] = [&[Up], &[Up, Right], &[Right], &[Down, Right], &[Down], &[Down, Left], &[Left], &[Up, Left], &[]];
        for (at, directions) in (0..).zip(around) {
            let mut pad = Pad::default();
            dpad(&mut pad, at);
            assert_eq!(buttons(&pad), directions);
        }
    }

    #[test]
    fn only_what_is_for_games_is_read() {
        let usage = |id, usage| Listed { id, usages: vec![usage], ..Listed::default() }.for_games();
        assert!(Listed { id: (VENDOR_SONY, 1), usages: vec![(1, 6), (1, 5)], ..Listed::default() }.for_games());
        assert!(usage((VENDOR_SONY, 1), (1, 5)) && usage((VENDOR_SONY, 1), (0, 0)));
        assert!(!usage((VENDOR_SONY, 1), (1, 6)) && !usage((VENDOR_SONY, 1), (0xff00, 5)));
        assert!(usage((VENDOR_VALVE, 1), (0xff00, 1)) && !usage((VENDOR_VALVE, 1), (1, 6)) && !usage((VENDOR_VALVE, 1), (1, 2)));
        assert!(usage((VENDOR_FLYDIGI_V2, 1), (USAGEPAGE_VENDOR_FLYDIGI, 1)) && !usage((VENDOR_FLYDIGI_V2, 1), (1, 5)));
    }
}
