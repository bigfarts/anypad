//! A controller's driver is one function that does all there is to do with it, from first to last: ask it what it is,
//! set it up, and read its reports till it is gone. Every controller has a thread for that ([`Reader`]), so a driver
//! waits for its controller, and neither the game nor another controller does.

use super::{DRIVERS, Half, Info, SETTLES};
use crate::platform::desktop::devices::{self, PadType, System};
use crate::platform::desktop::steam::Steam;
use crate::platform::pads::Pad;
use std::io;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// A HID device opened, on the thread that reads it.
pub(in crate::platform::desktop) trait Device {
    /// Wait for an input report, for so long at most. It starts with its number only if the device numbers them. An
    /// error is for good: the device is gone.
    fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>>;

    /// Send an output report, whose first byte is its number, or 0 if the device doesn't number them.
    fn write(&mut self, report: &[u8]) -> io::Result<()>;

    /// Ask for a feature report, of `length` bytes at most with its number.
    fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>>;

    /// Send a feature report, whose first byte is its number.
    fn set_feature(&mut self, report: &[u8]) -> io::Result<()>;

    /// The time, which the tests' device has its own.
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// What [`super::super::Gamepads`] is told of a controller.
#[derive(Debug)]
pub(in crate::platform::desktop) struct Sent {
    /// Its device's [`Info::key`].
    pub key: u64,
    pub news: News,
}

#[derive(Debug, PartialEq)]
pub(in crate::platform::desktop) enum News {
    /// There is a driver for the device. Its controller may not be there yet, if it is a dongle.
    Found { bluetooth: bool, serial: String, half: Option<Half> },
    /// The controller is there, and this is what it holds.
    Holds(Pad),
    /// The controller has gone, and the device it was on hasn't.
    Away,
    /// The device has gone.
    Gone,
}

/// The device has gone, or nobody wants to hear of it any more: the driver is through.
#[derive(Debug)]
pub(super) struct Gone;

/// A controller, as its driver has it.
pub(super) struct Controller {
    pub info: Info,
    pub pad_type: PadType,
    device: Box<dyn Device>,
    sent: Sender<Sent>,
    wanted: Weak<()>,
    found: bool,
}

/// How often a thread that waits looks whether it is still wanted.
const LOOKS: Duration = Duration::from_millis(500);

impl Controller {
    /// Wait for a report that says something wanted, for so long at most. The others are left.
    pub fn hear<T>(&mut self, wait: Duration, mut said: impl FnMut(&[u8]) -> Option<T>) -> Result<Option<T>, Gone> {
        let until = self.device.now().checked_add(wait);
        while self.wanted.strong_count() > 0 {
            let left = until.map_or(LOOKS, |until| until.saturating_duration_since(self.device.now()));
            match self.device.read(left.min(LOOKS)).map_err(|_| Gone)? {
                Some(report) => {
                    if let Some(said) = said(&report) {
                        return Ok(Some(said));
                    }
                }
                None if until.is_some_and(|until| self.device.now() >= until) => return Ok(None),
                None => {}
            }
        }
        Err(Gone)
    }

    /// Wait for a report, for so long at most.
    pub fn read(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Gone> {
        self.hear(wait, |report| Some(report.to_vec()))
    }

    /// Wait for so long, whatever it says.
    pub fn sleep(&mut self, wait: Duration) -> Result<(), Gone> {
        self.hear(wait, |_| None::<()>).map(drop)
    }

    pub fn now(&self) -> Instant {
        self.device.now()
    }

    /// Send an output report, whose first byte is its number, or 0 if the device doesn't number them.
    pub fn write(&mut self, report: &[u8]) -> io::Result<()> {
        self.device.write(report)
    }

    /// Ask for a feature report, of `length` bytes at most with its number.
    pub fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>> {
        self.device.feature(number, length)
    }

    /// Send a feature report, whose first byte is its number.
    pub fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        self.device.set_feature(report)
    }

    /// This driver is the one for the controller. `serial` is the number it says is its own however it is attached, if
    /// it was asked. A driver that returns without this leaves the controller to the next.
    pub fn found(&mut self, serial: Option<String>) {
        self.found_half(serial, None);
    }

    pub fn found_half(&mut self, serial: Option<String>, half: Option<Half>) {
        self.found = true;
        self.tell(News::Found { bluetooth: self.info.bluetooth, serial: plain(serial.as_ref().unwrap_or(&self.info.serial)), half });
    }

    pub fn holds(&mut self, pad: Pad) {
        self.tell(News::Holds(pad));
    }

    pub fn away(&mut self) {
        self.tell(News::Away);
    }

    fn tell(&self, news: News) {
        // (If nobody wants it any more, this is about to end.)
        let _ = self.sent.send(Sent { key: self.info.key, news });
    }

    /// Have the first driver that is the one for it read it, till it is gone.
    fn run(mut self) {
        for kind in DRIVERS {
            if (kind.may_be)(&self.info, self.pad_type) && ((kind.run)(&mut self).is_err() || self.found) {
                return;
            }
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.tell(News::Gone);
    }
}

/// A serial number without what each system and controller puts between its digits.
fn plain(serial: &str) -> String {
    serial.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

/// What a system's own module hands every HID device it finds.
pub(in crate::platform::desktop) struct Reader {
    steam: Steam,
    sent: Sender<Sent>,
    wanted: Weak<()>,
}

impl Reader {
    /// One, what its threads send, and what they go on for as long as it is kept.
    pub fn new(steam: Steam) -> (Reader, Receiver<Sent>, Arc<()>) {
        let (sent, receiver) = channel();
        let wanting = Arc::new(());
        (Reader { steam, sent, wanted: Arc::downgrade(&wanting) }, receiver, wanting)
    }

    pub fn wanted(&self) -> bool {
        self.wanted.strong_count() > 0
    }

    /// Read a device just found, if it may be a controller. `open` runs on the thread that reads it.
    pub fn attach<D: Device + 'static>(&self, info: Info, open: impl FnOnce() -> io::Result<D> + Send + 'static) {
        let name = info.name();
        log::debug!("gamepad: a HID device: {name}, {:04x}:{:04x}, usage {:02x}:{:02x}", info.id.0, info.id.1, info.usage.0, info.usage.1);
        if !info.for_games() || devices::ignored(System::HERE, &self.steam, info.id, info.version, &name) {
            return;
        }
        let pad_type = devices::pad_type(info.id, Some(&name), false);
        if !DRIVERS.iter().any(|kind| (kind.may_be)(&info, pad_type)) {
            return;
        }
        let (sent, wanted) = (self.sent.clone(), self.wanted.clone());
        let thread = std::thread::Builder::new().name("anypad controller".into()).spawn(move || {
            std::thread::sleep(SETTLES);
            match open() {
                Ok(device) => Controller { info, pad_type, device: Box::new(device), sent, wanted, found: false }.run(),
                Err(why) => log::warn!("gamepad: opening {name}: {why}"),
            }
        });
        if let Err(why) = thread {
            log::error!("gamepad: a thread for a controller: {why}");
        }
    }
}

/// A controller that isn't there, for the tests. Its driver runs on a thread as any other does, and time passes when
/// they say so: one of the two always waits for the other.
#[cfg(test)]
pub(super) mod bench {
    use super::*;
    use std::collections::{HashMap, VecDeque};

    /// What the controller says when it is asked.
    #[derive(Default)]
    pub struct Script {
        pub features: HashMap<u8, Vec<u8>>,
        /// What it answers an output report with that starts with this, in hexadecimal. Dots are any digits.
        pub answers: Vec<(String, Vec<u8>)>,
    }

    pub fn hex(report: &[u8]) -> String {
        report.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    enum Step {
        Says(Vec<u8>),
        Waits(Duration),
        Goes,
    }

    struct Scripted {
        script: Script,
        reports: VecDeque<Vec<u8>>,
        written: Sender<Vec<u8>>,
        now: Instant,
        /// Till when the test has let time pass.
        till: Instant,
        steps: Receiver<Step>,
        /// Told when there is nothing more to do till then.
        done: Sender<()>,
    }

    impl Device for Scripted {
        fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            let until = self.now + wait;
            loop {
                if let Some(report) = self.reports.pop_front() {
                    return Ok(Some(report));
                }
                if until <= self.till {
                    self.now = until;
                    return Ok(None);
                }
                self.now = self.till;
                let _ = self.done.send(());
                match self.steps.recv() {
                    Ok(Step::Says(report)) => self.reports.push_back(report),
                    Ok(Step::Waits(time)) => self.till += time,
                    Ok(Step::Goes) | Err(_) => return Err(io::ErrorKind::NotConnected.into()),
                }
            }
        }

        fn write(&mut self, report: &[u8]) -> io::Result<()> {
            let said = hex(report);
            let matches = |pattern: &str| pattern.bytes().zip(said.bytes()).all(|(wanted, digit)| wanted == b'.' || wanted == digit);
            match self.script.answers.iter().find(|(pattern, _)| matches(pattern)) {
                Some((_, answer)) => self.reports.push_back(answer.clone()),
                None => drop(self.written.send(report.into())),
            }
            Ok(())
        }

        fn feature(&mut self, number: u8, _length: usize) -> io::Result<Vec<u8>> {
            self.script.features.get(&number).cloned().ok_or_else(|| io::ErrorKind::Unsupported.into())
        }

        fn set_feature(&mut self, _report: &[u8]) -> io::Result<()> {
            Ok(())
        }

        fn now(&self) -> Instant {
            self.now
        }
    }

    pub struct Bench {
        steps: Sender<Step>,
        done: Receiver<()>,
        sent: Receiver<Sent>,
        writes: Receiver<Vec<u8>>,
        _wanting: Arc<()>,
        runs: bool,
        /// What has been written to it and not answered.
        pub written: Vec<Vec<u8>>,
        pub found: Option<(String, Option<Half>)>,
        pub pad: Option<Pad>,
    }

    impl Bench {
        /// Attach a controller that has sent these reports by the time it is opened, and wait till it is found, or
        /// till it is left.
        pub fn new(info: Info, script: Script, first: &[Vec<u8>]) -> Bench {
            let ((steps, to_do), (doing, done), (written, writes)) = (channel(), channel(), channel());
            let (reader, sent, wanting) = Reader::new(Steam::default());
            let (now, reports, wanted) = (Instant::now(), first.to_vec().into(), reader.wanted.clone());
            let pad_type = devices::pad_type(info.id, Some(&info.name()), false);
            std::thread::spawn(move || {
                let device = Scripted { script, reports, written, now, till: now, steps: to_do, done: doing };
                Controller { info, pad_type, device: Box::new(device), sent: reader.sent, wanted, found: false }.run();
            });
            let mut bench = Bench { steps, done, sent, writes, _wanting: wanting, runs: true, written: Vec::new(), found: None, pad: None };
            bench.catch_up();
            while bench.runs && bench.found.is_none() {
                bench.wait(Duration::from_millis(1));
            }
            bench
        }

        fn step(&mut self, step: Step) {
            let _ = self.steps.send(step);
            self.catch_up();
        }

        /// Let the driver do all there is to do.
        fn catch_up(&mut self) {
            self.runs = self.done.recv().is_ok();
            self.written.extend(self.writes.try_iter());
            for sent in self.sent.try_iter() {
                match sent.news {
                    News::Found { serial, half, .. } => self.found = Some((serial, half)),
                    News::Holds(pad) => self.pad = Some(pad),
                    News::Away | News::Gone => self.pad = None,
                }
            }
        }

        pub fn wait(&mut self, time: Duration) {
            self.step(Step::Waits(time));
        }

        /// The controller sends a report, and this is what it holds then.
        pub fn says(&mut self, report: &[u8]) -> Option<Pad> {
            self.step(Step::Says(report.into()));
            self.pad
        }

        pub fn goes(&mut self) {
            self.step(Step::Goes);
        }

        pub fn runs(&self) -> bool {
            self.runs
        }
    }
}

#[cfg(test)]
mod tests {
    use super::bench::{Bench, Script};
    use super::*;
    use crate::Button;
    use crate::platform::desktop::ids::*;

    #[test]
    fn a_controller_is_read_till_it_is_gone() {
        let info = Info { id: (VENDOR_SONY, 0x09cc), serial: "AA-bb:01".into(), ..Info::default() };
        let mut bench = Bench::new(info, Script::default(), &[]);
        assert_eq!(bench.found, Some(("aabb01".into(), None)));
        let mut report = vec![0; 64];
        (report[0], report[5]) = (1, 0x28);
        assert!(bench.says(&report).is_some_and(|pad| pad.held(Button::South)));
        bench.goes();
        assert!(bench.pad.is_none() && !bench.runs());
    }

    /// A thread ends soon after nobody wants it, though its controller stays and says nothing.
    #[test]
    fn a_thread_ends_when_it_is_not_wanted() {
        struct Silent;
        impl Device for Silent {
            fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
                std::thread::sleep(wait);
                Ok(None)
            }
            fn write(&mut self, _: &[u8]) -> io::Result<()> {
                Ok(())
            }
            fn feature(&mut self, _: u8, _: usize) -> io::Result<Vec<u8>> {
                Err(io::ErrorKind::Unsupported.into())
            }
            fn set_feature(&mut self, _: &[u8]) -> io::Result<()> {
                Ok(())
            }
        }
        let (reader, sent, wanting) = Reader::new(Steam::default());
        reader.attach(Info { id: (VENDOR_GOOGLE, PRODUCT_GOOGLE_STADIA_CONTROLLER), ..Info::default() }, || Ok(Silent));
        assert!(matches!(sent.recv().unwrap().news, News::Found { .. }));
        drop((reader, wanting));
        assert!(sent.iter().last().is_some_and(|last| last.news == News::Gone), "its end of the channel is closed");
    }
}
