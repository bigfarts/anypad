//! What Steam tells the games it starts about controllers, through the environment.
//!
//! With Steam Input on, Steam reads the controllers itself and gives its games a gamepad of its own for each. A game
//! that read the real ones too would have every press twice.

use super::devices::UsbId;
use super::mapping::Mapping;

#[derive(Debug, Default)]
pub(super) struct Steam {
    /// Whether its own gamepads are this game's to read.
    pub gives_its_own: bool,
    /// The controllers it reads for this game.
    pub taken: Vec<UsbId>,
    /// The only ones it leaves to this game, if it says so.
    pub left: Vec<UsbId>,
    /// Its players' own mappings.
    pub mappings: Vec<Mapping>,
}

impl Steam {
    pub fn here() -> Steam {
        Steam::told(|name| std::env::var(name).ok())
    }

    fn told(value: impl Fn(&str) -> Option<String>) -> Steam {
        let devices = |name| value(name).map(|list| usb_ids(&list)).unwrap_or_default();
        Steam {
            gives_its_own: value("SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD").is_some_and(|v| !matches!(v.to_ascii_lowercase().as_str(), "" | "0" | "false")),
            taken: devices("SDL_GAMECONTROLLER_IGNORE_DEVICES"),
            left: devices("SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT"),
            mappings: value("SDL_GAMECONTROLLERCONFIG").iter().flat_map(|all| all.lines()).filter_map(Mapping::parse).collect(),
        }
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
    fn only_the_ones_left_are_the_games() {
        let steam = Steam { left: vec![(1, 2)], ..Steam::default() };
        assert!(!steam.has_taken((1, 2)) && steam.has_taken((1, 3)));
        assert!(!Steam::told(|_| None).has_taken((1, 3)), "without Steam");
    }
}
