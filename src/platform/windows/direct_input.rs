//! A joystick no driver here is for, by what DirectInput makes of its reports: axes, buttons and hats, which are numbered
//! here as they are for the mappings.

mod motors;

use super::mappings::DIRECT_INPUT;
use super::{Opened, Ringer, open_device};
use crate::devices::{self, PadType, UsbId};
use crate::drivers::roster::Twins;
use crate::mapping::guid::{Guid, bus};
use crate::drivers::hid::{Listed, Otherwise};
use crate::devices::ids::*;
use crate::mapping::{DOWN, LEFT, Mapping, RIGHT, UP};
use crate::mapping::numbered::{HIGH, LOW, Numbered};
use crate::drivers::reader::{Asked as Requests, Line, News, Reader};
use crate::gamepad::{Ask, Info};
use motors::Motors;
#[cfg(test)]
use crate::pads::Pad;
#[cfg(test)]
use crate::drivers::steam::Steam;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{E_FAIL, HANDLE, HWND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateEventW;
use windows::core::{BOOL, GUID, HSTRING, Interface, Owned, PCWSTR, Result};

/// How often a thread that waits looks whether its joystick is still there.
const LOOKS: Duration = Duration::from_millis(500);

/// How often a joystick is asked that doesn't tell when something has changed.
const ASKED: Duration = Duration::from_millis(4);

/// How long after a joystick has come DirectInput is asked for it, again and again.
const KNOWS: [Duration; 4] = [Duration::ZERO, Duration::from_millis(100), Duration::from_millis(200), Duration::from_millis(1700)];

/// How long one takes to say where it is at first.
const STARTS: Duration = Duration::from_millis(50);

/// How to read a device just found that turns out to be none of the drivers', if it is a gamepad.
pub(super) fn otherwise(reader: &Reader, info: &Listed, path: &HSTRING) -> Option<Otherwise<Opened>> {
    let (id, (guid, mapping), path) = (info.id, mapping(reader, info)?, path.clone());
    let about = Info::mapped(&info.name(), guid, &mapping);
    Some(Box::new(move |device: Opened, line: &Line| {
        // (DirectInput opens it for itself.)
        drop(device);
        line.tell(0, News::BySystem { info: about.clone().into(), twins: Twins::OfId(id) });
        if let Err(why) = read(&path, about, &mapping, line) {
            log::debug!("gamepad: a joystick is gone: {why}");
        }
    }))
}

fn mapping(reader: &Reader, info: &Listed) -> Option<(Guid, Mapping)> {
    let id = info.id;
    // (These are XInput's.)
    if matches!(devices::pad_type(id, None, false), PadType::Xbox360 | PadType::XboxOne) || id == (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD) {
        return None;
    }
    let bus = if id.0 != 0 && id.1 != 0 { bus::USB } else { bus::BLUETOOTH };
    let guid = Guid::new(bus, (id.0, id.1, 0), Some(&info.maker), Some(&info.product), 0, 0);
    Some((guid, reader.own.find(DIRECT_INPUT, guid).or(reader.own.any())?.clone()))
}

/// Read it till it is gone, or not wanted.
pub(super) fn read(path: &HSTRING, about: Info, mapping: &Mapping, line: &Line) -> Result<()> {
    let Some(joystick) = KNOWS.into_iter().find_map(|wait| {
        std::thread::sleep(wait);
        line.wanted().then(|| Joystick::at(path)).and_then(Result::transpose)
    }) else {
        return Ok(());
    };
    let mut joystick = joystick?;
    line.ring_with(joystick.ringer.bell());
    let mut numbered = joystick.numbered((about.vendor, about.product), mapping);
    if joystick.motors.is_some() {
        line.tell(0, News::Is(Info { rumble: true, ..about }.into()));
    }
    // (It may be another program's alone for now.)
    if joystick.acquire().is_ok() {
        std::thread::sleep(STARTS);
        let _ = joystick.hold(&mut numbered);
    }
    let mut held = numbered.pad();
    line.tell(0, News::Holds(held));
    let mut requests = Requests::default();
    loop {
        while let Some((_, ask)) = requests.next(line, Instant::now()) {
            if let Ask::Rumble(strengths, _) = ask
                && let Err(why) = joystick.shake(strengths)
            {
                log::debug!("gamepad: a joystick's motors: {why}");
            }
        }
        if !line.wanted() {
            return Ok(());
        }
        joystick.wait(requests.due());
        let looked = joystick.look(&mut numbered, |numbered| {
            if numbered.pad() != held {
                held = numbered.pad();
                line.tell(0, News::Holds(held));
            }
        });
        if looked.is_err() && joystick.acquire().is_err() {
            // (Either it is gone, or it will be back.)
            open_device(path, 0)?;
        }
    }
}

struct Joystick {
    device: IDirectInputDevice8W,
    inputs: Inputs,
    /// Set when something has changed.
    changed: Owned<HANDLE>,
    ringer: Arc<Ringer>,
    /// Whether it tells of that, and keeps what it was. One that doesn't is asked what it holds.
    tells: bool,
    motors: Option<Motors>,
}

impl Joystick {
    /// The joystick that is this HID device, if DirectInput has it.
    fn at(path: &HSTRING) -> Result<Option<Joystick>> {
        let mut direct_input: Option<IDirectInput8W> = None;
        // SAFETY: the program itself, and a place for the interface that is asked for.
        let direct_input = unsafe {
            let program = GetModuleHandleW(PCWSTR::null())?;
            DirectInput8Create(program.into(), DIRECTINPUT_VERSION, &IDirectInput8W::IID, (&raw mut direct_input).cast(), None)?;
            direct_input.ok_or(E_FAIL)?
        };
        let mut ids: Vec<GUID> = Vec::new();
        // SAFETY: `joystick` runs during this call only, with the list.
        unsafe { direct_input.EnumDevices(DI8DEVCLASS_GAMECTRL, Some(joystick), (&raw mut ids).cast(), DIEDFL_ATTACHEDONLY)? };
        for id in ids {
            let mut device = None;
            // SAFETY: a joystick's id, and a place for it.
            if unsafe { direct_input.CreateDevice(&id, &mut device, None) }.is_ok()
                && let Some(device) = device
                && is_at(&device, path)
            {
                return Joystick::of(device).map(Some);
            }
        }
        Ok(None)
    }

    fn of(device: IDirectInputDevice8W) -> Result<Joystick> {
        let mut objects = Objects { device: &device, inputs: Inputs::default() };
        // SAFETY: what is wanted of it is in places that are kept during each call. `object` runs during its own only,
        // with the list.
        let (changed, tells, motors) = unsafe {
            let mut format = format();
            device.SetDataFormat(&mut DIDATAFORMAT {
                dwSize: size_of::<DIDATAFORMAT>() as u32,
                dwObjSize: size_of::<DIOBJECTDATAFORMAT>() as u32,
                dwFlags: DIDF_ABSAXIS,
                dwDataSize: size_of::<State>() as u32,
                dwNumObjs: format.len() as u32,
                rgodf: format.as_mut_ptr(),
            })?;
            let motors = Motors::of(&device);
            if motors.is_none() {
                // (No window is asked for with these two.)
                device.SetCooperativeLevel(HWND::default(), DISCL_BACKGROUND | DISCL_NONEXCLUSIVE)?;
            }
            device.EnumObjects(Some(object), (&raw mut objects).cast(), DIDFT_AXIS | DIDFT_BUTTON | DIDFT_POV)?;
            let length = DIPROPDWORD { diph: header::<DIPROPDWORD>(0, DIPH_DEVICE), dwData: KEPT as u32 };
            // (A success too may say that it has to be asked.)
            let is_kept = (device.vtable().SetProperty)(device.as_raw(), numbered_property(DIPROP_BUFFERSIZE), (&raw const length.diph).cast_mut());
            let changed = Owned::new(CreateEventW(None, false, false, PCWSTR::null())?);
            let is_told = (device.vtable().SetEventNotification)(device.as_raw(), *changed);
            (changed, [is_kept, is_told].iter().all(|result| result.is_ok() && *result != DI_POLLEDDEVICE), motors)
        };
        let Objects { mut inputs, .. } = objects;
        inputs.axes.sort();
        Ok(Joystick { device, inputs, changed, ringer: Ringer::new()?, tells, motors })
    }

    fn numbered(&self, id: UsbId, mapping: &Mapping) -> Numbered {
        let counts = self.inputs.counts();
        Numbered::new(mapping, counts, &Numbered::rests(id, counts[0]))
    }

    fn acquire(&self) -> Result<()> {
        // SAFETY: a device that is kept.
        unsafe { self.device.Acquire() }
    }

    /// Wait till something has changed, or is asked of it, or till then, or for a while.
    fn wait(&self, till: Option<Instant>) {
        let most = if self.tells { LOOKS } else { ASKED };
        self.ringer.wait(*self.changed, till.map_or(most, |till| till.saturating_duration_since(Instant::now()).min(most)));
    }

    /// Shake its motors, if it has any.
    fn shake(&mut self, strengths: [u16; 2]) -> Result<()> {
        self.motors.as_mut().map_or(Ok(()), |motors| motors.shake(&self.device, strengths))
    }

    /// Have `numbered` do what it has done since the last time, and look at that after each.
    fn look(&self, numbered: &mut Numbered, mut done: impl FnMut(&Numbered)) -> Result<()> {
        let (changes, is_all) = if self.tells { self.changes()? } else { (Vec::new(), false) };
        // (Those of one report have the same number.)
        for changes in changes.chunk_by(|one, other| one.dwSequence == other.dwSequence) {
            changes.iter().for_each(|change| self.inputs.change(numbered, change.dwOfs, change.dwData));
            done(numbered);
        }
        if !is_all {
            self.hold(numbered)?;
            done(numbered);
        }
        Ok(())
    }

    /// What has changed since the last time, and whether that is all of it: it only keeps so many.
    fn changes(&self) -> Result<(Vec<DIDEVICEOBJECTDATA>, bool)> {
        let (mut changes, mut count) = (vec![DIDEVICEOBJECTDATA::default(); KEPT], KEPT as u32);
        // SAFETY: places for as many changes as it says.
        let result = unsafe {
            self.device.Poll()?;
            (self.device.vtable().GetDeviceData)(self.device.as_raw(), size_of::<DIDEVICEOBJECTDATA>() as u32, changes.as_mut_ptr(), &mut count, 0)
        };
        result.ok()?;
        changes.truncate(count as usize);
        Ok((changes, result.0 != DI_BUFFEROVERFLOW))
    }

    /// Have `numbered` hold what it holds now.
    fn hold(&self, numbered: &mut Numbered) -> Result<()> {
        let mut state = State::default();
        // SAFETY: a place for the state, in the format that was set.
        unsafe {
            self.device.Poll()?;
            self.device.GetDeviceState(size_of::<State>() as u32, (&raw mut state).cast())?;
        }
        self.inputs.put(numbered, &state);
        Ok(())
    }
}

impl Drop for Joystick {
    fn drop(&mut self) {
        self.motors = None;
        // SAFETY: a device that is kept till after this.
        unsafe {
            let _ = self.device.Unacquire();
            let _ = self.device.SetEventNotification(HANDLE::default());
        }
    }
}

/// How many changes it keeps for the next look.
const KEPT: usize = 128;

/// DirectInput has a joystick: `ids` is the list for them.
unsafe extern "system" fn joystick(about: *mut DIDEVICEINSTANCEW, ids: *mut c_void) -> BOOL {
    // SAFETY: what `Joystick::at` gave it, and what DirectInput says of one.
    unsafe {
        if (*about).dwDevType & DIDEVTYPE_HID != 0 {
            (*ids.cast::<Vec<GUID>>()).push((*about).guidInstance);
        }
    }
    true.into()
}

/// How DirectInput is told of one of its own properties: by a number where the address of an id would be. (The `windows`
/// crate has the numbers as ids.)
fn numbered_property(property: GUID) -> *const GUID {
    std::ptr::without_provenance(property.to_u128() as usize)
}

/// Whether a joystick is the HID device with this path.
fn is_at(device: &IDirectInputDevice8W, path: &HSTRING) -> bool {
    let mut about = DIPROPGUIDANDPATH { diph: header::<DIPROPGUIDANDPATH>(0, DIPH_DEVICE), ..DIPROPGUIDANDPATH::default() };
    // SAFETY: a place for the property, as long as it says.
    let is_known = unsafe { device.GetProperty(numbered_property(DIPROP_GUIDANDPATH), &mut about.diph) }.is_ok();
    is_known && String::from_utf16_lossy(&about.wszPath).trim_end_matches('\0').eq_ignore_ascii_case(&path.to_string_lossy())
}

/// What every property starts with: which it is of, and in what way that is said.
fn header<Property>(object: u32, how: u32) -> DIPROPHEADER {
    DIPROPHEADER { dwSize: size_of::<Property>() as u32, dwHeaderSize: size_of::<DIPROPHEADER>() as u32, dwObj: object, dwHow: how }
}

/// What a joystick holds, as DirectInput is asked to write it.
#[repr(C)]
struct State {
    axes: [i32; 8],
    hats: [u32; 4],
    buttons: [u8; 128],
}

impl Default for State {
    fn default() -> State {
        State { axes: [0; 8], hats: [NO_WAY; 4], buttons: [0; 128] }
    }
}

const HATS: u32 = std::mem::offset_of!(State, hats) as u32;
const BUTTONS: u32 = std::mem::offset_of!(State, buttons) as u32;

/// A hat that is in its middle.
const NO_WAY: u32 = u32::MAX;

/// The axes there are places for, in order. There may be two sliders.
const AXES: [GUID; 8] = [GUID_XAxis, GUID_YAxis, GUID_ZAxis, GUID_RxAxis, GUID_RyAxis, GUID_RzAxis, GUID_Slider, GUID_Slider];
const SLIDER: usize = 6;

/// What goes where in a [`State`]: the first axis of each kind, and any hat and any button in turn.
fn format() -> Vec<DIOBJECTDATAFORMAT> {
    /// It needn't have it.
    const OPTIONAL: u32 = 0x8000_0000;
    let object = |pguid, place, what, flags| DIOBJECTDATAFORMAT { pguid, dwOfs: place, dwType: OPTIONAL | what | DIDFT_ANYINSTANCE, dwFlags: flags };
    let axes = (0..).zip(&AXES).map(|(at, axis)| object(&raw const *axis, at * 4, DIDFT_AXIS, DIDOI_ASPECTPOSITION));
    let hats = (0..4).map(|at| object(&raw const GUID_POV_HAT, HATS + at * 4, DIDFT_POV, 0));
    let buttons = (0..128).map(|at| object(null_mut(), BUTTONS + at, DIDFT_BUTTON, 0));
    axes.chain(hats).chain(buttons).collect()
}

/// (In a place of its own, as the format points to it.)
static GUID_POV_HAT: GUID = GUID_POV;

/// A joystick's axes, by where each is in a [`State`], and how many buttons and hats it has.
#[derive(Debug, Default, PartialEq)]
struct Inputs {
    axes: Vec<usize>,
    buttons: usize,
    hats: usize,
    sliders: usize,
}

/// What `object` has to do with.
struct Objects<'a> {
    device: &'a IDirectInputDevice8W,
    inputs: Inputs,
}

/// A joystick has an axis, a button or a hat: `objects` is [`Objects`].
unsafe extern "system" fn object(about: *mut DIDEVICEOBJECTINSTANCEW, objects: *mut c_void) -> BOOL {
    // SAFETY: what `Joystick::of` gave it, and what DirectInput says of one.
    let (about, objects) = unsafe { (&*about, &mut *objects.cast::<Objects>()) };
    objects.inputs.add(about.dwType, &about.guidType, || set_up(objects.device, about.dwType).is_ok());
    true.into()
}

/// Have an axis go from end to end as every system's do, with no part in the middle where it says nothing.
fn set_up(device: &IDirectInputDevice8W, axis: u32) -> Result<()> {
    let range = DIPROPRANGE { diph: header::<DIPROPRANGE>(axis, DIPH_BYID), lMin: LOW, lMax: HIGH };
    let dead = DIPROPDWORD { diph: header::<DIPROPDWORD>(axis, DIPH_BYID), dwData: 0 };
    // SAFETY: two properties, as long as they say, which are only read.
    unsafe {
        device.SetProperty(numbered_property(DIPROP_RANGE), (&raw const range.diph).cast_mut())?;
        device.SetProperty(numbered_property(DIPROP_DEADZONE), (&raw const dead.diph).cast_mut())
    }
}

impl Inputs {
    /// Add one, if it is of a kind there is a place for. An axis has to be set up for that.
    fn add(&mut self, what: u32, kind: &GUID, set_up: impl FnOnce() -> bool) {
        if what & DIDFT_BUTTON != 0 {
            self.buttons += 1;
        } else if what & DIDFT_POV != 0 {
            self.hats = (self.hats + 1).min(4);
        } else if what & DIDFT_AXIS != 0
            && let Some(mut at) = AXES.iter().position(|axis| axis == kind)
        {
            if at == SLIDER {
                at += self.sliders;
                self.sliders += 1;
            }
            if set_up() {
                self.axes.push(at);
            }
        }
    }

    fn counts(&self) -> [usize; 3] {
        [self.axes.len(), self.buttons, self.hats]
    }

    /// Have the joystick do what has changed, by where that is in a [`State`].
    fn change(&self, numbered: &mut Numbered, place: u32, now: u32) {
        if place >= BUTTONS {
            numbered.button((place - BUTTONS) as usize, now != 0);
        } else if place >= HATS {
            numbered.hat(((place - HATS) / 4) as usize, directions(now));
        } else {
            // (The numbers are 16 bits long, whatever comes.)
            let axes = self.axes.iter().enumerate().filter(|(_, at)| **at == (place / 4) as usize);
            axes.for_each(|(number, _)| numbered.axis(number, (now as i16).into()));
        }
    }

    /// Have it hold all that a state says.
    fn put(&self, numbered: &mut Numbered, state: &State) {
        for (number, at) in self.axes.iter().enumerate() {
            if let Some(at) = state.axes.get(*at) {
                numbered.axis(number, (*at as i16).into());
            }
        }
        state.buttons.iter().enumerate().for_each(|(number, held)| numbered.button(number, *held != 0));
        state.hats.iter().enumerate().for_each(|(number, way)| numbered.hat(number, directions(*way)));
    }
}

/// A hat's directions, by which way it points: in hundredths of a degree, around from up to the right.
fn directions(way: u32) -> u8 {
    const AROUND: [u8; 8] = [UP, UP | RIGHT, RIGHT, DOWN | RIGHT, DOWN, DOWN | LEFT, LEFT, UP | LEFT];
    // (Some have the middle in 16 bits only.)
    if way & 0xffff == 0xffff { 0 } else { AROUND[(way.wrapping_add(2250) % 36000 / 4500) as usize] }
}

/// The same of one that `against_sdl` has made up, on the thread that asks.
#[cfg(test)]
pub(super) struct Asked(Joystick, Numbered, Info);

#[cfg(test)]
impl Asked {
    pub fn of(info: &Listed, path: &HSTRING, own: crate::mapping::own::Own) -> Option<Asked> {
        let (guid, mapping) = mapping(&Reader::new(Steam::default(), own.into()).0, info)?;
        let joystick = Joystick::at(path).unwrap()?;
        let mut numbered = joystick.numbered(info.id, &mapping);
        joystick.acquire().unwrap();
        joystick.hold(&mut numbered).unwrap();
        Some(Asked(joystick, numbered, Info::mapped(&info.name(), guid, &mapping)))
    }

    pub fn counts(&self) -> [usize; 3] {
        self.0.inputs.counts()
    }

    pub fn rests_in_the_middle(&self, id: UsbId) -> bool {
        !Numbered::rests(id, self.0.inputs.counts()[0]).is_empty()
    }

    pub fn info(&self) -> &Info {
        &self.2
    }

    pub fn has_motors(&self) -> bool {
        self.0.motors.is_some()
    }

    pub fn shake(&mut self, strengths: [u16; 2]) {
        self.0.shake(strengths).unwrap();
    }

    pub fn pad(&mut self) -> Pad {
        self.0.look(&mut self.1, |_| {}).unwrap();
        self.1.pad()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hat_points_around() {
        assert_eq!([0, 4500, 9000, 13500, 18000, 22500, 27000, 31500, 35999].map(directions), [1, 3, 2, 6, 4, 12, 8, 9, 1]);
        assert_eq!([NO_WAY, 0xffff].map(directions), [0, 0]);
    }

    /// Axes are numbered by their kinds, whatever order they come in, and one that can't be set up isn't.
    #[test]
    fn axes_have_an_order_of_their_own() {
        let mut inputs = Inputs::default();
        for (kind, is_set_up) in [(GUID_Slider, true), (GUID_RzAxis, true), (GUID_XAxis, true), (GUID_Slider, true), (GUID_YAxis, false), (GUID_Key, true)] {
            inputs.add(DIDFT_ABSAXIS, &kind, || is_set_up);
        }
        (0..5).for_each(|_| inputs.add(DIDFT_POV, &GUID_POV, || true));
        inputs.axes.sort();
        assert_eq!((&inputs.axes[..], inputs.counts()), (&[0, 5, 6, 7][..], [4, 0, 4]));
    }
}
