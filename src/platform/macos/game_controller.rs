//! The controllers macOS has drivers of its own for, through its GameController framework. Those it keeps to itself
//! can't be read any other way, such as Xbox's over USB.
//!
//! The framework is the main thread's: it brings its controllers up to date in that thread's run loop, so this reads
//! them there, whenever the loop has done its work. A program that runs none, which no window is without, has none of
//! these.

use crate::platform::apple::{Model, Reading};
use crate::drivers::reader::{Asked, Line, News, Reader};
use crate::devices::{PadType, System, UsbId};
use crate::drivers::roster::Twins;
use crate::devices::ids::*;
use crate::pads::Pad;
use objc2::rc::{Retained, autoreleasepool};
use objc2::{ClassType, msg_send};
use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFRetained, CFRunLoop, CFRunLoopActivity, CFRunLoopObserver, CFRunLoopObserverContext, CFRunLoopTimer, kCFRunLoopCommonModes,
};
use objc2_game_controller::GCController;
use objc2_io_kit::IOHIDDevice;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Whether the framework has a driver for a HID device.
pub(super) fn reads(device: &IOHIDDevice) -> bool {
    if super::is_made_up(device) {
        return false;
    }
    // (It may not have seen it yet.)
    (0..3).any(|turn| {
        std::thread::sleep(Duration::from_millis(10) * turn.min(1));
        // SAFETY: the class method as the framework declares it, and a device held through the call.
        unsafe { msg_send![GCController::class(), supportsHIDDevice: device] }
    })
}

/// Hand `reader` the framework's controllers, for as long as it is wanted.
pub(super) fn watch(reader: Arc<Reader>) {
    if let Some(main) = CFRunLoop::main() {
        watch_in(&main, reader);
    }
}

fn watch_in(run_loop: &CFRunLoop, reader: Arc<Reader>) {
    // SAFETY: a timer that does nothing but end the run loop's wait.
    let timer = unsafe { CFRunLoopTimer::new(None, f64::MAX, f64::MAX, 0, 0, Some(nothing), null_mut()) };
    let Some(timer) = timer.map(Timer) else { return };
    // SAFETY: a constant of the framework's.
    run_loop.add_timer(Some(&timer.0), unsafe { kCFRunLoopCommonModes });
    let watching = Box::into_raw(Box::new(Watching { reader, controllers: Vec::new(), start: Instant::now(), timer }));
    let mut context = CFRunLoopObserverContext { version: 0, info: watching.cast(), retain: None, release: None, copyDescription: None };
    // SAFETY: the context is copied, and what it points to is there till `look` drops it and the observer with it.
    unsafe {
        let observer = CFRunLoopObserver::new(None, CFRunLoopActivity::BeforeWaiting.0, true, 0, Some(look), &mut context);
        run_loop.add_observer(observer.as_deref(), kCFRunLoopCommonModes);
    }
    run_loop.wake_up();
}

unsafe extern "C-unwind" fn nothing(_timer: *mut CFRunLoopTimer, _context: *mut c_void) {}

/// What ends the run loop's wait when there is something to do by itself. The run loop has it for as long as this is
/// kept.
struct Timer(CFRetained<CFRunLoopTimer>);

impl Drop for Timer {
    fn drop(&mut self) {
        self.0.invalidate();
    }
}

/// What the main thread's run loop has this read.
struct Watching {
    reader: Arc<Reader>,
    start: Instant,
    timer: Timer,
    /// Those it listed the last time, and what is told of those that are for this.
    controllers: Vec<(Retained<GCController>, Option<Told>)>,
}

/// The main thread's run loop has nothing more to do for now: `context` is the [`Watching`].
unsafe extern "C-unwind" fn look(observer: *mut CFRunLoopObserver, _activity: CFRunLoopActivity, context: *mut c_void) {
    let watching = context.cast::<Watching>();
    // SAFETY: what `watch` gave it, which only this uses, on the one thread it runs on. It doesn't run again once the
    // observer, which is there through this call, is invalid.
    unsafe {
        if (*watching).reader.wanted() {
            autoreleasepool(|_| (*watching).look());
        } else {
            (*observer).invalidate();
            drop(Box::from_raw(watching));
        }
    }
}

impl Watching {
    fn look(&mut self) {
        // SAFETY: the framework's own list, on the main thread.
        let listed = unsafe { GCController::controllers() }.to_vec();
        self.controllers.retain(|(known, _)| listed.contains(known));
        for controller in listed {
            if !self.controllers.iter().any(|(known, _)| *known == controller) {
                let told = Told::of(&controller, &self.reader);
                self.controllers.push((controller, told));
            }
        }
        for (_, told) in &mut self.controllers {
            let Some(told) = told else { continue };
            told.look(self.start.elapsed());
        }
        let due = self.controllers.iter().filter_map(|(_, told)| told.as_ref()?.asked.due()).min();
        let wait = due.map_or(f64::MAX, |due| CFAbsoluteTimeGetCurrent() + due.saturating_duration_since(Instant::now()).as_secs_f64());
        self.timer.0.set_next_fire_date(wait);
    }
}

/// The main thread's run loop.
struct Main(CFRetained<CFRunLoop>);

// SAFETY: it may be woken up from any thread, which is all this is used for there.
unsafe impl Send for Main {}
unsafe impl Sync for Main {}

impl Main {
    fn wake(&self) {
        self.0.wake_up();
    }
}

/// A controller that is told of.
struct Told {
    reading: Reading,
    held: Option<Pad>,
    asked: Asked,
    line: Line,
}

impl Told {
    /// One the framework has just listed, if it is a gamepad.
    fn of(controller: &Retained<GCController>, reader: &Reader) -> Option<Told> {
        let (reading, layout) = Reading::of(controller, &reader.own)?;
        if reader.steam.keeps(System::MacOs, layout.id, 0) {
            return None;
        }
        let line = reader.line();
        if let Some(main) = CFRunLoop::main().map(Main) {
            line.ring_with(Arc::new(move || main.wake()));
        }
        line.tell(0, News::BySystem { info: reading.info(&layout).into(), twins: twins(layout.model, &layout.name) });
        Some(Told { reading, held: None, asked: Asked::default(), line })
    }

    /// Do what is asked of it, and tell what it holds and feels, if that has changed.
    fn look(&mut self, now: Duration) {
        while let Some((_, ask)) = self.asked.next(&self.line, Instant::now()) {
            self.reading.does(ask);
        }
        self.reading.felt(now).for_each(|sensed| self.line.tell(0, News::Sensed(sensed)));
        let now = self.reading.pad();
        if self.held.replace(now) != Some(now) {
            self.line.tell(0, News::Holds(now));
        }
    }
}

/// Which HID devices a controller may be, by its name too.
fn twins(model: Model, name: &str) -> Twins {
    const ADAPTERS: &[UsbId] = &[
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER),
        (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER1),
        (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER2),
        (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER3),
    ];
    match model {
        Model::Xbox => Twins::OfTypes(&[PadType::XboxOne, PadType::Xbox360]),
        Model::Ps4 => Twins::OfTypes(&[PadType::Ps4]),
        Model::Ps5 => Twins::OfTypes(&[PadType::Ps5]),
        Model::SwitchPro => Twins::OfTypes(&[PadType::SwitchPro]),
        Model::JoyConPair => Twins::OfTypes(&[PadType::JoyConPair, PadType::JoyConLeft, PadType::JoyConRight]),
        Model::JoyCon(id) => Twins::OfId(id),
        _ if name.starts_with("NVIDIA Controller") => Twins::OfId((VENDOR_NVIDIA, PRODUCT_NVIDIA_SHIELD_CONTROLLER_V104)),
        _ if name.starts_with("Stadia") => Twins::OfId((VENDOR_GOOGLE, PRODUCT_GOOGLE_STADIA_CONTROLLER)),
        _ if name.contains("GameCube Controller Adapter") => Twins::OfIds(ADAPTERS),
        _ if name == "8Bitdo SN30 Pro" => Twins::OfIds(&[(VENDOR_8BITDO, PRODUCT_8BITDO_SN30_PRO), (VENDOR_8BITDO, PRODUCT_8BITDO_SN30_PRO_BT)]),
        _ if name == "8BitDo Pro 2" => Twins::OfIds(&[(VENDOR_8BITDO, PRODUCT_8BITDO_PRO_2), (VENDOR_8BITDO, PRODUCT_8BITDO_PRO_2_BT)]),
        _ if name == "8BitDo Pro 3" => Twins::OfId((VENDOR_8BITDO, PRODUCT_8BITDO_PRO_3)),
        _ if name.starts_with("8BitDo Ultimate 2 Wireless") => Twins::OfId((VENDOR_8BITDO, PRODUCT_8BITDO_ULTIMATE2_WIRELESS)),
        _ => Twins::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::steam::Steam;
    use crate::{Axis, Button};
    use objc2::runtime::AnyObject;
    use objc2::{AllocAnyThread, DefinedClass, define_class};
    use objc2_core_foundation::kCFRunLoopDefaultMode;
    use objc2_foundation::{NSDictionary, NSString};
    use objc2_game_controller::{GCControllerAxisInput, GCControllerButtonInput, GCPhysicalInputProfile, GCSystemGestureState};
    use std::cell::Cell;
    use std::ptr::null_mut;

    /// Where an element is, and whether the system has a use for it, or had.
    #[derive(Default)]
    struct At(Cell<f32>, Cell<bool>);

    define_class!(
        #[unsafe(super(GCControllerAxisInput))]
        #[ivars = At]
        struct MadeAxis;

        impl MadeAxis {
            #[unsafe(method(value))]
            fn at(&self) -> f32 {
                self.ivars().0.get()
            }

            #[unsafe(method(isAnalog))]
            fn analog(&self) -> bool {
                true
            }
        }
    );

    define_class!(
        #[unsafe(super(GCControllerButtonInput))]
        #[ivars = At]
        struct MadeButton;

        impl MadeButton {
            #[unsafe(method(isPressed))]
            fn pressed(&self) -> bool {
                self.ivars().0.get() > 0.0
            }

            #[unsafe(method(isAnalog))]
            fn analog(&self) -> bool {
                false
            }

            #[unsafe(method(isBoundToSystemGesture))]
            fn bound(&self) -> bool {
                self.ivars().1.get()
            }

            #[unsafe(method(setPreferredSystemGestureState:))]
            fn set_gesture(&self, state: GCSystemGestureState) {
                self.ivars().1.set(state != GCSystemGestureState::Disabled);
            }
        }
    );

    define_class!(
        #[unsafe(super(GCPhysicalInputProfile))]
        #[ivars = (Retained<MadeAxis>, Retained<MadeButton>)]
        struct MadeProfile;

        impl MadeProfile {
            #[unsafe(method_id(elements))]
            fn all(&self) -> Retained<NSDictionary<NSString, AnyObject>> {
                let (axis, button) = self.ivars();
                let keys = ["Left Thumbstick X Axis", "Button Home"].map(NSString::from_str);
                NSDictionary::from_slices(&[&*keys[0], &*keys[1]], &[axis.as_ref() as &AnyObject, button.as_ref()])
            }

            #[unsafe(method_id(buttons))]
            fn only_buttons(&self) -> Retained<NSDictionary<NSString, AnyObject>> {
                NSDictionary::from_slices(&[&*NSString::from_str("Button Home")], &[self.ivars().1.as_ref()])
            }
        }
    );

    define_class!(
        #[unsafe(super(GCController))]
        #[ivars = Retained<MadeProfile>]
        struct MadeController;

        impl MadeController {
            #[unsafe(method_id(vendorName))]
            fn name(&self) -> Option<Retained<NSString>> {
                Some(NSString::from_str("Controller"))
            }

            #[unsafe(method_id(productCategory))]
            fn category(&self) -> Retained<NSString> {
                NSString::from_str("Xbox One")
            }

            #[unsafe(method_id(physicalInputProfile))]
            fn profile(&self) -> Retained<GCPhysicalInputProfile> {
                self.ivars().clone().into_super()
            }
        }
    );

    /// A controller of the framework's is read by what the framework says of it.
    #[test]
    fn a_controller_is_read() {
        // SAFETY: what each class inherits its start from takes nothing.
        let (axis, button, controller) = unsafe {
            let axis: Retained<MadeAxis> = msg_send![super(MadeAxis::alloc().set_ivars(At::default())), init];
            let button: Retained<MadeButton> = msg_send![super(MadeButton::alloc().set_ivars(At(Cell::new(0.0), Cell::new(true)))), init];
            let profile: Retained<MadeProfile> = msg_send![super(MadeProfile::alloc().set_ivars((axis.clone(), button.clone()))), init];
            let controller: Retained<MadeController> = msg_send![super(MadeController::alloc().set_ivars(profile)), init];
            (axis, button, controller.into_super())
        };
        let (reader, told, _wanting) = Reader::new(Steam::default(), Arc::default());
        let mut reading = Told::of(&controller, &reader).unwrap();
        assert!(!button.ivars().1.get(), "the system's use of it is off");
        let mut look = || {
            reading.look(Duration::ZERO);
            told.take().into_iter().map(|sent| sent.news).collect::<Vec<_>>()
        };
        let mut pad = Pad::default();
        let [News::BySystem { info, .. }, News::Holds(held)] = &look()[..] else { panic!() };
        assert_eq!((&*info.name, &info.buttons[..], *held), ("Xbox One Wireless Controller", &[Button::Guide][..], pad));
        assert_eq!(look(), []);
        button.ivars().0.set(1.0);
        axis.ivars().0.set(-1.0);
        pad.set(Button::Guide, true);
        pad.set_axis(Axis::LeftX, -1.0);
        assert_eq!(look(), [News::Holds(pad)]);
        drop(reading);
        assert!(matches!(told.take()[..], [ref sent] if sent.news == News::Gone));
    }

    /// The run loop reads them for as long as they are wanted, and has nothing left of it then.
    #[test]
    fn the_run_loop_lets_go() {
        let (reader, _, wanting) = Reader::new(Steam::default(), Arc::default());
        let reader = Arc::new(reader);
        let run_loop = CFRunLoop::current().unwrap();
        watch_in(&run_loop, reader.clone());
        // SAFETY: a constant of the framework's.
        let mode = unsafe { kCFRunLoopDefaultMode };
        // (A run loop with nothing but an observer doesn't run. The main thread's always has more.)
        // SAFETY: a timer that does nothing, which the run loop holds.
        unsafe {
            unsafe extern "C-unwind" fn nothing(_: *mut objc2_core_foundation::CFRunLoopTimer, _: *mut c_void) {}
            let timer = objc2_core_foundation::CFRunLoopTimer::new(None, 0.0, 0.001, 0, 0, Some(nothing), null_mut());
            run_loop.add_timer(timer.as_deref(), mode);
        }
        let turn = || CFRunLoop::run_in_mode(mode, 0.02, false);
        turn();
        assert_eq!(Arc::strong_count(&reader), 2);
        drop(wanting);
        turn();
        assert_eq!(Arc::strong_count(&reader), 1);
        turn();
    }
}
