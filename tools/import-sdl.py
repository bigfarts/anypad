#!/usr/bin/env python3
"""Make the tables of devices and mappings from SDL's: tools/import-sdl.py <an SDL source folder>

Every table is counted twice, by its rows as read and by its raw lines. A difference stops the import, and so does
anything in a row that isn't known here. What is left out on purpose is printed.
"""
import pathlib, re, sys
from collections import Counter

sdl = pathlib.Path(sys.argv[1])
out = pathlib.Path(__file__).resolve().parent.parent / "src"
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


def rows_of(what, source, row):
    """Every row that matches, with what SDL says of it: the comment beside it, or the lines right above it."""
    rows, above, beside = [], [], 0
    for line in source.splitlines():
        if m := re.match(row, line):
            comment = re.fullmatch(r"\s*(?://\s*(.*?)|/\*\s*(.*?)\s*\*/)?\s*", line[m.end():])
            if not comment:
                sys.exit(f"{what}: what is after {line}")
            comment = " ".join((comment[1] or comment[2] or "").split())
            beside += comment != ""
            rows.append((m.groups(), [], comment) if comment else (m.groups(), above, ""))
            above = []
        elif m := re.match(r"\s*//+\s*(.*?)\s*$", line):
            above.append(m[1])
        else:
            above = []
    same(what, len(rows), len(re.findall(row, source, re.M)))
    same(f"{what}' comments", beside, len(re.findall(row + r"[ \t]*(?://|/\*)[ \t]*\S", source, re.M)))
    return rows


def commented(row, above, beside, indent="    "):
    """A row of a table with what SDL says of it."""
    return "".join(f"{indent}// {line}\n" for line in above) + f"{indent}{row}" + (f" // {beside}" if beside else "") + "\n"


def text(name):
    return "None" if name is None else 'Some("' + name.replace("\\", "\\\\").replace('"', '\\"') + '")'


# The mapping database: a table for each interface this library reads through a mapping, with its system.
TABLES = {
    "ifdef SDL_JOYSTICK_DINPUT": ("platform/windows", "DIRECT_INPUT", "DirectInput's"),
    "ifdef SDL_JOYSTICK_XINPUT": ("platform/windows", "XINPUT", "XInput's, which is the same for every one"),
    "ifdef SDL_PLATFORM_MACOS": ("platform/macos", "IOKIT", "IOKit's"),
    "ifdef SDL_JOYSTICK_MFI": ("platform/apple", "GAME_CONTROLLER", "GameController's"),
    "ifdef SDL_JOYSTICK_EMSCRIPTEN": ("platform/web", "STANDARD", "The one every gamepad has that has none of its own"),
    "ifdef SDL_PLATFORM_ANDROID": ("platform/android", "ANDROID", "Android's"),
    "if defined(SDL_JOYSTICK_LINUX) || defined(SDL_PLATFORM_OPENBSD)": ("platform/linux", "EVDEV", "evdev's"),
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
    "lefttrigger": "LeftTrigger", "righttrigger": "RightTrigger",
}
SPANS = {"": "Whole", "+": "Upper", "-": "Lower"}
HATS = {"1": "UP", "2": "RIGHT", "4": "DOWN", "8": "LEFT"}
# Buttons are named by where they are, which is what SDL does too unless a game asks for their labels.
BY_PLACE = "!SDL_GAMECONTROLLER_USE_BUTTON_LABELS:=1"
# A GameCube controller's are by its labels unless it is said: its B is on the left, and its X on the right.
GAMECUBE = {
    (int(vendor, 16), int(product, 16))
    for rows in re.findall(r"initial_gamecube_devices\[\] = \{(.*?)\n\};", (joystick / "SDL_joystick.c").read_text(), re.S)
    for vendor, product in re.findall(r"MAKE_VIDPID\(0x(\w+), 0x(\w+)\)", rows)
}
BY_GAMECUBES_LABELS = {"b": "x", "x": "b"}
if not GAMECUBE:
    sys.exit("mappings: no GameCube controllers")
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
    # (One for all there are has no id.)
    digits = "0" * 32 if digits in ("xinput", "default") else digits
    if not re.fullmatch(r"[0-9a-f]{32,}", digits):
        sys.exit(f"mappings: no id in {row}")
    left_out["ids with digits too many, which SDL doesn't read"] += len(digits) > 32
    digits = digits[:32]
    # (The name's CRC may be in the id. It is kept beside it here.)
    crc, binds = int(digits[6:8] + digits[4:6], 16) or None, []
    digits = digits[:4] + "0000" + digits[8:]
    vendor, product = (int(digits[at + 2:at + 4] + digits[at:at + 2], 16) for at in (8, 16))
    labels = {} if any(field.startswith("hint:") for field in fields) or (vendor, product) not in GAMECUBE else BY_GAMECUBES_LABELS
    left_out["GameCube mappings turned to places"] += bool(labels)
    for what, value in (field.split(":", 1) for field in fields):
        if what == "crc":
            crc = crc or int(value, 16)
        elif what == "hint" and value == BY_PLACE:
            pass
        elif value == "":
            left_out["bindings to nothing"] += 1
        else:
            try:
                bind = f"({output(labels.get(what, what))}, {input(value)})"
            except (AttributeError, KeyError):
                sys.exit(f"mappings: {what}:{value} in {row}")
            if bind not in binds:
                binds.append(bind)
    # What is on its first four buttons. (One without a name has its device's.)
    face = "GameCube" if labels or "GAMECUBE_LABELS" in row else "Nintendo" if "BUTTON_LABELS" in row else None
    made = f"Mapping::nameless(" if name == "*" else f"Mapping::of({text(name)[5:-1]}, "
    made += f"0x{digits}, &[{', '.join(binds)}])"
    made += f".named(0x{crc:04x})" if crc else ""
    made += f".labeled(Labels::{face})" if face else ""
    return (digits, crc), f"    {made},\n"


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
for section, (system, table, what) in list(TABLES.items()):
    # (A few are for some versions of Android only. The older ones' have a table of their own, which comes first there.)
    if older := [row for row in sections[section] if "sdk<=:" in row]:
        last, = {int(last) for row in older for last in re.findall(r"sdk<=:(\d+)", row)}
        since = {int(first) for row in sections[section] for first in re.findall(r"sdk>=:(\d+)", row)}
        if since != {last + 1}:
            sys.exit(f"mappings: for versions to {last}, and from {since}")
        sections[section] = [row for row in sections[section] if row not in older]
        sections["older"] = older
        TABLES["older"] = (system, f"{table}_TO_{last}", f"{what} for version {last} and those before it, which come before the others")
for section, (system, table, what) in TABLES.items():
    rows = {}
    for key, row in (mapping(re.sub(r"sdk[<>]=:\d+,", "", row)) for row in sections.pop(section)):
        # (SDL has the later of two for one device take the earlier's place.)
        left_out["mappings a later one replaces"] += key in rows
        rows[key] = row
    print(f"  {table}: {len(rows)}")
    systems[system] = systems.get(system, "") + f"\n/// {what}.\npub static {table}: &[Mapping] = &[\n{''.join(rows.values())}];\n"
for system, tables in systems.items():
    used = [side for side in ("DOWN", "LEFT", "RIGHT", "UP") if re.search(rf"\b{side}\b", tables)]
    words = ", ".join(sorted([*used, "Input::*", "Mapping", "Output::*", "Span::*"]))
    uses = "use crate::gamepad::Labels;\n" * ("Labels::" in tables)
    write(f"{system}/mappings", "Its devices' mappings", "SDL_gamepad_db.h", f"""use crate::{{Axis::*, Button::*}};
{uses}use crate::mapping::{{{words}}};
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
rows = rows_of("controllers", source,
    r"^\s*\{\s*MAKE_CONTROLLER_ID\s*\(\s*0[xX](\w+),\s*0[xX](\w+)\s*\),\s*k_eControllerType_(\w+),\s*"
    r'(?:NULL|"([^"]*)")\s*\},?')
same("controllers in all", len(rows), len(re.findall(r"^\s*\{\s*MAKE_CONTROLLER_ID", source, re.M)))
if new := {kind for (_, _, kind, _), *_ in rows} - KINDS.keys():
    sys.exit(f"controllers: the kinds {', '.join(sorted(new))}")
controllers = {}
for (vendor, product, kind, name), *said in rows:
    left_out["controllers listed again"] += usb_id(vendor, product) in controllers
    controllers.setdefault(usb_id(vendor, product), (KINDS[kind], text(name or None), said))
write("devices/controllers", "The controllers known, in order", "controller_list.h", f"""use crate::devices::{{Kind::{{self, *}}, UsbId}};

pub static CONTROLLERS: &[(UsbId, Kind, Option<&str>)] = &[
{''.join(commented(f"({id}, {kind}, {name}),", *said) for id, (kind, name, said) in sorted(controllers.items()))}];
""")

# The lists of devices with something particular about them.
LISTS = {
    "old_xboxone_controllers": ("OLD_XBOX_ONE", "Xbox One controllers from before the share button"),
    "blacklist_devices": ("NO_JOYSTICK", "Devices that say they are joysticks and are none"),
    "gamecube_devices": ("GAMECUBE", "GameCube controllers, and pads made like them"),
    "rog_gamepad_mice": ("ROG_MICE", "Mice that say they are joysticks too"),
    "zero_centered_devices": ("ZERO_CENTERED", "Joysticks whose every axis rests at 0"),
}
UNUSED = {"arcadestick_devices", "flightstick_devices", "throttle_devices", "wheel_devices"}
source = (joystick / "SDL_joystick.c").read_text()
count, body = 0, "use crate::devices::UsbId;\n"
for name, rows in re.findall(r"static Uint32 initial_(\w+)\[\] = \{(.*?)\n\};", source, re.S):
    rows = rows_of(name, rows, r"^\s*MAKE_VIDPID\(0x(\w+), 0x(\w+)\),?")
    count += len(rows)
    if name in UNUSED:
        left_out[name] = len(rows)
        continue
    list, what = LISTS.pop(name)
    body += f"\n/// {what}.\npub static {list}: &[UsbId] = &[\n"
    for id, above, beside in rows:
        # (SDL says nothing of some that the controllers' list tells of.)
        if not above and not beside and usb_id(*id) in controllers:
            *_, (above, beside) = controllers[usb_id(*id)]
        body += commented(f"{usb_id(*id)},", above, beside)
    body += "];\n"
same("devices", count, len(re.findall(r"^\s*MAKE_VIDPID\(", source, re.M)))
if LISTS:
    sys.exit(f"devices: no {', '.join(LISTS)}")
write("devices/lists", "Devices with something particular about them", "SDL_joystick.c", body)

# Who makes controllers with Xbox's protocols, which one tells by its USB interface.
source = (joystick / "hidapi/SDL_hidapijoystick.c").read_text()
lists = re.findall(r"SUPPORTED_VENDORS\[\] = \{(.*?)\};", source, re.S)
if len(lists) != 2:
    sys.exit(f"makers: {len(lists)} lists")
makers = [rows_of(f"{console} makers", rows, r"^\s*0x(\w+),") for console, rows in zip(("Xbox 360", "Xbox One"), lists)]
same("makers", sum(map(len, makers)), len(re.findall(r"^\s*0x\w+,", source, re.M)))
write("drivers/makers", "Whose controllers may speak Xbox's protocols", "SDL_hidapijoystick.c", "\n".join(
    f"/// The {console}'s.\npub static {list}: &[u16] = &[\n"
    + "".join(commented(f"0x{id.lower()},", *said) for (id,), *said in rows) + "];\n"
    for console, list, rows in zip(("Xbox 360", "Xbox One"), ("XBOX_360", "XBOX_ONE"), makers)))

# The vendors', products' and usages' names.
source = (joystick / "usb_ids.h").read_text()
rows = rows_of("ids", source, r"^#define (\w+)[ \t]+(0[xX][0-9a-fA-F]+)")
same("ids in all", len(rows), len(re.findall(r"^#define \w+[ \t]+\S", source, re.M)))
names, body = {}, ""
for (name, value), above, beside in rows:
    left_out["ids said again"] += name in names
    if names.setdefault(name, value) != value:
        sys.exit(f"ids: {name} is both {names[name]} and {value}")
    if f" {name.removeprefix('USB_')}:" not in body:
        body += ("\n" if above else "") + commented(f"pub const {name.removeprefix('USB_')}: u16 = {value.lower()};", above, beside, "")
write("devices/ids", "Vendors, products and usages by name", "usb_ids.h", "#![allow(dead_code)]\n\n" + body.lstrip("\n"))

print("left out:")
for what, count in left_out.items():
    if count:
        print(f"  {what}: {count}")
