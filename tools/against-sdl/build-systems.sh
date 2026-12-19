#!/bin/sh
# Build the program that says what SDL makes of a system's own devices:
#   tools/against-sdl/build-systems.sh <evdev, macos, windows or browser> <an SDL source folder> <a folder it was built in for that system, with libSDL3.a> <that system's compiler> <its ar> <the program to make>
# (For Linux, CMake's SDL_UNIX_CONSOLE_BUILD makes one that needs no display.) Then, with it as ANYPAD_ORACLE:
#   tools/in-linux.sh ... evdev::against_sdl --ignored --nocapture
#   cargo test macos::against_sdl -- --ignored --nocapture
# A browser's is made of SDL for macOS, and asked by:
#   cargo test web::against_sdl -- --ignored --nocapture
# Windows's is an .exe, and the two libraries it and the tests need are made beside it. (tools/in-wine.sh has the rest.)
set -e
system=$1 sdl=$2 built=$3 cc=$4 ar=$5 out=$6 here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
config=$(dirname "$(find "$built" -name SDL_build_config.h | head -1)")
case $system in
    evdev) program="$here/evdev.c"; libraries="-lm -lpthread -ldl" ;;
    macos)
        program="$here/macos.m"
        libraries="-fobjc-arc -framework GameController -framework Foundation -framework IOKit -framework CoreHaptics -framework ForceFeedback -framework Cocoa -framework Carbon -framework Metal -framework QuartzCore -framework CoreAudio -framework AudioToolbox -framework AVFoundation -framework CoreMedia -framework CoreVideo -framework UniformTypeIdentifiers"
        ;;
    windows)
        program="$here/windows.c"
        libraries="-static -lsetupapi -lwinmm -limm32 -lversion -lole32 -loleaut32 -lgdi32 -luser32 -ladvapi32 -lshell32 -luuid -ldxguid"
        beside=$(dirname "$out")
        "$cc" -O1 -w -shared -static "$here/windows/dinput8.c" -ldxguid -luuid -luser32 -o "$beside/dinput8.dll"
        "$cc" -O1 -w -shared -static "$here/windows/xinput1_4.c" "$here/windows/xinput1_4.def" -o "$beside/xinput1_4.dll"
        ;;
    browser)
        program="$here/browser.m"
        libraries="-fobjc-arc -framework JavaScriptCore $(sed -n '/^    macos)/,/;;/s/.*libraries="-fobjc-arc \(.*\)"/\1/p' "$0")"
        ;;
    *) echo "evdev, macos, windows or browser, not $system" >&2; exit 1 ;;
esac
# (SDL has the guide button held for a quarter of a second at least, which isn't done here.)
cat "$built/libSDL3.a" > "$work/libSDL3.a"; "$ar" d "$work/libSDL3.a" SDL_gamepad.c.o
sed 's/\(#define SDL_MINIMUM_GUIDE_BUTTON_DELAY_MS\).*/\1 0/' "$sdl/src/joystick/SDL_gamepad.c" > "$work/SDL_gamepad.c"
parts=
if [ $system = browser ]; then
    # (It is built as if for the browser: none of this system's joysticks, and none of its mappings.)
    sed -e 's/#define SDL_JOYSTICK_\(HIDAPI\|IOKIT\|MFI\|VIRTUAL\) 1//' \
        -e 's/#include <SDL3\/SDL_platform_defines.h>/&\n#undef SDL_PLATFORM_MACOS\n#undef SDL_PLATFORM_APPLE\n#define SDL_JOYSTICK_EMSCRIPTEN 1/' \
        "$config/SDL_build_config.h" > "$work/SDL_build_config.h"
    config=$work
    parts="joystick/SDL_joystick.c joystick/emscripten/SDL_sysjoystick.c"
    "$ar" d "$work/libSDL3.a" SDL_joystick.c.o
fi
set -- -O1 -w -DUSING_GENERATED_CONFIG_H -I "$here/browser" -I "$config" -I "$sdl/include" -I "$sdl/src" -I "$sdl/src/joystick"
"$cc" "$@" -c "$work/SDL_gamepad.c" -o "$work/SDL_gamepad.o"
for part in $parts; do
    "$cc" "$@" -c "$sdl/src/$part" -o "$work/part-$(echo "$part" | tr / -).o"
done
"$cc" "$@" "$program" "$work/SDL_gamepad.o" $(find "$work" -name "part-*.o") "$work/libSDL3.a" $libraries -o "$out"
