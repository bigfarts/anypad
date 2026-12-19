//! What a device is, by its vendor and product: the controllers known, and the devices with something particular
//! about them. (The lists are SDL's: `tools/import-sdl.py`.)

use super::ids::*;
use super::steam::Steam;
use std::collections::{HashMap, HashSet};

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
    /// One the list names and nothing asks about.
    Other,
}

impl Kind {
    fn named(name: &str) -> Kind {
        match name {
            "UnknownNonSteamController" => Kind::Unknown,
            "XBox360Controller" => Kind::Xbox360,
            "XBoxOneController" => Kind::XboxOne,
            "PS3Controller" => Kind::Ps3,
            "PS4Controller" => Kind::Ps4,
            "PS5Controller" => Kind::Ps5,
            "XInputPS4Controller" => Kind::XInputPs4,
            "SwitchProController" => Kind::SwitchPro,
            "SwitchInputOnlyController" => Kind::SwitchInputOnly,
            "XInputSwitchController" => Kind::XInputSwitch,
            "SteamController" | "SteamControllerV2" => Kind::SteamController,
            "SteamControllerNeptune" => Kind::SteamDeck,
            "SteamControllerTriton" => Kind::SteamTriton,
            _ => Kind::Other,
        }
    }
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

/// The devices with something particular about them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum List {
    /// Xbox One controllers from before the share button.
    OldXboxOne,
    /// Devices that say they are joysticks and are none.
    NoJoystick,
    GameCube,
    /// Mice that say they are joysticks too.
    RogMice,
    Wheel,
    /// Joysticks whose every axis rests at 0.
    ZeroCentered,
}

impl List {
    fn named(name: &str) -> Option<List> {
        Some(match name {
            "old_xboxone_controllers" => List::OldXboxOne,
            "blacklist_devices" => List::NoJoystick,
            "gamecube_devices" => List::GameCube,
            "rog_gamepad_mice" => List::RogMice,
            "wheel_devices" => List::Wheel,
            "zero_centered_devices" => List::ZeroCentered,
            _ => return None,
        })
    }
}

/// Every device known.
pub(super) struct Devices {
    system: System,
    controllers: HashMap<UsbId, (Kind, Option<&'static str>)>,
    lists: HashSet<(List, UsbId)>,
    steam: Steam,
}

impl Devices {
    pub fn new(system: System, steam: Steam) -> Devices {
        let mut controllers = HashMap::new();
        for row in rows(include_str!("../../../data/controllers.txt")) {
            let mut parts = row.splitn(4, ' ');
            let mut next = || parts.next();
            if let (Some(id), Some(kind)) = (usb_id(next(), next()), next()) {
                // (The first row for a device is the one that counts.)
                controllers.entry(id).or_insert((Kind::named(kind), next()));
            }
        }
        let mut lists = HashSet::new();
        let mut list = None;
        for row in rows(include_str!("../../../data/devices.txt")) {
            if let Some(name) = row.strip_prefix('[') {
                list = List::named(name.trim_end_matches(']'));
            } else if let (Some(list), Some((vendor, product))) = (list, row.split_once(' ')) {
                lists.extend(usb_id(Some(vendor), Some(product)).map(|id| (list, id)));
            }
        }
        Devices { system, controllers, lists, steam }
    }

    pub fn kind(&self, id: UsbId) -> Kind {
        self.controllers.get(&id).map_or(Kind::Unknown, |(kind, _)| *kind)
    }

    /// A better name than the device's own, if there is one.
    pub fn name(&self, id: UsbId) -> Option<&'static str> {
        self.controllers.get(&id)?.1
    }

    pub fn has(&self, list: List, id: UsbId) -> bool {
        self.lists.contains(&(list, id))
    }

    /// A gamepad's type by its ids and, for a few, its name. `shown` is the type it looks like to its player, where
    /// one made to look like another console's speaks Xbox's protocol.
    pub fn pad_type(&self, id: UsbId, name: Option<&str>, shown: bool) -> PadType {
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
            _ if shown && self.has(List::GameCube, id) => PadType::GameCube,
            _ => match self.kind(id) {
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

    /// Whether a device is one to pass over: no joystick at all, or one Steam reads for its games.
    pub fn ignored(&self, id: UsbId, version: u16, name: &str) -> bool {
        if self.has(List::NoJoystick, id) || self.has(List::RogMice, id) || self.no_gamepads_name(name) {
            return true;
        }
        let steams_own = match self.system {
            System::MacOs => (id, version) == ((VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), 0),
            _ => id == (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD),
        };
        if steams_own { !self.steam.gives_its_own } else { self.steam.has_taken(id) }
    }

    /// Whether a name is a touchpad's, a keyboard's or another device's that says it is a joystick.
    fn no_gamepads_name(&self, name: &str) -> bool {
        /// A controller's own other devices, as Linux's drivers name them.
        const LINUX_ENDS: [&str; 7] = [" Motion Sensors", " IMU", " Touchpad", " Accelerometer", " IR", " Motion Plus", " Nunchuk"];
        const STARTS: [&str; 2] = ["uinput-", "Mouse "];
        const ENDS: [&str; 2] = [" Pen", " Finger"];
        const ANYWHERE: [&str; 7] = ["Synaptics ", "Trackpad", "Clickpad", " Keyboard", " Laptop ", " LED ", " Thelio "];
        (self.system == System::Linux && LINUX_ENDS.iter().any(|end| name.ends_with(end)))
            || STARTS.iter().any(|start| name.starts_with(start))
            || ENDS.iter().any(|end| name.ends_with(end))
            // (Ipega's pads have keyboard modes, and say so.)
            || (!name.starts_with("PG-") && ANYWHERE.iter().any(|word| name.contains(word)))
    }
}

fn rows(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.lines().filter(|l| !l.is_empty() && !l.starts_with('#'))
}

fn usb_id(vendor: Option<&str>, product: Option<&str>) -> Option<UsbId> {
    let id = |text: &str| u16::from_str_radix(text, 16).ok();
    Some((id(vendor?)?, id(product?)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn devices(system: System) -> Devices {
        Devices::new(system, Steam::default())
    }

    #[test]
    fn the_controllers_are_read_whole() {
        let devices = devices(System::HERE);
        assert_eq!(rows(include_str!("../../../data/controllers.txt")).count(), 570);
        // (Two are in it twice.)
        assert_eq!(devices.controllers.len(), 568);
        assert_eq!(devices.kind((0x054c, 0x0ce6)), Kind::Ps5);
        assert_eq!(devices.kind((0x1532, 0x0401)), Kind::Ps4);
        assert_eq!(devices.kind((0x1234, 0x5678)), Kind::Unknown);
        // (Listed again as an Xbox One controller.)
        assert_eq!(devices.kind((0x0f0d, 0x00ed)), Kind::XInputPs4);
    }

    #[test]
    fn every_list_has_its_devices() {
        let devices = devices(System::HERE);
        for list in [List::OldXboxOne, List::NoJoystick, List::GameCube, List::RogMice, List::Wheel, List::ZeroCentered] {
            assert!(devices.lists.iter().any(|(of, _)| *of == list), "{list:?}");
        }
        assert!(devices.has(List::GameCube, (0x057e, 0x0337)));
        assert!(!devices.has(List::GameCube, (0x057e, 0x2009)));
    }

    #[test]
    fn names_that_are_no_gamepads() {
        let none = |system, name| devices(system).no_gamepads_name(name);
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
        let alone = devices(System::Linux);
        assert!(alone.ignored(steams, 0, "Steam Virtual Gamepad") && !alone.ignored(dualsense, 0, "DualSense"));
        let steam = Steam { gives_its_own: true, taken: vec![dualsense], left: Vec::new() };
        let under = Devices::new(System::Linux, steam);
        assert!(!under.ignored(steams, 0, "Steam Virtual Gamepad") && under.ignored(dualsense, 0, "DualSense"));
    }
}
