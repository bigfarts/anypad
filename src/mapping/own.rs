//! The mappings that a game and its players have of their own, beside those known for the system.

use super::Mapping;
use super::guid::Guid;
use crate::MappingError;
use crate::devices::System;
use std::borrow::Cow;

/// Whose a mapping is. A player's goes before a game's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Whose {
    Games,
    Players,
}

/// What a mapping is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For {
    /// The device with its id.
    Device,
    /// Any device that has no other.
    Any,
    /// Any that XInput has and that has no other.
    XInput,
}

#[derive(Debug, Default)]
pub struct Own(Vec<(For, Whose, Mapping)>);

impl Own {
    /// What the game says, and what is in the environment: the name of a file with more, and the players' own, as Steam
    /// gives them. `android` is the version of Android, on that.
    pub fn here(games: &str, android: Option<i32>) -> Own {
        Own::told(games, android, |name| std::env::var(name).ok())
    }

    fn told(games: &str, android: Option<i32>, value: impl Fn(&str) -> Option<String>) -> Own {
        let file = value("SDL_GAMECONTROLLERCONFIG_FILE").filter(|file| !file.is_empty());
        let file = file.and_then(|file| read(&file)).unwrap_or_default();
        let mut own = Own::default();
        let players = value("SDL_GAMECONTROLLERCONFIG").unwrap_or_default();
        for (text, whose) in [(String::from_utf8_lossy(&file), Whose::Games), (players.into(), Whose::Players), (games.into(), Whose::Games)] {
            for (_, line) in lines(&text) {
                // (Steam gives only those for here.)
                if (whose == Whose::Players || is_for_here(line))
                    && holds(line, android, &value)
                    && let Some((what, mapping)) = read_line(line, |_| {})
                {
                    own.put(what, whose, mapping);
                }
            }
        }
        own
    }

    /// Take one, in the place of one that is for the same.
    fn put(&mut self, what: For, whose: Whose, mapping: Mapping) {
        match self.0.iter_mut().find(|(other, _, known)| *other == what && known.is_for_the_same(&mapping)) {
            Some((_, others, _)) if *others > whose => {}
            Some(place) => *place = (what, whose, mapping),
            None => self.0.push((what, whose, mapping)),
        }
    }

    /// The mapping for a device: one of these, or one of those `known` for the system.
    pub fn find<'a>(&'a self, known: impl IntoIterator<Item = &'a Mapping, IntoIter: Clone>, device: Guid) -> Option<&'a Mapping> {
        let own = || self.0.iter().filter(|(what, ..)| *what == For::Device).map(|(.., mapping)| mapping);
        let found = Mapping::find(known.into_iter().chain(own()), device)?;
        Some(own().find(|mapping| mapping.is_for_the_same(found)).unwrap_or(found))
    }

    /// The one for a device that has no other.
    pub fn any(&self) -> Option<&Mapping> {
        self.others(For::Any)
    }

    /// The one for what XInput has no other for.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn xinput(&self) -> Option<&Mapping> {
        self.others(For::XInput)
    }

    fn others(&self, what: For) -> Option<&Mapping> {
        self.0.iter().find(|(other, ..)| *other == what).map(|(.., mapping)| mapping)
    }
}

/// What can't be read of a game's. (Those for other systems are left as they are.)
pub fn unread(games: &str) -> Vec<MappingError> {
    let mut unread = Vec::new();
    for (line, text) in lines(games).filter(|(_, text)| is_for_here(text)) {
        if read_line(text, |field| unread.push(MappingError::Field { line, field: field.into() })).is_none() {
            unread.push(MappingError::Line { line });
        }
    }
    unread
}

/// The lines that say something, with their numbers from 1.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    (1..).zip(text.lines().map(str::trim)).filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
}

/// What a line is for, and its mapping. `unknown` is told of each thing in it that isn't known.
fn read_line(line: &str, unknown: impl FnMut(&str)) -> Option<(For, Mapping)> {
    let (id, rest) = line.split_once(',')?;
    let (what, id) = match id.to_ascii_lowercase().as_str() {
        "default" => (For::Any, "0".repeat(32).into()),
        "xinput" => (For::XInput, "0".repeat(32).into()),
        _ => (For::Device, newer_id(id, System::HERE)),
    };
    Some((what, Mapping::read(&format!("{id},{rest}"), unknown)?))
}

fn read(file: &str) -> Option<Vec<u8>> {
    let read = std::fs::read(file);
    // (A browser has no files, and nowhere to say so.)
    #[cfg(not(web))]
    if let Err(why) = &read {
        log::warn!("gamepad: the mappings in {file}: {why}");
    }
    read.ok()
}

/// What a line's field with this name says.
fn field<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    line.split(',').find_map(|field| field.trim().strip_prefix(name))
}

/// Whether a line is for this system. Most lists have those for every one.
fn is_for_here(line: &str) -> bool {
    let names: &[&str] = if cfg!(target_os = "macos") {
        &["macOS", "Mac OS X"]
    } else if cfg!(windows) {
        &["Windows"]
    } else if cfg!(target_os = "ios") {
        &["iOS"]
    } else if cfg!(target_os = "android") {
        &["Android"]
    } else if cfg!(target_family = "wasm") {
        &["Emscripten"]
    } else {
        &["Linux"]
    };
    field(line, "platform:").is_none_or(|platform| names.iter().any(|name| name.eq_ignore_ascii_case(platform)))
}

/// Whether what a line asks for is so: a version of Android, or something in the environment, `hint:NAME:=1`, where the
/// number counts if there is none of that name.
fn holds(line: &str, android: Option<i32>, value: impl Fn(&str) -> Option<String>) -> bool {
    let version = |name| android.zip(field(line, name).and_then(|version| version.trim().parse().ok()));
    if version("sdk>=:").is_some_and(|(is, least)| is < least) || version("sdk<=:").is_some_and(|(is, most)| is > most) {
        return false;
    }
    let Some(hint) = field(line, "hint:") else { return true };
    let (name, default) = hint.split_once(":=").unwrap_or((hint, "0"));
    let (name, wanted) = name.strip_prefix('!').map_or((name, true), |name| (name, false));
    // (These say something else: which buttons it means.)
    if matches!(name, "SDL_GAMECONTROLLER_USE_BUTTON_LABELS" | "SDL_GAMECONTROLLER_USE_GAMECUBE_LABELS") {
        return true;
    }
    let is = match value(name).filter(|value| !value.is_empty()) {
        Some(value) => !value.starts_with('0') && !value.eq_ignore_ascii_case("false"),
        None => default.trim().parse() != Ok(0),
    };
    is == wanted
}

/// A device's id as it is now, if it is written as SDL had them before 2.0.5 on two systems: its vendor first.
fn newer_id(id: &str, system: System) -> Cow<'_, str> {
    let zeros = |from, to| id.get(from..to).is_some_and(|digits| digits.bytes().all(|digit| digit == b'0'));
    let is_old = id.len() == 32
        && match system {
            System::Windows => id.get(20..) == Some("504944564944"),
            System::MacOs => zeros(4, 16) && zeros(20, 32),
            _ => false,
        };
    let product = if system == System::Windows { 4..8 } else { 16..20 };
    match (id.get(..4), id.get(product)) {
        (Some(vendor), Some(product)) if is_old => format!("03000000{vendor}0000{product}000000000000").into(),
        _ => id.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;
    use crate::mapping::{Input, Output};

    const ID: &str = "030000004c050000e60c000011010000";
    const OTHER: &str = "030000004c050000e60c000022020000";

    /// Which button of a device's is the lowest of the four.
    fn south(mapping: Option<&Mapping>) -> Option<u8> {
        mapping?.binds.iter().find_map(|(output, input)| match (output, input) {
            (Output::Press(Button::South), Input::Button(number)) => Some(*number),
            _ => None,
        })
    }

    fn own(games: &str, players: &str) -> Own {
        Own::told(games, None, |name| (name == "SDL_GAMECONTROLLERCONFIG").then(|| players.into()))
    }

    #[test]
    fn a_players_goes_first() {
        let device = Guid::parse(ID);
        let known = [Mapping::parse(&format!("{ID},Known,a:b1,")).unwrap()];
        let found = |games: &str, players: &str| south(own(games, players).find(&known, device));
        let line = |button| format!("{ID},Mine,a:b{button},");
        assert_eq!(found("", ""), Some(1));
        assert_eq!(found(&line(2), ""), Some(2));
        assert_eq!(found(&format!("# {}\n\n{}\n{}", line(5), line(2), line(3)), ""), Some(3), "the last is what counts");
        assert_eq!(found(&line(2), &line(4)), Some(4));
        // One for another version doesn't go before one that is for this.
        assert_eq!(found(&format!("{OTHER},Mine,a:b6,"), ""), Some(1));
        assert_eq!(south(own(&format!("{OTHER},Mine,a:b6,"), "").find(&[], device)), Some(6));
    }

    /// What it says may be in a file too.
    #[test]
    fn a_file_is_read() {
        let file = std::env::temp_dir().join(format!("anypad-mappings-{}", std::process::id()));
        std::fs::write(&file, format!("{ID},Mine,a:b7,\r\n{OTHER},Mine,a:b8,\r\n")).unwrap();
        let own = Own::told(&format!("{OTHER},Mine,a:b9,"), None, |name| (name == "SDL_GAMECONTROLLERCONFIG_FILE").then(|| file.to_str().unwrap().into()));
        assert_eq!([ID, OTHER].map(|id| south(own.find(&[], Guid::parse(id)))), [Some(7), Some(9)]);
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn only_what_is_for_here_is_taken() {
        let here = |line: &str| south(own(&format!("{ID},Mine,a:b1,{line}"), "").find(&[], Guid::parse(ID))).is_some();
        let this = [cfg!(target_os = "linux"), cfg!(target_os = "macos"), cfg!(windows)];
        assert_eq!(["platform:Linux,", "platform:Mac OS X,", "platform:windows,"].map(here), this);
        assert!(here("") && !here("platform:Nothing,"));
        // (A player's are only those for here.)
        assert!(south(own("", &format!("{ID},Mine,a:b1,platform:Nothing,")).find(&[], Guid::parse(ID))).is_some());
    }

    #[test]
    fn a_game_is_told_what_cant_be_read() {
        let list = format!("# A list\n\n{ID},Mine,a:b1,guide:,crc:1a2b,type:ps5,face:sony,hint:ON:=1,sdk>=:30,\n{ID}\nA Pad,a:b1,\n\t{ID},Mine,a:b1,c:b2,b:q3,type:toaster,x\nzz,Mine,platform:Nothing,");
        let field = |field: &str| MappingError::Field { line: 6, field: field.into() };
        let unread = unread(&list);
        assert_eq!(unread, [MappingError::Line { line: 4 }, MappingError::Line { line: 5 }, field("c:b2"), field("b:q3"), field("type:toaster"), field("x")]);
        assert_eq!(unread[0].to_string(), "line 4 doesn't start with a controller's id and a name");
        assert_eq!(unread[2].to_string(), "line 6 has \"c:b2\", which isn't known");
        assert_eq!(south(own(&list, "").find(&[], Guid::parse(ID))), Some(1), "the rest of it is taken");
    }

    #[test]
    fn a_mapping_may_ask_for_something() {
        let set = |name: &str| match name {
            "ON" => Some("1".into()),
            "OFF" => Some("False".into()),
            "EMPTY" => Some(String::new()),
            _ => None,
        };
        let is = |line: &str| holds(&format!("{ID},Mine,a:b1,{line}"), Some(30), set);
        assert!(is("hint:ON:=0,") && is("hint:!OFF:=1,") && is("hint:EMPTY:=1,") && is("hint:NONE:=1,") && is("hint:!NONE,"));
        assert!(!is("hint:!ON:=0,") && !is("hint:OFF:=1,") && !is("hint:EMPTY:=0,") && !is("hint:NONE,"));
        assert!(is("hint:SDL_GAMECONTROLLER_USE_BUTTON_LABELS:=0,"));
        assert!(is("sdk>=:30,sdk<=:30,") && !is("sdk>=:31,") && !is("sdk<=:29,"));
        assert!(holds("sdk>=:99,", None, set), "this isn't Android");
    }

    #[test]
    fn one_may_be_for_any_device() {
        let own = own("default,Any,a:b1,\nxinput,XInput's,a:b2,\nDefault,Any,a:b3,", "");
        assert_eq!([south(own.any()), south(own.xinput())], [Some(3), Some(2)]);
        assert_eq!(own.find(&[], Guid::default()), None, "only where there is no other");
    }

    #[test]
    fn older_ids_are_made_new() {
        let new = "030000004c050000e60c000000000000";
        assert_eq!(newer_id("4c05e60c000000000000504944564944", System::Windows), new);
        assert_eq!(newer_id("4c05000000000000e60c000000000000", System::MacOs), new);
        for id in [new, ID, "", "é"] {
            assert_eq!([System::Windows, System::MacOs, System::Linux].map(|system| newer_id(id, system)), [id; 3]);
        }
    }
}
