#!/bin/sh
# Build the program that says what SDL makes of Linux's event devices:
#   tools/against-sdl/build-evdev.sh <an SDL source folder> <a folder it was built in for Linux, with libSDL3.a> <that Linux's compiler> <its ar> <the program to make>
# (CMake's SDL_UNIX_CONSOLE_BUILD makes one that needs no display.) Then:
#   ANYPAD_ORACLE=<the program> tools/in-linux.sh ... evdev::against_sdl --ignored --nocapture
set -e
sdl=$1 built=$2 cc=$3 ar=$4 out=$5 here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
config=$(dirname "$(find "$built" -name SDL_build_config.h | head -1)")
# (SDL has the guide button held for a quarter of a second at least, which isn't done here.)
cp "$built/libSDL3.a" "$work/libSDL3.a"; "$ar" d "$work/libSDL3.a" "$("$ar" t "$work/libSDL3.a" | grep -x "SDL_gamepad.c.o")"
sed 's/\(#define SDL_MINIMUM_GUIDE_BUTTON_DELAY_MS\).*/\1 0/' "$sdl/src/joystick/SDL_gamepad.c" > "$work/SDL_gamepad.c"
"$cc" -O1 -w -DUSING_GENERATED_CONFIG_H -I "$config" -I "$sdl/include" -I "$sdl/src" -I "$sdl/src/joystick" "$here/evdev.c" "$work/SDL_gamepad.c" \
    "$work/libSDL3.a" -lm -lpthread -ldl -o "$out"
