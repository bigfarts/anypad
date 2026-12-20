//! Windows's own part: its HID devices. One with no driver here is read by what DirectInput makes of its reports
//! ([`direct_input`]). What speaks one of Xbox's protocols has no reports of its own for a program, and is XInput's
//! ([`xinput`]).

#[cfg(test)]
mod against_sdl;
mod direct_input;
#[rustfmt::skip]
mod mappings;
mod xinput;

use crate::devices::UsbId;
use crate::drivers::hid::{Device, Listed};
use crate::devices::ids::*;
use crate::drivers::reader::{Bell, Reader};
use crate::Error;
use crate::drivers::usb::{self, Commands};
use std::collections::HashSet;
use std::ffi::c_void;
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::{DEVPROPKEY, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject};
use windows::core::{GUID, HRESULT, HSTRING, Owned, PCWSTR};

pub use crate::drivers::Gamepads;

/// Start reading gamepads.
pub fn open(mappings: &str) -> Result<Gamepads, Error> {
    Gamepads::open(mappings, &[], |reader| {
        watch(reader.clone())?;
        usb::watch(reader, |_| {})
    })
}

/// How often the thread that finds devices looks whether it is wanted.
const LOOKS: Duration = Duration::from_secs(1);

/// How long after a device has come or gone XInput is asked what it has, as it may know of it later.
const XINPUT_KNOWS: [Duration; 2] = [Duration::from_millis(300), Duration::from_secs(2)];

/// How long a device may take for what it is sent.
const SENT: Duration = Duration::from_secs(1);

/// Hand `reader` every HID device, the ones attached and then each that comes, and what XInput has.
fn watch(reader: Arc<Reader>) -> io::Result<()> {
    let (tell, changes) = channel();
    // (From before the list is made, so none is missed. One that comes in between is there twice.)
    let watching = Watching::new(tell)?;
    std::thread::Builder::new().name("anypad devices".into()).spawn(move || {
        let _watching = watching;
        find(&reader, &changes);
    })?;
    Ok(())
}

fn find(reader: &Arc<Reader>, changes: &Receiver<Change>) {
    let mut here = HashSet::new();
    let mut found = |path: HSTRING| {
        if here.insert(same(&path)) && !is_xinputs(&path) {
            attach(reader, path);
        }
    };
    match listed() {
        Ok(paths) => paths.into_iter().for_each(&mut found),
        Err(why) => log::error!("gamepad: listing devices: {why}"),
    }
    let mut slots = xinput::Slots::new();
    slots.look(reader);
    let mut looks = Vec::new();
    while reader.wanted() {
        let next = looks.iter().min().map_or(LOOKS, |at: &Instant| at.saturating_duration_since(Instant::now()).min(LOOKS));
        if let Ok(change) = changes.recv_timeout(next) {
            match change {
                Change::Came(path) => {
                    if here.insert(same(&path)) && !is_xinputs(&path) {
                        attach(reader, path);
                    }
                }
                Change::Went(path) => drop(here.remove(&same(&path))),
            }
            looks = XINPUT_KNOWS.map(|wait| Instant::now() + wait).into();
        }
        let due = looks.len();
        looks.retain(|at| *at > Instant::now());
        if looks.len() < due {
            slots.look(reader);
        }
    }
}

/// A path as another way to write it has it too.
fn same(path: &HSTRING) -> String {
    path.to_string_lossy().to_ascii_uppercase()
}

/// Whether a device is XInput's. (It says nothing the usual way.)
fn is_xinputs(path: &HSTRING) -> bool {
    same(path).contains("IG_")
}

/// A HID device has come, or gone.
enum Change {
    Came(HSTRING),
    Went(HSTRING),
}

/// The system tells of changes for as long as this is kept.
struct Watching {
    notification: HCMNOTIFICATION,
    _tell: Box<Sender<Change>>,
}

// SAFETY: the system's handle may be let go of on any thread.
unsafe impl Send for Watching {}

impl Watching {
    fn new(tell: Sender<Change>) -> io::Result<Watching> {
        let tell = Box::new(tell);
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            u: CM_NOTIFY_FILTER_0 { DeviceInterface: CM_NOTIFY_FILTER_0_0 { ClassGuid: GUID_DEVINTERFACE_HID } },
            ..CM_NOTIFY_FILTER::default()
        };
        let mut notification = HCMNOTIFICATION::default();
        // SAFETY: the sender has a place of its own, and is kept till the system has been told to stop.
        check(unsafe { CM_Register_Notification(&filter, Some((&raw const *tell).cast()), Some(changed), &mut notification) })?;
        Ok(Watching { notification, _tell: tell })
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        // SAFETY: what `new` was given. This waits till `changed` is through.
        unsafe { CM_Unregister_Notification(self.notification) };
    }
}

/// A device has come or gone: `context` is the sender.
unsafe extern "system" fn changed(
    _notification: HCMNOTIFICATION, context: *const c_void, action: CM_NOTIFY_ACTION, event: *const CM_NOTIFY_EVENT_DATA, _size: u32,
) -> u32 {
    let change: fn(HSTRING) -> Change = match action {
        CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL => Change::Came,
        CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL => Change::Went,
        _ => return 0,
    };
    // SAFETY: what `Watching::new` gave it, and for these two an interface's path, which ends in a zero.
    unsafe {
        let path = PCWSTR((&raw const (*event).u.DeviceInterface.SymbolicLink).cast());
        let _ = (*context.cast::<Sender<Change>>()).send(change(HSTRING::from_wide(path.as_wide())));
    }
    0
}

/// The paths of the HID devices there are.
fn listed() -> io::Result<Vec<HSTRING>> {
    loop {
        let (mut length, mut list) = (0, Vec::new());
        // SAFETY: a class, and places for what is asked.
        check(unsafe { CM_Get_Device_Interface_List_SizeW(&mut length, &GUID_DEVINTERFACE_HID, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) })?;
        list.resize(length as usize, 0);
        // SAFETY: the same.
        match unsafe { CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_HID, PCWSTR::null(), &mut list, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) } {
            // (One has come since.)
            CR_BUFFER_SMALL => {}
            result => return check(result).map(|()| texts(&list).map(HSTRING::from_wide).collect()),
        }
    }
}

/// The texts in a list of them, each of which ends in a zero.
fn texts(list: &[u16]) -> impl Iterator<Item = &[u16]> {
    list.split(|unit| *unit == 0).take_while(|text| !text.is_empty())
}

fn check(result: CONFIGRET) -> io::Result<()> {
    if result == CR_SUCCESS { Ok(()) } else { Err(io::Error::other(format!("the configuration manager's error {}", result.0))) }
}

fn attach(reader: &Reader, path: HSTRING) {
    if let Some(info) = info(&path) {
        let otherwise = direct_input::otherwise(reader, &info, &path);
        reader.attach(info, move || Opened::new(&path), otherwise);
    }
}

/// Devices that hang when they are asked what they are, or worse. (A product of 0 is every one.)
const NOT_ASKED: [UsbId; 8] = [
    (0x045e, 0x0822), // Microsoft Precision Mouse
    (0x0738, 0x2217), // SPEEDLINK COMPETITION PRO, which turns into an Android controller
    (0x0d8c, 0x0014), // Sharkoon Skiller SGH2 headset
    (0x1532, 0x0109), // Razer Lycosa Gaming keyboard
    (0x1532, 0x010b), // Razer Arctosa Gaming keyboard
    (0x1532, 0x0227), // Razer Huntsman Gaming keyboard
    (0x1b1c, 0x1b3d), // Corsair Gaming keyboard
    (0x1ccf, 0x0000), // All of Konami Amusement's
];

/// What a device is, if it is something to play with.
fn info(path: &HSTRING) -> Option<Listed> {
    let device = open_device(path, 0).ok()?;
    let mut about = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..HIDD_ATTRIBUTES::default() };
    // SAFETY: a HID device, and a place for what it is.
    if !unsafe { HidD_GetAttributes(*device, &mut about) } {
        return None;
    }
    let id = (about.VendorID, about.ProductID);
    // (The adapter is read over USB, where all four of its controllers are there.)
    if NOT_ASKED.contains(&id) || NOT_ASKED.contains(&(id.0, 0)) || id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER) {
        return None;
    }
    let usages = Sizes::of(&device).map(|sizes| vec![sizes.usage]).unwrap_or_default();
    let mut info = Listed { id, version: about.VersionNumber, usages, ..Listed::default() };
    if !info.for_games() && !info.is_joystick() {
        return None;
    }
    let place = Place::of(path);
    // (A USB device has no longer ones, and some hang if they are asked for more.)
    let room = if place.bus == Bus::Usb { 126 } else { 4095 };
    let text = |ask: unsafe fn(HANDLE, *mut c_void, u32) -> bool| {
        let mut text = vec![0u16; room + 1];
        // SAFETY: a HID device, and a place for so many bytes.
        let is_there = unsafe { ask(*device, text.as_mut_ptr().cast(), (room * size_of::<u16>()) as u32) };
        if is_there { texts(&text).next().map(String::from_utf16_lossy).unwrap_or_default() } else { String::new() }
    };
    info.serial = text(HidD_GetSerialNumberString);
    info.maker = text(HidD_GetManufacturerString);
    info.product = text(HidD_GetProductString);
    place.complete(&mut info);
    Some(info)
}

/// What a device is attached by.
#[derive(Clone, Copy, PartialEq)]
enum Bus {
    Usb,
    Bluetooth,
    /// Bluetooth Low Energy.
    LowEnergy,
    Other,
}

/// Where a device is in the system's tree of them.
struct Place {
    bus: Bus,
    /// The one its reports come through.
    parent: Option<Node>,
}

/// What Bluetooth says of a device, which these are the names of: its address, its maker and its model.
const BLUETOOTH_SAYS: GUID = GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a);
const BLUETOOTH_ADDRESS: DEVPROPKEY = DEVPROPKEY { fmtid: BLUETOOTH_SAYS, pid: 1 };
const BLUETOOTH_MAKER: DEVPROPKEY = DEVPROPKEY { fmtid: BLUETOOTH_SAYS, pid: 4 };
const BLUETOOTH_MODEL: DEVPROPKEY = DEVPROPKEY { fmtid: BLUETOOTH_SAYS, pid: 5 };

impl Place {
    fn of(path: &HSTRING) -> Place {
        let parent = Node::of(path).and_then(Node::parent);
        let kinds = parent.map(|parent| parent.texts(&DEVPKEY_Device_CompatibleIds, DEVPROP_TYPE_STRING_LIST)).unwrap_or_default();
        let bus = kinds.iter().find_map(|kind| match kind.to_ascii_uppercase() {
            kind if kind.contains("USB") => Some(Bus::Usb),
            kind if kind.contains("BTHENUM") => Some(Bus::Bluetooth),
            kind if kind.contains("BTHLEDEVICE") => Some(Bus::LowEnergy),
            _ => None,
        });
        Place { bus: bus.unwrap_or(Bus::Other), parent }
    }

    /// Add what the system knows of it, and what it doesn't say itself.
    fn complete(&self, info: &mut Listed) {
        let Some(parent) = self.parent else { return };
        let fill = |text: &mut String, with: &dyn Fn() -> Option<String>| {
            if text.is_empty() {
                *text = with().unwrap_or_default();
            }
        };
        info.bluetooth = matches!(self.bus, Bus::Bluetooth | Bus::LowEnergy);
        match self.bus {
            Bus::Usb => {
                let number = parent.texts(&DEVPKEY_Device_HardwareIds, DEVPROP_TYPE_STRING_LIST).iter().find_map(|id| number_after(id, "MI_"));
                // (One with a single interface has no number for it.)
                info.interface = Some(number.unwrap_or(0));
                fill(&mut info.maker, &|| parent.text(&DEVPKEY_Device_Manufacturer));
                fill(&mut info.serial, &|| serial(&if number.is_some() { parent.parent()? } else { parent }.id()?));
            }
            Bus::LowEnergy => {
                fill(&mut info.maker, &|| parent.text(&BLUETOOTH_MAKER));
                fill(&mut info.serial, &|| parent.text(&BLUETOOTH_ADDRESS));
                fill(&mut info.product, &|| parent.text(&BLUETOOTH_MODEL).or_else(|| parent.parent()?.text(&DEVPKEY_NAME)));
            }
            Bus::Bluetooth | Bus::Other => {}
        }
    }
}

/// The hexadecimal number that comes after some letters.
fn number_after(text: &str, letters: &str) -> Option<u8> {
    let text = text.to_ascii_uppercase();
    let (_, number) = text.split_once(letters)?;
    u8::from_str_radix(number.split(|digit: char| !digit.is_ascii_hexdigit()).next()?, 16).ok()
}

/// The serial number in a USB device's own id, which is there only if it has one.
fn serial(id: &str) -> Option<String> {
    id.rsplit_once('\\').map(|(_, serial)| serial).filter(|serial| !serial.contains('&')).map(String::from)
}

/// A device in the system's tree.
#[derive(Clone, Copy)]
struct Node(u32);

impl Node {
    fn of(path: &HSTRING) -> Option<Node> {
        let id = property(DEVPROP_TYPE_STRING, |kind, value, length| {
            // SAFETY: a path, a property, and places for what is asked, as long as `property` says.
            unsafe { CM_Get_Device_Interface_PropertyW(path, &DEVPKEY_Device_InstanceId, kind, value, length, 0) }
        })?;
        let mut node = 0;
        // SAFETY: an id, which ends in a zero, and a place for the device.
        let result = unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) };
        (result == CR_SUCCESS).then_some(Node(node))
    }

    fn parent(self) -> Option<Node> {
        let mut node = 0;
        // SAFETY: a place for the device.
        (unsafe { CM_Get_Parent(&mut node, self.0, 0) } == CR_SUCCESS).then_some(Node(node))
    }

    fn texts(self, name: &DEVPROPKEY, kind: DEVPROPTYPE) -> Vec<String> {
        // SAFETY: a property, and places for what is asked, as long as `property` says.
        let list = property(kind, |kind, value, length| unsafe { CM_Get_DevNode_PropertyW(self.0, name, kind, value, length, 0) });
        texts(&list.unwrap_or_default()).map(String::from_utf16_lossy).collect()
    }

    fn text(self, name: &DEVPROPKEY) -> Option<String> {
        self.texts(name, DEVPROP_TYPE_STRING).into_iter().next()
    }

    fn id(self) -> Option<String> {
        self.text(&DEVPKEY_Device_InstanceId)
    }
}

/// A property that is text, by asking twice: how long it is, and then for it.
fn property(wanted: DEVPROPTYPE, ask: impl Fn(&mut DEVPROPTYPE, Option<*mut u8>, &mut u32) -> CONFIGRET) -> Option<Vec<u16>> {
    let (mut kind, mut length) = (DEVPROPTYPE::default(), 0);
    if ask(&mut kind, None, &mut length) != CR_BUFFER_SMALL || kind != wanted {
        return None;
    }
    // (With a zero more, whatever it ends in.)
    let mut value = vec![0u16; (length as usize).div_ceil(size_of::<u16>()) + 1];
    (ask(&mut kind, Some(value.as_mut_ptr().cast()), &mut length) == CR_SUCCESS).then_some(value)
}

fn open_device(path: &HSTRING, access: u32) -> windows::core::Result<Owned<HANDLE>> {
    // SAFETY: a path, and a handle that is nobody else's.
    unsafe { Ok(Owned::new(CreateFileW(path, access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None)?)) }
}

/// What a device is for, and how long its reports are with their numbers.
struct Sizes {
    usage: (u16, u16),
    input: usize,
    output: usize,
    feature: usize,
}

impl Sizes {
    fn of(device: &Owned<HANDLE>) -> Option<Sizes> {
        let (mut described, mut sizes) = (PHIDP_PREPARSED_DATA::default(), HIDP_CAPS::default());
        // SAFETY: a HID device, places for what is asked, and what the first gives is the second's and the last's.
        let is_known = unsafe {
            HidD_GetPreparsedData(**device, &mut described) && {
                let result = HidP_GetCaps(described, &mut sizes);
                HidD_FreePreparsedData(described);
                result == HIDP_STATUS_SUCCESS
            }
        };
        is_known.then(|| Sizes {
            usage: (sizes.UsagePage, sizes.Usage),
            input: sizes.InputReportByteLength.into(),
            output: sizes.OutputReportByteLength.into(),
            feature: sizes.FeatureReportByteLength.into(),
        })
    }
}

/// A device opened, on the thread that reads it.
struct Opened {
    device: Owned<HANDLE>,
    sizes: Sizes,
    reading: Job,
    ringer: Arc<Ringer>,
    /// Whether the system still has the buffer, for the next report.
    is_reading: bool,
    buffer: Box<[u8]>,
    path: HSTRING,
    /// Its interface for commands, once it has been sent one.
    commands: Option<Commands>,
}

/// Something the system does meanwhile. It has a place of its own, as the system writes there.
struct Job {
    overlapped: Box<OVERLAPPED>,
    done: Owned<HANDLE>,
}

impl Job {
    fn new() -> io::Result<Job> {
        // SAFETY: an event that is nobody else's.
        let done = unsafe { Owned::new(CreateEventW(None, true, false, PCWSTR::null())?) };
        Ok(Job { overlapped: Box::new(OVERLAPPED { hEvent: *done, ..OVERLAPPED::default() }), done })
    }

    /// Whether it is done within so long.
    fn is_done(&self, wait: Duration) -> bool {
        // SAFETY: an event that is kept.
        unsafe { WaitForSingleObject(*self.done, milliseconds(wait)) == WAIT_OBJECT_0 }
    }
}

/// As long as this at least.
fn milliseconds(wait: Duration) -> u32 {
    wait.as_micros().div_ceil(1000).try_into().unwrap_or(u32::MAX - 1)
}

/// What ends a thread's wait for its device, from any other.
struct Ringer(Owned<HANDLE>);

// SAFETY: an event is any thread's.
unsafe impl Send for Ringer {}
unsafe impl Sync for Ringer {}

impl Ringer {
    fn new() -> windows::core::Result<Arc<Ringer>> {
        // SAFETY: an event that is nobody else's.
        unsafe { Ok(Arc::new(Ringer(Owned::new(CreateEventW(None, false, false, PCWSTR::null())?)))) }
    }

    /// Wait till something is so, or it rings, for so long at most. Whether it is.
    fn wait(&self, event: HANDLE, wait: Duration) -> bool {
        // SAFETY: two events that are kept.
        unsafe { WaitForMultipleObjects(&[event, *self.0], false, milliseconds(wait)) == WAIT_OBJECT_0 }
    }

    fn bell(self: &Arc<Ringer>) -> Bell {
        let ringer = self.clone();
        // SAFETY: an event that is kept.
        Arc::new(move || drop(unsafe { SetEvent(*ringer.0) }))
    }
}

/// Whether something was started, done already or not.
fn started(result: windows::core::Result<()>) -> windows::core::Result<()> {
    result.or_else(|why| if why.code() == HRESULT::from_win32(ERROR_IO_PENDING.0) { Ok(()) } else { Err(why) })
}

impl Opened {
    fn new(path: &HSTRING) -> io::Result<Opened> {
        let device = open_device(path, (GENERIC_READ | GENERIC_WRITE).0)?;
        let sizes = Sizes::of(&device).ok_or(io::ErrorKind::InvalidData)?;
        Opened::of(device, sizes, path)
    }

    fn of(device: Owned<HANDLE>, sizes: Sizes, path: &HSTRING) -> io::Result<Opened> {
        // (The system keeps so many reports that haven't been read yet.)
        // SAFETY: a HID device.
        unsafe { HidD_SetNumInputBuffers(*device, 64) };
        let buffer = vec![0; sizes.input].into_boxed_slice();
        Ok(Opened { device, sizes, reading: Job::new()?, ringer: Ringer::new()?, is_reading: false, buffer, path: path.clone(), commands: None })
    }

    /// Have something done that takes a while, and wait for it. This is how many bytes it was.
    fn finish(&self, start: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>) -> io::Result<usize> {
        let (mut job, mut length) = (Job::new()?, 0);
        started(start(&mut *job.overlapped))?;
        let in_time = job.is_done(SENT);
        // SAFETY: the job that was started, which is through when this returns: it waits for that, also once it is
        // called off.
        unsafe {
            if !in_time {
                let _ = CancelIoEx(*self.device, Some(&*job.overlapped));
            }
            GetOverlappedResult(*self.device, &*job.overlapped, &mut length, true)?;
        }
        Ok(length as usize)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.is_reading {
            let mut length = 0;
            // SAFETY: what `read` started. The buffer is the system's till this returns.
            unsafe {
                let _ = CancelIoEx(*self.device, Some(&*self.reading.overlapped));
                let _ = GetOverlappedResult(*self.device, &*self.reading.overlapped, &mut length, true);
            }
        }
    }
}

/// Bytes with zeros after them, so that they are as long as Windows wants them.
fn padded(report: &[u8], length: usize) -> Vec<u8> {
    let mut report = report.to_vec();
    report.resize(report.len().max(length), 0);
    report
}

impl Device for Opened {
    fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
        if !self.is_reading {
            // SAFETY: the buffer and the job have places of their own, and are left alone till the system is through.
            started(unsafe { ReadFile(*self.device, Some(&mut self.buffer), None, Some(&mut *self.reading.overlapped)) })?;
            self.is_reading = true;
        }
        if !self.ringer.wait(*self.reading.done, wait) {
            return Ok(None);
        }
        self.is_reading = false;
        let mut length = 0;
        // SAFETY: the job that was started, which is done.
        unsafe { GetOverlappedResult(*self.device, &*self.reading.overlapped, &mut length, false) }?;
        let report = &self.buffer[..length as usize];
        // (A 0 is there if the device doesn't number its reports.)
        let report = report.strip_prefix(&[0]).unwrap_or(report);
        Ok((!report.is_empty()).then(|| report.to_vec()))
    }

    fn bell(&self) -> Bell {
        self.ringer.bell()
    }

    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        let report = padded(report, self.sizes.output);
        // SAFETY: the report is kept till it is sent.
        self.finish(|job| unsafe { WriteFile(*self.device, Some(&report), None, Some(job)) }).map(drop)
    }

    fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>> {
        /// What gets a device's feature report, whose length `HidD_GetFeature` doesn't tell.
        const IOCTL_HID_GET_FEATURE: u32 = 0x000b_0192;
        let mut report = padded(&[number], length.max(self.sizes.feature));
        let (place, room) = (report.as_mut_ptr().cast::<c_void>(), report.len() as u32);
        // SAFETY: the same place for what is asked and for the answer, which is kept till it is there.
        let got = self.finish(|job| unsafe { DeviceIoControl(*self.device, IOCTL_HID_GET_FEATURE, Some(place), room, Some(place), room, None, Some(job)) })?;
        // (A 0 isn't counted.)
        report.truncate((got + usize::from(number == 0)).min(length));
        Ok(report)
    }

    fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        let report = padded(report, self.sizes.feature);
        // SAFETY: as many bytes as it says.
        let is_sent = unsafe { HidD_SetFeature(*self.device, report.as_ptr().cast(), report.len() as u32) };
        if is_sent { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    fn command(&mut self, command: &[u8]) -> io::Result<Vec<u8>> {
        if self.commands.is_none() {
            // (Its USB device is above the interface its reports come through.)
            let above = std::iter::successors(Node::of(&self.path), |node| node.parent()).skip(1).take(2);
            let ids: Vec<String> = above.filter_map(Node::id).collect();
            self.commands = Some(Commands::of(|device| ids.iter().any(|id| device.instance_id().eq_ignore_ascii_case(id)))?);
        }
        self.commands.as_mut().map_or_else(|| Err(io::ErrorKind::NotFound.into()), |commands| commands.send(command))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::windows::io::FromRawHandle;
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE, SetNamedPipeHandleState};

    /// What is read and written goes as a device's reports do, and it ends when the device does. (The device is a pipe.)
    #[test]
    fn reports_come_and_go() {
        let path = HSTRING::from(format!(r"\\.\pipe\anypad {}", std::process::id()));
        // SAFETY: a pipe of this test's own, and the other end of it.
        let (mut device, opened) = unsafe {
            let pipe = CreateNamedPipeW(&path, PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 1024, 1024, 0, None);
            let opened = open_device(&path, (GENERIC_READ | GENERIC_WRITE).0).unwrap();
            SetNamedPipeHandleState(*opened, Some(&PIPE_READMODE_MESSAGE), None, None).unwrap();
            (File::from_raw_handle(pipe.0), opened)
        };
        let sizes = Sizes { usage: (1, 5), input: 16, output: 8, feature: 0 };
        let mut opened = Opened::of(opened, sizes, &path).unwrap();
        let (soon, later) = (Duration::from_millis(20), Duration::from_secs(5));
        let start = Instant::now();
        assert_eq!(opened.read(soon).unwrap(), None);
        assert!(start.elapsed() >= soon);
        for report in [[0, 1, 2, 3], [7, 0, 0, 9], [0, 4, 5, 6]] {
            device.write_all(&report).unwrap();
        }
        let mut read = || opened.read(later).unwrap().unwrap();
        assert_eq!([read(), read(), read()], [vec![1, 2, 3], vec![7, 0, 0, 9], vec![4, 5, 6]], "a number of 0 isn't there");
        opened.write(&[5, 6]).unwrap();
        let mut written = [1; 16];
        assert_eq!(device.read(&mut written).unwrap(), 8, "as long as it has them");
        assert_eq!(written[..3], [5, 6, 0]);
        assert_eq!(opened.read(soon).unwrap(), None, "it goes while it is being read");
        drop(device);
        assert!(opened.read(later).is_err());
    }

    /// What Windows says of the devices there are can be read. (Wine has a mouse and a keyboard.)
    #[test]
    fn devices_are_listed() {
        for path in listed().unwrap() {
            println!("{path}: {:?}, usage {:x?}", Node::of(&path).and_then(Node::id), open_device(&path, 0).ok().and_then(|device| Sizes::of(&device)).map(|sizes| sizes.usage));
            // (Wine doesn't say what a device is a part of.)
            assert!(Node::of(&path).and_then(Node::id).is_some());
        }
    }

    #[test]
    fn what_the_system_says_is_read() {
        assert_eq!(number_after(r"USB\VID_054C&PID_0CE6&REV_0100&MI_03", "MI_"), Some(3));
        assert_eq!(number_after(r"USB\VID_054C&PID_09CC&REV_0100", "MI_"), None);
        assert_eq!(serial(r"USB\VID_057E&PID_2009\000000000001").as_deref(), Some("000000000001"));
        assert_eq!(serial(r"USB\VID_054C&PID_0CE6\6&2F3A1B7C&0&2"), None, "it has none");
        assert!(is_xinputs(&HSTRING::from(r"\\?\hid#vid_045e&pid_02ea&ig_00#7&1&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}")));
        let list: Vec<u16> = "one\0two\0\0\0".encode_utf16().collect();
        assert_eq!(texts(&list).map(String::from_utf16_lossy).collect::<Vec<_>>(), ["one", "two"]);
    }
}
