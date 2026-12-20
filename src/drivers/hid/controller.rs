//! A controller's driver is one function that does all there is to do with it, from first to last: ask it what it is,
//! set it up, and read its reports till it is gone. Every controller has a thread for that ([`Reader`]), so a driver
//! waits for its controller, and neither the game nor another controller does.

use super::{DRIVERS, Half, Listed, SETTLES};
use crate::devices::PadType;
use crate::drivers::reader::{Asked, Bell, Changed, Line, News, Reader};
use crate::drivers::steam::{Front, slot_by_name};
use crate::gamepad::{Ask, Info, Sensed, Sensor};
use crate::pads::Pad;
use std::io;
use std::time::{Duration, Instant};

/// A HID device opened, on the thread that reads it.
pub trait Device {
    /// Wait for an input report, for so long at most, or till the [`Self::bell`] rings. It starts with its number only if
    /// the device numbers them. An error is for good: the device is gone.
    fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>>;

    /// What ends a wait for a report, the next one if there is none now.
    fn bell(&self) -> Bell;

    /// Send an output report, whose first byte is its number, or 0 if the device doesn't number them.
    fn write(&mut self, report: &[u8]) -> io::Result<()>;

    /// Ask for a feature report, of `length` bytes at most with its number.
    fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>>;

    /// Send a feature report, whose first byte is its number.
    fn set_feature(&mut self, report: &[u8]) -> io::Result<()>;

    /// Send a command to the USB interface some have for that beside their HID one, and wait for the answer. There may
    /// be none, which is empty.
    fn command(&mut self, command: &[u8]) -> io::Result<Vec<u8>>;

    /// The time, which the tests' device has its own.
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// The device has gone, or nobody wants to hear of it any more: the driver is through.
#[derive(Debug)]
pub(super) struct Gone;

/// A controller, as its driver has it.
pub(super) struct Controller<'a> {
    pub listed: Listed,
    pub pad_type: PadType,
    device: &'a mut dyn Device,
    line: &'a Line,
    found: bool,
    asked: Asked,
    /// Till when it may say nothing, while [`Self::attend`] waits for it.
    until: Option<Instant>,
    /// When [`Self::attend`] says that it is time.
    pub wakes: Option<Instant>,
    /// Whether somebody wants to know what its sensors feel.
    senses: bool,
    /// What is behind it if it is one of Steam's own, which has just this one, and what it is itself.
    front: Front,
    itself: Option<Info>,
}

/// What a controller said: what it holds now, and what its sensors felt since the last.
#[derive(Debug, Default)]
pub(super) struct Said {
    pub pad: Pad,
    pub felt: Vec<Sensed>,
}

impl Said {
    /// How it turned and how it sped up, at a time by its own clock.
    pub fn feels(&mut self, at: Duration, turned: [f32; 3], sped_up: [f32; 3]) {
        self.turns(at, turned);
        self.speeds_up(at, sped_up);
    }

    pub fn turns(&mut self, at: Duration, felt: [f32; 3]) {
        self.felt.push(Sensed { sensor: Sensor::Gyroscope, felt, at });
    }

    pub fn speeds_up(&mut self, at: Duration, felt: [f32; 3]) {
        self.felt.push(Sensed { sensor: Sensor::Accelerometer, felt, at });
    }
}

/// What a driver has to do next.
pub(super) enum Heard<T> {
    /// The controller said something.
    Said(T),
    /// Have one of its controllers do something.
    Asked(u8, Ask),
    /// It is the time that was [`Controller::wakes`].
    Time,
    /// It said nothing for as long as it may.
    Nothing,
}

/// The system's own way to read a device that is none of the drivers' here, if it has one.
pub type Otherwise<D> = Box<dyn FnOnce(D, &Line) + Send>;

/// As long as any system's wait can be. (A thread that has nothing to do doesn't wake up for that.)
pub const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);

/// How long one may say nothing that says only what is new.
pub(super) const EVER: Duration = Duration::MAX;

impl<'a> Controller<'a> {
    fn new(listed: Listed, pad_type: PadType, device: &'a mut dyn Device, line: &'a Line, front: Front) -> Controller<'a> {
        let now = device.now();
        let mut controller = Controller { listed, pad_type, device, line, found: false, asked: Asked::default(), until: None, wakes: None, senses: false, front, itself: None };
        controller.looks_behind(now);
        controller
    }

    /// Look what is behind it if it is one of Steam's own, which are HID devices on macOS. Whether that is new.
    fn looks_behind(&mut self, now: Instant) -> bool {
        let Listed { id, version, product, .. } = &self.listed;
        self.front.look(now, || slot_by_name(*id, product).filter(|_| cfg!(target_os = "macos") && *version == 0))
    }

    /// Wait for a report that says something wanted, for so long at most. The others are left.
    pub fn hear<T>(&mut self, wait: Duration, mut said: impl FnMut(&[u8]) -> Option<T>) -> Result<Option<T>, Gone> {
        let until = self.device.now().checked_add(wait);
        while self.line.wanted() {
            let left = until.map_or(LONGEST, |until| until.saturating_duration_since(self.device.now()));
            match self.device.read(left.min(LONGEST)).map_err(|_| Gone)? {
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

    /// Wait for what there is to do next: `said` is given each report and the time. The controller may say nothing for
    /// `quiet`, whatever is asked of it meanwhile.
    pub fn attend<T>(&mut self, quiet: Duration, mut said: impl FnMut(&[u8], Instant) -> Option<T>) -> Result<Heard<T>, Gone> {
        loop {
            let (now, wanted) = (self.device.now(), self.line.wanted());
            if let Some((which, ask)) = self.asked.next(self.line, now) {
                if let Ask::Sensors(senses) = ask
                    && std::mem::replace(&mut self.senses, senses) == senses
                {
                    continue;
                }
                return Ok(Heard::Asked(which, ask));
            }
            if !wanted {
                return Err(Gone);
            }
            if self.wakes.is_some_and(|at| now >= at) {
                self.wakes = None;
                return Ok(Heard::Time);
            }
            if self.looks_behind(now)
                && let Some(itself) = &self.itself
            {
                self.line.tell(0, News::Is(self.front.info(itself, None).into()));
            }
            let until = *self.until.get_or_insert_with(|| now.checked_add(quiet).unwrap_or(now + LONGEST));
            if now >= until {
                self.until = None;
                return Ok(Heard::Nothing);
            }
            let next = [self.asked.due(), self.wakes, self.front.due()].into_iter().flatten().fold(until, Instant::min);
            if let Some(report) = self.device.read(next.saturating_duration_since(now)).map_err(|_| Gone)?
                && let Some(said) = said(&report, self.device.now())
            {
                self.until = None;
                return Ok(Heard::Said(said));
            }
        }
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

    /// The same, where nothing is to be done if it can't be sent. (If it has gone, the next read says so.)
    pub fn send(&mut self, report: &[u8]) {
        let _ = self.write(report);
    }

    /// Ask for a feature report, of `length` bytes at most with its number.
    pub fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>> {
        self.device.feature(number, length)
    }

    /// Send a feature report, whose first byte is its number.
    pub fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        self.device.set_feature(report)
    }

    /// Send a command to the USB interface some have for that beside their HID one, and wait for the answer. There may
    /// be none, which is empty.
    pub fn command(&mut self, command: &[u8]) -> io::Result<Vec<u8>> {
        self.device.command(command)
    }

    /// What is known of it before it is asked anything: as a driver's, it has at least the usual buttons and axes.
    pub fn info(&self) -> Info {
        self.listed.info(self.pad_type)
    }

    /// This driver is the one for the controller. A driver that returns without this leaves the controller to the next.
    /// The serial number is the same however it is attached.
    pub fn found(&mut self, info: Info) {
        self.found_half(info, None);
    }

    pub fn found_half(&mut self, info: Info, half: Option<Half>) {
        self.found_in(0, info, half);
    }

    /// One of several on the same device.
    pub fn found_in(&mut self, which: u8, info: Info, half: Option<Half>) {
        self.found = true;
        let info = self.told(info);
        let serial = plain(info.serial.as_deref().unwrap_or_default());
        self.line.tell(which, News::Found { info: info.into(), bluetooth: self.listed.bluetooth, serial, half });
    }

    /// What a game is told that it is.
    fn told(&mut self, info: Info) -> Info {
        let told = self.front.info(&info, None);
        self.itself = Some(info);
        told
    }

    /// More is known of what it is now.
    pub fn is(&mut self, info: Info) {
        self.is_in(0, info);
    }

    /// Or of what one of several is.
    pub fn is_in(&mut self, which: u8, info: Info) {
        let info = self.told(info);
        self.line.tell(which, News::Is(info.into()));
    }

    pub fn holds(&mut self, pad: Pad) {
        self.holds_in(0, pad);
    }

    /// What one of several holds.
    pub fn holds_in(&mut self, which: u8, pad: Pad) {
        self.line.tell(which, News::Holds(self.front.pad(pad)));
    }

    /// What it said. What its sensors felt is left if nobody wants to know.
    pub fn says(&mut self, said: &mut Said) {
        for sensed in said.felt.drain(..).filter(|_| self.senses) {
            self.line.tell(0, News::Sensed(sensed));
        }
        self.holds(said.pad);
    }

    pub fn away(&mut self) {
        self.away_in(0);
    }

    /// One of several is away.
    pub fn away_in(&mut self, which: u8) {
        self.senses = false;
        self.asked.forget(self.line, which);
        self.line.tell(which, News::Away);
    }

    /// Whether anybody still wants to hear of it. If not, and it isn't gone, it can be put back as it was.
    pub fn wanted(&self) -> bool {
        self.line.wanted()
    }

    /// See [`Line::changed`].
    pub fn changed(&self) -> Changed {
        self.line.changed()
    }

    /// Have the first driver that is the one for it read it, till it is gone. It is none's if this says no.
    fn run(mut self) -> bool {
        self.listed.for_games() && DRIVERS.iter().any(|kind| (kind.may_be)(&self.listed, self.pad_type) && ((kind.run)(&mut self).is_err() || self.found))
    }
}

/// A serial number without what each system and controller puts between its digits.
fn plain(serial: &str) -> String {
    serial.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

impl Reader {
    /// Read a HID device just found, if it may be a controller. `open` runs on the thread that reads it, and so does
    /// `otherwise` if no driver is the one for it.
    pub fn attach<D: Device + 'static>(&self, info: Listed, open: impl FnOnce() -> io::Result<D> + Send + 'static, otherwise: Option<Otherwise<D>>) {
        let name = info.name();
        log::debug!("gamepad: a device: {name}, {:04x}:{:04x}, usages {:02x?}", info.id.0, info.id.1, info.usages);
        if self.leaves(info.id, info.version, &name) {
            return;
        }
        let pad_type = info.pad_type();
        let may_be = info.for_games() && DRIVERS.iter().any(|kind| (kind.may_be)(&info, pad_type));
        if !may_be && otherwise.is_none() {
            return;
        }
        let (line, front) = (self.line(), Front::of(&self.steam));
        if may_be {
            line.tell(0, News::Tried { id: info.id, pad_type });
        }
        line.thread(move |line| {
            std::thread::sleep(SETTLES);
            // (It may have been found, or have settled, after nobody wanted it.)
            if !line.wanted() {
                return;
            }
            match open() {
                Ok(mut device) => {
                    line.ring_with(device.bell());
                    if !Controller::new(info, pad_type, &mut device, &line, front).run()
                        && let Some(otherwise) = otherwise
                    {
                        otherwise(device, &line);
                    }
                }
                Err(why) => log::warn!("gamepad: opening {name}: {why}"),
            }
        });
    }
}

/// A controller that isn't there, for the tests. Its driver runs on a thread as any other does, and time passes when
/// they say so: one of the two always waits for the other.
#[cfg(test)]
pub(super) mod bench {
    use super::*;
    use crate::drivers::reader::Told;
    use crate::drivers::steam::Steam;
    use std::collections::{HashMap, VecDeque};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, Sender, channel};

    /// What the controller says when it is asked.
    #[derive(Clone, Default)]
    pub struct Script {
        pub features: HashMap<u8, Vec<u8>>,
        /// What it answers an output report with that starts with this, in hexadecimal. Dots are any digits.
        pub answers: Vec<(String, Vec<u8>)>,
        /// The same for commands. One with none of these has no interface for them.
        pub commands: Vec<(String, Vec<u8>)>,
    }

    /// The answer among these to what starts with its pattern.
    pub fn answer<'a>(answers: &'a [(String, Vec<u8>)], said: &[u8]) -> Option<&'a Vec<u8>> {
        let said = hex(said);
        let matches = |pattern: &str| pattern.len() <= said.len() && pattern.bytes().zip(said.bytes()).all(|(wanted, digit)| wanted == b'.' || wanted == digit);
        answers.iter().find(|(pattern, _)| matches(pattern)).map(|(_, answer)| answer)
    }

    pub fn hex(report: &[u8]) -> String {
        report.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// What something sent to a controller was sent as.
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        /// An output report, or a command.
        Report,
        Feature,
    }

    enum Step {
        Says(Vec<u8>),
        Waits(Duration),
        Rings,
        Goes,
    }

    struct Scripted {
        script: Script,
        reports: VecDeque<Vec<u8>>,
        written: Sender<(Kind, Vec<u8>)>,
        now: Instant,
        /// Till when the test has let time pass.
        till: Instant,
        steps: Receiver<Step>,
        bell: Bell,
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
                    Ok(Step::Rings) => return Ok(None),
                    Ok(Step::Goes) | Err(_) => return Err(io::ErrorKind::NotConnected.into()),
                }
            }
        }

        fn bell(&self) -> Bell {
            self.bell.clone()
        }

        fn write(&mut self, report: &[u8]) -> io::Result<()> {
            match answer(&self.script.answers, report) {
                Some(answer) => self.reports.push_back(answer.clone()),
                None => drop(self.written.send((Kind::Report, report.into()))),
            }
            Ok(())
        }

        fn feature(&mut self, number: u8, _length: usize) -> io::Result<Vec<u8>> {
            self.script.features.get(&number).cloned().ok_or_else(|| io::ErrorKind::Unsupported.into())
        }

        fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
            let _ = self.written.send((Kind::Feature, report.into()));
            Ok(())
        }

        fn command(&mut self, command: &[u8]) -> io::Result<Vec<u8>> {
            if self.script.commands.is_empty() {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let _ = self.written.send((Kind::Report, command.into()));
            Ok(answer(&self.script.commands, command).cloned().unwrap_or_default())
        }

        fn now(&self) -> Instant {
            self.now
        }
    }

    pub struct Bench {
        steps: Sender<Step>,
        done: Receiver<()>,
        told: Arc<Told>,
        writes: Receiver<(Kind, Vec<u8>)>,
        wanting: Option<Arc<()>>,
        runs: bool,
        /// What has been written to it and not answered.
        pub written: Vec<Vec<u8>>,
        /// The feature reports it has been sent.
        pub set: Vec<Vec<u8>>,
        pub found: Option<(String, Option<Half>)>,
        pub info: Info,
        /// What its sensors have felt.
        pub sensed: Vec<Sensed>,
        pub pad: Option<Pad>,
        /// What each of several holds, the first of which is [`Self::pad`].
        pub pads: [Option<Pad>; 4],
    }

    impl Bench {
        /// Attach a controller that has sent these reports by the time it is opened, and wait till it is found, or
        /// till it is left.
        pub fn new(info: Listed, script: Script, first: &[Vec<u8>]) -> Bench {
            Bench::under(Steam::default(), info, script, first)
        }

        /// The same, with what Steam says.
        pub fn under(steam: Steam, info: Listed, script: Script, first: &[Vec<u8>]) -> Bench {
            let ((steps, to_do), (doing, done), (written, writes)) = (channel(), channel(), channel());
            let front = Front::of(&steam);
            let (reader, told, wanting) = Reader::new(steam, Arc::default());
            let (now, reports, line) = (Instant::now(), first.to_vec().into(), reader.line());
            let (pad_type, ring) = (info.pad_type(), steps.clone());
            let bell: Bell = Arc::new(move || drop(ring.send(Step::Rings)));
            std::thread::spawn(move || {
                let mut device = Scripted { script, reports, written, now, till: now, steps: to_do, bell, done: doing };
                line.ring_with(device.bell());
                Controller::new(info, pad_type, &mut device, &line, front).run();
                // (Whoever waits for it is told that it is gone first.)
                drop(line);
            });
            let mut bench = Bench { steps, done, told, writes, wanting: Some(wanting), runs: true, written: Vec::new(), set: Vec::new(), found: None, info: Info::default(), sensed: Vec::new(), pad: None, pads: [None; 4] };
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
            for (kind, sent) in self.writes.try_iter() {
                if kind == Kind::Feature { self.set.push(sent) } else { self.written.push(sent) }
            }
            for sent in self.told.take() {
                let pad = &mut self.pads[usize::from(sent.key.1)];
                match sent.news {
                    // (Of several, this is of the first.)
                    News::Found { .. } | News::Is(_) if sent.key.1 != 0 => {}
                    News::Found { info, serial, half, .. } => (self.info, self.found) = (*info, Some((serial, half))),
                    News::Holds(held) => *pad = Some(held),
                    News::Away => *pad = None,
                    News::Gone => self.pads = [None; 4],
                    News::Is(info) => self.info = *info,
                    News::Sensed(sensed) => self.sensed.push(sensed),
                    News::Tried { .. } | News::BySystem { .. } => {}
                }
            }
            self.pad = self.pads[0];
        }

        pub fn wait(&mut self, time: Duration) {
            self.step(Step::Waits(time));
        }

        /// The controller sends a report, and this is what it holds then.
        pub fn says(&mut self, report: &[u8]) -> Option<Pad> {
            self.step(Step::Says(report.into()));
            self.pad
        }

        /// Ask something of it.
        pub fn asks(&mut self, what: Ask) {
            self.told.ask((0, 0), what);
            self.catch_up();
        }

        /// Nobody wants it any more.
        pub fn is_left(&mut self) {
            self.wanting = None;
            self.told.ring();
            self.catch_up();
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
    use crate::devices::UsbId;
    use crate::devices::ids::*;
    use crate::drivers::roster::Twins;
    use crate::drivers::steam::Steam;
    use std::sync::Arc;
    use std::sync::mpsc::channel;

    #[test]
    fn a_controller_is_read_till_it_is_gone() {
        let info = Listed { id: (VENDOR_SONY, 0x09cc), serial: "AA-bb:01".into(), ..Listed::default() };
        let mut bench = Bench::new(info, Script::default(), &[]);
        assert_eq!(bench.found, Some(("aabb01".into(), None)));
        let mut report = vec![0; 64];
        (report[0], report[5]) = (1, 0x28);
        assert!(bench.says(&report).is_some_and(|pad| pad.held(Button::South)));
        bench.goes();
        assert!(bench.pad.is_none() && !bench.runs());
    }

    /// A controller that says nothing.
    struct Silent;
    impl Device for Silent {
        fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            std::thread::park_timeout(wait);
            Ok(None)
        }
        fn bell(&self) -> Bell {
            let thread = std::thread::current();
            Arc::new(move || thread.unpark())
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
        fn command(&mut self, _: &[u8]) -> io::Result<Vec<u8>> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    const STADIA: UsbId = (VENDOR_GOOGLE, PRODUCT_GOOGLE_STADIA_CONTROLLER);

    /// A device may be found after nobody wants any more. It isn't opened, which would start it.
    #[test]
    fn nothing_is_opened_that_is_not_wanted() {
        let (reader, _, wanting) = Reader::new(Steam::default(), Arc::default());
        let (opens, opened) = channel();
        drop(wanting);
        reader.attach(Listed { id: STADIA, ..Listed::default() }, move || {
            let _ = opens.send(());
            Ok(Silent)
        }, None);
        assert!(opened.recv().is_err());
    }

    /// What no driver is for is the system's to read, on the same thread. One that may be a driver's is tried first.
    #[test]
    fn a_device_of_no_driver_is_the_systems() {
        let (reader, told, _wanting) = Reader::new(Steam::default(), Arc::default());
        let (reads, read) = channel();
        for id in [(0x1234, 0x5678), (VENDOR_SONY, 0x7fff)] {
            let reads = reads.clone();
            let otherwise = move |_, line: &Line| {
                line.tell(0, News::BySystem { info: Box::default(), twins: Twins::None });
                let _ = reads.send(());
            };
            reader.attach(Listed { id, ..Listed::default() }, || Ok(Silent), Some(Box::new(otherwise)));
            read.recv().unwrap();
        }
        let joysticks = told.take().iter().filter(|sent| matches!(sent.news, News::BySystem { .. })).count();
        assert_eq!(joysticks, 2);
    }

    /// A thread ends soon after nobody wants it, though its controller stays and says nothing.
    #[test]
    fn a_thread_ends_when_it_is_not_wanted() {
        let (reader, told, wanting) = Reader::new(Steam::default(), Arc::default());
        let wait = |wanted: fn(&News) -> bool| while !told.take().iter().any(|sent| wanted(&sent.news)) {
            std::thread::sleep(Duration::from_millis(1));
        };
        reader.attach(Listed { id: STADIA, ..Listed::default() }, || Ok(Silent), None);
        wait(|news| matches!(news, News::Found { .. }));
        drop((reader, wanting));
        told.ring();
        wait(|news| *news == News::Gone);
    }
}
