//! Devices that aren't there, to a Linux kernel that takes them for real. Its `vhci-hcd` has the USB devices of another
//! computer, and speaks USB/IP with them over a socket whose other end is here ([`Plugged`]). Its `uhid` has the HID
//! devices some program speaks for, which is how BlueZ has Bluetooth's ([`Paired`]). From the kernel on, all is as it is
//! with a controller in hand.
//!
//! `tools/in-linux.sh` runs these in a virtual machine: they need root, and the kernel's modules.

use crate::devices::UsbId;
use crate::devices::ids::*;
use crate::platform::{Backend, open};
use crate::drivers::Gamepads;
use crate::drivers::hid::{answer, described_xbox_one, gip_says};
use crate::drivers::usb::Commands;
use crate::{Button, Event, EventKind};
use nusb::MaybeFuture;
use nusb::descriptors::TransferType;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The class of HID interfaces.
const HID: u8 = 3;

/// How long anything here may take.
const SOON: Duration = Duration::from_secs(10);

/// What the device says on an endpoint.
enum Said {
    Packet(Vec<u8>),
    /// An error, after which it says nothing on that one till it is told to go on.
    Stall,
}

/// What an interface has: its class, subclass and protocol, its alternate settings, and its endpoints' descriptors.
type Interface = ((u8, u8, u8), u8, Vec<[u8; 7]>);

/// An endpoint of 64-byte packets.
fn endpoint(address: u8, kind: TransferType) -> [u8; 7] {
    [7, 5, address, if kind == TransferType::Bulk { 2 } else { 3 }, 64, 0, 1]
}

/// A gamepad's report descriptor, with one input report of this number and so many bytes.
pub fn reports(number: u8, length: u8) -> Vec<u8> {
    vec![5, 1, 9, 5, 0xa1, 1, 0x15, 0, 0x26, 0xff, 0, 0x75, 8, 0x95, length, 0x85, number, 9, 0x30, 0x81, 2, 0xc0]
}

struct Device {
    id: UsbId,
    class: (u8, u8, u8),
    interfaces: Vec<Interface>,
    /// What it answers a packet with, on the endpoint whose number is the same.
    answers: Vec<(String, Vec<u8>)>,
    /// What its HID interface says its reports are.
    descriptor: Vec<u8>,
    /// Its HID interface's feature reports.
    features: Vec<Vec<u8>>,
}

impl Device {
    fn new(id: UsbId, class: (u8, u8, u8), interfaces: Vec<Interface>) -> Device {
        Device { id, class, interfaces, answers: Vec::new(), descriptor: reports(1, 63), features: Vec::new() }
    }
}

#[derive(Default)]
struct State {
    /// The reads the kernel has asked for: each one's number, endpoint and length.
    asked: VecDeque<(u32, u8, usize)>,
    to_say: HashMap<u8, VecDeque<Said>>,
    stalled: Vec<u8>,
    /// What it has been sent, by endpoint.
    heard: Vec<(u8, Vec<u8>)>,
    /// What it has been asked or told on its control endpoint.
    asked_for: Vec<[u8; 8]>,
}

/// A device plugged in, till it is dropped.
struct Plugged {
    port: u32,
    state: Arc<Mutex<State>>,
    to_kernel: Arc<UnixStream>,
}

const HOST: &str = "/sys/devices/platform/vhci_hcd.0";

impl Plugged {
    fn new(port: u32, device: Device) -> Plugged {
        let (ours, kernels) = UnixStream::pair().unwrap();
        let (state, to_kernel) = (Arc::<Mutex<State>>::default(), Arc::new(ours.try_clone().unwrap()));
        let id = device.id;
        {
            let (state, to_kernel) = (state.clone(), to_kernel.clone());
            std::thread::spawn(move || device.run(ours, &state, &to_kernel));
        }
        // (The last is for full speed, 12 Mbit/s.)
        std::fs::write(format!("{HOST}/attach"), format!("{port} {} {} 2", kernels.as_raw_fd(), 0x10001 + port)).unwrap();
        let plugged = Plugged { port, state, to_kernel };
        soon("the kernel to have it", || {
            let mut devices = nusb::list_devices().wait().unwrap();
            devices.any(|device| (device.vendor_id(), device.product_id()) == id && device.interfaces().count() > 0).then_some(())
        });
        plugged
    }

    fn says(&self, endpoint: u8, said: Said) {
        let mut state = self.state.lock().unwrap();
        state.to_say.entry(endpoint).or_default().push_back(said);
        state.say(&self.to_kernel);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

impl Drop for Plugged {
    fn drop(&mut self) {
        let _ = std::fs::write(format!("{HOST}/detach"), self.port.to_string());
    }
}

/// An answer to the kernel: its kind, the number of what it answers, how that went, and what is said.
fn tell(mut kernel: &UnixStream, kind: u32, number: u32, status: i32, length: usize, said: &[u8]) {
    let words = [kind, number, 0, 0, 0, status as u32, length as u32, 0, 0, 0, 0, 0];
    let packet = [&words.map(u32::to_be_bytes).concat(), said].concat();
    // (It may be gone.)
    let _ = kernel.write_all(&packet);
}

const ANSWERS_SUBMIT: u32 = 3;
const ANSWERS_UNLINK: u32 = 4;
const STALLED: i32 = -32;
const UNLINKED: i32 = -104;

impl State {
    /// Say what there is to say to the reads there are.
    fn say(&mut self, to_kernel: &UnixStream) {
        for (number, endpoint, length) in std::mem::take(&mut self.asked) {
            let said = if self.stalled.contains(&endpoint) { None } else { self.to_say.get_mut(&endpoint).and_then(VecDeque::pop_front) };
            match said {
                None => self.asked.push_back((number, endpoint, length)),
                Some(Said::Stall) => {
                    self.stalled.push(endpoint);
                    tell(to_kernel, ANSWERS_SUBMIT, number, STALLED, 0, &[]);
                }
                Some(Said::Packet(mut packet)) => {
                    // (What doesn't fit is for the next read.)
                    let rest = packet.split_off(packet.len().min(length));
                    if !rest.is_empty() {
                        self.to_say.entry(endpoint).or_default().push_front(Said::Packet(rest));
                    }
                    tell(to_kernel, ANSWERS_SUBMIT, number, 0, packet.len(), &packet);
                }
            }
        }
    }
}

impl Device {
    /// Do what the kernel asks, till it hangs up.
    fn run(self, mut from_kernel: UnixStream, state: &Mutex<State>, to_kernel: &UnixStream) {
        let mut asked = [0; 48];
        while from_kernel.read_exact(&mut asked).is_ok() {
            let word = |at: usize| u32::from_be_bytes(asked[at * 4..][..4].try_into().unwrap());
            let (kind, number, incoming, endpoint, length) = (word(0), word(1), word(3) == 1, word(4) as u8, word(6) as usize);
            if kind == 2 {
                let mut state = state.lock().unwrap();
                let (before, cancelled) = (state.asked.len(), word(5));
                state.asked.retain(|(number, ..)| *number != cancelled);
                tell(to_kernel, ANSWERS_UNLINK, number, if state.asked.len() < before { UNLINKED } else { 0 }, 0, &[]);
                continue;
            }
            let mut sent = vec![0; if incoming { 0 } else { length }];
            from_kernel.read_exact(&mut sent).unwrap();
            let mut state = state.lock().unwrap();
            match (endpoint, incoming) {
                (0, _) => {
                    let setup: [u8; 8] = asked[40..].try_into().unwrap();
                    state.asked_for.push(setup);
                    if let [0x02, 1, 0, 0, stalled, ..] = setup {
                        state.stalled.retain(|endpoint| endpoint | 0x80 != stalled);
                    }
                    match self.control(setup) {
                        Some(mut said) => {
                            said.truncate(length);
                            tell(to_kernel, ANSWERS_SUBMIT, number, 0, if incoming { said.len() } else { length }, &said);
                        }
                        None => tell(to_kernel, ANSWERS_SUBMIT, number, STALLED, 0, &[]),
                    }
                }
                (_, true) => state.asked.push_back((number, endpoint, length)),
                (_, false) => {
                    if let Some(said) = answer(&self.answers, &sent) {
                        state.to_say.entry(endpoint).or_default().push_back(Said::Packet(said.clone()));
                    }
                    state.heard.push((endpoint, sent));
                    tell(to_kernel, ANSWERS_SUBMIT, number, 0, length, &[]);
                }
            }
            state.say(to_kernel);
        }
    }

    /// What it says on its control endpoint, or nothing to what it doesn't know.
    fn control(&self, setup: [u8; 8]) -> Option<Vec<u8>> {
        let ((vendor, product), (class, subclass, protocol)) = (self.id, self.class);
        match setup {
            [0x80, 6, 0, 1, ..] => {
                let ([v, w], [p, q]) = (vendor.to_le_bytes(), product.to_le_bytes());
                Some(vec![18, 1, 0, 2, class, subclass, protocol, 64, v, w, p, q, 0, 1, 0, 0, 0, 1])
            }
            [0x80, 6, 0, 2, ..] => {
                let mut all = vec![9, 2, 0, 0, self.interfaces.len() as u8, 1, 0, 0x80, 50];
                for (number, ((class, subclass, protocol), settings, endpoints)) in (0..).zip(&self.interfaces) {
                    for setting in 0..*settings {
                        all.extend([9, 4, number, setting, endpoints.len() as u8, *class, *subclass, *protocol, 0]);
                        if *class == HID {
                            all.extend([9, 0x21, 0x11, 1, 0, 1, 0x22, self.descriptor.len() as u8, 0]);
                        }
                        all.extend(endpoints.concat());
                    }
                }
                all[2] = all.len() as u8;
                Some(all)
            }
            [0x81, 6, 0, 0x22, ..] => Some(self.descriptor.clone()),
            [0xa1, 1, number, 3, ..] => self.features.iter().find(|feature| feature[0] == number).cloned(),
            [0x80, 0, ..] => Some(vec![0, 0]),
            [0xc1, 1, ..] => Some(vec![0; 20]),
            // Set a configuration or an interface, go on after a stall, and a HID device's own.
            [0x00, 9, ..] | [0x01, 11, ..] | [0x02, 1, ..] | [0x21, ..] => Some(Vec::new()),
            _ => None,
        }
    }
}

pub fn soon<T>(what: &str, mut there: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + SOON;
    loop {
        if let Some(there) = there() {
            return there;
        }
        assert!(Instant::now() < until, "waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Wait for an event.
fn event(gamepads: &mut Gamepads, wanted: EventKind) -> Event {
    soon(&format!("{wanted:?}"), || gamepads.poll().into_iter().find(|event| event.kind == wanted))
}

/// Wait for an event of an adapter that says the same all the time, as they do.
fn event_of(gamepads: &mut Gamepads, plugged: &Plugged, report: impl Fn() -> Said, wanted: EventKind) -> Event {
    soon(&format!("{wanted:?}"), || {
        plugged.says(1, report());
        gamepads.poll().into_iter().find(|event| event.kind == wanted)
    })
}

/// The kernel's driver for the first interface of a device.
fn driver(id: UsbId) -> Option<String> {
    let device = nusb::list_devices().wait().unwrap().find(|device| (device.vendor_id(), device.product_id()) == id)?;
    let name = device.sysfs_path().file_name()?.to_str()?;
    let driver = std::fs::read_link(device.sysfs_path().join(format!("{name}:1.0/driver"))).ok()?;
    Some(driver.file_name()?.to_str()?.into())
}

/// One at a time: each finds every device there is.
static TURN: Mutex<()> = Mutex::new(());

/// Says what is logged, when.
struct Told;

impl log::Log for Told {
    fn enabled(&self, about: &log::Metadata) -> bool {
        about.target().starts_with("anypad")
    }

    fn log(&self, said: &log::Record) {
        if self.enabled(said.metadata()) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            eprintln!("{:.4} {}", now.as_secs_f64() % 1000.0, said.args());
        }
    }

    fn flush(&self) {}
}

fn turn() -> MutexGuard<'static, ()> {
    // What is logged says why a controller wasn't found.
    let _ = log::set_logger(&Told).map(|()| log::set_max_level(log::LevelFilter::Debug));
    TURN.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// The GameCube adapter is taken from the kernel's driver, read through a stall, given back, and unplugged.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn an_adapter() {
    let _turn = turn();
    const ADAPTER: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER);
    let interface = ((HID, 0, 0), 1, vec![endpoint(0x81, TransferType::Interrupt), endpoint(0x02, TransferType::Interrupt)]);
    let plugged = Plugged::new(0, Device { descriptor: reports(0x21, 36), ..Device::new(ADAPTER, (0, 0, 0), vec![interface]) });
    soon("the kernel's driver", || driver(ADAPTER).filter(|driver| driver == "usbhid"));

    let mut gamepads = open("").unwrap();
    soon("its start", || plugged.state().heard.contains(&(2, vec![0x13])).then_some(()));
    assert!(plugged.state().asked_for.contains(&[0x21, 11, 1, 0, 0, 0, 0, 0]), "it wasn't told to send whole reports");
    assert_ne!(driver(ADAPTER).as_deref(), Some("usbhid"), "the kernel's driver still has it");
    let report = |pressed| {
        let mut report = [0; 37];
        (report[0], report[1], report[2]) = (0x21, 0x10, pressed);
        report[4..8].fill(0x80);
        Said::Packet(report.into())
    };
    event_of(&mut gamepads, &plugged, || report(0), EventKind::Connected);
    let first = event_of(&mut gamepads, &plugged, || report(1), EventKind::Pressed(Button::South)).pad;
    plugged.says(1, Said::Stall);
    soon("it to be told to go on", || plugged.state().asked_for.contains(&[0x02, 1, 0, 0, 0x81, 0, 0, 0]).then_some(()));
    assert_eq!(event_of(&mut gamepads, &plugged, || report(0), EventKind::Released(Button::South)).pad, first);

    drop(gamepads);
    soon("the kernel's driver to have it back", || driver(ADAPTER).filter(|driver| driver == "usbhid"));

    let mut gamepads = open("").unwrap();
    event_of(&mut gamepads, &plugged, || report(0), EventKind::Connected);
    drop(plugged);
    event(&mut gamepads, EventKind::Disconnected);
}

/// An Xbox One controller, which says what it is in parts, and has a faster setting and an interface for its sound.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn an_xbox_one_controller() {
    let _turn = turn();
    let class = (0xff, 71, 208);
    let first = (class, 2, vec![endpoint(0x02, TransferType::Interrupt), endpoint(0x82, TransferType::Interrupt)]);
    let (hello, answers) = gip_says();
    let device = Device { answers, ..Device::new((VENDOR_MICROSOFT, 0x02dd), class, vec![first, (class, 1, Vec::new())]) };
    let plugged = Plugged::new(1, device);
    plugged.says(2, Said::Packet(hello));
    let mut gamepads = open("").unwrap();
    event(&mut gamepads, EventKind::Connected);
    for set in [[0x01, 11, 1, 0, 0, 0, 0, 0], [0x01, 11, 0, 0, 1, 0, 0, 0]] {
        assert!(plugged.state().asked_for.contains(&set), "{set:?} isn't in {:?}", plugged.state().asked_for);
    }
    plugged.says(2, Said::Packet([&[0x20, 0, 1, 14, 0x10][..], &[0; 13]].concat()));
    event(&mut gamepads, EventKind::Pressed(Button::South));
    drop(plugged);
    event(&mut gamepads, EventKind::Disconnected);
}

/// HORI's Xbox 360 controllers are asked something first.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn an_xbox_360_controller() {
    let _turn = turn();
    let interface = ((0xff, 93, 1), 1, vec![endpoint(0x81, TransferType::Interrupt), endpoint(0x01, TransferType::Interrupt)]);
    let plugged = Plugged::new(2, Device::new((VENDOR_HORI, 0xfff0), (0xff, 0xff, 0xff), vec![interface]));
    let mut gamepads = open("").unwrap();
    event(&mut gamepads, EventKind::Connected);
    assert!(plugged.state().asked_for.contains(&[0xc1, 1, 0, 1, 0, 0, 20, 0]));
    // (Those dropped have it for a while yet.)
    drop(std::mem::replace(&mut gamepads, open("").unwrap()));
    event(&mut gamepads, EventKind::Connected);
    let mut report = vec![0; 20];
    (report[1], report[3]) = (20, 0x10);
    plugged.says(1, Said::Packet(report));
    event(&mut gamepads, EventKind::Pressed(Button::South));
}

const PRO: UsbId = (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_PRO);

/// A Switch 2 controller, which takes commands on an interface beside its HID one.
fn switch_2(answers: Vec<(String, Vec<u8>)>) -> Device {
    let hid = ((HID, 0, 0), 1, vec![endpoint(0x81, TransferType::Interrupt)]);
    let bulk = ((0xff, 0, 0), 1, vec![endpoint(0x02, TransferType::Bulk), endpoint(0x82, TransferType::Bulk)]);
    Device { answers, descriptor: reports(5, 63), ..Device::new(PRO, (0, 0, 0), vec![hid, bulk]) }
}

/// The answers to commands may be longer than a packet, or not there.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn commands() {
    let _turn = turn();
    let said: Vec<u8> = (0..0x50).collect();
    let _plugged = Plugged::new(3, switch_2(vec![("0291".into(), said.clone())]));
    let mut commands = Commands::of(|device| (device.vendor_id(), device.product_id()) == PRO).unwrap();
    assert_eq!(commands.send(&[2, 0x91, 0, 1]).unwrap(), said);
    assert_eq!(commands.send(&[3, 0x91, 0, 1]).unwrap(), []);
    assert_eq!(commands.send(&[2, 0x91, 0, 1]).unwrap(), said);
}

/// A Switch 2 controller is set up by its commands, and read as the kernel's HID device.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn a_switch_2_controller() {
    let _turn = turn();
    let plugged = Plugged::new(4, switch_2(vec![(String::new(), vec![1])]));
    let mut gamepads = open("").unwrap();
    event(&mut gamepads, EventKind::Connected);
    assert!(plugged.state().heard.iter().any(|(endpoint, command)| *endpoint == 2 && command[..2] == [3, 0x91]), "{:?}", plugged.state().heard);
    // (Those dropped have it for a while yet.)
    drop(std::mem::replace(&mut gamepads, open("").unwrap()));
    event(&mut gamepads, EventKind::Connected);
    let mut report = vec![0; 64];
    (report[0], report[5]) = (5, 0x04);
    plugged.says(1, Said::Packet(report));
    event(&mut gamepads, EventKind::Pressed(Button::South));
}

/// Another maker's for the PlayStation 5, found when it is plugged in and asked for a feature report.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn a_hid_controller_over_usb() {
    let _turn = turn();
    let mut gamepads = open("").unwrap();
    for _ in 0..2 {
        let interface = ((HID, 0, 0), 1, vec![endpoint(0x84, TransferType::Interrupt), endpoint(0x03, TransferType::Interrupt)]);
        let mut says = vec![0; 48];
        (says[0], says[2], says[4]) = (3, 0x28, 0x40);
        let plugged = Plugged::new(5, Device { features: vec![says], ..Device::new((VENDOR_HORI, 0xfff1), (0, 0, 0), vec![interface]) });
        event(&mut gamepads, EventKind::Connected);
        let mut report = vec![0; 64];
        report[..9].copy_from_slice(&[1, 0x80, 0x80, 0x80, 0x80, 0, 0, 0, 0x28]);
        plugged.says(4, Said::Packet(report));
        event(&mut gamepads, EventKind::Pressed(Button::South));
        drop(plugged);
        event(&mut gamepads, EventKind::Disconnected);
    }
}

/// A controller of Bluetooth's, till it is dropped.
pub struct Paired(Arc<File>);

impl Paired {
    /// One whose feature reports are these, by their numbers, just as it hands them over.
    pub fn new(id: UsbId, name: &str, descriptor: &[u8], features: Vec<(u8, Vec<u8>)>) -> Paired {
        Self::on(5, id, name, descriptor, features)
    }

    /// The same on any bus.
    pub fn on(bus: u16, (vendor, product): UsbId, name: &str, descriptor: &[u8], features: Vec<(u8, Vec<u8>)>) -> Paired {
        let file = Arc::new(File::options().read(true).write(true).open("/dev/uhid").unwrap());
        let field = |text: &str, length: usize| text.bytes().chain(std::iter::repeat(0)).take(length).collect::<Vec<_>>();
        let words = [u32::from(vendor), product.into(), 0x100, 0].map(u32::to_ne_bytes).concat();
        let lengths = [descriptor.len() as u16, bus].map(u16::to_ne_bytes).concat();
        Self::tell(&file, 11, &[field(name, 128), field("", 64), field("aa:bb:cc:dd:ee:ff", 64), lengths, words, descriptor.to_vec()].concat());
        let kernel = file.clone();
        std::thread::spawn(move || {
            let mut said = [0; 4380];
            while (&*kernel).read(&mut said).is_ok() {
                let (kind, id, number) = (u32::from_ne_bytes(said[..4].try_into().unwrap()), &said[4..8], said[8]);
                match kind {
                    9 => {
                        let feature = features.iter().find(|(of, _)| *of == number).map(|(_, feature)| feature.as_slice());
                        let (error, feature) = feature.map_or((5_u16, &[][..]), |feature| (0, feature));
                        Self::tell(&kernel, 10, &[id, &error.to_ne_bytes(), &(feature.len() as u16).to_ne_bytes(), feature].concat());
                    }
                    13 => Self::tell(&kernel, 14, &[id, &[0, 0]].concat()),
                    _ => {}
                }
            }
        });
        Paired(file)
    }

    fn tell(mut kernel: &File, kind: u32, said: &[u8]) {
        // (It may be gone.)
        let _ = kernel.write_all(&[&kind.to_ne_bytes(), said].concat());
    }

    pub fn says(&self, report: &[u8]) {
        Self::tell(&self.0, 12, &[&(report.len() as u16).to_ne_bytes(), report].concat());
    }
}

impl Drop for Paired {
    fn drop(&mut self) {
        Self::tell(&self.0, 1, &[]);
    }
}

/// An Xbox One controller over Bluetooth, whose reports are read by their descriptor.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn a_controller_over_bluetooth() {
    let _turn = turn();
    let paired = Paired::new((VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_S_REV2_BLUETOOTH), "Xbox Wireless Controller", &described_xbox_one(), Vec::new());
    let mut gamepads = open("").unwrap();
    event(&mut gamepads, EventKind::Connected);
    let mut report = [0; 17];
    (report[0], report[14]) = (1, 0x10);
    [2, 4, 6, 8].into_iter().for_each(|middle| report[middle] = 0x80);
    paired.says(&report);
    event(&mut gamepads, EventKind::Pressed(Button::North));
    paired.says(&[2, 1]);
    event(&mut gamepads, EventKind::Pressed(Button::Guide));
    drop(paired);
    event(&mut gamepads, EventKind::Disconnected);
}

/// The kernel has a joystick for a HID device too. It is left alone while the device is read here, and read where that
/// can't be.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn a_controller_there_is_twice() {
    let _turn = turn();
    let nodes = |folder: &str, start: &str| -> Vec<_> {
        let names = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|node| node.path());
        names.filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(start))).collect()
    };
    let before = nodes("/dev", "hidraw");
    let paired = Paired::new((VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_S_REV2_BLUETOOTH), "Xbox Wireless Controller", &described_xbox_one(), Vec::new());
    let hid = soon("its HID node", || nodes("/dev", "hidraw").into_iter().find(|node| !before.contains(node)));
    soon("its joystick", || (!nodes("/dev/input", "js").is_empty()).then_some(()));
    // (Long enough for every device there is.)
    let found = || {
        let (mut gamepads, until, mut events) = (open("").unwrap(), Instant::now() + Duration::from_millis(400), Vec::new());
        while Instant::now() < until {
            events.extend(gamepads.poll());
            std::thread::sleep(Duration::from_millis(5));
        }
        (gamepads, events.into_iter().map(|event| event.kind).collect::<Vec<_>>())
    };
    let mut report = [0; 17];
    (report[0], report[14]) = (1, 0x01);
    [2, 4, 6, 8].into_iter().for_each(|middle| report[middle] = 0x80);

    let (gamepads, events) = found();
    assert_eq!((events, gamepads.roster.by_system()), (vec![EventKind::Connected], 1));
    drop(gamepads);
    std::fs::remove_file(hid).unwrap();
    let (mut gamepads, events) = found();
    assert_eq!((events, gamepads.roster.by_system()), (vec![EventKind::Connected], 1));
    paired.says(&report);
    event(&mut gamepads, EventKind::Pressed(Button::South));
    drop(paired);
    event(&mut gamepads, EventKind::Disconnected);
}

/// The kernel has its joystick a moment before its HID node. One that comes just as the reading starts is there once all
/// the same.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn a_controller_comes_as_reading_starts() {
    let _turn = turn();
    let twice: Vec<_> = (0..40)
        .filter_map(|round| {
            let paired = Paired::new((VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_S_REV2_BLUETOOTH), "Xbox Wireless Controller", &described_xbox_one(), Vec::new());
            std::thread::sleep(Duration::from_micros(round * 50));
            let mut gamepads = open("").unwrap();
            event(&mut gamepads, EventKind::Connected);
            std::thread::sleep(Duration::from_millis(60));
            let more: Vec<_> = gamepads.poll().into_iter().map(|event| event.kind).collect();
            drop(paired);
            event(&mut gamepads, EventKind::Disconnected);
            (!more.is_empty()).then_some((round, more))
        })
        .collect();
    assert!(twice.is_empty(), "{} of 40 came twice: {twice:?}", twice.len());
}

/// The first Steam Controller over Bluetooth. Its answers come with their number twice or without it, by BlueZ's version.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn a_steam_controller_over_bluetooth() {
    let _turn = turn();
    for number in [&[3, 3][..], &[]] {
        let mut answer = [number, &[0xc0, 0x83]].concat();
        answer.resize(number.len() + 19, 0);
        let paired = Paired::new((VENDOR_VALVE, 0x1106), "SteamController", &reports(3, 19), vec![(3, answer)]);
        let mut gamepads = open("").unwrap();
        event(&mut gamepads, EventKind::Connected);
        drop(paired);
        event(&mut gamepads, EventKind::Disconnected);
    }
}
