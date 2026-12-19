//! What Steam tells the games it starts about controllers, through the environment.
//!
//! With Steam Input on, Steam reads the controllers itself and gives its games a gamepad of its own for each. A game
//! that read the real ones too would have every press twice.

use crate::devices::{System, UsbId};
use crate::devices::ids::*;
use crate::mapping::Mapping;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct Steam {
    /// Whether its own gamepads are this game's to read.
    pub gives_its_own: bool,
    /// The controllers it reads for this game.
    pub taken: Vec<UsbId>,
    /// The only ones it leaves to this game, if it says so.
    pub left: Vec<UsbId>,
    /// Its players' own mappings.
    pub mappings: Vec<Mapping>,
    /// The file where it says what is behind each of its own gamepads. It writes it anew when that changes.
    pub behind: Option<PathBuf>,
}

/// Whether the face buttons of one of Steam's own gamepads come by their labels, which they do if one of Nintendo's is
/// behind it.
#[derive(Debug, Default)]
pub struct Labels {
    /// Where Steam says so.
    said: Option<PathBuf>,
    by_label: bool,
    looked: Option<Instant>,
}

/// How often that is looked at.
const LOOKS: Duration = Duration::from_secs(3);

impl Labels {
    pub fn of(steam: &Steam) -> Labels {
        Labels { said: steam.behind.clone(), ..Labels::default() }
    }

    /// The same now, for the one that `slot` says it is of Steam's, if it is one.
    pub fn now(&mut self, slot: impl FnOnce() -> Option<u32>) -> bool {
        if let Some(file) = &self.said
            && self.looked.is_none_or(|looked| looked.elapsed() >= LOOKS)
        {
            self.by_label = slot().is_some_and(|slot| std::fs::read_to_string(file).is_ok_and(|said| is_by_label(&said, slot)));
            self.looked = Some(Instant::now());
        }
        self.by_label
    }
}

/// The same, by what is in the file: `[slot 0]`, and below it `type=switchpro` and other things.
fn is_by_label(said: &str, slot: u32) -> bool {
    let mut lines = said.lines().skip_while(|line| *line != format!("[slot {slot}]")).skip(1).take_while(|line| !line.starts_with('['));
    lines.any(|line| matches!(line, "type=switchpro" | "type=joyconleft" | "type=joyconright" | "type=joyconpair"))
}

impl Steam {
    pub fn here() -> Steam {
        let steam = Steam::told(|name| std::env::var(name).ok());
        // (In Proton there are only the controllers that are the game's, and its own have other ids.)
        #[cfg(windows)]
        if steam.gives_its_own && is_wine() {
            return Steam { taken: Vec::new(), left: Vec::new(), ..steam };
        }
        steam
    }

    fn told(value: impl Fn(&str) -> Option<String>) -> Steam {
        let devices = |name| value(name).map(|list| usb_ids(&list)).unwrap_or_default();
        Steam {
            gives_its_own: value("SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD").is_some_and(|v| !matches!(v.to_ascii_lowercase().as_str(), "" | "0" | "false")),
            taken: devices("SDL_GAMECONTROLLER_IGNORE_DEVICES"),
            left: devices("SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT"),
            mappings: value("SDL_GAMECONTROLLERCONFIG").iter().flat_map(|all| all.lines()).filter_map(Mapping::parse).collect(),
            behind: value("SteamVirtualGamepadInfo").filter(|file| !file.is_empty()).map(PathBuf::from),
        }
    }

    /// Whether a controller is none of this game's: one Steam reads for it, or one of Steam's own if it has none.
    pub fn keeps(&self, system: System, id: UsbId, version: u16) -> bool {
        let steams_own = match system {
            System::MacOs => (id, version) == ((VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), 0),
            _ => id == (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD),
        };
        if steams_own { !self.gives_its_own } else { self.has_taken(id) }
    }

    /// Whether Steam reads a controller for this game.
    pub fn has_taken(&self, id: UsbId) -> bool {
        if self.left.is_empty() { self.taken.contains(&id) } else { !self.left.contains(&id) }
    }
}

/// A list of devices: `0x054c/0x0ce6,0x045e/0x02ea`.
fn usb_ids(list: &str) -> Vec<UsbId> {
    let id = |text: &str| u16::from_str_radix(text.trim().strip_prefix("0x")?, 16).ok();
    list.split(',').filter_map(|device| device.split_once('/')).filter_map(|(vendor, product)| Some((id(vendor)?, id(product)?))).collect()
}

/// Whether this is Wine, which is how Steam runs a game of Windows's on another system.
#[cfg(windows)]
fn is_wine() -> bool {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{s, w};
    // SAFETY: names that end in a zero, and a library every program has.
    unsafe { GetModuleHandleW(w!("ntdll.dll")).is_ok_and(|ntdll| GetProcAddress(ntdll, s!("wine_get_version")).is_some()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_steam_says_is_read() {
        let steam = Steam::told(|name| {
            let value = match name {
                "SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD" => "1",
                "SDL_GAMECONTROLLER_IGNORE_DEVICES" => "0x054c/0x0ce6, 0x28DE/0x1102,nothing",
                "SDL_GAMECONTROLLERCONFIG" => "030000004c050000e60c000011010000,A Pad,a:b0,\n\n030000004c050000c405000011010000,Another,a:b1,",
                _ => return None,
            };
            Some(value.into())
        });
        assert!(steam.gives_its_own);
        assert_eq!(steam.mappings.len(), 2);
        assert_eq!(steam.taken, [(0x054c, 0x0ce6), (0x28de, 0x1102)]);
        assert!(steam.has_taken((0x28de, 0x1102)) && !steam.has_taken((0x045e, 0x02ea)));
    }

    #[test]
    fn nintendos_are_by_label() {
        let said = "[slot 0]\nname=A Pad\nVID=0x045e\ntype=xbox360\n[slot 1]\nname=Another\ntype=switchpro\nhandle=2\n[slot 11]\ntype=ps5\n";
        assert_eq!([0, 1, 2, 11].map(|slot| is_by_label(said, slot)), [false, true, false, false]);
    }

    #[test]
    fn only_the_ones_left_are_the_games() {
        let steam = Steam { left: vec![(1, 2)], ..Steam::default() };
        assert!(!steam.has_taken((1, 2)) && steam.has_taken((1, 3)));
        assert!(!Steam::told(|_| None).has_taken((1, 3)), "without Steam");
    }

    /// Steam's own pad is passed over unless Steam gives it to the game, and the pads behind it unless it doesn't.
    #[test]
    fn a_pad_steam_has_taken_is_its_own() {
        let dualsense = (0x054c, 0x0ce6);
        let steams = (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD);
        let left = |steam: &Steam| [steams, dualsense].map(|id| !steam.keeps(System::Linux, id, 0));
        assert_eq!(left(&Steam::default()), [false, true]);
        assert_eq!(left(&Steam { gives_its_own: true, taken: vec![dualsense], ..Steam::default() }), [true, false]);
    }
}
