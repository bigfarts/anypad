//! What Steam tells the games it starts about controllers, through the environment.
//!
//! With Steam Input on, Steam reads the controllers itself and gives its games a gamepad of its own for each. A game
//! that read the real ones too would have every press twice. What is behind each of its own is in a file, and a game is
//! told of that and not of Steam's ([`Front`]).

use crate::Button;
use crate::devices::ids::*;
use crate::devices::{PadType, System, UsbId};
use crate::gamepad::Info;
use crate::mapping::Mapping;
use crate::pads::Pad;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Debug, Default)]
pub struct Steam {
    /// Whether its own gamepads are this game's to read.
    pub gives_its_own: bool,
    /// The controllers it reads for this game.
    pub taken: Vec<UsbId>,
    /// The only ones it leaves to this game, if it says so.
    pub left: Vec<UsbId>,
    /// The file where it says what is behind each of its own gamepads. It writes it anew when that changes.
    pub behind: Option<PathBuf>,
}

/// What stands between a game and a controller if that is one of Steam's own gamepads. Any other has nothing behind it.
#[derive(Debug, Default)]
pub struct Front {
    /// Where Steam says what is behind it, when it wrote that, and what that was.
    file: Option<PathBuf>,
    written: Option<SystemTime>,
    said: String,
    looked: Option<Instant>,
    /// Which of Steam's own it is, from 0. That is whose it is too.
    slot: Option<u32>,
    behind: Option<Behind>,
}

/// The controller behind one.
#[derive(Clone, Debug, Default, PartialEq)]
struct Behind {
    name: String,
    id: UsbId,
    pad_type: PadType,
    /// What Steam's own interface knows it by, or 0.
    handle: u64,
}

/// How often it is looked at.
const LOOKS: Duration = Duration::from_secs(3);

impl Front {
    pub fn of(steam: &Steam) -> Front {
        Front { file: steam.behind.clone(), ..Front::default() }
    }

    /// Look what is behind it, if it is time. `slot` says which of Steam's own it is, if it is one. Whether that is new.
    pub fn look(&mut self, now: Instant, slot: impl FnOnce() -> Option<u32>) -> bool {
        if self.looked.is_some_and(|looked| self.file.is_none() || now < looked + LOOKS) {
            return false;
        }
        self.looked = Some(now);
        let before = (self.slot, self.behind.take());
        self.slot = slot();
        if let (Some(_), Some(file)) = (self.slot, &self.file) {
            let written = std::fs::metadata(file).and_then(|file| file.modified()).ok();
            // (What can't be read now is as it was.)
            if written.is_some()
                && written != self.written
                && let Ok(said) = std::fs::read(file)
            {
                (self.written, self.said) = (written, String::from_utf8_lossy(&said).into_owned());
            }
        }
        self.behind = self.slot.and_then(|slot| Behind::read(&self.said, slot));
        before.0 != self.slot || before.1 != self.behind
    }

    /// When to look again, if there is anything to see.
    pub fn due(&self) -> Option<Instant> {
        self.looked.filter(|_| self.slot.is_some() && self.file.is_some()).map(|looked| looked + LOOKS)
    }

    /// What a game is told that it is, by what Steam's own is: that with the name and the ids of what is behind it. A
    /// name its mapping has for it goes first, unless Steam itself knows what is behind it.
    pub fn info(&self, info: &Info, mapping: Option<&Mapping>) -> Info {
        let mut info = info.clone();
        if let Some(slot) = self.slot {
            info.player = u8::try_from(slot).ok();
        }
        if let Some(Behind { name, id, pad_type, handle }) = &self.behind {
            (info.is_steams, info.steam_handle) = (true, (*handle != 0).then_some(*handle));
            if !name.is_empty() && (*handle != 0 || mapping.is_none_or(|mapping| mapping.name.is_none())) {
                info.name.clone_from(name);
            }
            (info.vendor, info.product, info.pad_type) = (id.0, id.1, *pad_type);
        }
        info
    }

    /// Whether its face buttons come by their labels, which they do if one of Nintendo's is behind it: the first is A,
    /// which is on the right.
    pub fn by_label(&self) -> bool {
        use PadType::*;
        self.behind.as_ref().is_some_and(|behind| matches!(behind.pad_type, SwitchPro | JoyConLeft | JoyConRight | JoyConPair))
    }

    /// What it holds, by place.
    pub fn pad(&self, mut pad: Pad) -> Pad {
        if self.by_label() {
            for [one, other] in [[Button::South, Button::East], [Button::West, Button::North]] {
                let held = pad.held(one);
                pad.set(one, pad.held(other));
                pad.set(other, held);
            }
        }
        pad
    }
}

impl Behind {
    /// What is behind one by what is in the file: `[slot 0]`, and below it `name=A Pad` and other things. The first that
    /// is said of one counts.
    fn read(said: &str, slot: u32) -> Option<Behind> {
        let is_its = |line: &&str| line.strip_prefix("[slot ").and_then(leading_number) == Some(slot);
        let mut lines = said.split(['\r', '\n']).skip_while(|line| !is_its(line));
        lines.next()?;
        let mut behind = Behind::default();
        for (what, value) in lines.take_while(|line| !line.starts_with("[slot ")).filter_map(|line| line.split_once('=')) {
            match what {
                "name" => behind.name = value.into(),
                "VID" => behind.id.0 = number(value) as u16,
                "PID" => behind.id.1 = number(value) as u16,
                "type" => behind.pad_type = PadType::parse(value).unwrap_or_default(),
                "handle" => behind.handle = number(value),
                _ => {}
            }
        }
        Some(behind)
    }
}

/// A number with `0x` before its hexadecimal digits, or a decimal one.
fn number(text: &str) -> u64 {
    let text = text.trim().to_ascii_lowercase();
    text.strip_prefix("0x").map_or_else(|| text.parse(), |digits| u64::from_str_radix(digits, 16)).unwrap_or_default()
}

/// The number a text starts with.
pub fn leading_number(text: &str) -> Option<u32> {
    text[..text.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(text.len())].parse().ok()
}

/// Which of Steam's own one is on macOS, where they are Xbox 360 controllers with a number in their name: "GamePad-1" is
/// the first.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn slot_by_name(id: UsbId, product: &str) -> Option<u32> {
    let number = product.strip_prefix("GamePad-").filter(|_| id == (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER))?;
    leading_number(number)?.checked_sub(1)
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
                _ => return None,
            };
            Some(value.into())
        });
        assert!(steam.gives_its_own);
        assert_eq!(steam.taken, [(0x054c, 0x0ce6), (0x28de, 0x1102)]);
        assert!(steam.has_taken((0x28de, 0x1102)) && !steam.has_taken((0x045e, 0x02ea)));
    }

    /// What is behind one is what a game is told of, and that may change. What can't be read is as it was.
    #[test]
    fn a_game_is_told_what_is_behind() {
        let file = std::env::temp_dir().join(format!("anypad-steam-{}", std::process::id()));
        let said = "[slot 0]\nname=A Pad\nVID=0x045e\nPID=654\ntype=xbox360\n[slot 1]\r\nname=Another\ntype=switchpro\nhandle=0x20\n[slot 1]\nname=No\n[slot 11]\ntype=ps5\n";
        std::fs::write(&file, said).unwrap();
        let mut front = Front::of(&Steam { behind: Some(file.clone()), ..Steam::default() });
        let own = Info { name: "Steam's".into(), vendor: VENDOR_VALVE, ..Info::default() };
        let mut now = Instant::now();
        assert!(!front.look(now, || None) && front.info(&own, None) == own && front.due().is_none());
        let mut sees = |slot| {
            now += LOOKS;
            let new = front.look(now, || slot);
            assert!(front.due().is_some() && !front.look(now, || None), "it isn't time");
            let Info { name, vendor, product, pad_type, steam_handle, player, .. } = front.info(&own, None);
            (new, (name, vendor, product, pad_type), steam_handle, player, front.by_label())
        };
        let first = || ("A Pad".into(), 0x045e, 654, PadType::Xbox360);
        assert_eq!(sees(Some(0)), (true, first(), None, Some(0), false));
        assert_eq!(sees(Some(1)), (true, ("Another".into(), 0, 0, PadType::SwitchPro), Some(32), Some(1), true));
        assert!(!sees(Some(1)).0);
        assert_eq!(sees(Some(11)).1, ("Steam's".into(), 0, 0, PadType::Ps5));
        assert_eq!(sees(Some(2)), (true, ("Steam's".into(), VENDOR_VALVE, 0, PadType::Standard), None, Some(2), false));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(sees(Some(0)), (true, first(), None, Some(0), false));
    }

    /// A name its mapping has goes before one Steam has only by its file.
    #[test]
    fn a_mapping_may_have_the_name() {
        let mapping = Mapping::of("The Mapping's", 0, &[]);
        let name = |handle| {
            let behind = Behind { name: "A Pad".into(), handle, ..Behind::default() };
            Front { behind: Some(behind), ..Front::default() }.info(&Info { name: "The Mapping's".into(), ..Info::default() }, Some(&mapping)).name
        };
        assert_eq!([name(0), name(1)], ["The Mapping's", "A Pad"]);
    }

    #[test]
    fn a_nintendos_buttons_come_by_label() {
        let front = |pad_type| Front { behind: Some(Behind { pad_type, ..Behind::default() }), ..Front::default() };
        let mut pad = Pad::default();
        [Button::South, Button::West, Button::Start].into_iter().for_each(|button| pad.set(button, true));
        let turned = front(PadType::JoyConPair).pad(pad);
        assert!([Button::East, Button::North, Button::Start].into_iter().all(|button| turned.held(button)));
        assert!(!turned.held(Button::South) && !turned.held(Button::West));
        assert!(front(PadType::Ps5).pad(pad) == pad && Front::default().pad(pad) == pad);
    }

    #[test]
    fn steams_own_have_numbers_on_macos() {
        let slot = |product| slot_by_name((VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), product);
        assert_eq!(["GamePad-1", "GamePad-12", "GamePad-", "GamePad-0", "Controller"].map(slot), [Some(0), Some(11), None, None, None]);
        assert_eq!(slot_by_name((VENDOR_SONY, 1), "GamePad-1"), None);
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
