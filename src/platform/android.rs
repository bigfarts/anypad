//! Android's gamepads, by the key and motion events that the app's activity hands over in Kotlin
//! (`android/anypad/Gamepads.kt`) before anything else hears them.
//!
//! Android has no way to ask a gamepad what it holds: that comes as the activity's key and motion events, on Java's main
//! thread. The activity gives each to `Gamepads.take`, which hands it on through the native methods below. Those have
//! [`reading`] make of it what it is for a gamepad, and a game's poll takes what has changed. What is asked of a gamepad's
//! motors, lights and sensors goes through `Gamepads` the other way. Which gamepads are attached
//! is in the system's list of input devices, which is asked for through JNI (with ndk-context's VM, which android-activity
//! sets).

#[cfg(all(test, target_os = "macos"))]
mod against_sdl;
#[rustfmt::skip]
mod mappings;
mod reading;

use super::Backend;
use crate::gamepad::{Ask, Gamepad, Info, Sensed};
use crate::mapping::own::Own;
use crate::pads::{Pad, Pads};
use crate::rumbles::Rumbles;
use crate::{Error, Event, Id};
use jni::objects::{JBooleanArray, JClass, JClassLoader, JFloatArray, JIntArray, JObject, JString, JValue};
use jni::refs::LoaderContext;
use jni::sys::{jboolean, jfloat, jint, jlong};
use jni::{Env, EnvUnowned, jni_sig, jni_str};
use reading::{Device, KEYS, Range, Reading};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How often the system's list of devices is looked at.
const LISTED_EVERY: Duration = Duration::from_secs(1);

/// The devices there are, by the system's id for each.
#[derive(Default)]
struct Attached {
    /// How each is read, or nothing if it is no gamepad.
    devices: HashMap<i32, Option<Reading>>,
    /// What is to be told of them.
    news: Vec<(i32, News)>,
    /// The game's own mappings, as it has them.
    mappings: String,
}

enum News {
    Came(Info),
    Holds(Pad),
    Sensed(Sensed),
    Went,
}

/// What is attached, while there is someone to read it. (Java's main thread has nothing of ours to keep it in.)
static ATTACHED: Mutex<Option<Attached>> = Mutex::new(None);

fn attached() -> MutexGuard<'static, Option<Attached>> {
    ATTACHED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How much there is at most to be told before what the sensors feel is left out. (A game may not ask for long.)
const MOST: usize = 4096;

pub struct Gamepads {
    pads: Pads<i32>,
    rumbles: Rumbles<i32>,
    start: Instant,
    /// When the device list was last looked at.
    listed: Option<Instant>,
}

/// Start reading gamepads.
pub fn open(mappings: &str) -> Result<Gamepads, Error> {
    *attached() = Some(Attached { mappings: mappings.into(), ..Attached::default() });
    Ok(Gamepads { pads: Pads::default(), rumbles: Rumbles::default(), start: Instant::now(), listed: None })
}

impl Backend for Gamepads {
    fn poll(&mut self) -> Vec<Event> {
        if self.listed.is_none_or(|at| at.elapsed() >= LISTED_EVERY) {
            self.listed = Some(Instant::now());
            if let Err(why) = list() {
                log::warn!("gamepad: listing the input devices: {why}");
            }
        }
        let news = attached().as_mut().map(|attached| std::mem::take(&mut attached.news)).unwrap_or_default();
        for (id, news) in news {
            match news {
                News::Came(info) => drop(self.pads.connect(&id, info)),
                News::Holds(pad) => self.pads.update(&id, pad),
                News::Sensed(sensed) => self.pads.sense(&id, sensed),
                News::Went => {
                    self.pads.disconnect(&id);
                    self.rumbles.forget(&id);
                    close(id);
                }
            }
        }
        while let Some((id, ask)) = self.rumbles.next(self.start.elapsed()) {
            does(id, &ask);
        }
        self.pads.take()
    }

    fn gamepads(&self) -> impl Iterator<Item = &Gamepad> {
        self.pads.iter()
    }

    fn gamepads_mut(&mut self) -> impl Iterator<Item = &mut Gamepad> {
        self.pads.iter_mut()
    }

    fn ask(&mut self, pad: Id, what: Ask) {
        if let Ask::Player(player) = what {
            self.pads.set_player(pad, player);
        } else if let Some(id) = self.pads.key(pad).copied()
            && let Some(ask) = self.rumbles.ask(id, what, self.start.elapsed())
        {
            does(id, &ask);
        }
    }
}

impl Drop for Gamepads {
    fn drop(&mut self) {
        while let Some((id, ask)) = self.rumbles.stop_one() {
            does(id, &ask);
        }
        for id in self.pads.keys() {
            close(*id);
        }
        *attached() = None;
    }
}

impl Attached {
    /// A device that wasn't known before.
    fn add(&mut self, id: i32, found: Option<(Reading, Info)>) {
        if let Entry::Vacant(place) = self.devices.entry(id) {
            place.insert(found.map(|(reading, info)| {
                self.news.push((id, News::Came(info)));
                reading
            }));
        }
    }

    /// Only these are still there.
    fn keep(&mut self, all: &[i32]) {
        for (id, reading) in self.devices.extract_if(|id, _| !all.contains(id)) {
            if reading.is_some() {
                self.news.push((id, News::Went));
            }
        }
    }

    /// Have a gamepad do something, if the device is one.
    fn hear(&mut self, id: i32, what: impl FnOnce(&mut Reading)) -> bool {
        let Some(Some(reading)) = self.devices.get_mut(&id) else { return false };
        what(reading);
        self.news.push((id, News::Holds(reading.pad())));
        true
    }
}

/// Look which devices are there.
fn list() -> jni::errors::Result<()> {
    let context = ndk_context::android_context();
    // SAFETY: the process's VM, which android-activity hands ndk-context as the app starts.
    let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
    vm.attach_current_thread(|env| {
        let ids = env.call_static_method(jni_str!("android/view/InputDevice"), jni_str!("getDeviceIds"), jni_sig!("()[I"), &[])?.l()?;
        let ids = env.cast_local::<JIntArray>(ids)?;
        let mut all = vec![0; ids.len(env)?];
        ids.get_region(env, 0, &mut all)?;
        if let Some(attached) = &mut *attached() {
            attached.keep(&all);
        }
        all.into_iter().try_for_each(|id| meet(env, id))
    })
}

/// Have a gamepad do what is asked of it.
fn does(id: i32, ask: &Ask) {
    match *ask {
        Ask::Rumble(strengths, _) => {
            let strengths = attached().as_ref().and_then(|attached| Some(attached.devices.get(&id)?.as_ref()?.strengths(strengths)));
            let Some(strengths) = strengths else { return };
            tell(|env, class| {
                let each = JIntArray::new(env, strengths.len())?;
                each.set_region(env, 0, &strengths)?;
                env.call_static_method(class, jni_str!("shake"), jni_sig!("(I[I)V"), &[JValue::Int(id), JValue::Object(&each)]).map(drop)
            });
        }
        Ask::Light([red, green, blue]) => {
            let color = JValue::Int(i32::from_be_bytes([0xff, red, green, blue]));
            tell(|env, class| env.call_static_method(class, jni_str!("light"), jni_sig!("(II)V"), &[JValue::Int(id), color]).map(drop));
        }
        Ask::Sensors(on) => {
            tell(|env, class| env.call_static_method(class, jni_str!("feel"), jni_sig!("(IZ)V"), &[JValue::Int(id), JValue::Bool(on)]).map(drop));
        }
        _ => {}
    }
}

/// A gamepad's lights and sensors are the system's again.
fn close(id: i32) {
    tell(|env, class| env.call_static_method(class, jni_str!("close"), jni_sig!("(I)V"), &[JValue::Int(id)]).map(drop));
}

/// Do something with the app's `Gamepads`.
fn tell(what: impl FnOnce(&mut Env, &JClass) -> jni::errors::Result<()>) {
    // SAFETY: the process's VM, which android-activity hands ndk-context as the app starts.
    let vm = unsafe { jni::JavaVM::from_raw(ndk_context::android_context().vm().cast()) };
    let done = vm.attach_current_thread(|env| {
        env.with_local_frame(16, |env| {
            let class = gamepads(env)?;
            what(env, &class)
        })
    });
    if let Err(why) = done {
        log::debug!("gamepad: asking something of one: {why}");
    }
}

/// The app's `Gamepads`. (Only the app's own class loader knows it.)
fn gamepads<'local>(env: &mut Env<'local>) -> jni::errors::Result<JClass<'local>> {
    // SAFETY: the app's context, which android-activity hands ndk-context with the VM, and which is there till the end.
    let context = unsafe { JObject::from_raw(env, ndk_context::android_context().context().cast()) };
    let loader = env.call_method(&context, jni_str!("getClassLoader"), jni_sig!("()Ljava/lang/ClassLoader;"), &[])?.l()?;
    let loader = env.cast_local::<JClassLoader>(loader)?;
    LoaderContext::Loader(&loader).load_class(env, jni_str!("anypad.Gamepads"), true)
}

/// Find out what a device is, if it isn't known yet.
fn meet(env: &mut Env, id: i32) -> jni::errors::Result<()> {
    // (An id below 0 is the keyboard on the screen.)
    let Some(mappings) = attached().as_ref().filter(|attached| id >= 0 && !attached.devices.contains_key(&id)).map(|attached| attached.mappings.clone()) else {
        return Ok(());
    };
    // (Each leaves its objects behind, of which there is only so much room.)
    let found = env.with_local_frame(64, |env| -> jni::errors::Result<_> {
        let version = env.get_static_field(jni_str!("android/os/Build$VERSION"), jni_str!("SDK_INT"), jni_sig!("I"))?.i()?;
        Ok(device(env, id)?.and_then(|device| Reading::of(&device, version, &Own::here(&mappings, Some(version)))))
    })?;
    if let Some(attached) = &mut *attached() {
        attached.add(id, found);
    }
    Ok(())
}

/// What the system says of a device, if it is still there.
fn device(env: &mut Env, id: i32) -> jni::errors::Result<Option<Device>> {
    let class = jni_str!("android/view/InputDevice");
    let device = env.call_static_method(class, jni_str!("getDevice"), jni_sig!("(I)Landroid/view/InputDevice;"), &[JValue::Int(id)])?.l()?;
    if device.is_null() {
        return Ok(None);
    }
    let text = |env: &mut Env, text: JObject| {
        let text = env.cast_local::<JString>(text)?;
        if text.is_null() { Ok(String::new()) } else { text.try_to_string(env) }
    };
    let name = env.call_method(&device, jni_str!("getName"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
    let descriptor = env.call_method(&device, jni_str!("getDescriptor"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
    let vendor = env.call_method(&device, jni_str!("getVendorId"), jni_sig!("()I"), &[])?.i()?;
    let product = env.call_method(&device, jni_str!("getProductId"), jni_sig!("()I"), &[])?.i()?;
    const ALPHABETIC: i32 = 2;

    let codes = JIntArray::new(env, KEYS.len())?;
    codes.set_region(env, 0, &KEYS.map(|(key, _)| key))?;
    let has = env.call_method(&device, jni_str!("hasKeys"), jni_sig!("([I)[Z"), &[JValue::Object(&codes)])?.l()?;
    let mut all = [false; KEYS.len()];
    env.cast_local::<JBooleanArray>(has)?.get_region(env, 0, &mut all)?;

    let list = env.call_method(&device, jni_str!("getMotionRanges"), jni_sig!("()Ljava/util/List;"), &[])?.l()?;
    let mut ranges = Vec::new();
    for at in 0..env.call_method(&list, jni_str!("size"), jni_sig!("()I"), &[])?.i()? {
        ranges.push(env.with_local_frame(8, |env| -> jni::errors::Result<_> {
            let range = env.call_method(&list, jni_str!("get"), jni_sig!("(I)Ljava/lang/Object;"), &[JValue::Int(at)])?.l()?;
            Ok(Range {
                axis: env.call_method(&range, jni_str!("getAxis"), jni_sig!("()I"), &[])?.i()?,
                source: env.call_method(&range, jni_str!("getSource"), jni_sig!("()I"), &[])?.i()?,
                least: env.call_method(&range, jni_str!("getMin"), jni_sig!("()F"), &[])?.f()?,
                length: env.call_method(&range, jni_str!("getRange"), jni_sig!("()F"), &[])?.f()?,
            })
        })?);
    }
    let class = gamepads(env)?;
    let besides = env.call_static_method(&class, jni_str!("has"), jni_sig!("(I)[I"), &[JValue::Int(id)])?.l()?;
    let mut counts = [0; 4];
    env.cast_local::<JIntArray>(besides)?.get_region(env, 0, &mut counts)?;
    let [motors, light, feels @ ..] = counts;
    Ok(Some(Device {
        name: text(env, name)?,
        descriptor: text(env, descriptor)?,
        id: (vendor as u16, product as u16),
        sources: env.call_method(&device, jni_str!("getSources"), jni_sig!("()I"), &[])?.i()?,
        is_keyboard: env.call_method(&device, jni_str!("getKeyboardType"), jni_sig!("()I"), &[])?.i()? == ALPHABETIC,
        has: all.to_vec(),
        ranges,
        motors: motors as usize,
        light: light != 0,
        sensors: [1, 4].into_iter().zip(feels).filter(|(_, feels)| *feels != 0).filter_map(|(sensor, _)| reading::sensor(sensor)).collect(),
    }))
}

/// Have a gamepad do something, which may be the first that is heard of it. Whether it is one.
fn hear(env: &mut EnvUnowned, id: i32, what: impl FnOnce(&mut Env, &mut Reading) -> jni::errors::Result<()>) -> bool {
    let heard = env.with_env(|env| -> jni::errors::Result<bool> {
        meet(env, id)?;
        let mut went = Ok(());
        let heard = attached().as_mut().is_some_and(|attached| attached.hear(id, |reading| went = what(env, reading)));
        went.map(|()| heard)
    });
    heard.resolve::<jni::errors::LogErrorAndDefault>()
}

/// `Gamepads.key`: a key went down or up. Whether it is a gamepad's, which the activity then keeps from the rest of the
/// app. (Any other goes on, as a keyboard's.)
#[unsafe(no_mangle)]
extern "system" fn Java_anypad_Gamepads_key<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>, device: jint, code: jint, scan: jint, down: jboolean) -> jboolean {
    let Some(number) = reading::number(code, scan) else { return false };
    hear(&mut env, device, |_, reading| {
        reading.key(number, down);
        Ok(())
    })
}

/// `Gamepads.motion`: where a device's axes are now, each at its `AXIS_*` number. Whether it is a gamepad's.
#[unsafe(no_mangle)]
extern "system" fn Java_anypad_Gamepads_motion<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>, device: jint, axes: JFloatArray<'local>) -> jboolean {
    hear(&mut env, device, |env, reading| {
        let mut at = [0.0; 64];
        let count = axes.len(env)?.min(at.len());
        axes.get_region(env, 0, &mut at[..count])?;
        reading.motion(|axis| at.get(axis as usize).copied().unwrap_or(0.0));
        Ok(())
    })
}

/// `Gamepads.sensed`: what one of a device's sensors felt, by its type, and when in nanoseconds.
#[unsafe(no_mangle)]
extern "system" fn Java_anypad_Gamepads_sensed<'local>(_env: EnvUnowned<'local>, _class: JClass<'local>, device: jint, kind: jint, at: jlong, x: jfloat, y: jfloat, z: jfloat) {
    if let Some(attached) = &mut *attached()
        && let Some(sensor) = reading::sensor(kind)
        && attached.news.len() < MOST
    {
        attached.news.push((device, News::Sensed(Sensed { sensor, felt: [x, y, z], at: Duration::from_nanos(at as u64) })));
    }
}
