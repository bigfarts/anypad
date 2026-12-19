#!/usr/bin/env python3
"""Bring SDL's controller data into data/ and src/platform/desktop/ids.rs: tools/import-sdl.py <an SDL source folder>

Every table is counted twice, by its rows as parsed and by its raw lines, and a difference stops the import.
"""
import pathlib, re, sys

sdl = pathlib.Path(sys.argv[1])
root = pathlib.Path(__file__).resolve().parent.parent
joystick = sdl / "src/joystick"
version = ".".join(
    re.search(rf"#define SDL_{part}_VERSION\s+(\d+)", (sdl / "include/SDL3/SDL_version.h").read_text())[1]
    for part in ("MAJOR", "MINOR", "MICRO")
)


def note(mark, what, file):
    return f"{mark} {what}: SDL {version}'s {file}, changed into this form by tools/import-sdl.py (LICENSE-SDL.txt).\n"


def same(what, parsed, raw):
    if parsed != raw:
        sys.exit(f"{what}: parsed {parsed} of {raw}")
    print(f"{what}: {parsed}")


# The mapping database: a file for each system this library reads through a mapping.
SECTIONS = {
    "ifdef SDL_JOYSTICK_WGI": "wgi",
    "ifdef SDL_JOYSTICK_DINPUT": "dinput",
    "ifdef SDL_PLATFORM_MACOS": "macos",
    "ifdef SDL_JOYSTICK_MFI": "mfi",
    "if defined(SDL_JOYSTICK_LINUX) || defined(SDL_PLATFORM_OPENBSD)": "linux",
}
lines = (joystick / "SDL_gamepad_db.h").read_text().splitlines()
sections, stack = {}, []
for line in map(str.strip, lines):
    if m := re.match(r"#\s*(if\w*)\s*(.*)", line):
        stack.append(f"{m[1]} {m[2]}")
    elif re.match(r"#\s*(else|elif)", line):
        sys.exit(f"mappings: an unexpected {line}")
    elif re.match(r"#\s*endif", line):
        stack.pop()
    elif m := re.match(r'"(.*)",?\s*(//.*|/\*.*)?$', line):
        sections.setdefault(" && ".join(stack), []).append(m[1])
same("mappings", sum(map(len, sections.values())), sum(l.strip().startswith('"') for l in lines))
for section, name in SECTIONS.items():
    body = "\n".join(sections.pop(section))
    (root / f"data/mappings/{name}.txt").write_text(note("#", "Mappings", "SDL_gamepad_db.h") + body + "\n")
print("  left out:", ", ".join(f"{s.split('_')[-1]} ({len(m)})" for s, m in sections.items()))

# The controllers' types, in SDL's order: the first row for a device is the one that counts.
text = (joystick / "controller_list.h").read_text()
rows = re.findall(
    r"^\s*\{\s*MAKE_CONTROLLER_ID\s*\(\s*0[xX](\w+),\s*0[xX](\w+)\s*\),\s*k_eControllerType_(\w+),\s*"
    r'(?:NULL|"([^"]*)")\s*\}',
    text, re.M)
same("controllers", len(rows), len(re.findall(r"^\s*\{\s*MAKE_CONTROLLER_ID", text, re.M)))
(root / "data/controllers.txt").write_text(
    note("#", "Vendor, product, type and name", "controller_list.h")
    + "".join(f"{int(v, 16):04x} {int(p, 16):04x} {kind} {name}".rstrip() + "\n" for v, p, kind, name in rows))

# The lists of devices with something particular about them.
text = (joystick / "SDL_joystick.c").read_text()
out = note("#", "Devices by what is particular about them", "SDL_joystick.c")
count = 0
for name, body in re.findall(r"static Uint32 initial_(\w+)\[\] = \{(.*?)\n\};", text, re.S):
    out += f"[{name}]\n"
    for v, p in re.findall(r"^\s*MAKE_VIDPID\(0x(\w+), 0x(\w+)\)", body, re.M):
        out += f"{int(v, 16):04x} {int(p, 16):04x}\n"
        count += 1
same("devices", count, len(re.findall(r"^\s*MAKE_VIDPID\(", text, re.M)))
(root / "data/devices.txt").write_text(out)

# The vendors', products' and usages' names.
text = (joystick / "usb_ids.h").read_text()
ids = re.findall(r"^#define (\w+)[ \t]+(0[xX][0-9a-fA-F]+)", text, re.M)
same("ids", len(ids), len(re.findall(r"^#define \w+[ \t]+\S", text, re.M)))
names = {}
for name, value in ids:
    # (SDL says one of them twice.)
    if names.setdefault(name, value) != value:
        sys.exit(f"ids: {name} is both {names[name]} and {value}")
(root / "src/platform/desktop/ids.rs").write_text(
    note("//!", "Vendors, products and usages by name", "usb_ids.h")
    + "#![allow(dead_code)]\n\n"
    + "".join(f"pub const {name.removeprefix('USB_')}: u16 = {value.lower()};\n" for name, value in names.items()))
