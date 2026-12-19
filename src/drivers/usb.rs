//! Raw USB, through `nusb`, for what a system has no HID device for: Xbox controllers on macOS, where it has no driver of
//! its own for them, and Nintendo's GameCube adapter on the others. The Switch 2's controllers have a HID device and,
//! beside it, an interface that takes [`Commands`].

use crate::devices::UsbId;
use super::hid::{Device, Listed, pad_type_by_interface};
use crate::devices::ids::*;
use super::reader::{Bell, Reader};
use futures_core::Stream;
use nusb::descriptors::TransferType;
use nusb::hotplug::HotplugEvent;
use nusb::transfer::{Buffer, Bulk, BulkOrInterrupt, ControlIn, ControlOut, ControlType, Direction, In, Interrupt, Out, Recipient, TransferError};
use nusb::{DeviceInfo, Endpoint, Interface, MaybeFuture};
use std::collections::HashSet;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::Thread;
use std::time::{Duration, Instant};

/// How often the thread that finds devices looks whether it is wanted.
const LOOKS: Duration = Duration::from_secs(1);

/// How long a device may take for what it is sent.
const SENT: Duration = Duration::from_secs(1);

/// How long an interface may be busy: whoever had it before may still be about to let go of it.
const BUSY: Duration = Duration::from_secs(1);

/// The class of HID interfaces.
const HID: u8 = 3;

/// Hand `reader` what is read this way of every device, the ones attached and then each that comes. The system's own
/// driver comes first: `settle` waits for it, if there may be one.
pub fn watch(reader: Arc<Reader>, settle: fn(&DeviceInfo)) -> io::Result<()> {
    // (From before the list is made, so none is missed. One that comes in between is there twice.)
    let mut watch = nusb::watch_devices()?;
    std::thread::Builder::new().name("anypad USB devices".into()).spawn(move || {
        let mut here = HashSet::new();
        let mut found = |device: &DeviceInfo| {
            if here.insert(device.id())
                && is_read_here(device)
                && let Err(why) = {
                    settle(device);
                    attach(&reader, device)
                }
            {
                log::warn!("gamepad: a USB device, {:04x}:{:04x}: {why}", device.vendor_id(), device.product_id());
            }
        };
        match nusb::list_devices().wait() {
            Ok(devices) => devices.for_each(|device| found(&device)),
            Err(why) => log::error!("gamepad: listing USB devices: {why}"),
        }
        let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
        while reader.wanted() {
            match Pin::new(&mut watch).poll_next(&mut Context::from_waker(&waker)) {
                Poll::Ready(Some(HotplugEvent::Connected(device))) => found(&device),
                // (A device that comes again has another id.)
                Poll::Ready(Some(HotplugEvent::Disconnected(_))) => {}
                Poll::Ready(None) => return,
                Poll::Pending => std::thread::park_timeout(LOOKS),
            }
        }
    })?;
    Ok(())
}

/// Wakes the thread that waits for a device.
struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Whether a device is one to open, by what is known of it before.
fn is_read_here(device: &DeviceInfo) -> bool {
    let id = (device.vendor_id(), device.product_id());
    if cfg!(not(target_os = "macos")) && id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER) {
        return true;
    }
    // (The tests' devices are all read, though they are Linux's.)
    if cfg!(any(target_os = "macos", test)) {
        // (One of a class of its own has no interfaces there till something opens it.)
        let may_speak = |class| pad_type_by_interface(id.0, Some(0), class).is_some();
        device.interfaces().any(|about| may_speak((about.class(), about.subclass(), about.protocol())))
            || (device.class() == 0xff && [(0xff, 93, 1), (0xff, 71, 208)].into_iter().any(may_speak))
    } else {
        false
    }
}

/// Hand `reader` each interface of a device.
fn attach(reader: &Reader, found: &DeviceInfo) -> Result<(), nusb::Error> {
    let device = found.open().wait()?;
    let Some(configuration) = device.active_configuration().ok().or_else(|| device.configurations().next()) else { return Ok(()) };
    if device.active_configuration().is_err() {
        device.set_configuration(configuration.configuration_value()).wait()?;
    }
    let text = |text: Option<&str>| text.unwrap_or_default().to_string();
    for interface in configuration.interfaces() {
        let (number, about) = (interface.interface_number(), interface.first_alt_setting());
        let info = Listed {
            id: (found.vendor_id(), found.product_id()),
            version: found.device_version(),
            interface: Some(number),
            class: (about.class(), about.subclass(), about.protocol()),
            maker: text(found.manufacturer_string()),
            product: text(found.product_string()),
            serial: text(found.serial_number()),
            ..Listed::default()
        };
        let (device, id) = (device.clone(), info.id);
        reader.attach(info, move || Opened::new(device, number, id), None);
    }
    Ok(())
}

/// An interface claimed, on the thread that reads it.
struct Opened {
    input: Endpoint<Interrupt, In>,
    output: Option<Endpoint<Interrupt, Out>>,
    /// Wakes the thread that reads it.
    wake: Arc<Unpark>,
    /// Whether it is a HID interface, whose reports have a number only if it numbers them.
    hid: bool,
    /// (The last to go: the driver can have it back when the others have let go.)
    _taken: Taken,
}

/// Claim an interface, which whoever had it before may still be about to let go of.
fn claimed(claim: impl Fn() -> Result<Interface, nusb::Error>) -> Result<Interface, nusb::Error> {
    let until = Instant::now() + BUSY;
    loop {
        match claim() {
            Err(why) if why.kind() == nusb::ErrorKind::Busy && Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            claimed => return claimed,
        }
    }
}

/// An interface taken from the system's own driver.
struct Taken {
    device: nusb::Device,
    number: u8,
}

impl Drop for Taken {
    fn drop(&mut self) {
        // (Where it had none, or has no such thing, nothing happens.)
        let _ = self.device.attach_kernel_driver(self.number);
    }
}

/// Set an Xbox One controller's interfaces as SDL does: the first to the faster of its settings, which Microsoft's newer
/// ones have, and the others, which are for its sound, to their first.
fn choose_settings(device: &nusb::Device, first: &Interface, id: UsbId) {
    if id.0 == VENDOR_MICROSOFT && first.descriptors().any(|about| about.alternate_setting() == 1) {
        let _ = first.set_alt_setting(1).wait();
    }
    let Ok(configuration) = device.active_configuration() else { return };
    for other in configuration.interfaces().filter(|other| other.interface_number() != first.interface_number()) {
        let about = other.first_alt_setting();
        if (about.class(), about.subclass(), about.protocol()) == (0xff, 71, 208)
            && let Ok(other) = device.claim_interface(other.interface_number()).wait()
        {
            let _ = other.set_alt_setting(0).wait();
        }
    }
}

impl Opened {
    fn new(device: nusb::Device, number: u8, id: UsbId) -> io::Result<Opened> {
        let interface = claimed(|| device.detach_and_claim_interface(number).wait())?;
        let taken = Taken { device, number };
        let (class, subclass) = interface.descriptor().map_or((0, 0), |about| (about.class(), about.subclass()));
        let hid = class == HID;
        if hid {
            // As the system's driver does, which some adapters wait for: have it send whole reports.
            let whole = ControlOut { control_type: ControlType::Class, recipient: Recipient::Interface, request: 11, value: 1, index: number.into(), data: &[] };
            let _ = interface.control_out(whole, SENT).wait();
        } else if subclass == 93 && matches!(id, (VENDOR_HORI, _) | (0x05ac, 0x055b) | (VENDOR_POWERA_ALT, 0x4010 | 0x4025)) {
            // These Xbox 360 ones say nothing till they are asked this.
            let ask = ControlIn { control_type: ControlType::Vendor, recipient: Recipient::Interface, request: 1, value: 0x100, index: 0, length: 20 };
            let _ = interface.control_in(ask, Duration::from_millis(100)).wait();
        } else if subclass == 71 {
            choose_settings(&taken.device, &interface, id);
        }
        let input = endpoint(&interface)?;
        let mut opened = Opened { input, output: endpoint(&interface).ok(), wake: Arc::new(Unpark(std::thread::current())), hid, _taken: taken };
        opened.listen();
        Ok(opened)
    }

    /// Wait for two reports: the second may come while the first is read.
    fn listen(&mut self) {
        while self.input.pending() < 2 {
            let place = self.input.allocate(self.input.max_packet_size());
            self.input.submit(place);
        }
    }

    /// Listen anew after an error that isn't for good.
    fn listen_again(&mut self) -> io::Result<()> {
        self.input.cancel_all();
        while self.input.pending() > 0 {
            self.input.wait_next_complete(SENT).ok_or(io::ErrorKind::TimedOut)?;
        }
        self.input.clear_halt().wait()?;
        self.listen();
        Ok(())
    }
}

impl Device for Opened {
    fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
        let waker = Waker::from(self.wake.clone());
        let mut look = || self.input.poll_next_complete(&mut Context::from_waker(&waker));
        let mut done = look();
        if done.is_pending() {
            // (Either there is something then, or the bell has rung, or it has been long enough.)
            std::thread::park_timeout(wait);
            done = look();
        }
        let Poll::Ready(done) = done else { return Ok(None) };
        match done.status {
            Ok(()) => {
                let report = done.buffer.to_vec();
                self.input.submit(done.buffer);
                Ok(Some(report))
            }
            Err(why @ (TransferError::Disconnected | TransferError::Cancelled)) => Err(why.into()),
            Err(_) => self.listen_again().map(|()| None),
        }
    }

    fn bell(&self) -> Bell {
        let wake = self.wake.clone();
        Arc::new(move || wake.0.unpark())
    }

    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        let output = self.output.as_mut().ok_or(io::ErrorKind::Unsupported)?;
        // (A 0 is there for a HID device that doesn't number its reports, and isn't sent.)
        let sent = if self.hid { report.strip_prefix(&[0]).unwrap_or(report) } else { report };
        send(output, sent)
    }

    fn feature(&mut self, _number: u8, _length: usize) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn set_feature(&mut self, _report: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn command(&mut self, _command: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// The interface some controllers have beside their HID one, which takes commands and answers them.
pub struct Commands {
    commands: Endpoint<Bulk, Out>,
    answers: Endpoint<Bulk, In>,
}

impl Commands {
    /// The one of the device that `is_it`.
    pub fn of(is_it: impl Fn(&DeviceInfo) -> bool) -> io::Result<Commands> {
        let device = nusb::list_devices().wait()?.find(|device| is_it(device)).ok_or(io::ErrorKind::NotFound)?;
        let device = device.open().wait()?;
        let interface = claimed(|| device.claim_interface(1).wait())?;
        Ok(Commands { commands: endpoint(&interface)?, answers: endpoint(&interface)? })
    }

    /// Send a command and wait for its answer, which is empty if there is none.
    pub fn send(&mut self, command: &[u8]) -> io::Result<Vec<u8>> {
        send(&mut self.commands, command)?;
        let (mut answer, packet) = (Vec::new(), self.answers.max_packet_size());
        loop {
            let said = self.answers.transfer_blocking(Buffer::new(packet), Duration::from_millis(100));
            answer.extend_from_slice(&said.buffer);
            // (It ends with a packet that isn't full, or with the last.)
            if said.status.is_err() || said.buffer.len() < packet {
                return Ok(answer);
            }
        }
    }
}

/// An interface's first endpoint of a kind and a direction.
fn endpoint<Kind: BulkOrInterrupt, Way: nusb::transfer::EndpointDirection>(interface: &Interface) -> io::Result<Endpoint<Kind, Way>> {
    let is_it = |kind: TransferType, way: Direction| kind == Kind::TYPE && way == Way::DIR;
    let about = interface.descriptor().ok_or(io::ErrorKind::NotFound)?;
    let place = about.endpoints().find(|one| is_it(one.transfer_type(), one.direction())).ok_or(io::ErrorKind::NotFound)?;
    Ok(interface.endpoint(place.address())?)
}

fn send<Kind: BulkOrInterrupt>(to: &mut Endpoint<Kind, Out>, what: &[u8]) -> io::Result<()> {
    Ok(to.transfer_blocking(what.to_vec().into(), SENT).status?)
}
