//! What a device is, by its vendor and product.

#[rustfmt::skip]
mod controllers;
#[rustfmt::skip]
pub(super) mod lists;
#[rustfmt::skip]
mod makers;

use super::ids::*;
use super::steam::Steam;
use controllers::CONTROLLERS;

/// A device's vendor and product.
pub(super) type UsbId = (u16, u16);

/// The system whose rules apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) enum System {
    Windows,
    MacOs,
    Linux,
}

impl System {
    pub const HERE: System = if cfg!(windows) {
        System::Windows
    } else if cfg!(target_os = "macos") {
        System::MacOs
    } else {
        System::Linux
    };
}

/// The kind of controller the list gives a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Unknown,
    Xbox360,
    XboxOne,
    Ps3,
    Ps4,
    Ps5,
    /// A PlayStation 4 pad that speaks Xbox's protocol.
    XInputPs4,
    SwitchPro,
    SwitchInputOnly,
    /// A Switch pad that speaks Xbox's protocol.
    XInputSwitch,
    SteamController,
    SteamDeck,
    SteamTriton,
}

/// A gamepad's type, as far as how it is read and mapped goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PadType {
    #[default]
    Standard,
    Xbox360,
    XboxOne,
    Ps3,
    Ps4,
    Ps5,
    SwitchPro,
    JoyConLeft,
    JoyConRight,
    JoyConPair,
    GameCube,
}

fn known(id: UsbId) -> Option<&'static (UsbId, Kind, Option<&'static str>)> {
    let at = CONTROLLERS.binary_search_by_key(&id, |(id, ..)| *id).ok()?;
    Some(&CONTROLLERS[at])
}

pub(super) fn kind(id: UsbId) -> Kind {
    known(id).map_or(Kind::Unknown, |(_, kind, _)| *kind)
}

/// A better name than the device's own, if there is one.
pub(super) fn name(id: UsbId) -> Option<&'static str> {
    known(id)?.2
}

/// A gamepad's type by its ids and, for a few, its name. `shown` is the type it looks like to its player, where
/// one made to look like another console's speaks Xbox's protocol.
pub(super) fn pad_type(id: UsbId, name: Option<&str>, shown: bool) -> PadType {
    let says = |text: &str| name.is_some_and(|n| n.contains(text));
    match id {
        (0, 0) => match name {
            Some("Lic Pro Controller" | "Nintendo Wireless Gamepad" | "Wireless Gamepad") => PadType::SwitchPro,
            _ => PadType::Standard,
        },
        (1, 1) => PadType::Standard,
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT | PRODUCT_NINTENDO_SWITCH2_JOYCON_LEFT) => PadType::JoyConLeft,
        // (A Nintendo Online NES controller has no type of its own.)
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT | PRODUCT_NINTENDO_SWITCH2_JOYCON_RIGHT) if says("NES Controller") => PadType::Standard,
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT | PRODUCT_NINTENDO_SWITCH2_JOYCON_RIGHT) => PadType::JoyConRight,
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP) if says("(L)") => PadType::JoyConLeft,
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP) if says("L+R") => PadType::JoyConPair,
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP) => PadType::JoyConRight,
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_PAIR | PRODUCT_NINTENDO_SWITCH2_JOYCON_PAIR) => PadType::JoyConPair,
        _ if shown && lists::GAMECUBE.contains(&id) => PadType::GameCube,
        _ => match kind(id) {
            Kind::Xbox360 => PadType::Xbox360,
            Kind::XboxOne => PadType::XboxOne,
            Kind::Ps3 => PadType::Ps3,
            Kind::Ps4 => PadType::Ps4,
            Kind::Ps5 => PadType::Ps5,
            Kind::XInputPs4 if shown => PadType::Ps4,
            Kind::SwitchPro | Kind::SwitchInputOnly => PadType::SwitchPro,
            Kind::XInputSwitch if shown => PadType::SwitchPro,
            Kind::XInputSwitch => PadType::Xbox360,
            _ => PadType::Standard,
        },
    }
}

/// A gamepad's type by its USB interface's class, subclass and protocol, which say so of one that speaks one of Xbox's
/// protocols. Its ids needn't be known then.
pub(super) fn pad_type_by_interface(vendor: u16, interface: Option<u8>, class: (u8, u8, u8)) -> Option<PadType> {
    match class {
        (0xff, 93, 1 | 129) if makers::XBOX_360.contains(&vendor) => Some(PadType::Xbox360),
        (0xff, 71, 208) if interface == Some(0) && makers::XBOX_ONE.contains(&vendor) => Some(PadType::XboxOne),
        _ => None,
    }
}

/// Which HID devices may be the same controller as one the system reads itself.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) enum Twins {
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

/// Whether a device is one to pass over: no joystick at all, or one Steam reads for its games.
pub(super) fn ignored(system: System, steam: &Steam, id: UsbId, version: u16, name: &str) -> bool {
    if lists::NO_JOYSTICK.contains(&id) || lists::ROG_MICE.contains(&id) || no_gamepads_name(system, name) {
        return true;
    }
    let steams_own = match system {
        System::MacOs => (id, version) == ((VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), 0),
        _ => id == (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD),
    };
    if steams_own { !steam.gives_its_own } else { steam.has_taken(id) }
}

/// Whether a name is a touchpad's, a keyboard's or another device's that says it is a joystick.
fn no_gamepads_name(system: System, name: &str) -> bool {
    /// A controller's own other devices, as Linux's drivers name them.
    const LINUX_ENDS: [&str; 7] = [" Motion Sensors", " IMU", " Touchpad", " Accelerometer", " IR", " Motion Plus", " Nunchuk"];
    const STARTS: [&str; 2] = ["uinput-", "Mouse "];
    const ENDS: [&str; 2] = [" Pen", " Finger"];
    const ANYWHERE: [&str; 7] = ["Synaptics ", "Trackpad", "Clickpad", " Keyboard", " Laptop ", " LED ", " Thelio "];
    (system == System::Linux && LINUX_ENDS.iter().any(|end| name.ends_with(end)))
        || STARTS.iter().any(|start| name.starts_with(start))
        || ENDS.iter().any(|end| name.ends_with(end))
        // (Ipega's pads have keyboard modes, and say so.)
        || (!name.starts_with("PG-") && ANYWHERE.iter().any(|word| name.contains(word)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controllers_are_found() {
        assert!(CONTROLLERS.is_sorted_by(|a, b| a.0 < b.0), "in order, each once");
        assert_eq!(kind((0x054c, 0x0ce6)), Kind::Ps5);
        assert_eq!(kind((0x1532, 0x0401)), Kind::Ps4);
        assert_eq!(kind((0x1234, 0x5678)), Kind::Unknown);
        // (SDL lists it again as an Xbox One controller.)
        assert_eq!(kind((0x0f0d, 0x00ed)), Kind::XInputPs4);
    }

    #[test]
    fn names_that_are_no_gamepads() {
        let none = no_gamepads_name;
        assert!(none(System::Linux, "DualSense Wireless Controller Touchpad"));
        assert!(!none(System::Windows, "DualSense Wireless Controller Touchpad"));
        assert!(none(System::MacOs, "Usb Keyboard Usb Keyboard Consumer Control"));
        assert!(!none(System::MacOs, "PG-9021 Keyboard"));
        assert!(!none(System::Linux, "Xbox Wireless Controller"));
    }

    /// Steam's own pad is passed over unless Steam gives it to the game, and the pads behind it unless it doesn't.
    #[test]
    fn a_pad_steam_has_taken_is_its_own() {
        let dualsense = (0x054c, 0x0ce6);
        let steams = (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD);
        let left = |steam: &Steam| [steams, dualsense].map(|id| !ignored(System::Linux, steam, id, 0, "A Pad"));
        assert_eq!(left(&Steam::default()), [false, true]);
        assert_eq!(left(&Steam { gives_its_own: true, taken: vec![dualsense], ..Steam::default() }), [true, false]);
    }
}
