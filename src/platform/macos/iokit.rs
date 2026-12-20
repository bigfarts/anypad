//! A joystick no driver here is for, by what IOKit makes of its reports: elements that say what they are for, which are
//! numbered here as they are for the mappings.

use super::mappings::IOKIT;
use super::force_feedback::{Motors, has_motors};
use super::{Opened, game_controller, number};
use crate::devices::{self, Kind};
use crate::drivers::roster::Twins;
use crate::mapping::guid::{Guid, bus};
use crate::drivers::hid::{Device, LONGEST, Listed, Otherwise, is_joystick};
use crate::devices::ids::*;
use crate::mapping::{DOWN, LEFT, Mapping, RIGHT, UP};
use crate::mapping::numbered::{HIGH, LOW, Numbered};
use crate::drivers::reader::{Asked, Line, News, Reader};
use crate::drivers::steam::{Front, slot_by_name};
use crate::gamepad::{Ask, Info};
use objc2_core_foundation::{CFArray, CFRetained};
use objc2_io_kit::{IOHIDDevice, IOHIDElement, IOHIDElementType, kIOReturnSuccess};
use std::collections::HashSet;
use std::io;
use std::ptr::NonNull;
use std::time::Instant;

/// How to read a device just found that turns out to be none of the drivers', if it is a gamepad.
pub(super) fn otherwise(reader: &Reader, device: &IOHIDDevice, info: &Listed) -> Option<Otherwise<Opened>> {
    let first = (number(device, "PrimaryUsagePage")? as u16, number(device, "PrimaryUsage")? as u16);
    let (guid, mapping, slot) = mapping(reader, info, first)?;
    // (The framework has some of these, and the 360Controller driver's are its own.)
    if !info.driver_360 && game_controller::reads(device) {
        return None;
    }
    let (id, mut front) = (info.id, Front::of(&reader.steam));
    front.look(Instant::now(), || slot);
    let serial = (!info.serial.is_empty()).then(|| info.serial.clone());
    let about = Info { serial, rumble: has_motors(device.service()), ..Info::mapped(&info.name(), guid, &mapping) };
    Some(Box::new(move |mut device: Opened, line: &Line| {
        line.tell(0, News::BySystem { info: front.info(&about, Some(&mapping)).into(), twins: Twins::OfId(id) });
        if let Err(why) = read(&mut device, &about, &mapping, (front, slot), line, id) {
            log::debug!("gamepad: a joystick is gone: {why}");
        }
    }))
}

/// Its axes say how far they are from their ends, and which end by their sign.
pub(super) const NACON_UNLIMITED: devices::UsbId = (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_X_UNLIMITED_BT);

/// The id and the mapping of a device that is first of all a joystick, and which of Steam's own it is.
pub(super) fn mapping(reader: &Reader, info: &Listed, first: (u16, u16)) -> Option<(Guid, Mapping, Option<u32>)> {
    // (Xbox's newer ones say nothing this way.)
    if !is_joystick(first) || (devices::kind(info.id) == Kind::XboxOne && !info.driver_360) {
        return None;
    }
    if reader.leaves(info.id, info.version, &info.name()) {
        return None;
    }
    let guid = Guid::new(bus::USB, (info.id.0, info.id.1, info.version), Some(&info.maker), Some(&info.product), 0, 0);
    let mapping = reader.own.find(IOKIT, guid).or(reader.own.any())?;
    Some((guid, mapping.clone(), slot_by_name(info.id, &info.product)))
}

/// Read it till it is gone, or not wanted. It may be a `front` of Steam's, with the number it has there.
fn read(device: &mut Opened, about: &Info, mapping: &Mapping, (mut front, slot): (Front, Option<u32>), line: &Line, id: devices::UsbId) -> io::Result<()> {
    let unlimited = id == NACON_UNLIMITED;
    let mut elements = Elements::of(elements(&device.device));
    let mut numbered = Numbered::new(mapping, elements.counts(), &Numbered::rests(id, elements.axes.len()));
    numbered.by_label = front.by_label();
    // (Where its axes rest may be known before it says anything. Its hats would all be up.)
    elements.turn_axes(&mut numbered, unlimited, |element| value(&device.device, element));
    let mut held = numbered.pad();
    line.tell(0, News::Holds(held));
    let (mut asked, mut motors) = (Asked::default(), None);
    loop {
        while let Some((_, ask)) = asked.next(line, Instant::now()) {
            if let Ask::Rumble(strengths, _) = ask
                && let Err(why) = shake(&mut motors, device, strengths)
            {
                log::debug!("gamepad: a joystick's motors: {why}");
            }
        }
        if !line.wanted() {
            return Ok(());
        }
        if front.look(Instant::now(), || slot) {
            numbered.by_label = front.by_label();
            line.tell(0, News::Is(front.info(about, Some(mapping)).into()));
        }
        let due = [asked.due(), front.due()].into_iter().flatten().min();
        let wait = due.map_or(LONGEST, |due| due.saturating_duration_since(Instant::now()).min(LONGEST));
        if device.read(wait)?.is_none() {
            continue;
        }
        elements.turn_axes(&mut numbered, unlimited, |element| value(&device.device, element));
        elements.press(&mut numbered, |element| value(&device.device, element));
        if held != numbered.pad() {
            held = numbered.pad();
            line.tell(0, News::Holds(held));
        }
    }
}

/// Shake a device's motors, which are its own from the first time.
fn shake(motors: &mut Option<Motors>, device: &Opened, strengths: [u16; 2]) -> io::Result<()> {
    let service = device.device.service();
    if !has_motors(service) {
        return Ok(());
    }
    if motors.is_none() {
        *motors = Some(Motors::new(service)?);
    }
    motors.as_mut().map_or(Ok(()), |motors| motors.shake(strengths))
}

/// What an element said last.
fn value(device: &IOHIDDevice, element: &IOHIDElement) -> Option<i32> {
    let mut value = NonNull::dangling();
    // SAFETY: an element of this device's, and a place for the value. The element holds the value that is put there.
    unsafe { (device.value(element, NonNull::from(&mut value)) == kIOReturnSuccess).then(|| value.as_ref().integer_value() as i32) }
}

/// An element of a device's reports.
pub(super) struct Element<E> {
    pub page: u32,
    pub usage: u32,
    /// The numbers it goes between.
    pub low: i32,
    pub high: i32,
    pub element: E,
}

/// Those a device has for what is put into it, in IOKit's order, each once.
fn elements(device: &IOHIDDevice) -> Vec<Element<CFRetained<IOHIDElement>>> {
    fn add(elements: &CFArray, found: &mut Vec<Element<CFRetained<IOHIDElement>>>, seen: &mut HashSet<u32>) {
        // SAFETY: what both that call and an element's children are.
        for element in unsafe { elements.cast_unchecked::<IOHIDElement>() } {
            match element.r#type() {
                IOHIDElementType::Collection => {
                    if let Some(children) = element.children() {
                        add(&children, found, seen);
                    }
                }
                IOHIDElementType::Input_Misc | IOHIDElementType::Input_Button | IOHIDElementType::Input_Axis if seen.insert(element.cookie()) => {
                    let (page, usage, low, high) = (element.usage_page(), element.usage(), element.logical_min() as i32, element.logical_max() as i32);
                    found.push(Element { page, usage, low, high, element });
                }
                _ => {}
            }
        }
    }
    let (mut found, mut seen) = (Vec::new(), HashSet::new());
    // SAFETY: no dictionary asks for all of them.
    if let Some(elements) = unsafe { device.matching_elements(None, 0) } {
        add(&elements, &mut found, &mut seen);
    }
    found
}

/// A device's axes, buttons and hats, in the order their numbers are.
pub(super) struct Elements<E> {
    pub axes: Vec<Element<E>>,
    buttons: Vec<Element<E>>,
    hats: Vec<Element<E>>,
}

impl<E> Elements<E> {
    pub fn of(elements: Vec<Element<E>>) -> Elements<E> {
        let mut sorted = Elements { axes: Vec::new(), buttons: Vec::new(), hats: Vec::new() };
        for element in elements {
            let kind = match (element.page, element.usage) {
                // X to the wheel, and then a rudder, a throttle, an accelerator and a brake.
                (0x01, 0x30..=0x38) | (0x02, 0xba | 0xbb | 0xc4 | 0xc5) => &mut sorted.axes,
                (0x01, 0x39) => &mut sorted.hats,
                // Start, select and the menu's, and the d-pad's. The others are the buttons without a name, and a remote's.
                (0x01, 0x3d | 0x3e | 0x85 | 0x90..=0x93) | (0x09 | 0x0c, _) => &mut sorted.buttons,
                _ => continue,
            };
            kind.push(element);
        }
        [&mut sorted.axes, &mut sorted.buttons, &mut sorted.hats].into_iter().for_each(|kind| kind.sort_by_key(|element| element.usage));
        sorted
    }

    pub fn counts(&self) -> [usize; 3] {
        [self.axes.len(), self.buttons.len(), self.hats.len()]
    }

    pub fn turn_axes(&mut self, numbered: &mut Numbered, unlimited: bool, value: impl Fn(&E) -> Option<i32>) {
        for (number, axis) in self.axes.iter_mut().enumerate() {
            let Some(at) = value(&axis.element) else { continue };
            // (Some go beyond what they say.)
            (axis.low, axis.high) = (axis.low.min(at), axis.high.max(at));
            let place = if unlimited && (axis.low, axis.high) != (0, 255) { if at >= 0 { at - HIGH } else { at - LOW } } else { axis.place(at) };
            numbered.axis(number, (place as i16).into());
        }
    }

    pub fn press(&self, numbered: &mut Numbered, value: impl Fn(&E) -> Option<i32>) {
        for (number, button) in self.buttons.iter().enumerate() {
            if let Some(at) = value(&button.element) {
                numbered.button(number, at != 0);
            }
        }
        for (number, hat) in self.hats.iter().enumerate() {
            if let Some(at) = value(&hat.element) {
                numbered.hat(number, hat.directions(at));
            }
        }
    }
}

impl<E> Element<E> {
    /// Where an axis is, of where every system's axes go.
    fn place(&self, at: i32) -> i32 {
        let range = self.high.wrapping_sub(self.low) as f32;
        if range == 0.0 { at } else { (at.wrapping_sub(self.low) as f32 * (HIGH - LOW) as f32 / range + LOW as f32) as i32 }
    }

    /// A hat's, which has eight from up around to the right, or four. Anything else is its middle.
    fn directions(&self, at: i32) -> u8 {
        let at = at.wrapping_sub(self.low);
        let eighth = match self.high.wrapping_sub(self.low) {
            3 => at.wrapping_mul(2),
            7 => at,
            _ => return 0,
        };
        const AROUND: [u8; 8] = [UP, RIGHT | UP, RIGHT, RIGHT | DOWN, DOWN, LEFT | DOWN, LEFT, LEFT | UP];
        usize::try_from(eighth).ok().and_then(|eighth| AROUND.get(eighth)).copied().unwrap_or(0)
    }
}
