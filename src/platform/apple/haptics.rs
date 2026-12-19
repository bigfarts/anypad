//! A controller's motors, which CoreHaptics plays a sound on for as long as they are to shake, as loud as that is.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AllocAnyThread, msg_send};
use objc2_core_haptics::{
    CHHapticDynamicParameter, CHHapticDynamicParameterIDHapticIntensityControl, CHHapticEngine, CHHapticEngineStoppedReason, CHHapticEvent,
    CHHapticEventParameter, CHHapticEventParameterIDHapticIntensity, CHHapticEventTypeHapticContinuous, CHHapticPattern, CHHapticPatternPlayer,
};
use objc2_foundation::{NSArray, NSError};
use objc2_game_controller::{
    GCDeviceHaptics, GCHapticDurationInfinite, GCHapticsLocality, GCHapticsLocalityHandles, GCHapticsLocalityLeftHandle, GCHapticsLocalityLeftTrigger,
    GCHapticsLocalityRightHandle, GCHapticsLocalityRightTrigger, GCHapticsLocalityTriggers,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What a controller has to shake with.
pub struct Motors {
    haptics: Retained<GCDeviceHaptics>,
    /// The one for low sounds and the one for high ones, from when they first shake, and those in the triggers.
    handles: [Option<Motor>; 2],
    triggers: [Option<Motor>; 2],
}

impl Motors {
    pub fn of(haptics: Retained<GCDeviceHaptics>) -> Motors {
        Motors { haptics, handles: [None, None], triggers: [None, None] }
    }

    /// Whether there are any in its handles, and in its triggers.
    pub fn places(&self) -> [bool; 2] {
        // SAFETY: constants and a property of the framework's.
        unsafe {
            let places = self.haptics.supportedLocalities();
            [GCHapticsLocalityHandles, GCHapticsLocalityTriggers].map(|place| places.containsObject(place))
        }
    }

    pub fn shake(&mut self, strengths: [u16; 2]) {
        // SAFETY: constants of the framework's.
        let places = unsafe { [GCHapticsLocalityLeftHandle, GCHapticsLocalityRightHandle] };
        shake(&self.haptics, &mut self.handles, places, strengths);
    }

    pub fn shake_triggers(&mut self, strengths: [u16; 2]) {
        // SAFETY: as above.
        let places = unsafe { [GCHapticsLocalityLeftTrigger, GCHapticsLocalityRightTrigger] };
        shake(&self.haptics, &mut self.triggers, places, strengths);
    }
}

fn shake(haptics: &GCDeviceHaptics, motors: &mut [Option<Motor>; 2], places: [&GCHapticsLocality; 2], strengths: [u16; 2]) {
    for ((motor, place), strength) in motors.iter_mut().zip(places).zip(strengths) {
        // (The system stops it for reasons of its own. It is another one then.)
        if motor.as_ref().is_some_and(|motor| motor.lost.load(Ordering::Relaxed)) {
            *motor = None;
        }
        let done = match motor {
            None if strength == 0 => Ok(()),
            None => Motor::new(haptics, place).and_then(|new| motor.insert(new).shake(strength)),
            Some(motor) => motor.shake(strength),
        };
        if let Err(why) = done {
            log::warn!("gamepad: its motors: {}", why.map_or("there is none".into(), |why| why.localizedDescription().to_string()));
        }
    }
}

/// One of them.
struct Motor {
    engine: Retained<CHHapticEngine>,
    player: Retained<ProtocolObject<dyn CHHapticPatternPlayer>>,
    shakes: bool,
    /// Whether the system has stopped the engine, and what played on it.
    lost: Arc<AtomicBool>,
}

impl Motor {
    /// The one at a place, or why it can't be had.
    fn new(haptics: &GCDeviceHaptics, place: &GCHapticsLocality) -> Result<Motor, Option<Retained<NSError>>> {
        let lost = Arc::new(AtomicBool::new(false));
        let is_lost = || {
            let lost = lost.clone();
            move || lost.store(true, Ordering::Relaxed)
        };
        let (stopped, reset) = (is_lost(), is_lost());
        let (stopped, reset) = (RcBlock::new(move |_: CHHapticEngineStoppedReason| stopped()), RcBlock::new(reset));
        // SAFETY: each is called as its framework declares it, and the engine keeps the blocks, which any thread may run.
        unsafe {
            let engine: Option<Retained<CHHapticEngine>> = msg_send![haptics, createEngineWithLocality: place];
            let engine = engine.ok_or(None)?;
            engine.startAndReturnError()?;
            engine.setStoppedHandler(RcBlock::as_ptr(&stopped));
            engine.setResetHandler(RcBlock::as_ptr(&reset));
            let loudest = CHHapticEventParameter::initWithParameterID_value(CHHapticEventParameter::alloc(), CHHapticEventParameterIDHapticIntensity, 1.0);
            let sound = CHHapticEvent::initWithEventType_parameters_relativeTime_duration(
                CHHapticEvent::alloc(),
                CHHapticEventTypeHapticContinuous,
                &NSArray::from_retained_slice(&[loudest]),
                0.0,
                GCHapticDurationInfinite.into(),
            );
            let pattern = CHHapticPattern::initWithEvents_parameters_error(CHHapticPattern::alloc(), &NSArray::from_retained_slice(&[sound]), &NSArray::new())?;
            let player = engine.createPlayerWithPattern_error(&pattern)?;
            Ok(Motor { engine, player, shakes: false, lost })
        }
    }

    fn shake(&mut self, strength: u16) -> Result<(), Option<Retained<NSError>>> {
        // SAFETY: as above.
        unsafe {
            if strength > 0 {
                let strength = f32::from(strength) / f32::from(u16::MAX);
                let parameter = CHHapticDynamicParameter::alloc();
                let loud = CHHapticDynamicParameter::initWithParameterID_value_relativeTime(parameter, CHHapticDynamicParameterIDHapticIntensityControl, strength, 0.0);
                self.player.sendParameters_atTime_error(&NSArray::from_retained_slice(&[loud]), 0.0)?;
            }
            match (strength > 0, self.shakes) {
                (true, false) => self.player.startAtTime_error(0.0)?,
                (false, true) => self.player.stopAtTime_error(0.0)?,
                _ => {}
            }
        }
        self.shakes = strength > 0;
        Ok(())
    }
}

/// It shakes no more.
impl Drop for Motor {
    fn drop(&mut self) {
        // SAFETY: as above. Nothing is to be done when it has stopped.
        unsafe {
            let _ = self.player.cancelAndReturnError();
            self.engine.stopWithCompletionHandler(std::ptr::null_mut());
        }
    }
}
