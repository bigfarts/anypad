//! What a device is, by its vendor and product.

#[rustfmt::skip]
mod controllers;
#[rustfmt::skip]
pub mod lists;
#[rustfmt::skip]
pub mod ids;

use ids::*;
use controllers::CONTROLLERS;

/// A device's vendor and product.
pub type UsbId = (u16, u16);

/// The system whose rules apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub enum System {
    Windows,
    MacOs,
    Linux,
    Android,
}

impl System {
    pub const HERE: System = if cfg!(windows) {
        System::Windows
    } else if cfg!(target_os = "macos") {
        System::MacOs
    } else if cfg!(target_os = "android") {
        System::Android
    } else {
        System::Linux
    };
}

/// The kind of controller the list gives a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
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
pub enum PadType {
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

impl PadType {
    /// What SDL calls each, but for those it doesn't know the type of.
    const NAMES: [(&str, PadType); 11] = [
        ("standard", PadType::Standard),
        ("xbox360", PadType::Xbox360),
        ("xboxone", PadType::XboxOne),
        ("ps3", PadType::Ps3),
        ("ps4", PadType::Ps4),
        ("ps5", PadType::Ps5),
        ("switchpro", PadType::SwitchPro),
        ("joyconleft", PadType::JoyConLeft),
        ("joyconright", PadType::JoyConRight),
        ("joyconpair", PadType::JoyConPair),
        ("gamecube", PadType::GameCube),
    ];

    /// The one SDL calls so.
    pub(crate) fn parse(name: &str) -> Option<PadType> {
        Self::NAMES.into_iter().find(|(of, _)| of.eq_ignore_ascii_case(name)).map(|(_, pad_type)| pad_type)
    }

    #[cfg(test)]
    pub(crate) fn name(self) -> &'static str {
        Self::NAMES.into_iter().find(|(_, of)| *of == self).map(|(name, _)| name).unwrap()
    }
}

fn known(id: UsbId) -> Option<&'static (UsbId, Kind, Option<&'static str>)> {
    let at = CONTROLLERS.binary_search_by_key(&id, |(id, ..)| *id).ok()?;
    Some(&CONTROLLERS[at])
}

pub fn kind(id: UsbId) -> Kind {
    known(id).map_or(Kind::Unknown, |(_, kind, _)| *kind)
}

/// A better name than the device's own, if there is one.
pub fn name(id: UsbId) -> Option<&'static str> {
    known(id)?.2
}

/// A controller's name, by its maker's and its own: without what is said twice, and a better one for those known.
pub fn full_name(id: UsbId, maker: &str, product: &str) -> String {
    const SHORTER: [(&str, &str); 14] = [
        ("(Standard system devices) ", ""),
        ("8BitDo Tech Ltd", "8BitDo"),
        ("ASTRO Gaming", "ASTRO"),
        ("Bensussen Deutsch & Associates,Inc.(BDA)", "BDA"),
        ("Guangzhou Chicken Run Network Technology Co., Ltd.", "GameSir"),
        ("HORI CO.,LTD.", "HORI"),
        ("HORI CO.,LTD", "HORI"),
        ("Mad Catz Inc.", "Mad Catz"),
        ("Nintendo Co., Ltd.", "Nintendo"),
        ("NVIDIA Corporation ", ""),
        ("Performance Designed Products", "PDP"),
        ("QANBA USA, LLC", "Qanba"),
        ("QANBA USA,LLC", "Qanba"),
        ("Unknown ", ""),
    ];
    if let Some(name) = name(id) {
        return name.into();
    }
    let (maker, product) = (maker.trim_start_matches(' '), product.trim_start_matches(' '));
    let mut name = match pad_type(id, None, true) {
        _ if !product.is_empty() => if maker.is_empty() { product.into() } else { format!("{maker} {product}") },
        _ if id == (0, 0) => "Controller".into(),
        PadType::Xbox360 => "Xbox 360 Controller".into(),
        PadType::XboxOne => "Xbox One Controller".into(),
        PadType::Ps3 => "PS3 Controller".into(),
        PadType::Ps4 => "PS4 Controller".into(),
        PadType::Ps5 => "DualSense Wireless Controller".into(),
        PadType::SwitchPro => "Nintendo Switch Pro Controller".into(),
        _ => format!("0x{:04x}/0x{:04x}", id.0, id.1),
    };
    name.truncate(name.trim_end_matches(' ').len());
    while name.contains("  ") {
        name = name.replace("  ", " ");
    }
    let starts = |(long, _): &&(&str, &str)| name.get(..long.len()).is_some_and(|start| start.eq_ignore_ascii_case(long));
    if let Some((long, short)) = SHORTER.iter().find(starts) {
        name.replace_range(..long.len(), short);
    }
    if let Some(twice) = said_twice(name.as_bytes()) {
        name.replace_range(..twice, "");
    }
    name
}

/// How much of the start of a name is there again later on: whole words, with the space or the dash after them.
fn said_twice(name: &[u8]) -> Option<usize> {
    (1..name.len().saturating_sub(1)).find_map(|at| {
        let same = match (name.starts_with(b"HORI "), name[at..].starts_with(b"HORl ")) {
            (true, true) => 5,
            _ => name.iter().zip(&name[at..]).take_while(|(one, other)| one.eq_ignore_ascii_case(other)).count(),
        };
        (1..=same).rev().find(|end| matches!(name.get(*end), Some(b' ' | b'-'))).map(|end| end + 1)
    })
}

/// A gamepad's type by its ids and, for a few, its name. `shown` is the type it looks like to its player, where
/// one made to look like another console's speaks Xbox's protocol.
pub fn pad_type(id: UsbId, name: Option<&str>, shown: bool) -> PadType {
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

/// Whether a device is one to pass over: it says it is a joystick, and is none.
pub fn ignored(system: System, id: UsbId, name: &str) -> bool {
    lists::NO_JOYSTICK.contains(&id) || lists::ROG_MICE.contains(&id) || no_gamepads_name(system, name)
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
}
