#!/bin/sh
# Build the oracle: tools/against-sdl/build.sh <an SDL source folder> <a folder it was built in, with libSDL3.a> <the program to make>
# Then: ANYPAD_ORACLE=<the program> cargo test against_sdl -- --ignored --nocapture
set -e
sdl=$1 built=$2 out=$3 here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
config=$(dirname "$(find "$built" -name SDL_build_config.h | head -1)")
flags="-O1 -w -DUSING_GENERATED_CONFIG_H -I $config -I $sdl/include -I $sdl/src $(pkg-config --cflags libusb-1.0)"
# SDL's clock, its HID and USB devices and its thread for writing make way for the oracle's.
cp "$(find "$built" -name libSDL3.a | head -1)" "$work/libSDL3.a"; chmod u+w "$work/libSDL3.a"
for part in SDL_hidapi.c SDL_hidapi_gip.c SDL_hidapi_luna.c SDL_hidapi_rumble.c SDL_hidapi_shield.c SDL_hidapi_xboxone.c SDL_libusb.c SDL_timer.c; do ar d "$work/libSDL3.a" "$(ar t "$work/libSDL3.a" | grep -x "$part.o")"; done
ranlib "$work/libSDL3.a" 2>/dev/null
clocks=$(for f in GetTicksNS GetTicks DelayNS DelayPrecise Delay; do printf -- "-DSDL_%s_REAL=SDL_%s_LEFT " $f $f; done)
cc $flags $clocks -c "$sdl/src/timer/SDL_timer.c" -o "$work/timer.o"
cc $flags -c "$here/oracle.c" -o "$work/oracle.o"
# Its driver for Xbox One controllers over USB is there on macOS too, where SDL leaves them to the system.
sed 's/defined(SDL_PLATFORM_MACOS) && defined(SDL_JOYSTICK_MFI)/0/' "$sdl/src/joystick/hidapi/SDL_hidapi_gip.c" > "$work/SDL_hidapi_gip.c"
cc $flags -I "$sdl/src/joystick/hidapi" -c "$work/SDL_hidapi_gip.c" -o "$work/gip.o"
# And its driver for those over Bluetooth has the part that is only there on Linux, which says what their reports have.
sed 's/^#ifdef SDL_PLATFORM_LINUX$/#if 1/' "$sdl/src/joystick/hidapi/SDL_hidapi_xboxone.c" > "$work/SDL_hidapi_xboxone.c"
cc $flags -I "$sdl/src/joystick/hidapi" -c "$work/SDL_hidapi_xboxone.c" -o "$work/xboxone.o"
# These two leave out on macOS what doesn't work there.
for part in luna shield; do
    sed 's/^#ifdef SDL_PLATFORM_MACOS$/#if 0/; s/^#ifndef SDL_PLATFORM_MACOS$/#if 1/; s/^#if.*defined(SDL_PLATFORM_MACOS).*$/#if 0/' "$sdl/src/joystick/hidapi/SDL_hidapi_$part.c" > "$work/SDL_hidapi_$part.c"
    cc $flags -I "$sdl/src/joystick/hidapi" -c "$work/SDL_hidapi_$part.c" -o "$work/$part.o"
done
cc "$work/oracle.o" "$work/gip.o" "$work/luna.o" "$work/shield.o" "$work/xboxone.o" "$work/timer.o" "$work/libSDL3.a" $(PKG_CONFIG_PATH=$(dirname "$(find "$built" -name sdl3.pc | head -1)") pkg-config --static --libs-only-other sdl3) \
    -framework Cocoa -framework IOKit -framework ForceFeedback -framework Carbon -framework CoreAudio -framework AudioToolbox \
    -framework AVFoundation -framework CoreMedia -framework CoreVideo -framework GameController -framework CoreHaptics -framework Metal \
    -framework QuartzCore -framework Foundation -framework UniformTypeIdentifiers -liconv -Wl,-undefined,dynamic_lookup -o "$out"
