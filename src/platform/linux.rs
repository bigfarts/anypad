//! Linux's own part: its HID devices, as `/dev/hidraw*` has them, and what its own drivers make of controllers, which is
//! in [`evdev`]. The kernel says what there is to know of each in `/sys`, and a new one, or one this may read from now
//! on, changes something in `/dev`.

#[cfg(test)]
mod emulated;
mod evdev;
#[rustfmt::skip]
mod mappings;

use crate::drivers::hid::{Device, Listed, usages};
use crate::devices::ids::*;
use crate::drivers::reader::{Bell, Reader};
use crate::Error;
use crate::drivers::usb::{self, Commands};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use rustix::fs::{Access, access, inotify};
use rustix::io::Errno;
use rustix::ioctl::{Direction, Ioctl, IoctlOutput, Opcode, ioctl, opcode};
use std::collections::HashSet;
use std::ffi::{OsString, c_void};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirEntryExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub use crate::drivers::Gamepads;

/// Start reading gamepads.
pub fn open(mappings: &str) -> Result<Gamepads, Error> {
    Gamepads::open(mappings, mappings::EVDEV, |reader| {
        watch(reader.clone())?;
        usb::watch(reader, |_| {})
    })
}

/// How often the thread that finds devices looks whether it is wanted.
const LOOKS: Duration = Duration::from_secs(1);

/// How long after a change there may be another: a controller has several nodes, and the one to read it by comes last.
const SETTLES: Duration = Duration::from_millis(10);

/// Hand `reader` every device, the ones attached and then each that comes.
fn watch(reader: Arc<Reader>) -> io::Result<()> {
    let changes = inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)?;
    // (Who may read a device is set some time after it is there.)
    let what = inotify::WatchFlags::CREATE | inotify::WatchFlags::ATTRIB | inotify::WatchFlags::DELETE;
    inotify::add_watch(&changes, "/dev", what)?;
    std::thread::Builder::new().name("anypad devices".into()).spawn(move || {
        let (mut here, mut joysticks) = ([HashSet::new(), HashSet::new()], evdev::Joysticks::default());
        while reader.wanted() {
            // (This folder is there only while there is something in it. Watching it again changes nothing.)
            let _ = inotify::add_watch(&changes, "/dev/input", what);
            look(&reader, &mut here, &mut joysticks);
            loop {
                match ready([PollFd::new(&changes, PollFlags::IN)], LOOKS).map(|[ready]| ready) {
                    Ok(true) => break,
                    Ok(false) if reader.wanted() => {}
                    Ok(false) => return,
                    Err(why) => return log::error!("gamepad: watching for devices: {why}"),
                }
            }
            std::thread::sleep(SETTLES);
            // What has changed is looked up anew, whatever it says.
            while rustix::io::read(&changes, &mut [0; 4096]).is_ok_and(|read| read > 0) {}
        }
    })?;
    Ok(())
}

/// Hand `reader` the devices that aren't `here` yet. (The second is its node's own number, which tells it from one that
/// had its name before.)
fn look(reader: &Reader, [hid, events]: &mut [HashSet<Node>; 2], joysticks: &mut evdev::Joysticks) {
    // (The HID node of a controller comes after its joystick's. So of every joystick there is now, it is there too.)
    let nodes = new_nodes("/dev/input", b"event", events);
    if !nodes.is_empty() {
        std::thread::sleep(SETTLES);
    }
    for node in new_nodes("/dev", b"hidraw", hid) {
        let path = Path::new("/dev").join(&node.0);
        if access(&path, Access::READ_OK | Access::WRITE_OK).is_err() {
            continue;
        }
        if let Some((info, usb)) = info(&node.0) {
            let doubles = info.bluetooth && info.id.0 == VENDOR_VALVE;
            reader.attach(info, move || Opened::new(&path, usb, doubles), None);
        }
        hid.insert(node);
    }
    // (After the HID devices, so it is known which of these are read there.)
    let again = joysticks.attach(reader, nodes.iter().map(|(name, _)| name.clone()).collect());
    events.extend(nodes.into_iter().filter(|(name, _)| !again.contains(name)));
}

/// A node by its name, and by the number of its own it has.
type Node = (OsString, u64);

/// The nodes of a folder whose names start so, but for those known. These are forgotten when they go.
fn new_nodes(folder: &str, start: &[u8], known: &mut HashSet<Node>) -> Vec<Node> {
    let nodes = fs::read_dir(folder).into_iter().flatten().flatten().map(|node| (node.file_name(), node.ino()));
    let nodes: HashSet<Node> = nodes.filter(|(name, _)| name.as_bytes().starts_with(start)).collect();
    known.retain(|node| nodes.contains(node));
    nodes.into_iter().filter(|node| !known.contains(node)).collect()
}

// The buses a controller may be on.
const USB: u32 = 3;
const BLUETOOTH: u32 = 5;
const I2C: u32 = 0x18;
const SPI: u32 = 0x1c;

/// What there is to know of a device, and its USB device if it has one.
fn info(name: &OsString) -> Option<(Listed, Option<PathBuf>)> {
    let device = fs::canonicalize(Path::new("/sys/class/hidraw").join(name).join("device")).ok()?;
    let about = fs::read_to_string(device.join("uevent")).ok()?;
    let says = |key: &str| about.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('=')).unwrap_or_default();
    let mut ids = says("HID_ID").split(':').map(|id| u32::from_str_radix(id, 16));
    let (bus, vendor, product) = (ids.next()?.ok()?, ids.next()?.ok()? as u16, ids.next()?.ok()? as u16);
    // (The adapter is read over raw USB, where it can be told to start.)
    if !matches!(bus, USB | BLUETOOTH | I2C | SPI) || (vendor, product) == (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER) {
        return None;
    }
    // (A Bluetooth controller may be under a USB device too, which is the computer's own.)
    let over = |what: &str| device.ancestors().filter(|_| bus == USB).find(|over| over.join(what).exists());
    let read = |place: Option<&Path>, what| place.and_then(|place| fs::read_to_string(place.join(what)).ok()).map(|said| said.trim().to_string());
    let hex = |said: Option<String>| said.and_then(|said| u16::from_str_radix(&said, 16).ok());
    let usb = over("idVendor");
    let descriptor = fs::read(device.join("report_descriptor")).unwrap_or_default();
    let info = Listed {
        id: (vendor, product),
        version: hex(read(usb, "bcdDevice")).unwrap_or(0),
        bluetooth: bus == BLUETOOTH,
        interface: hex(read(over("bInterfaceNumber"), "bInterfaceNumber")).map(|number| number as u8),
        usages: usages(&descriptor),
        descriptor,
        maker: read(usb, "manufacturer").unwrap_or_default(),
        product: if usb.is_some() { read(usb, "product").unwrap_or_default() } else { says("HID_NAME").into() },
        serial: says("HID_UNIQ").into(),
        ..Listed::default()
    };
    Some((info, usb.map(Path::to_path_buf)))
}

/// Wait till one of these has something to read, for so long at most, and say which have. An error is for good: what it is
/// of is gone.
fn ready<const N: usize>(mut of: [PollFd<'_>; N], wait: Duration) -> io::Result<[bool; N]> {
    let wait = Timespec { tv_sec: wait.as_secs().try_into().unwrap_or(i64::MAX), tv_nsec: wait.subsec_nanos().into() };
    match poll(&mut of, Some(&wait)) {
        Ok(0) | Err(Errno::INTR) => Ok([false; N]),
        Ok(_) if of.iter().any(|of| of.revents().intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL)) => Err(io::ErrorKind::NotConnected.into()),
        Ok(_) => Ok(of.map(|of| of.revents().contains(PollFlags::IN))),
        Err(why) => Err(why.into()),
    }
}

/// What ends a thread's wait for its device, from any other.
struct Ringer(Arc<OwnedFd>);

impl Ringer {
    fn new() -> io::Result<Ringer> {
        Ok(Ringer(Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?)))
    }

    /// Wait till there is something to read, or it rings, for so long at most. Whether there is.
    fn wait(&self, of: &impl AsFd, wait: Duration) -> io::Result<bool> {
        self.wait_for_two([of, of], wait).map(|[is_ready, _]| is_ready)
    }

    /// The same, for either of two.
    fn wait_for_two(&self, [one, other]: [&impl AsFd; 2], wait: Duration) -> io::Result<[bool; 2]> {
        let [one, other, rings] = ready([PollFd::new(one, PollFlags::IN), PollFd::new(other, PollFlags::IN), PollFd::new(&self.0, PollFlags::IN)], wait)?;
        if rings {
            rustix::io::read(&self.0, &mut [0; 8])?;
        }
        Ok([one, other])
    }

    fn bell(&self) -> Bell {
        let event = self.0.clone();
        Arc::new(move || {
            let _ = rustix::io::write(&event, &1u64.to_ne_bytes());
        })
    }
}

/// A device opened, on the thread that reads it.
struct Opened {
    device: File,
    ringer: Ringer,
    usb: Option<PathBuf>,
    /// Its interface for commands, once it has been sent one.
    commands: Option<Commands>,
    /// Whether its feature reports may come with their number twice, or without it.
    doubles: bool,
}

impl Opened {
    fn new(path: &Path, usb: Option<PathBuf>, doubles: bool) -> io::Result<Opened> {
        Ok(Opened { device: File::options().read(true).write(true).open(path)?, ringer: Ringer::new()?, usb, commands: None, doubles })
    }
}

/// Ask a device's driver for something, which it fills the place with, or tell it what is there. It says how long that
/// is.
struct Ask<'a> {
    direction: Direction,
    group: u8,
    number: u8,
    place: &'a mut [u8],
}

// SAFETY: the opcode has the length of the place the pointer is to, which is all the kernel reads of it or writes to it.
unsafe impl Ioctl for Ask<'_> {
    type Output = usize;

    const IS_MUTATING: bool = true;

    fn opcode(&self) -> Opcode {
        opcode::from_components(self.direction, self.group, self.number, self.place.len())
    }

    fn as_ptr(&mut self) -> *mut c_void {
        self.place.as_mut_ptr().cast()
    }

    unsafe fn output_from_ptr(length: IoctlOutput, _place: *mut c_void) -> rustix::io::Result<usize> {
        Ok(usize::try_from(length).unwrap_or(0))
    }
}

/// `HIDIOCSFEATURE` and `HIDIOCGFEATURE`: send a feature report, or have the place filled with the one whose number it
/// starts with.
fn feature(number: u8, place: &mut [u8]) -> Ask<'_> {
    Ask { direction: Direction::ReadWrite, group: b'H', number, place }
}

const SEND: u8 = 6;
const ASK: u8 = 7;

impl Device for Opened {
    fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
        if !self.ringer.wait(&self.device, wait)? {
            return Ok(None);
        }
        // (One at a time. The longest there are have 547 bytes.)
        let mut report = [0; 1024];
        let length = self.device.read(&mut report)?;
        Ok(Some(report[..length].to_vec()))
    }

    fn bell(&self) -> Bell {
        self.ringer.bell()
    }

    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        self.device.write(report).map(drop)
    }

    fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>> {
        // (One with its number twice is a byte longer.)
        let mut report = vec![0; length + usize::from(self.doubles)];
        report[0] = number;
        // SAFETY: what a HID device's node takes.
        let got = unsafe { ioctl(&self.device, feature(ASK, &mut report)) }?;
        report.truncate(got);
        if self.doubles {
            // BlueZ before 5.56 leaves the number out, and later ones have it twice.
            match *report {
                [first, second, ..] if (first, second) == (number, number) => drop(report.remove(0)),
                [first, ..] if first != number => report.insert(0, number),
                _ => {}
            }
            report.truncate(length);
        }
        Ok(report)
    }

    fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        let mut report = report.to_vec();
        // (It may have stalled for what was before.)
        for _ in 0..50 {
            // SAFETY: what a HID device's node takes.
            match unsafe { ioctl(&self.device, feature(SEND, &mut report)) } {
                Err(Errno::PIPE) => {}
                sent => return Ok(sent.map(drop)?),
            }
        }
        Err(Errno::PIPE.into())
    }

    fn command(&mut self, command: &[u8]) -> io::Result<Vec<u8>> {
        if self.commands.is_none() {
            let usb = self.usb.as_ref().ok_or(io::ErrorKind::Unsupported)?;
            self.commands = Some(Commands::of(|device| fs::canonicalize(device.sysfs_path()).is_ok_and(|path| path == *usb))?);
        }
        self.commands.as_mut().map_or_else(|| Err(io::ErrorKind::NotFound.into()), |commands| commands.send(command))
    }
}
