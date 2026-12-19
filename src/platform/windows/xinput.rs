//! The controllers that speak one of Xbox's protocols, which Windows reads itself: up to four, each in a slot.

use super::mappings::XINPUT;
use crate::devices::{self, UsbId};
use crate::drivers::roster::Twins;
use crate::mapping::guid::{Guid, bus};
use crate::devices::ids::*;
use crate::mapping::{DOWN, LEFT, Mapping, RIGHT, UP};
use crate::mapping::numbered::{LOW, Numbered};
use crate::drivers::reader::{Asked as Requests, Line, News, Reader};
use crate::gamepad::Info;
use crate::drivers::steam::Labels;
#[cfg(test)]
use crate::pads::Pad;
#[cfg(test)]
use crate::drivers::steam::Steam;
use std::mem::transmute;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_DEVICE_NOT_CONNECTED, ERROR_SUCCESS};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Input::XboxController::*;
use windows::core::{PCSTR, s, w};

const SLOTS: usize = 4;

/// How often a controller is asked what it holds: XInput tells of nothing by itself. (They report every 4 ms at most.)
const ASKED: Duration = Duration::from_millis(2);

type GetState = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;
type GetCapabilities = unsafe extern "system" fn(u32, XINPUT_FLAG, *mut XINPUT_CAPABILITIES) -> u32;
type GetAbout = unsafe extern "system" fn(u32, u32, XINPUT_FLAG, *mut About) -> u32;
/// What a library's function is till it is known which.
type Any = unsafe extern "system" fn() -> isize;

/// Its functions, some of which it has no names for.
#[derive(Clone, Copy)]
struct XInput {
    state: GetState,
    capabilities: GetCapabilities,
    about: GetAbout,
}

/// What the function without a name says of a controller.
#[repr(C)]
#[derive(Default)]
struct About {
    capabilities: XINPUT_CAPABILITIES,
    vendor: u16,
    product: u16,
    version: u16,
    _unknown: u16,
    /// For one of Steam's own, which it is.
    steams: u32,
}

impl XInput {
    fn load() -> Option<XInput> {
        /// A function by its number.
        fn number(number: usize) -> PCSTR {
            PCSTR(std::ptr::without_provenance(number))
        }
        // SAFETY: names that end in a zero, numbers the library has had since Windows 8, and what these functions are.
        // It is never unloaded.
        unsafe {
            let library = LoadLibraryW(w!("XInput1_4.dll")).ok()?;
            Some(XInput {
                // (The one with a name leaves out the Xbox button.)
                state: transmute::<Any, GetState>(GetProcAddress(library, number(100))?),
                capabilities: transmute::<Any, GetCapabilities>(GetProcAddress(library, s!("XInputGetCapabilities"))?),
                about: transmute::<Any, GetAbout>(GetProcAddress(library, number(108))?),
            })
        }
    }

    /// What kind of controller is in a slot, if there is one.
    fn kind(self, slot: u32) -> Option<XINPUT_DEVSUBTYPE> {
        let mut about = XINPUT_CAPABILITIES::default();
        // SAFETY: a place for what is asked.
        (unsafe { (self.capabilities)(slot, XINPUT_FLAG_GAMEPAD, &mut about) } == ERROR_SUCCESS.0).then_some(about.SubType)
    }

    fn about(self, slot: u32) -> Option<About> {
        let mut about = About::default();
        // SAFETY: a place for what is asked.
        (unsafe { (self.about)(1, slot, XINPUT_FLAG::default(), &mut about) } == ERROR_SUCCESS.0).then_some(about)
    }

    /// Which of Steam's own it is, if it is one. (That changes as its players come and go.)
    fn steams(self, slot: u32) -> Option<u32> {
        self.about(slot).filter(|about| (about.vendor, about.product) == (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD)).map(|about| about.steams)
    }
}

/// XInput's slots, and which of them are being read.
pub(super) struct Slots {
    xinput: Option<XInput>,
    read: [Weak<()>; SLOTS],
}

impl Slots {
    pub fn new() -> Slots {
        let xinput = XInput::load();
        if xinput.is_none() {
            log::error!("gamepad: no XInput");
        }
        Slots { xinput, read: Default::default() }
    }

    /// Read each controller there is that isn't read yet.
    pub fn look(&mut self, reader: &Reader) {
        let Some(xinput) = self.xinput else { return };
        for (slot, read) in (0..).zip(&mut self.read) {
            if read.strong_count() == 0
                && let Some(kind) = xinput.kind(slot)
                && let Some(controller) = Controller::of(xinput, slot, kind, reader)
            {
                let reading = Arc::new(());
                *read = Arc::downgrade(&reading);
                reader.line().thread(move |line| {
                    controller.read(&line);
                    drop(reading);
                });
            }
        }
    }
}

struct Controller {
    xinput: XInput,
    slot: u32,
    id: UsbId,
    info: Info,
    numbered: Numbered,
    labels: Labels,
    /// The number of what it said last, or 0.
    packet: u32,
}

impl Controller {
    fn of(xinput: XInput, slot: u32, kind: XINPUT_DEVSUBTYPE, reader: &Reader) -> Option<Controller> {
        let name = format!("XInput {} #{}", what(kind)?, slot + 1);
        // (It may not know, and has no number for a wireless one.)
        let wireless = |about: &About| about.product == 0 && about.capabilities.Flags.contains(XINPUT_CAPS_WIRELESS);
        let (id, version) = match xinput.about(slot) {
            Some(about) if !wireless(&about) => ((about.vendor, about.product), about.version),
            about => ((VENDOR_MICROSOFT, PRODUCT_XBOX360_XUSB_CONTROLLER), about.map_or(0, |about| about.version)),
        };
        if reader.leaves(id, version, &name) {
            return None;
        }
        let guid = Guid::new(bus::USB, (id.0, id.1, version), None, Some(&name), b'x', kind.0);
        let mapping = Mapping::find(reader.steam.mappings.iter(), guid).or(XINPUT.first())?;
        // (Where its axes rest is known. The third and the last are the triggers.)
        let numbered = Numbered::new(mapping, [6, BUTTONS.len(), 1], &[0, 0, LOW, 0, 0, LOW]);
        let info = Info::mapped(&devices::full_name(id, "", &name), id, version, guid, mapping);
        Some(Controller { xinput, slot, id, info, numbered, labels: Labels::of(&reader.steam), packet: 0 })
    }

    /// Read it till it is gone, or not wanted.
    fn read(mut self, line: &Line) {
        let mut held = self.numbered.pad();
        line.tell(0, News::BySystem { info: self.info.clone().into(), twins: Twins::OfId(self.id) });
        line.tell(0, News::Holds(held));
        let mut requests = Requests::default();
        while line.wanted() && self.look() {
            while requests.next(line, Instant::now()).is_some() {}
            if self.numbered.pad() != held {
                held = self.numbered.pad();
                line.tell(0, News::Holds(held));
            }
            std::thread::sleep(ASKED);
        }
    }

    /// Ask what it holds now. It is gone if this says no.
    fn look(&mut self) -> bool {
        let mut state = XINPUT_STATE::default();
        // SAFETY: a place for what is asked.
        let result = unsafe { (self.xinput.state)(self.slot, &mut state) };
        // (The number is 0 till it has said something.)
        if result == ERROR_SUCCESS.0 && state.dwPacketNumber != 0 && state.dwPacketNumber != self.packet {
            self.packet = state.dwPacketNumber;
            self.numbered.by_label = self.labels.now(|| self.xinput.steams(self.slot));
            turn(&mut self.numbered, &state.Gamepad);
        }
        result != ERROR_DEVICE_NOT_CONNECTED.0
    }
}

/// The name of a kind of controller. One of no kind at all is none.
fn what(kind: XINPUT_DEVSUBTYPE) -> Option<&'static str> {
    Some(match kind {
        XINPUT_DEVSUBTYPE_UNKNOWN => return None,
        XINPUT_DEVSUBTYPE_GAMEPAD => "Controller",
        XINPUT_DEVSUBTYPE_WHEEL => "Wheel",
        XINPUT_DEVSUBTYPE_ARCADE_STICK => "ArcadeStick",
        XINPUT_DEVSUBTYPE_FLIGHT_STICK => "FlightStick",
        XINPUT_DEVSUBTYPE_DANCE_PAD => "DancePad",
        XINPUT_DEVSUBTYPE_GUITAR | XINPUT_DEVSUBTYPE_GUITAR_ALTERNATE | XINPUT_DEVSUBTYPE_GUITAR_BASS => "Guitar",
        XINPUT_DEVSUBTYPE_DRUM_KIT => "DrumKit",
        XINPUT_DEVSUBTYPE_ARCADE_PAD => "ArcadePad",
        _ => "Device",
    })
}

/// Its buttons, in the order of the mapping's numbers.
const BUTTONS: [XINPUT_GAMEPAD_BUTTON_FLAGS; 11] = [
    XINPUT_GAMEPAD_A,
    XINPUT_GAMEPAD_B,
    XINPUT_GAMEPAD_X,
    XINPUT_GAMEPAD_Y,
    XINPUT_GAMEPAD_LEFT_SHOULDER,
    XINPUT_GAMEPAD_RIGHT_SHOULDER,
    XINPUT_GAMEPAD_BACK,
    XINPUT_GAMEPAD_START,
    XINPUT_GAMEPAD_LEFT_THUMB,
    XINPUT_GAMEPAD_RIGHT_THUMB,
    // (The Xbox button, which has no name.)
    XINPUT_GAMEPAD_BUTTON_FLAGS(0x0400),
];
const DPAD: [(XINPUT_GAMEPAD_BUTTON_FLAGS, u8); 4] =
    [(XINPUT_GAMEPAD_DPAD_UP, UP), (XINPUT_GAMEPAD_DPAD_DOWN, DOWN), (XINPUT_GAMEPAD_DPAD_LEFT, LEFT), (XINPUT_GAMEPAD_DPAD_RIGHT, RIGHT)];

fn turn(numbered: &mut Numbered, state: &XINPUT_GAMEPAD) {
    let trigger = |at: u8| i32::from(at) * 257 + LOW;
    // (Up is more for it, and less for the mappings.)
    let axes = [
        state.sThumbLX.into(),
        (!state.sThumbLY).into(),
        trigger(state.bLeftTrigger),
        state.sThumbRX.into(),
        (!state.sThumbRY).into(),
        trigger(state.bRightTrigger),
    ];
    axes.into_iter().enumerate().for_each(|(number, at)| numbered.axis(number, at));
    BUTTONS.into_iter().enumerate().for_each(|(number, button)| numbered.button(number, state.wButtons.contains(button)));
    numbered.hat(0, DPAD.into_iter().filter(|(button, _)| state.wButtons.contains(*button)).map(|(_, direction)| direction).sum());
}

/// The same of one that `against_sdl` has made up, on the thread that asks.
#[cfg(test)]
pub(super) struct Asked(Controller);

#[cfg(test)]
impl Asked {
    /// What is in a slot, if it is a gamepad.
    pub fn of(slot: u32) -> Option<Asked> {
        let xinput = XInput::load().unwrap();
        Controller::of(xinput, slot, xinput.kind(slot)?, &Reader::new(Steam::default()).0).map(Asked)
    }

    pub fn pad(&mut self) -> Pad {
        assert!(self.0.look());
        self.0.numbered.pad()
    }
}
