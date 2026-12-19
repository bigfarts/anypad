//! The controllers macOS has drivers of its own for, through its GameController framework. Those it keeps to itself
//! can't be read any other way, such as Xbox's over USB.
//!
//! The framework is the main thread's: it brings its controllers up to date in that thread's run loop, so this reads
//! them there, whenever the loop has done its work. A program that runs none, which no window is without, has none of
//! these.

use super::mappings::GAME_CONTROLLER;
use crate::platform::desktop::devices::{self, PadType, System, Twins, UsbId};
use crate::platform::desktop::guid::{Guid, bus, crc16};
use crate::platform::desktop::ids::*;
use crate::platform::desktop::mapping::{Input, Mapping, Output, Span};
use crate::platform::desktop::numbered::{HIGH, Numbered};
use crate::platform::desktop::reader::{Line, News, Reader};
use crate::platform::desktop::steam::Steam;
use crate::platform::pads::Pad;
use crate::{Axis, Button};
use objc2::rc::{Retained, autoreleasepool};
use objc2::{ClassType, available, msg_send};
use objc2_core_foundation::{CFRunLoop, CFRunLoopActivity, CFRunLoopObserver, CFRunLoopObserverContext, kCFRunLoopCommonModes};
use objc2_foundation::NSString;
use objc2_game_controller::{GCController, GCControllerPlayerIndex, GCControllerAxisInput, GCControllerButtonInput, GCControllerElement, GCDevice, GCSystemGestureState};
use objc2_io_kit::IOHIDDevice;
use std::ffi::c_void;
use std::sync::Arc;
use std::time::Duration;

/// Whether the framework has a driver for a HID device.
pub(super) fn reads(device: &IOHIDDevice) -> bool {
    if super::is_made_up(device) || !available!(macos = 11.0) {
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
    if let Some(main) = CFRunLoop::main().filter(|_| available!(macos = 11.0)) {
        watch_in(&main, reader);
    }
}

fn watch_in(run_loop: &CFRunLoop, reader: Arc<Reader>) {
    let watching = Box::into_raw(Box::new(Watching { reader, controllers: Vec::new() }));
    let mut context = CFRunLoopObserverContext { version: 0, info: watching.cast(), retain: None, release: None, copyDescription: None };
    // SAFETY: the context is copied, and what it points to is there till `look` drops it and the observer with it.
    unsafe {
        let observer = CFRunLoopObserver::new(None, CFRunLoopActivity::BeforeWaiting.0, true, 0, Some(look), &mut context);
        run_loop.add_observer(observer.as_deref(), kCFRunLoopCommonModes);
    }
    run_loop.wake_up();
}

/// What the main thread's run loop has this read.
struct Watching {
    reader: Arc<Reader>,
    /// Those it listed the last time, and the reading of those that are for this.
    controllers: Vec<(Retained<GCController>, Option<Reading>)>,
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
                let reading = Reading::of(&controller, &self.reader);
                self.controllers.push((controller, reading));
            }
        }
        for (controller, reading) in &mut self.controllers {
            let Some(reading) = reading else { continue };
            reading.look();
            if let Some(player) = reading.line.player(0).filter(|player| reading.player != Some(*player)) {
                reading.player = Some(player);
                // (The framework has no more than four.)
                let player = if player < 4 { GCControllerPlayerIndex(player.into()) } else { GCControllerPlayerIndex::IndexUnset };
                // SAFETY: a property of a controller the framework listed, on the main thread.
                unsafe { controller.setPlayerIndex(player) };
            }
        }
    }
}

/// A controller, as it is read.
struct Reading {
    axes: Vec<Retained<GCControllerElement>>,
    buttons: Vec<Retained<GCControllerButtonInput>>,
    numbered: Numbered,
    held: Option<Pad>,
    /// Whose it has been said to be.
    player: Option<u8>,
    line: Line,
}

impl Reading {
    /// One the framework has just listed, if it is a gamepad.
    fn of(controller: &GCController, reader: &Reader) -> Option<Reading> {
        // SAFETY: properties the framework declares so, of a controller it listed, on the main thread.
        let (name, category, elements) = unsafe {
            if available!(macos = 11.3) && !GCController::shouldMonitorBackgroundEvents() {
                GCController::setShouldMonitorBackgroundEvents(true);
            }
            let category: Option<Retained<NSString>> = msg_send![controller, productCategory];
            let profile = controller.physicalInputProfile();
            // (The system has a use of its own for some buttons, whoever reads them.)
            for button in profile.buttons().allValues().iter().filter(|button| button.isBoundToSystemGesture()) {
                button.setPreferredSystemGestureState(GCSystemGestureState::Disabled);
            }
            (controller.vendorName().map(|name| name.to_string()), category.map(|category| category.to_string()), profile.elements())
        };
        let elements: Vec<_> = elements.allKeys().iter().filter_map(|key| Some((key.to_string(), elements.objectForKey(&key)?))).collect();
        let kinds: Vec<_> = elements.iter().map(|(name, element)| (name.as_str(), Element::of(element))).collect();
        let layout = Layout::of(name.as_deref(), category.as_deref(), &kinds, &reader.steam)?;
        let get = |name: &String| elements.iter().find(|(key, _)| key == name).map(|(_, element)| element.clone());
        let line = reader.line();
        line.tell(0, News::Joystick { twins: layout.twins });
        Some(Reading {
            axes: layout.axes.iter().filter_map(get).collect(),
            buttons: layout.buttons.iter().filter_map(|name| get(name)?.downcast().ok()).collect(),
            numbered: layout.numbered(),
            held: None,
            player: None,
            line,
        })
    }

    /// Tell what it holds, if that has changed.
    fn look(&mut self) {
        for (number, axis) in self.axes.iter().enumerate() {
            // SAFETY: values of elements the framework gave out, on the main thread.
            let at = unsafe { axis.downcast_ref::<GCControllerAxisInput>().map(|axis| axis.value()).or_else(|| Some(axis.downcast_ref::<GCControllerButtonInput>()?.value())) };
            self.numbered.axis(number, place(at.unwrap_or(0.0)));
        }
        for (number, button) in self.buttons.iter().enumerate() {
            // SAFETY: as above.
            self.numbered.button(number, unsafe { button.isPressed() });
        }
        let now = Some(self.numbered.pad());
        if self.held != now {
            self.held = now;
            self.line.tell(0, News::Holds(self.numbered.pad()));
        }
    }
}

/// Where an axis is, of where every system's axes go.
pub(super) fn place(at: f32) -> i32 {
    (at * HIGH as f32) as i32
}

/// What an element is, as far as it is read here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Element {
    Axis { analog: bool },
    Button { analog: bool },
    /// A d-pad, a stick or a touchpad, whose parts are elements too.
    Other,
}

impl Element {
    fn of(element: &GCControllerElement) -> Element {
        // SAFETY: a property of an element the framework gave out, on the main thread.
        let analog = unsafe { element.isAnalog() };
        if element.downcast_ref::<GCControllerAxisInput>().is_some() {
            Element::Axis { analog }
        } else if element.downcast_ref::<GCControllerButtonInput>().is_some() {
            Element::Button { analog }
        } else {
            Element::Other
        }
    }
}

/// How a controller is read: its elements by their names, in the order their numbers are.
pub(super) struct Layout {
    pub axes: Vec<String>,
    pub buttons: Vec<String>,
    id: UsbId,
    pub mapping: Mapping,
    twins: Twins,
}

/// A model that is told by what the framework says its controllers are.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Model {
    Xbox,
    Ps4,
    Ps5,
    SwitchPro,
    JoyConPair,
    /// One of the two, held sideways.
    JoyCon(UsbId),
    Remote,
    Other,
}

impl Model {
    fn of(category: &str) -> Model {
        match category {
            "Xbox One" => Model::Xbox,
            "DualShock 4" => Model::Ps4,
            "DualSense" => Model::Ps5,
            "Switch Pro Controller" => Model::SwitchPro,
            "Nintendo Switch Joy-Con (L/R)" => Model::JoyConPair,
            "Nintendo Switch Joy-Con (L)" => Model::JoyCon((VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT)),
            "Nintendo Switch Joy-Con (R)" => Model::JoyCon((VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT)),
            _ if category.starts_with("Siri Remote") => Model::Remote,
            _ => Model::Other,
        }
    }

    /// Which HID devices one may be, by its name too.
    fn twins(self, name: &str) -> Twins {
        const ADAPTERS: &[UsbId] = &[
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER),
            (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER1),
            (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER2),
            (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER3),
        ];
        match self {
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
}

impl Layout {
    pub fn of(name: Option<&str>, category: Option<&str>, elements: &[(&str, Element)], steam: &Steam) -> Option<Layout> {
        let model = Model::of(category.unwrap_or_default());
        let name = name.or(category).unwrap_or("MFi Gamepad");
        // (Steam's own are read as joysticks.)
        if model == Model::Xbox && name.starts_with("GamePad-") {
            return None;
        }
        let has = |element: &str| elements.iter().any(|(name, _)| *name == element);
        let is_backbone = name.starts_with("Backbone One");
        // (The framework doesn't say which id one has, so these are the likely ones.)
        let (id, name) = match model {
            Model::Ps5 if is_backbone => ((VENDOR_BACKBONE, PRODUCT_BACKBONE_ONE_IOS_PS5), name),
            _ if is_backbone => ((VENDOR_BACKBONE, PRODUCT_BACKBONE_ONE_IOS), name),
            Model::Xbox if has("Paddle 1") => ((VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLUETOOTH), "Xbox One Elite 2 Controller"),
            Model::Xbox if has("Button Share") => ((VENDOR_MICROSOFT, PRODUCT_XBOX_SERIES_X_BLE), "Xbox Series X Controller"),
            Model::Xbox => ((VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_S_REV1_BLUETOOTH), "Xbox One Wireless Controller"),
            Model::Ps4 => ((VENDOR_SONY, PRODUCT_SONY_DS4_SLIM), name),
            Model::Ps5 => ((VENDOR_SONY, PRODUCT_SONY_DS5), name),
            Model::SwitchPro => ((VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_PRO), name),
            Model::JoyConPair => ((VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_PAIR), name),
            Model::JoyCon(id) => (id, name),
            Model::Remote | Model::Other => ((VENDOR_APPLE, 4), name),
        };
        if devices::ignored(System::MacOs, steam, id, 0, name) {
            return None;
        }
        let mut used: Vec<_> = elements.iter().filter(|(element, _)| !is_said_twice(element, has, model, is_backbone)).collect();
        used.sort_by_key(|(element, _)| element.to_lowercase());
        let axes: Vec<String> = used.iter().filter(|(_, kind)| matches!(kind, Element::Axis { analog: true } | Element::Button { analog: true })).map(|(name, _)| (*name).into()).collect();
        let buttons: Vec<String> = used.iter().filter(|(_, kind)| matches!(kind, Element::Button { .. })).map(|(name, _)| (*name).into()).collect();
        // (What it has is in the id where others have a version.)
        let has = axes.iter().chain(&buttons).fold(crc16(0, tidy(name).as_bytes()), |crc, element| crc16(crc, element.as_bytes()));
        let guid = Guid::new(bus::BLUETOOTH, (id.0, id.1, has), None, Some(name), b'm', 4);
        let mapping = Mapping::find(steam.mappings.iter().chain(GAME_CONTROLLER), guid).cloned().unwrap_or_else(|| mapping(guid, model, category, &axes, &buttons));
        Some(Layout { axes, buttons, id, mapping, twins: model.twins(name) })
    }

    pub fn numbered(&self) -> Numbered {
        Numbered::new(&self.mapping, [self.axes.len(), self.buttons.len(), 0], &Numbered::rests(self.id, self.axes.len()))
    }
}

/// A name without spaces around it, or more than one between its words.
fn tidy(name: &str) -> String {
    name.split(' ').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Whether an element is another said a second way, or is for something else.
fn is_said_twice(element: &str, has: impl Fn(&str) -> bool, model: Model, is_backbone: bool) -> bool {
    let Some((of, part)) = element.rsplit_once(' ') else { return false };
    let (of, across) = match (of.strip_suffix(" X"), of.strip_suffix(" Y"), part) {
        (Some(of), _, "Axis") => (of, Some(true)),
        (_, Some(of), "Axis") => (of, Some(false)),
        _ => (of, None),
    };
    let has = |part: &str| has(&format!("{of} {part}"));
    let has_axis = match part {
        "Left" | "Right" => has("X Axis"),
        "Up" | "Down" => has("Y Axis"),
        _ => false,
    };
    let has_ends = across.is_some_and(|across| if across { has("Left") && has("Right") } else { has("Up") && has("Down") });
    match of {
        "Left Thumbstick" | "Right Thumbstick" => has_axis,
        // (A remote's is a touchpad.)
        "Direction Pad" if model == Model::Remote => has_axis,
        "Direction Pad" | "Cardinal Direction Pad" => has_ends,
        "Touchpad 1" | "Touchpad 2" => across.is_some() || matches!(part, "Left" | "Right" | "Up" | "Down"),
        // (A pair's never says it is held.)
        "Button" => (part == "Home" && model == Model::JoyConPair) || (part == "Share" && is_backbone),
        _ => false,
    }
}

/// The mapping for a controller by the names of its elements, which are the framework's for all.
fn mapping(id: Guid, model: Model, category: Option<&str>, axes: &[String], buttons: &[String]) -> Mapping {
    use {Button::*, Output::*, Span::*};
    let mut binds: Vec<(Output, Input)> = Vec::new();
    for (number, axis) in (0..).zip(axes) {
        let bind = match axis.as_str() {
            "Left Thumbstick X Axis" | "Direction Pad X Axis" => (Move(Axis::LeftX, Whole), Input::Axis(number, Whole)),
            "Left Thumbstick Y Axis" | "Direction Pad Y Axis" => (Move(Axis::LeftY, Whole), Input::Flipped(number, Whole)),
            "Right Thumbstick X Axis" => (Move(Axis::RightX, Whole), Input::Axis(number, Whole)),
            "Right Thumbstick Y Axis" => (Move(Axis::RightY, Whole), Input::Flipped(number, Whole)),
            "Left Trigger" => (Move(Axis::TriggerLeft, Upper), Input::Axis(number, Upper)),
            "Right Trigger" => (Move(Axis::TriggerRight, Upper), Input::Axis(number, Upper)),
            _ => continue,
        };
        // (The last of two goes.)
        binds.retain(|(output, _)| *output != bind.0);
        binds.push(bind);
    }
    let nintendos = matches!(model, Model::SwitchPro | Model::JoyConPair);
    let sideways = matches!(model, Model::JoyCon(_));
    // (The first remote has no button in the middle of its pad. The others' say A for a press anywhere on it.)
    let has_center = category.and_then(|category| category.strip_prefix("Siri Remote (")).and_then(|which| which.chars().next()).is_some_and(|which| matches!(which, '2'..='9'));
    for (number, button) in (0..).zip(buttons) {
        let output = Press(match button.as_str() {
            "Button A" if has_center => continue,
            "Button A" => if nintendos { East } else { South },
            "Button B" => if nintendos { South } else if sideways { West } else { East },
            "Button X" => if nintendos { North } else if sideways { East } else { West },
            "Button Y" => if nintendos { West } else { North },
            "Direction Pad Left" | "Cardinal Direction Pad Left" => DPadLeft,
            "Direction Pad Right" | "Cardinal Direction Pad Right" => DPadRight,
            "Direction Pad Up" | "Cardinal Direction Pad Up" => DPadUp,
            "Direction Pad Down" | "Cardinal Direction Pad Down" => DPadDown,
            "Left Shoulder" => LeftShoulder,
            "Right Shoulder" => RightShoulder,
            "Left Thumbstick Button" => LeftStick,
            "Right Thumbstick Button" => RightStick,
            "Button Home" => Guide,
            "Button Menu" => if model == Model::Remote { East } else { Start },
            "Button Options" => Back,
            "Button Share" => Misc1,
            "Paddle 1" => RightPaddle1,
            "Paddle 2" => RightPaddle2,
            "Paddle 3" => LeftPaddle1,
            "Paddle 4" => LeftPaddle2,
            "Touchpad Button" => Touchpad,
            "Button Center" => South,
            "Left Trigger" => {
                first(&mut binds, Move(Axis::TriggerLeft, Upper), number);
                continue;
            }
            "Right Trigger" => {
                first(&mut binds, Move(Axis::TriggerRight, Upper), number);
                continue;
            }
            _ => continue,
        });
        first(&mut binds, output, number);
    }
    Mapping { id, crc: None, binds: binds.into() }
}

/// Have a button give this, if nothing does yet.
fn first(binds: &mut Vec<(Output, Input)>, output: Output, button: u8) {
    if !binds.iter().any(|(other, _)| *other == output) {
        binds.push((output, Input::Button(button)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::runtime::AnyObject;
    use objc2::{AllocAnyThread, DefinedClass, define_class};
    use objc2_core_foundation::kCFRunLoopDefaultMode;
    use objc2_foundation::NSDictionary;
    use objc2_game_controller::GCPhysicalInputProfile;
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
        let (axis, button, controller): (Retained<MadeAxis>, Retained<MadeButton>, Retained<MadeController>) = unsafe {
            let axis: Retained<MadeAxis> = msg_send![super(MadeAxis::alloc().set_ivars(At::default())), init];
            let button: Retained<MadeButton> = msg_send![super(MadeButton::alloc().set_ivars(At(Cell::new(0.0), Cell::new(true)))), init];
            let profile: Retained<MadeProfile> = msg_send![super(MadeProfile::alloc().set_ivars((axis.clone(), button.clone()))), init];
            (axis, button, msg_send![super(MadeController::alloc().set_ivars(profile)), init])
        };
        let (reader, told, _wanting) = Reader::new(Steam::default());
        let mut reading = Reading::of(&controller, &reader).unwrap();
        assert!(!button.ivars().1.get(), "the system's use of it is off");
        let mut look = || {
            reading.look();
            told.take().into_iter().map(|sent| sent.news).collect::<Vec<_>>()
        };
        let mut pad = Pad::default();
        assert_eq!(look(), [News::Joystick { twins: Model::Xbox.twins("") }, News::Holds(pad)]);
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
        let (reader, _, wanting) = Reader::new(Steam::default());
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
