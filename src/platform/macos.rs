//! macOS's own part: its HID devices, through IOKit. One with no driver here is read by what IOKit makes of its reports
//! ([`iokit`]), or by the GameController framework if that has one for it ([`game_controller`]).

#[cfg(test)]
mod against_sdl;
mod force_feedback;
mod game_controller;
mod iokit;
#[rustfmt::skip]
mod mappings;

use crate::drivers::hid::{Device, Listed};
use crate::devices::ids::*;
use crate::drivers::reader::{Bell, Reader};
use crate::Error;
use crate::drivers::usb::{self, Commands};
use nusb::DeviceInfo;
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFRunLoop, CFRunLoopMode, CFRunLoopRunResult, CFRunLoopSource, CFRunLoopSourceContext, CFString, kCFRunLoopDefaultMode};
use objc2_io_kit::{
    IOHIDDevice, IOHIDManager, IOHIDReportType, IOObjectConformsTo, IOObjectRelease, IOObjectRetain, IORegistryEntrySearchCFProperty, IOReturn,
    IOServiceGetBusyState, IOServiceGetMatchingService, io_service_t, kIORegistryIterateParents, kIORegistryIterateRecursively, kIOReturnSuccess,
};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_void};
use std::io;
use std::ptr::{NonNull, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use crate::drivers::Gamepads;

/// Start reading gamepads.
pub fn open(mappings: &str) -> Result<Gamepads, Error> {
    Gamepads::open(mappings, &[], |reader| {
        watch(reader.clone())?;
        usb::watch(reader, settle)
    })
}

/// How often the thread that finds devices looks whether it is wanted.
const LOOKS: Duration = Duration::from_secs(1);

/// Hand `reader` every HID device, the ones attached and then each that comes.
fn watch(reader: Arc<Reader>) -> io::Result<()> {
    game_controller::watch(reader.clone());
    std::thread::Builder::new().name("anypad devices".into()).spawn(move || {
        let Some(run_loop) = CFRunLoop::current() else { return };
        let manager = IOHIDManager::new(None, 0);
        // SAFETY: `found` runs in this thread's run loop only, which is below, and `reader` outlives that.
        unsafe {
            manager.set_device_matching(None);
            manager.register_device_matching_callback(Some(found), Arc::as_ptr(&reader).cast_mut().cast());
            manager.schedule_with_run_loop(&run_loop, mode());
        }
        while reader.wanted() {
            if CFRunLoop::run_in_mode(Some(mode()), LOOKS.as_secs_f64(), false) == CFRunLoopRunResult::Finished {
                // (There is nothing to run, so it didn't wait.)
                std::thread::sleep(LOOKS);
            }
        }
        // SAFETY: as above; nothing runs `found` after this.
        unsafe { manager.unschedule_from_run_loop(&run_loop, mode()) };
    })?;
    Ok(())
}

fn mode() -> &'static CFRunLoopMode {
    // SAFETY: a constant of the framework's.
    unsafe { kCFRunLoopDefaultMode }.expect("the framework has its constants")
}

/// The manager has a device: `context` is the [`Reader`].
unsafe extern "C-unwind" fn found(context: *mut c_void, _result: IOReturn, _manager: *mut c_void, device: NonNull<IOHIDDevice>) {
    // SAFETY: what `watch` gave it, and a device the manager holds through this call.
    let (reader, device) = unsafe { (&*context.cast_const().cast::<Reader>(), device.as_ref()) };
    let service = Service::of(device);
    let info = info(device);
    let otherwise = iokit::otherwise(reader, device, &info);
    reader.attach(info, move || Opened::new(service), otherwise);
}

/// A number that is among a device's properties.
fn number(device: &IOHIDDevice, name: &'static str) -> Option<i64> {
    device.property(&CFString::from_static_str(name))?.downcast::<CFNumber>().ok()?.as_i64()
}

fn info(device: &IOHIDDevice) -> Listed {
    let property = |name| device.property(&CFString::from_static_str(name));
    let number = |name| number(device, name).unwrap_or(0) as u16;
    let text = |name| property(name).and_then(|value| value.downcast::<CFString>().ok()).map(|text| text.to_string()).unwrap_or_default();
    let id = (number("VendorID"), number("ProductID"));
    let mut version = number("VersionNumber");
    if (id, version) == ((VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER), 0) {
        // Steam's own gamepad says it is this one. The real one is no virtual device, so it is told apart here.
        version = u16::from(!is_made_up(device));
    }
    // ("Bluetooth", and "Bluetooth Low Energy" with and without its spaces.)
    let bluetooth = text("Transport").starts_with("Bluetooth");
    Listed {
        id,
        version,
        bluetooth,
        interface: if bluetooth { None } else { interface(device.service()) },
        // (The system has a driver of its own for what would be told by this.)
        class: (0, 0, 0),
        // SAFETY: a service the device holds, and a name that ends in a zero.
        driver_360: unsafe { IOObjectConformsTo(device.service(), &mut io_name(c"Xbox360ControllerClass")) },
        usages: usages(device),
        maker: text("Manufacturer"),
        product: text("Product"),
        serial: text("SerialNumber"),
        ..Listed::default()
    }
}

/// Whether a device is some program's, and not attached at all.
fn is_made_up(device: &IOHIDDevice) -> bool {
    let made_up = device.property(&CFString::from_static_str("HIDVirtualDevice"));
    made_up.and_then(|made_up| made_up.downcast::<CFBoolean>().ok()).is_some_and(|made_up| made_up.as_bool())
}

/// What a device says it is.
fn usages(device: &IOHIDDevice) -> Vec<(u16, u16)> {
    let Some(pairs) = device.property(&CFString::from_static_str("DeviceUsagePairs")).and_then(|pairs| pairs.downcast::<CFArray>().ok()) else {
        return Vec::new();
    };
    // SAFETY: what this is of every device.
    let pairs = unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFNumber>>>(pairs) };
    let number = |pair: &CFDictionary<CFString, CFNumber>, key| pair.get(&CFString::from_static_str(key))?.as_i64().map(|number| number as u16);
    pairs.iter().filter_map(|pair| Some((number(&pair, "DeviceUsagePage")?, number(&pair, "DeviceUsage")?))).collect()
}

/// Which of its USB device's interfaces a HID device is, which is a thing said of one it is attached through.
fn interface(service: io_service_t) -> Option<u8> {
    let key = CFString::from_static_str("bInterfaceNumber");
    let parents = kIORegistryIterateRecursively | kIORegistryIterateParents;
    // SAFETY: a service held by its device, a name that ends in a zero, and a key.
    let number = unsafe { IORegistryEntrySearchCFProperty(service, &mut io_name(c"IOService"), Some(&key), None, parents) }?;
    u8::try_from(number.downcast::<CFNumber>().ok()?.as_i64()?).ok()
}

/// A name as IOKit takes one.
fn io_name(name: &CStr) -> [c_char; 128] {
    let mut place = [0; 128];
    place.iter_mut().zip(name.to_bytes()).for_each(|(place, byte)| *place = byte.cast_signed());
    place
}

/// A device's entry in the system's registry, held. It can go to another thread, as the device itself can't.
struct Service(io_service_t);

impl Service {
    fn of(device: &IOHIDDevice) -> Service {
        let service = device.service();
        IOObjectRetain(service);
        Service(service)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        IOObjectRelease(self.0);
    }
}

/// Wait till the system has its own driver for a device it has just found, if it has one. The device is the one with
/// this id in its registry.
fn settle(device: &DeviceInfo) {
    let Ok(id) = i64::try_from(device.registry_entry_id()) else { return };
    let this = CFDictionary::from_slices(&[&*CFString::from_static_str("IORegistryEntryID")], &[&*CFNumber::new_i64(id)]);
    // SAFETY: a dictionary of the kind this takes, which names the one service.
    let service = Service(unsafe { IOServiceGetMatchingService(0, Some(CFRetained::from(this.as_opaque()))) });
    let until = Instant::now() + Duration::from_secs(5);
    let mut busy = 0;
    // SAFETY: a service held, and a place for the number.
    while unsafe { IOServiceGetBusyState(service.0, &mut busy) } == 0 && busy > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A device opened, on the thread that reads it.
struct Opened {
    device: CFRetained<IOHIDDevice>,
    /// Its interface for commands, once it has been sent one.
    commands: Option<Commands>,
    ringer: Arc<Ringer>,
    inbox: Box<Inbox>,
    /// Where IOKit puts each report before it hands it over.
    buffer: Box<[Cell<u8>]>,
}

/// What IOKit has handed over, in this thread's run loop.
#[derive(Default)]
struct Inbox {
    reports: RefCell<VecDeque<Vec<u8>>>,
    gone: Cell<bool>,
}

/// What ends a wait in a thread's run loop: something for it to do, which is nothing.
struct Ringer {
    source: CFRetained<CFRunLoopSource>,
    run_loop: CFRetained<CFRunLoop>,
}

// SAFETY: a run loop and what it has to do may be told of from any thread, which is all this is used for there.
unsafe impl Send for Ringer {}
unsafe impl Sync for Ringer {}

impl Ringer {
    fn new(run_loop: CFRetained<CFRunLoop>) -> io::Result<Ringer> {
        unsafe extern "C-unwind" fn nothing(_: *mut c_void) {}
        let mut context = CFRunLoopSourceContext {
            version: 0,
            info: null_mut(),
            retain: None,
            release: None,
            copyDescription: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform: Some(nothing),
        };
        // SAFETY: the context is copied, and refers to nothing.
        let source = unsafe { CFRunLoopSource::new(None, 0, &mut context) }.ok_or(io::ErrorKind::OutOfMemory)?;
        run_loop.add_source(Some(&source), Some(mode()));
        Ok(Ringer { source, run_loop })
    }

    fn ring(&self) {
        self.source.signal();
        self.run_loop.wake_up();
    }
}

impl Opened {
    fn new(service: Service) -> io::Result<Opened> {
        let run_loop = CFRunLoop::current().ok_or(io::ErrorKind::Unsupported)?;
        let device = IOHIDDevice::new(None, service.0).ok_or(io::ErrorKind::NotFound)?;
        check(device.open(0))?;
        let size = number(&device, "MaxInputReportSize").unwrap_or(0);
        let buffer = vec![Cell::new(0); usize::try_from(size).unwrap_or(0).max(64)].into_boxed_slice();
        let opened = Opened { device, commands: None, ringer: Arc::new(Ringer::new(run_loop)?), inbox: Box::default(), buffer };
        opened.listen(true);
        Ok(opened)
    }

    fn send(&self, kind: IOHIDReportType, report: &[u8]) -> io::Result<()> {
        let Some((&number, rest)) = report.split_first() else { return Err(io::ErrorKind::InvalidInput.into()) };
        // (A 0 is there for a device that doesn't number its reports, and isn't sent.)
        let sent = if number == 0 { rest } else { report };
        // SAFETY: as many bytes as it says, which IOKit only reads.
        check(unsafe { self.device.set_report(kind, number.into(), NonNull::from(sent).cast(), sent.len() as isize) })
    }

    /// Have IOKit fill the inbox, or stop it.
    fn listen(&self, on: bool) {
        let buffer = NonNull::from(&*self.buffer).cast::<u8>();
        let inbox = if on { (&raw const *self.inbox).cast_mut().cast() } else { null_mut() };
        // SAFETY: the buffer and the inbox have places of their own, and cells for what is written through a shared
        // reference. Both outlive this, as `drop` stops it. The callbacks run in this thread's run loop only.
        unsafe {
            self.device.register_input_report_callback(buffer, self.buffer.len() as isize, if on { Some(reported) } else { None }, inbox);
            self.device.register_removal_callback(if on { Some(removed) } else { None }, inbox);
            if on {
                self.device.schedule_with_run_loop(&self.ringer.run_loop, mode());
            } else {
                self.device.unschedule_from_run_loop(&self.ringer.run_loop, mode());
            }
        }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.listen(false);
        self.device.close(0);
        self.ringer.source.invalidate();
    }
}

/// A report came in: `context` is the [`Inbox`].
unsafe extern "C-unwind" fn reported(
    context: *mut c_void, result: IOReturn, _device: *mut c_void, _kind: IOHIDReportType, _number: u32, report: NonNull<u8>, length: isize,
) {
    if result == kIOReturnSuccess {
        // SAFETY: what `Opened::listen` gave it, and as many bytes as IOKit says it put in the buffer.
        let (inbox, report) = unsafe { (&*context.cast_const().cast::<Inbox>(), std::slice::from_raw_parts(report.as_ptr(), length.max(0) as usize)) };
        inbox.reports.borrow_mut().push_back(report.to_vec());
    }
}

/// The device is gone: `context` is the [`Inbox`].
unsafe extern "C-unwind" fn removed(context: *mut c_void, _result: IOReturn, _device: *mut c_void) {
    // SAFETY: what `Opened::listen` gave it.
    unsafe { &*context.cast_const().cast::<Inbox>() }.gone.set(true);
}

impl Device for Opened {
    fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if let Some(report) = self.inbox.reports.borrow_mut().pop_front() {
                return Ok(Some(report));
            }
            let ran = CFRunLoop::run_in_mode(Some(mode()), left.as_secs_f64(), true);
            let empty = self.inbox.reports.borrow().is_empty();
            if empty && (self.inbox.gone.get() || ran == CFRunLoopRunResult::Finished) {
                return Err(io::ErrorKind::NotConnected.into());
            }
            // (If it has done something and there is no report, that was the bell.)
            if empty && (left.is_zero() || ran == CFRunLoopRunResult::HandledSource) {
                return Ok(None);
            }
        }
    }

    fn bell(&self) -> Bell {
        let ringer = self.ringer.clone();
        Arc::new(move || ringer.ring())
    }

    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        self.send(IOHIDReportType::Output, report)
    }

    fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        self.send(IOHIDReportType::Feature, report)
    }

    fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>> {
        let mut report = vec![0; length];
        let (first, rest) = report.split_first_mut().ok_or(io::ErrorKind::InvalidInput)?;
        *first = number;
        let skipped = usize::from(number == 0);
        let place = if number == 0 { NonNull::from(rest).cast() } else { NonNull::from(&mut report[..]).cast() };
        let mut got = (length - skipped) as isize;
        // SAFETY: a place for as many bytes as it says, and for how many IOKit put there.
        check(unsafe { self.device.report(IOHIDReportType::Feature, number.into(), place, NonNull::from(&mut got)) })?;
        report.truncate(got.max(0) as usize + skipped);
        Ok(report)
    }

    fn command(&mut self, command: &[u8]) -> io::Result<Vec<u8>> {
        if self.commands.is_none() {
            // (Both are where they are plugged in.)
            let place = number(&self.device, "LocationID");
            self.commands = Some(Commands::of(|device| place == Some(device.location_id().into()))?);
        }
        self.commands.as_mut().map_or_else(|| Err(io::ErrorKind::NotFound.into()), |commands| commands.send(command))
    }
}

fn check(result: IOReturn) -> io::Result<()> {
    if result == kIOReturnSuccess { Ok(()) } else { Err(io::Error::other(format!("IOKit's error {result:#010x}"))) }
}
