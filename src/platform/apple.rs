//! Apple's GameController framework, which macOS and iOS both have: what a controller is by what the framework says of it,
//! and what it holds. The framework's objects are the main thread's.

mod haptics;
#[rustfmt::skip]
pub mod mappings;

use crate::devices::{self, System, UsbId};
use crate::mapping::guid::{Guid, bus, crc16};
use crate::devices::ids::*;
use crate::mapping::{Input, Mapping, Output, Span};
use crate::mapping::numbered::{HIGH, Numbered};
use crate::gamepad::{Ask, Battery, Finger, GRAVITY, Info, Light, Power, Sensed, Sensor, SensorInfo};
use crate::pads::Pad;
use crate::{Axis, Button};
use haptics::Motors;
use mappings::GAME_CONTROLLER;
use objc2::rc::Retained;
use objc2::{AllocAnyThread, available};
use objc2_foundation::ns_string;
use objc2_game_controller::{
    GCColor, GCController, GCControllerAxisInput, GCControllerButtonInput, GCControllerDirectionPad, GCControllerElement, GCControllerPlayerIndex, GCDevice,
    GCDeviceBatteryState, GCSystemGestureState,
};
use std::time::Duration;

/// A controller, as it is read, and what is asked of it. Dropping this puts it back as it was.
pub struct Reading {
    controller: Retained<GCController>,
    axes: Vec<Retained<GCControllerElement>>,
    buttons: Vec<Retained<GCControllerButtonInput>>,
    numbered: Numbered,
    /// Each finger its touchpad can tell apart, if it has one. The framework has each as a d-pad.
    fingers: Option<[Option<Retained<GCControllerDirectionPad>>; 2]>,
    motors: Option<Motors>,
    /// The buttons the system has a use of its own for, whoever reads them, which it leaves meanwhile.
    gestures: Vec<(Retained<GCControllerButtonInput>, GCSystemGestureState)>,
    /// Whether somebody wants to know what its sensors feel, and what they said last.
    feels: bool,
    felt: [Option<[f32; 3]>; 2],
}

impl Reading {
    /// One the framework has just listed, if it is a gamepad, and how it is laid out. Its player's `own` mappings come
    /// first.
    pub fn of(controller: &Retained<GCController>, own: &[Mapping]) -> Option<(Reading, Layout)> {
        // SAFETY: properties the framework declares so, of a controller it listed, on the main thread.
        unsafe {
            if available!(macos = 11.3, ios = 14.5) && !GCController::shouldMonitorBackgroundEvents() {
                GCController::setShouldMonitorBackgroundEvents(true);
            }
            let (name, category, profile) = (controller.vendorName(), controller.productCategory(), controller.physicalInputProfile());
            let elements = profile.elements();
            let elements: Vec<_> = elements.allKeys().iter().filter_map(|key| Some((key.to_string(), elements.objectForKey(&key)?))).collect();
            let kinds: Vec<_> = elements.iter().map(|(name, element)| (name.as_str(), Element::of(element))).collect();
            let layout = Layout::of(name.map(|name| name.to_string()).as_deref(), Some(&category.to_string()), &kinds, own)?;
            let get = |name: &String| elements.iter().find(|(key, _)| key == name).map(|(_, element)| element.clone());
            let buttons = profile.buttons();
            let all = buttons.allValues();
            let gestures = all.iter().filter(|button| button.isBoundToSystemGesture()).map(|button| {
                let was = button.preferredSystemGestureState();
                button.setPreferredSystemGestureState(GCSystemGestureState::Disabled);
                (button, was)
            });
            let has_touchpad = buttons.objectForKey(ns_string!("Touchpad Button")).is_some();
            let fingers = || [ns_string!("Touchpad 1"), ns_string!("Touchpad 2")].map(|finger| profile.dpads().objectForKey(finger));
            let reading = Reading {
                controller: controller.clone(),
                axes: layout.axes.iter().filter_map(get).collect(),
                buttons: layout.buttons.iter().filter_map(|name| get(name)?.downcast().ok()).collect(),
                numbered: layout.numbered(),
                fingers: has_touchpad.then(fingers),
                motors: controller.haptics().map(Motors::of),
                gestures: gestures.collect(),
                feels: false,
                felt: [None; 2],
            };
            Some((reading, layout))
        }
    }

    /// What the controller is, and what it has.
    pub fn info(&self, layout: &Layout) -> Info {
        // SAFETY: properties of a controller the framework listed, on the main thread.
        let (turns, moves, light) = unsafe {
            let motion = self.controller.motion();
            let (turns, moves) = motion.map_or((false, false), |motion| (motion.hasRotationRate(), motion.hasGravityAndUserAcceleration()));
            (turns, moves, self.controller.light())
        };
        let sensors = [(turns, Sensor::Gyroscope), (moves, Sensor::Accelerometer)];
        let [rumble, trigger_rumble] = self.motors.as_ref().map_or([false; 2], Motors::places);
        Info {
            touchpads: self.fingers.iter().map(|fingers| fingers.len() as u8).collect(),
            sensors: sensors.into_iter().filter(|(has, _)| *has).map(|(_, sensor)| SensorInfo { sensor, rate: 0.0 }).collect(),
            rumble,
            trigger_rumble,
            light: if light.is_some() { Light::Color } else { Light::None },
            ..layout.info()
        }
    }

    /// What it holds now.
    pub fn pad(&mut self) -> Pad {
        for (number, axis) in self.axes.iter().enumerate() {
            // SAFETY: values of elements the framework gave out, on the main thread.
            let at = unsafe { axis.downcast_ref::<GCControllerAxisInput>().map(|axis| axis.value()).or_else(|| Some(axis.downcast_ref::<GCControllerButtonInput>()?.value())) };
            self.numbered.axis(number, place(at.unwrap_or(0.0)));
        }
        for (number, button) in self.buttons.iter().enumerate() {
            // SAFETY: as above.
            self.numbered.button(number, unsafe { button.isPressed() });
        }
        let mut pad = self.numbered.pad();
        for (number, finger) in self.fingers.iter().flatten().enumerate() {
            let Some(finger) = finger else { continue };
            // SAFETY: as above.
            let (x, y) = unsafe { (finger.xAxis().value(), finger.yAxis().value()) };
            // (One that is in the very middle isn't there.)
            pad.touch(0, number, ((x, y) != (0.0, 0.0)).then_some(Finger { x: (1.0 + x) / 2.0, y: (1.0 - y) / 2.0, pressure: 1.0 }));
        }
        // SAFETY: as above.
        if let Some((power, full)) = unsafe { self.controller.battery().map(|battery| (battery.batteryState(), battery.batteryLevel())) } {
            let power = match power {
                GCDeviceBatteryState::Discharging => Power::Battery,
                GCDeviceBatteryState::Charging => Power::Charging,
                GCDeviceBatteryState::Full => Power::Charged,
                _ => Power::Unknown,
            };
            pad.set_battery(Battery { power, percent: (power != Power::Unknown).then(|| (full * 100.0).round() as u8) });
        }
        pad
    }

    /// What its sensors feel, if that is wanted and has changed. The time is by any clock that only goes on.
    pub fn felt(&mut self, now: Duration) -> impl Iterator<Item = Sensed> {
        // SAFETY: values of what the framework gave out, on the main thread.
        let felt = unsafe {
            self.controller.motion().filter(|motion| self.feels && motion.sensorsActive()).map(|motion| {
                let (turns, moves) = (motion.rotationRate(), motion.acceleration());
                [
                    motion.hasRotationRate().then(|| [turns.x, turns.z, -turns.y].map(|around| around as f32)),
                    motion.hasGravityAndUserAcceleration().then(|| [moves.x, moves.y, moves.z].map(|along| -along as f32 * GRAVITY)),
                ]
            })
        };
        let last = &mut self.felt;
        felt.into_iter().flatten().zip([Sensor::Gyroscope, Sensor::Accelerometer]).zip(last).filter_map(move |((felt, sensor), last)| {
            let felt = felt.filter(|felt| *last != Some(*felt))?;
            *last = Some(felt);
            Some(Sensed { sensor, felt, at: now })
        })
    }

    /// Do what is asked of the controller.
    pub fn does(&mut self, ask: Ask) {
        // SAFETY: properties of a controller the framework listed, on the main thread.
        unsafe {
            match (ask, &mut self.motors) {
                // (The framework has no more than four.)
                (Ask::Player(player), _) => {
                    let player = player.filter(|player| *player < 4).map_or(GCControllerPlayerIndex::IndexUnset, |player| GCControllerPlayerIndex(player.into()));
                    self.controller.setPlayerIndex(player);
                }
                (Ask::Rumble(strengths, _), Some(motors)) => motors.shake(strengths),
                (Ask::RumbleTriggers(strengths, _), Some(motors)) => motors.shake_triggers(strengths),
                (Ask::Light(color), _) => {
                    if let Some(light) = self.controller.light() {
                        let [red, green, blue] = color.map(|part| f32::from(part) / 255.0);
                        light.setColor(&GCColor::initWithRed_green_blue(GCColor::alloc(), red, green, blue));
                    }
                }
                (Ask::Sensors(wanted), _) => {
                    (self.feels, self.felt) = (wanted, [None; 2]);
                    if let Some(motion) = self.controller.motion() {
                        motion.setSensorsActive(wanted);
                    }
                }
                _ => {}
            }
        }
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        if self.feels {
            self.does(Ask::Sensors(false));
        }
        self.does(Ask::Player(None));
        for (button, was) in &self.gestures {
            // SAFETY: as above.
            unsafe { button.setPreferredSystemGestureState(*was) };
        }
    }
}

/// Where an axis is, of where every system's axes go.
pub fn place(at: f32) -> i32 {
    (at * HIGH as f32) as i32
}

/// What an element is, as far as it is read here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Element {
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
pub struct Layout {
    pub axes: Vec<String>,
    pub buttons: Vec<String>,
    pub id: UsbId,
    pub guid: Guid,
    pub mapping: Mapping,
    #[cfg_attr(ios, allow(dead_code))]
    pub model: Model,
    pub name: String,
}

/// A model that is told by what the framework says its controllers are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Model {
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
}

impl Layout {
    pub fn of(name: Option<&str>, category: Option<&str>, elements: &[(&str, Element)], own: &[Mapping]) -> Option<Layout> {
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
        if devices::ignored(System::MacOs, id, name) {
            return None;
        }
        let mut used: Vec<_> = elements.iter().filter(|(element, _)| !is_said_twice(element, has, model, is_backbone)).collect();
        used.sort_by_key(|(element, _)| element.to_lowercase());
        let axes: Vec<String> = used.iter().filter(|(_, kind)| matches!(kind, Element::Axis { analog: true } | Element::Button { analog: true })).map(|(name, _)| (*name).into()).collect();
        let buttons: Vec<String> = used.iter().filter(|(_, kind)| matches!(kind, Element::Button { .. })).map(|(name, _)| (*name).into()).collect();
        // (What it has is in the id where others have a version.)
        let said = devices::full_name((0, 0), "", name);
        let has = axes.iter().chain(&buttons).fold(crc16(0, said.as_bytes()), |crc, element| crc16(crc, element.as_bytes()));
        let guid = Guid::new(bus::BLUETOOTH, (id.0, id.1, has), None, Some(name), b'm', 4);
        let mapping = Mapping::find(own.iter().chain(GAME_CONTROLLER), guid).cloned().unwrap_or_else(|| mapping(guid, model, category, &axes, &buttons));
        Some(Layout { axes, buttons, id, guid, mapping, model, name: said })
    }

    /// What the controller is.
    pub fn info(&self) -> Info {
        // (Its id has no version.)
        Info { version: 0, ..Info::mapped(&self.name, self.guid, &self.mapping) }
    }

    pub fn numbered(&self) -> Numbered {
        Numbered::new(&self.mapping, [self.axes.len(), self.buttons.len(), 0], &Numbered::rests(self.id, self.axes.len()))
    }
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
    Mapping::made(id, binds)
}

/// Have a button give this, if nothing does yet.
fn first(binds: &mut Vec<(Output, Input)>, output: Output, button: u8) {
    if !binds.iter().any(|(other, _)| *other == output) {
        binds.push((output, Input::Button(button)));
    }
}
