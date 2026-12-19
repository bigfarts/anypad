//! A joystick's motors, by Apple's ForceFeedback framework: a wave that goes back and forth once a second, as far as
//! they are to shake.

use objc2_core_foundation::CFUUID;
use objc2_io_kit::io_service_t;
use std::ffi::c_void;
use std::io;
use std::ptr::{NonNull, null_mut};

/// Which of the effects is a sine.
const SINE: [u8; 16] = 0xe559_c463_c5cd_11d6_8a1c_0003_9353_bd00_u128.to_be_bytes();

const OBJECT_OFFSETS: u32 = 2;
const CARTESIAN: u32 = 0x10;
const NO_BUTTON: u32 = u32::MAX;
const RESET: u32 = 1;
const ACTUATORS_ON: u32 = 0x10;
/// Which parts of an effect have changed: how long it is, and the wave.
const LENGTH_AND_WAVE: u32 = 0x101;

/// What is as far as a wave goes, and as loud as an effect is.
const MOST: u32 = 10_000;
/// A minute, in microseconds. (It is asked for again long before that.)
const LONGEST: u32 = 0xffff * 1000;

#[repr(C)]
struct Effect {
    size: u32,
    flags: u32,
    length: u32,
    sample_period: u32,
    gain: u32,
    button: u32,
    repeat: u32,
    axis_count: u32,
    axes: *mut u32,
    directions: *mut i32,
    envelope: *mut c_void,
    wave_size: u32,
    wave: *mut Wave,
    delay: u32,
}

#[derive(Default)]
#[repr(C)]
struct Wave {
    magnitude: u32,
    offset: i32,
    phase: u32,
    period: u32,
}

#[link(name = "ForceFeedback", kind = "framework")]
unsafe extern "C" {
    fn FFIsForceFeedback(service: io_service_t) -> i32;
    fn FFCreateDevice(service: io_service_t, device: *mut *mut c_void) -> i32;
    fn FFReleaseDevice(device: *mut c_void) -> i32;
    fn FFDeviceSendForceFeedbackCommand(device: *mut c_void, command: u32) -> i32;
    fn FFDeviceCreateEffect(device: *mut c_void, kind: *const CFUUID, effect: *mut Effect, made: *mut *mut c_void) -> i32;
    fn FFEffectSetParameters(effect: *mut c_void, to: *mut Effect, which: u32) -> i32;
    fn FFEffectStart(effect: *mut c_void, times: u32, flags: u32) -> i32;
}

/// Whether a device has motors that this shakes.
pub fn has_motors(service: io_service_t) -> bool {
    // SAFETY: a service that is held through the call.
    unsafe { FFIsForceFeedback(service) == 0 }
}

pub struct Motors {
    device: NonNull<c_void>,
    /// The wave, once they have shaken.
    wave: Option<NonNull<c_void>>,
}

impl Motors {
    /// Those of a device that has some.
    pub fn new(service: io_service_t) -> io::Result<Motors> {
        let mut device = null_mut();
        // SAFETY: a service that is held through the calls, and a place for the device, which this releases.
        unsafe {
            check(FFCreateDevice(service, &mut device))?;
            let motors = Motors { device: NonNull::new(device).ok_or(io::ErrorKind::NotFound)?, wave: None };
            check(FFDeviceSendForceFeedbackCommand(device, RESET))?;
            check(FFDeviceSendForceFeedbackCommand(device, ACTUATORS_ON))?;
            Ok(motors)
        }
    }

    pub fn shake(&mut self, [low, high]: [u16; 2]) -> io::Result<()> {
        // (They are all one motor to the framework.)
        let strength = (u32::from(low / 2) + u32::from(high / 2)) / 2;
        let mut wave = Wave { magnitude: strength * MOST / 0x7fff, period: 1_000_000, ..Wave::default() };
        let (mut axes, mut directions) = ([0; 2], [0; 2]);
        let mut effect = Effect {
            size: size_of::<Effect>() as u32,
            flags: OBJECT_OFFSETS | CARTESIAN,
            length: LONGEST,
            sample_period: 0,
            gain: MOST,
            button: NO_BUTTON,
            repeat: 0,
            axis_count: 2,
            axes: axes.as_mut_ptr(),
            directions: directions.as_mut_ptr(),
            envelope: null_mut(),
            wave_size: size_of::<Wave>() as u32,
            wave: &mut wave,
            delay: 0,
        };
        // SAFETY: an effect laid out as the framework has it, whose parts are there through the calls, for this device.
        unsafe {
            let wave = if let Some(wave) = self.wave {
                check(FFEffectSetParameters(wave.as_ptr(), &mut effect, LENGTH_AND_WAVE))?;
                wave
            } else {
                let mut made = null_mut();
                let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = SINE;
                let sine = CFUUID::constant_uuid_with_bytes(None, a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p).ok_or(io::ErrorKind::OutOfMemory)?;
                check(FFDeviceCreateEffect(self.device.as_ptr(), &*sine, &mut effect, &mut made))?;
                *self.wave.insert(NonNull::new(made).ok_or(io::ErrorKind::NotFound)?)
            };
            check(FFEffectStart(wave.as_ptr(), 1, 0))
        }
    }
}

/// They shake no more, as nothing of the device's is left.
impl Drop for Motors {
    fn drop(&mut self) {
        // SAFETY: a device that this made, which nothing uses after this.
        unsafe { FFReleaseDevice(self.device.as_ptr()) };
    }
}

fn check(result: i32) -> io::Result<()> {
    if result >= 0 { Ok(()) } else { Err(io::Error::other(format!("ForceFeedback's error {result:#010x}"))) }
}
