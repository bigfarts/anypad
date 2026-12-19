//! A joystick's motors, by what DirectInput calls force feedback: a wave that goes back and forth once a second, as far
//! as they are to shake.

use super::{header, numbered_property};
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::{Error, Result, w};

/// What is as far as a wave goes, and as loud as an effect is.
const MOST: u32 = 10_000;
/// A minute, in microseconds. (It is asked for again long before that.)
const LONGEST: u32 = 0xffff * 1000;

pub struct Motors {
    /// The wave, once they have shaken.
    wave: Option<IDirectInputEffect>,
    /// Only a window's program may shake them, and no other at the same time.
    _window: Window,
}

impl Motors {
    /// Those of a device that has some, if they can be this program's. Its format is set.
    pub fn of(device: &IDirectInputDevice8W) -> Option<Motors> {
        let mut can = DIDEVCAPS { dwSize: size_of::<DIDEVCAPS>() as u32, ..DIDEVCAPS::default() };
        let centers = DIPROPDWORD { diph: header::<DIPROPDWORD>(0, DIPH_DEVICE), dwData: DIPROPAUTOCENTER_ON };
        // SAFETY: a place for what it can, as long as it says, a window that is kept as long as the device is this
        // program's, and a property that is only read.
        unsafe {
            device.GetCapabilities(&mut can).ok()?;
            if can.dwFlags & DIDC_FORCEFEEDBACK == 0 {
                return None;
            }
            let window = Window::new().ok()?;
            device.SetCooperativeLevel(window.0, DISCL_BACKGROUND | DISCL_EXCLUSIVE).ok()?;
            device.Acquire().ok()?;
            // (It may do neither.)
            let _ = device.SendForceFeedbackCommand(DISFFC_RESET);
            let _ = device.Unacquire();
            let _ = device.SetProperty(numbered_property(DIPROP_AUTOCENTER), (&raw const centers.diph).cast_mut());
            Some(Motors { wave: None, _window: window })
        }
    }

    pub fn shake(&mut self, device: &IDirectInputDevice8W, [low, high]: [u16; 2]) -> Result<()> {
        // (They are all one motor to DirectInput.)
        let strength = (u32::from(low / 2) + u32::from(high / 2)) / 2;
        let mut wave = DIPERIODIC { dwMagnitude: strength * MOST / 0x7fff, dwPeriod: 1_000_000, ..DIPERIODIC::default() };
        let (mut axes, mut directions) = ([0; 2], [0; 2]);
        let mut effect = DIEFFECT {
            dwSize: size_of::<DIEFFECT>() as u32,
            dwFlags: DIEFF_OBJECTOFFSETS | DIEFF_CARTESIAN,
            dwDuration: LONGEST,
            dwGain: MOST,
            dwTriggerButton: DIEB_NOTRIGGER,
            cAxes: 2,
            rgdwAxes: axes.as_mut_ptr(),
            rglDirection: directions.as_mut_ptr(),
            cbTypeSpecificParams: size_of::<DIPERIODIC>() as u32,
            lpvTypeSpecificParams: (&raw mut wave).cast(),
            ..DIEFFECT::default()
        };
        // SAFETY: an effect whose parts are there through the calls, for this device.
        unsafe {
            let wave = if let Some(wave) = &self.wave {
                again(device, || wave.SetParameters(&mut effect, DIEP_DURATION | DIEP_TYPESPECIFICPARAMS))?;
                wave
            } else {
                again(device, || device.SendForceFeedbackCommand(DISFFC_RESET))?;
                device.SendForceFeedbackCommand(DISFFC_SETACTUATORSON)?;
                let mut made = None;
                device.CreateEffect(&GUID_Sine, &mut effect, &mut made, None)?;
                self.wave.insert(made.ok_or(E_FAIL)?)
            };
            again(device, || wave.Start(1, 0))
        }
    }
}

/// Do something to a device that is this program's, or that was and can be again.
fn again(device: &IDirectInputDevice8W, mut what: impl FnMut() -> Result<()>) -> Result<()> {
    let is_lost = |why: &Error| why.code() == DIERR_INPUTLOST || why.code().0 == DIERR_NOTEXCLUSIVEACQUIRED;
    match what() {
        Err(why) if is_lost(&why) => {
            // SAFETY: a device that is kept.
            unsafe { device.Acquire()? };
            what()
        }
        done => done,
    }
}

/// They shake no more.
impl Drop for Motors {
    fn drop(&mut self) {
        if let Some(wave) = &self.wave {
            // SAFETY: an effect that is kept till after this.
            let _ = unsafe { wave.Unload() };
        }
    }
}

/// A window that is never seen, of this thread's.
struct Window(HWND);

impl Window {
    fn new() -> Result<Window> {
        // SAFETY: a class that every program has, and a name that ends in a zero.
        unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("anypad"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) }.map(Window)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: a window of this thread's.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}
