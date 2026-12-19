//! Controllers read over HID, each kind by a driver of its own.
//!
//! Every controller has a thread, which opens it, sets it up and reads its reports till it is gone. So a driver can
//! wait for its controller and nobody waits for the driver: [`super::Gamepads`] is sent what changed.

#[cfg(test)]
mod against_sdl;
mod playstation;

use super::devices::{self, PadType, System, UsbId};
use super::ids::*;
use super::steam::Steam;
use crate::platform::pads::Pad;
use std::io;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Every kind of controller with a driver, in the order they are asked.
const DRIVERS: [&Kind; 2] = [&playstation::DUALSHOCK_4, &playstation::DUALSENSE];

/// How long a controller just attached is left before it is opened: it may not answer yet.
const SETTLES: Duration = Duration::from_millis(10);

/// How long a controller may say nothing before its driver is asked about it.
const QUIET: Duration = Duration::from_millis(500);

/// A HID device, as its system lists it.
#[derive(Clone, Debug, Default)]
pub(super) struct Info {
    /// The system's key for it, which no other device has.
    pub key: u64,
    pub id: UsbId,
    pub version: u16,
    pub bluetooth: bool,
    /// The usage page and the usage of what it says it is; zeros if the system doesn't know.
    pub usage: (u16, u16),
    pub maker: String,
    pub product: String,
    pub serial: String,
}

impl Info {
    fn name(&self) -> String {
        let (maker, product) = (self.maker.trim(), self.product.trim());
        match devices::name(self.id) {
            Some(name) => name.into(),
            None if product.starts_with(maker) => product.into(),
            None => format!("{maker} {product}").trim().into(),
        }
    }

    /// Whether it says it is something to play with. (Valve's and Flydigi's pads say they are something else.)
    fn for_games(&self) -> bool {
        matches!(self.id.0, VENDOR_VALVE | VENDOR_FLYDIGI_V1 | VENDOR_FLYDIGI_V2)
            || (matches!(self.usage.0, 0 | USAGEPAGE_GENERIC_DESKTOP)
                && matches!(self.usage.1, 0 | USAGE_GENERIC_JOYSTICK | USAGE_GENERIC_GAMEPAD | USAGE_GENERIC_MULTIAXISCONTROLLER))
    }
}

/// A HID device opened. A report's first byte is its number, or 0 if the device doesn't number them.
pub(super) trait Device {
    /// Its next input report, or `None` if there is none in time. An error is the device's end.
    fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>>;

    /// Send it an output report.
    fn write(&mut self, report: &[u8]) -> io::Result<()>;

    /// Ask it for a feature report, of `length` bytes at most.
    fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>>;
}

/// A kind of controller.
struct Kind {
    /// Whether a device may be one, before it is opened.
    may_be: fn(&Info, PadType) -> bool,
    /// Set one up that is opened, or say it is none after all.
    open: fn(&Info, PadType, &mut dyn Device) -> Option<Opened>,
}

struct Opened {
    driver: Box<dyn Driver>,
    /// The controller's own number, which it has however it is attached.
    serial: String,
    /// Whether it is there, where the device may be a dongle with none on.
    here: bool,
}

trait Driver {
    /// What a report says. `None` if it isn't the controller's own.
    fn report(&mut self, report: &[u8]) -> Option<Change>;

    /// The controller has said nothing for a while.
    fn quiet(&mut self, _device: &mut dyn Device) -> Option<Change> {
        None
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Change {
    /// The controller is there, and this is what it holds.
    Holds(Pad),
    /// The controller has gone, and the device it was on hasn't.
    Away,
}

/// What a controller's thread sends of it.
pub(super) struct Sent {
    /// Its device's [`Info::key`].
    pub key: u64,
    pub news: News,
}

pub(super) enum News {
    Found { bluetooth: bool, serial: String, here: bool },
    Changed(Change),
    Gone,
}

/// What reads the controllers a system's module finds.
#[derive(Clone)]
pub(super) struct Reader {
    steam: Arc<Steam>,
    news: Sender<Sent>,
    /// Gone once nobody wants the news.
    wanted: Weak<()>,
}

impl Reader {
    /// One that reads till the last part, which wants its news, is dropped.
    pub fn new(steam: Arc<Steam>) -> (Reader, Receiver<Sent>, Arc<()>) {
        let (news, sent) = channel();
        let wanting = Arc::new(());
        (Reader { steam, news, wanted: Arc::downgrade(&wanting) }, sent, wanting)
    }

    pub fn wanted(&self) -> bool {
        self.wanted.strong_count() > 0
    }

    /// Read a device just found, if it may be a controller, on a thread of its own.
    pub fn attach<D: Device>(&self, info: Info, open: impl FnOnce() -> io::Result<D> + Send + 'static) {
        let name = info.name();
        log::debug!("gamepad: a HID device: {name}, {:04x}:{:04x}, usage {:02x}:{:02x}", info.id.0, info.id.1, info.usage.0, info.usage.1);
        if !info.for_games() || devices::ignored(System::HERE, &self.steam, info.id, info.version, &name) {
            return;
        }
        let pad_type = devices::pad_type(info.id, Some(&name), false);
        if !DRIVERS.iter().any(|kind| (kind.may_be)(&info, pad_type)) {
            return;
        }
        let reader = self.clone();
        let read = move || {
            std::thread::sleep(SETTLES);
            match open() {
                Ok(mut device) => {
                    if let Err(why) = reader.read(&info, pad_type, &mut device) {
                        log::debug!("gamepad: {name}: {why}");
                    }
                }
                Err(why) => log::warn!("gamepad: opening {name}: {why}"),
            }
            reader.send(info.key, News::Gone);
        };
        if let Err(why) = std::thread::Builder::new().name("anypad controller".into()).spawn(read) {
            log::warn!("gamepad: a thread for a controller: {why}");
        }
    }

    /// Read a controller till it is gone, which is an error, or nobody wants its news.
    fn read(&self, info: &Info, pad_type: PadType, device: &mut dyn Device) -> io::Result<()> {
        let mut kinds = DRIVERS.iter().filter(|kind| (kind.may_be)(info, pad_type));
        let Some(Opened { mut driver, serial, here }) = kinds.find_map(|kind| (kind.open)(info, pad_type, device)) else {
            return Ok(());
        };
        self.send(info.key, News::Found { bluetooth: info.bluetooth, serial: plain(&serial), here });
        let mut heard = Instant::now();
        while self.wanted() {
            let report = device.read(QUIET.saturating_sub(heard.elapsed()))?;
            let mut change = report.and_then(|report| driver.report(&report));
            if change.is_some() {
                heard = Instant::now();
            } else if heard.elapsed() >= QUIET {
                heard = Instant::now();
                change = driver.quiet(device);
            }
            if let Some(change) = change {
                self.send(info.key, News::Changed(change));
            }
        }
        Ok(())
    }

    fn send(&self, key: u64, news: News) {
        // (Nobody may want it any more, which the loops look at themselves.)
        let _ = self.news.send(Sent { key, news });
    }
}

/// A serial number without what each system and controller puts between its digits.
fn plain(serial: &str) -> String {
    serial.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

/// `N` of a report's bytes, if it has them.
fn bytes<const N: usize>(report: &[u8], at: usize) -> Option<[u8; N]> {
    report.get(at..at + N)?.try_into().ok()
}

/// Where a stick is that says so in a byte, whose middle is between 127 and 128.
fn stick(byte: u8) -> f32 {
    (f32::from(byte) * 257.0 - 32768.0) / 32767.0
}

/// CRC-32, as Bluetooth's reports end in.
fn crc32(data: impl IntoIterator<Item = u8>) -> u32 {
    !data.into_iter().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| if crc & 1 != 0 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, VecDeque};

    /// A device that says what it is told to, and is gone after that.
    #[derive(Default)]
    pub struct Scripted {
        pub reports: VecDeque<Vec<u8>>,
        pub features: HashMap<u8, Vec<u8>>,
        pub written: Vec<Vec<u8>>,
    }

    impl Device for Scripted {
        fn read(&mut self, _wait: Duration) -> io::Result<Option<Vec<u8>>> {
            self.reports.pop_front().map(Some).ok_or_else(|| io::ErrorKind::NotConnected.into())
        }

        fn write(&mut self, report: &[u8]) -> io::Result<()> {
            self.written.push(report.into());
            Ok(())
        }

        fn feature(&mut self, number: u8, _length: usize) -> io::Result<Vec<u8>> {
            self.features.get(&number).cloned().ok_or_else(|| io::ErrorKind::Unsupported.into())
        }
    }

    #[test]
    fn the_crc_is_the_usual_one() {
        assert_eq!(crc32(*b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn a_stick_goes_from_end_to_end() {
        assert_eq!((stick(0).max(-1.0), stick(255)), (-1.0, 1.0));
        assert!(stick(127) < 0.0 && stick(128) > 0.0 && stick(128) < 0.01);
    }

    #[test]
    fn only_what_is_for_games_is_read() {
        let usage = |id, usage| Info { id, usage, ..Info::default() }.for_games();
        assert!(usage((VENDOR_SONY, 1), (1, 5)) && usage((VENDOR_SONY, 1), (0, 0)));
        assert!(!usage((VENDOR_SONY, 1), (1, 6)) && !usage((VENDOR_SONY, 1), (0xff00, 5)));
        assert!(usage((VENDOR_VALVE, 1), (0xff00, 1)));
    }

    /// A device's thread says it was found, what it held, and that it is gone.
    #[test]
    fn a_controller_is_read_till_it_is_gone() {
        let (reader, sent, _wanting) = Reader::new(Arc::default());
        let info = Info { key: 5, id: (VENDOR_SONY, 0x09cc), serial: "AA-bb:01".into(), ..Info::default() };
        let mut report = vec![0; 64];
        report[0] = 1;
        reader.attach(info, move || Ok(Scripted { reports: [report].into(), ..Scripted::default() }));
        drop(reader);
        let news: Vec<Sent> = sent.iter().collect();
        assert!(news.iter().all(|sent| sent.key == 5));
        assert!(matches!(&news[0].news, News::Found { bluetooth: false, serial, here: true } if serial == "aabb01"));
        assert!(matches!(news[1].news, News::Changed(Change::Holds(_))));
        assert!(matches!(news[2].news, News::Gone) && news.len() == 3);
    }
}
