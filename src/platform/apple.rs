//! Apple's GameController framework, which macOS and iOS both have: what a controller is by what the framework says of it,
//! and what it holds. The framework's objects are the main thread's.

#[rustfmt::skip]
pub mod mappings;

use crate::devices::{self, System, UsbId};
use crate::mapping::guid::{Guid, bus, crc16};
use crate::devices::ids::*;
use crate::mapping::{Input, Mapping, Output, Span};
use crate::mapping::numbered::{HIGH, Numbered};
use crate::gamepad::Info;
use crate::pads::Pad;
use crate::{Axis, Button};
use mappings::GAME_CONTROLLER;
use objc2::available;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2_foundation::NSString;
use objc2_game_controller::{GCController, GCControllerAxisInput, GCControllerButtonInput, GCControllerElement, GCControllerPlayerIndex, GCDevice, GCSystemGestureState};

/// Whether the framework is one that says what each controller has. Before that it knew only those like its own.
pub fn is_here() -> bool {
    available!(macos = 11.0, ios = 14.0)
}

/// A controller, as it is read.
pub struct Reading {
    axes: Vec<Retained<GCControllerElement>>,
    buttons: Vec<Retained<GCControllerButtonInput>>,
    numbered: Numbered,
}

impl Reading {
    /// One the framework has just listed, if it is a gamepad, and how it is laid out. Its player's `own` mappings come
    /// first.
    pub fn of(controller: &GCController, own: &[Mapping]) -> Option<(Reading, Layout)> {
        // SAFETY: properties the framework declares so, of a controller it listed, on the main thread.
        let (name, category, elements) = unsafe {
            if available!(macos = 11.3, ios = 14.5) && !GCController::shouldMonitorBackgroundEvents() {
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
        let layout = Layout::of(name.as_deref(), category.as_deref(), &kinds, own)?;
        let get = |name: &String| elements.iter().find(|(key, _)| key == name).map(|(_, element)| element.clone());
        let reading = Reading {
            axes: layout.axes.iter().filter_map(get).collect(),
            buttons: layout.buttons.iter().filter_map(|name| get(name)?.downcast().ok()).collect(),
            numbered: layout.numbered(),
        };
        Some((reading, layout))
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
        self.numbered.pad()
    }

    /// Have the controller this is of show whose it is, from 0, if it has lights for that.
    pub fn show(&self, controller: &GCController, player: Option<u8>) {
        // (The framework has no more than four.)
        let player = player.filter(|player| *player < 4).map_or(GCControllerPlayerIndex::IndexUnset, |player| GCControllerPlayerIndex(player.into()));
        // SAFETY: a property of a controller the framework listed, on the main thread.
        unsafe { controller.setPlayerIndex(player) };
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
        let has = axes.iter().chain(&buttons).fold(crc16(0, tidy(name).as_bytes()), |crc, element| crc16(crc, element.as_bytes()));
        let guid = Guid::new(bus::BLUETOOTH, (id.0, id.1, has), None, Some(name), b'm', 4);
        let mapping = Mapping::find(own.iter().chain(GAME_CONTROLLER), guid).cloned().unwrap_or_else(|| mapping(guid, model, category, &axes, &buttons));
        Some(Layout { axes, buttons, id, guid, mapping, model, name: tidy(name) })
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
    Mapping::made(id, binds)
}

/// Have a button give this, if nothing does yet.
fn first(binds: &mut Vec<(Output, Input)>, output: Output, button: u8) {
    if !binds.iter().any(|(other, _)| *other == output) {
        binds.push((output, Input::Button(button)));
    }
}
