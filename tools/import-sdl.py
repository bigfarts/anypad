#!/usr/bin/env python3
"""Make the desktop's tables of devices and mappings from SDL's: tools/import-sdl.py <an SDL source folder>

Every table is counted twice, by its rows as read and by its raw lines. A difference stops the import, and so does
anything in a row that isn't known here. What is left out on purpose is printed.
"""
import pathlib, re, sys
from collections import Counter

sdl = pathlib.Path(sys.argv[1])
out = pathlib.Path(__file__).resolve().parent.parent / "src/platform/desktop"
joystick = sdl / "src/joystick"
version = ".".join(
    re.search(rf"#define SDL_{part}_VERSION\s+(\d+)", (sdl / "include/SDL3/SDL_version.h").read_text())[1]
    for part in ("MAJOR", "MINOR", "MICRO")
)


def write(name, what, source, body):
    note = f"//! {what}. Made from SDL {version}'s {source} by tools/import-sdl.py (LICENSE-SDL.txt): change it there.\n\n"
    (out / f"{name}.rs").write_text(note + body)


def same(what, read, raw):
    if read != raw:
        sys.exit(f"{what}: read {read} of {raw}")
    print(f"{what}: {read}")


def usb_id(vendor, product):
    return f"(0x{int(vendor, 16):04x}, 0x{int(product, 16):04x})"


def text(name):
    return "None" if name is None else 'Some("' + name.replace("\\", "\\\\").replace('"', '\\"') + '")'


# The mapping database: a table for each interface this library reads through a mapping, with its system.
TABLES = {
    "ifdef SDL_JOYSTICK_WGI": ("windows", "GAMING_INPUT", "Windows.Gaming.Input's"),
    "ifdef SDL_JOYSTICK_DINPUT": ("windows", "DIRECT_INPUT", "DirectInput's"),
    "ifdef SDL_PLATFORM_MACOS": ("macos", "IOKIT", "IOKit's"),
    "ifdef SDL_JOYSTICK_MFI": ("macos", "GAME_CONTROLLER", "GameController's"),
    "if defined(SDL_JOYSTICK_LINUX) || defined(SDL_PLATFORM_OPENBSD)": ("linux", "EVDEV", "evdev's"),
}
BUTTONS = {
    "a": "South", "b": "East", "x": "West", "y": "North", "back": "Back", "guide": "Guide", "start": "Start",
    "leftstick": "LeftStick", "rightstick": "RightStick", "leftshoulder": "LeftShoulder", "rightshoulder": "RightShoulder",
    "dpup": "DPadUp", "dpdown": "DPadDown", "dpleft": "DPadLeft", "dpright": "DPadRight", "touchpad": "Touchpad",
    "paddle1": "RightPaddle1", "paddle2": "LeftPaddle1", "paddle3": "RightPaddle2", "paddle4": "LeftPaddle2",
    **{f"misc{n}": f"Misc{n}" for n in range(1, 7)},
}
AXES = {
    "leftx": "LeftX", "lefty": "LeftY", "rightx": "RightX", "righty": "RightY",
    "lefttrigger": "TriggerLeft", "righttrigger": "TriggerRight",
}
SPANS = {"": "Whole", "+": "Upper", "-": "Lower"}
HATS = {"1": "UP", "2": "RIGHT", "4": "DOWN", "8": "LEFT"}
# Buttons are named by where they are, which is what SDL does too unless a game asks for their labels.
BY_PLACE = "!SDL_GAMECONTROLLER_USE_BUTTON_LABELS:=1"
left_out = Counter()


def output(field):
    half, name = re.fullmatch(r"([+-]?)(\w+)", field).groups()
    if name in AXES:
        return f"Move({AXES[name]}, {'Upper' if 'trigger' in name else SPANS[half]})"
    return f"Press({BUTTONS[name]})"


def input(field):
    if m := re.fullmatch(r"b(\d+)", field):
        return f"Button({m[1]})"
    if m := re.fullmatch(r"h(\d+)\.(\d+)", field):
        return f"Hat({m[1]}, {HATS[m[2]]})"
    half, axis, flipped = re.fullmatch(r"([+-]?)a(\d+)(~?)", field).groups()
    return f"{'Flipped' if flipped else 'Axis'}({axis}, {SPANS[half]})"


def mapping(row):
    digits, name, *fields = row.rstrip(",").split(",")
    if not re.fullmatch(r"[0-9a-f]{32,}", digits):
        sys.exit(f"mappings: no id in {row}")
    left_out["ids with digits too many, which SDL doesn't read"] += len(digits) > 32
    digits = digits[:32]
    crc, binds = None, []
    for what, value in (field.split(":", 1) for field in fields):
        if what == "crc":
            crc = f"0x{int(value, 16):04x}"
        elif what == "hint" and value == BY_PLACE:
            pass
        elif value == "":
            left_out["bindings to nothing"] += 1
        else:
            try:
                bind = f"({output(what)}, {input(value)})"
            except (AttributeError, KeyError):
                sys.exit(f"mappings: {what}:{value} in {row}")
            if bind not in binds:
                binds.append(bind)
    crc = f"Some({crc})" if crc else "None"
    return (digits, crc), f"    // {name}\n    Mapping {{ id: Guid::hex(0x{digits}), crc: {crc}, binds: Borrowed(&[{', '.join(binds)}]) }},\n"


sections, inside = {}, []
lines = (joystick / "SDL_gamepad_db.h").read_text().splitlines()
for line in map(str.strip, lines):
    if m := re.match(r"#\s*(if\w*)\s*(.*)", line):
        inside.append(f"{m[1]} {m[2]}")
    elif re.match(r"#\s*(else|elif)", line):
        sys.exit(f"mappings: an unexpected {line}")
    elif re.match(r"#\s*endif", line):
        inside.pop()
    elif m := re.match(r'"(.*)",?\s*(//.*|/\*.*)?$', line):
        sections.setdefault(" && ".join(inside), []).append(m[1])
same("mappings", sum(map(len, sections.values())), sum(l.strip().startswith('"') for l in lines))
systems = {}
for section, (system, table, what) in TABLES.items():
    rows = {}
    for key, row in (mapping(row) for row in sections.pop(section)):
        # (SDL has the later of two for one device take the earlier's place.)
        left_out["mappings a later one replaces"] += key in rows
        rows[key] = row
    print(f"  {table}: {len(rows)}")
    systems[system] = systems.get(system, "") + f"\n/// {what}.\npub static {table}: &[Mapping] = &[\n{''.join(rows.values())}];\n"
for system, tables in systems.items():
    write(f"{system}/mappings", "Its devices' mappings", "SDL_gamepad_db.h", f"""use crate::{{Axis::*, Button::*}};
use crate::platform::desktop::guid::Guid;
use crate::platform::desktop::mapping::{{DOWN, Input::*, LEFT, Mapping, Output::*, RIGHT, Span::*, UP}};
use std::borrow::Cow::Borrowed;
{tables}""")
for section, rows in sections.items():
    left_out[f"{section.split('_')[-1]}'s mappings"] = len(rows)

# What kind each controller is, in its ids' order. The first row SDL has for one is the one that counts.
KINDS = {
    "XBox360Controller": "Xbox360", "XBoxOneController": "XboxOne", "PS3Controller": "Ps3", "PS4Controller": "Ps4",
    "PS5Controller": "Ps5", "XInputPS4Controller": "XInputPs4", "SwitchProController": "SwitchPro",
    "SwitchInputOnlyController": "SwitchInputOnly", "XInputSwitchController": "XInputSwitch",
    "SteamController": "SteamController", "SteamControllerV2": "SteamController",
    "SteamControllerNeptune": "SteamDeck", "SteamControllerTriton": "SteamTriton",
    # (Nothing is done for these by their kind.)
    "UnknownNonSteamController": "Unknown", "AppleController": "Unknown", "AndroidController": "Unknown",
    "SwitchJoyConLeft": "Unknown", "SwitchJoyConRight": "Unknown", "SwitchJoyConPair": "Unknown", "MobileTouch": "Unknown",
}
source = (joystick / "controller_list.h").read_text()
rows = re.findall(
    r"^\s*\{\s*MAKE_CONTROLLER_ID\s*\(\s*0[xX](\w+),\s*0[xX](\w+)\s*\),\s*k_eControllerType_(\w+),\s*"
    r'(?:NULL|"([^"]*)")\s*\}',
    source, re.M)
same("controllers", len(rows), len(re.findall(r"^\s*\{\s*MAKE_CONTROLLER_ID", source, re.M)))
if new := {kind for _, _, kind, _ in rows} - KINDS.keys():
    sys.exit(f"controllers: the kinds {', '.join(sorted(new))}")
controllers = {}
for vendor, product, kind, name in rows:
    left_out["controllers listed again"] += usb_id(vendor, product) in controllers
    controllers.setdefault(usb_id(vendor, product), (KINDS[kind], text(name or None)))
write("devices/controllers", "The controllers known, in order", "controller_list.h", f"""use crate::platform::desktop::devices::{{Kind::{{self, *}}, UsbId}};

pub static CONTROLLERS: &[(UsbId, Kind, Option<&str>)] = &[
{''.join(f"    ({id}, {kind}, {name}),{chr(10)}" for id, (kind, name) in sorted(controllers.items()))}];
""")

# The lists of devices with something particular about them.
LISTS = {
    "old_xboxone_controllers": ("OLD_XBOX_ONE", "Xbox One controllers from before the share button"),
    "blacklist_devices": ("NO_JOYSTICK", "Devices that say they are joysticks and are none"),
    "gamecube_devices": ("GAMECUBE", "GameCube controllers, and pads made like them"),
    "rog_gamepad_mice": ("ROG_MICE", "Mice that say they are joysticks too"),
    "wheel_devices": ("WHEELS", "Wheels"),
    "zero_centered_devices": ("ZERO_CENTERED", "Joysticks whose every axis rests at 0"),
}
UNUSED = {"arcadestick_devices", "flightstick_devices", "throttle_devices"}
source = (joystick / "SDL_joystick.c").read_text()
count, body = 0, "use crate::platform::desktop::devices::UsbId;\n"
for name, rows in re.findall(r"static Uint32 initial_(\w+)\[\] = \{(.*?)\n\};", source, re.S):
    ids = re.findall(r"^\s*MAKE_VIDPID\(0x(\w+), 0x(\w+)\)", rows, re.M)
    count += len(ids)
    if name in UNUSED:
        left_out[name] = len(ids)
        continue
    list, what = LISTS.pop(name)
    body += f"\n/// {what}.\npub static {list}: &[UsbId] = &[\n" + "".join(f"    {usb_id(*id)},\n" for id in ids) + "];\n"
same("devices", count, len(re.findall(r"^\s*MAKE_VIDPID\(", source, re.M)))
if LISTS:
    sys.exit(f"devices: no {', '.join(LISTS)}")
write("devices/lists", "Devices with something particular about them", "SDL_joystick.c", body)

# Who makes controllers with Xbox's protocols, which one tells by its USB interface.
source = (joystick / "hidapi/SDL_hidapijoystick.c").read_text()
makers = [re.findall(r"^\s*0x(\w+),", rows, re.M) for rows in re.findall(r"SUPPORTED_VENDORS\[\] = \{(.*?)\};", source, re.S)]
if len(makers) != 2:
    sys.exit(f"makers: {len(makers)} lists")
same("makers", sum(map(len, makers)), len(re.findall(r"^\s*0x\w+,", source, re.M)))
write("devices/makers", "Whose controllers may speak Xbox's protocols", "SDL_hidapijoystick.c", "\n".join(
    f"/// The {console}'s.\npub static {list}: &[u16] = &[{', '.join(f'0x{id.lower()}' for id in ids)}];\n"
    for console, list, ids in zip(("Xbox 360", "Xbox One"), ("XBOX_360", "XBOX_ONE"), makers)))

# The vendors', products' and usages' names.
source = (joystick / "usb_ids.h").read_text()
ids = re.findall(r"^#define (\w+)[ \t]+(0[xX][0-9a-fA-F]+)", source, re.M)
same("ids", len(ids), len(re.findall(r"^#define \w+[ \t]+\S", source, re.M)))
names = {}
for name, value in ids:
    left_out["ids said again"] += name in names
    if names.setdefault(name, value) != value:
        sys.exit(f"ids: {name} is both {names[name]} and {value}")
write("ids", "Vendors, products and usages by name", "usb_ids.h", "#![allow(dead_code)]\n\n" + "".join(
    f"pub const {name.removeprefix('USB_')}: u16 = {value.lower()};\n" for name, value in names.items()))

print("left out:")
for what, count in left_out.items():
    if count:
        print(f"  {what}: {count}")
