#!/bin/sh
# Build the program that says what SDL makes of a system's own devices:
#   tools/against-sdl/build-systems.sh <evdev, macos, windows, browser or android> <an SDL source folder> <a folder it was built in for that system, with libSDL3.a> <that system's compiler> <its ar> <the program to make>
# (For Linux, CMake's SDL_UNIX_CONSOLE_BUILD makes one that needs no display.) Then, with it as ANYPAD_ORACLE:
#   tools/in-linux.sh ... evdev::against_sdl --ignored --nocapture
#   DYLD_INSERT_LIBRARIES=$ANYPAD_ORACLE.dylib cargo test macos::against_sdl -- --ignored --nocapture
# A browser's and Android's are made of SDL for macOS, and asked by:
#   cargo test web::against_sdl -- --ignored --nocapture
#   cargo test android::against_sdl -- --ignored --nocapture
# Android's needs a JDK, Kotlin's compiler, and ANDROID_JAR to be the android.jar of its SDK.
# Windows's is an .exe, and the two libraries it and the tests need are made beside it. (tools/in-wine.sh has the rest.)
set -e
system=$1 sdl=$2 built=$3 cc=$4 ar=$5 out=$6 here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
config=$(dirname "$(find "$built" -name SDL_build_config.h | head -1)")
case $system in
    evdev) program="$here/evdev.c"; libraries="-lm -lpthread -ldl" ;;
    macos)
        program="$here/macos.m $out.dylib"
        libraries="-fobjc-arc -framework GameController -framework Foundation -framework IOKit -framework CoreHaptics -framework ForceFeedback -framework Cocoa -framework Carbon -framework Metal -framework QuartzCore -framework CoreAudio -framework AudioToolbox -framework AVFoundation -framework CoreMedia -framework CoreVideo -framework UniformTypeIdentifiers"
        "$cc" -O1 -w -dynamiclib -fobjc-arc "$here/macos/made-up.m" -install_name "$out.dylib" -framework Foundation -framework GameController -framework CoreHaptics -framework ForceFeedback -framework IOKit -o "$out.dylib"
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
    android)
        program="$here/android/android.c"
        libraries="-shared $(sed -n '/^    macos)/,/;;/s/.*libraries="-fobjc-arc \(.*\)"/\1/p' "$0")"
        ;;
    *) echo "evdev, macos, windows, browser or android, not $system" >&2; exit 1 ;;
esac
# (SDL has the guide button held for a quarter of a second at least, which isn't done here.)
cat "$built/libSDL3.a" > "$work/libSDL3.a"; "$ar" d "$work/libSDL3.a" SDL_gamepad.c.o
sed 's/\(#define SDL_MINIMUM_GUIDE_BUTTON_DELAY_MS\).*/\1 0/' "$sdl/src/joystick/SDL_gamepad.c" > "$work/SDL_gamepad.c"
parts= folders=
if [ $system = browser ] || [ $system = android ]; then
    # (It is built as if for that system: none of this one's joysticks, and none of its mappings.)
    folder=$system driver=ANDROID
    if [ $system = browser ]; then folder=emscripten driver=EMSCRIPTEN; fi
    sed -E -e 's/#define SDL_JOYSTICK_(HIDAPI|IOKIT|MFI|VIRTUAL) 1//' \
        -e "s/#include <SDL3\/SDL_platform_defines.h>/&\n#undef SDL_PLATFORM_MACOS\n#undef SDL_PLATFORM_APPLE\n#define SDL_JOYSTICK_$driver 1/" \
        "$config/SDL_build_config.h" > "$work/SDL_build_config.h"
    config=$work
    cp "$sdl/src/joystick/SDL_joystick.c" "$sdl/src/joystick/$folder/SDL_sysjoystick.c" "$work"
    parts="SDL_joystick SDL_sysjoystick"
    folders="-I $here/browser -I $sdl/src/joystick/$folder"
    "$ar" d "$work/libSDL3.a" SDL_joystick.c.o
fi
if [ $system = android ]; then
    # (What SDL has for Android only in its gamepads is for its mappings.)
    sed -i.was 's/#include "SDL_internal.h"/&\n#define SDL_PLATFORM_ANDROID 1\n#define SDL_GetAndroidSDKVersion android_version\nint android_version(void);\nconst char *SDL_GetAndroidInternalStoragePath(void);/' "$work/SDL_gamepad.c"
    mkdir -p "$work/android" "$work/src/joystick/android" "$work/src/core/android" "$out.classes"
    # (Its driver looks for this one from where it is in SDL.)
    cp "$here/android/include/SDL_android.h" "$work/src/core/android/"
    folders="-I $work -I $work/src/joystick/android -I $sdl/src/joystick/android -I $here/android/include"
    javap -constants -cp "$ANDROID_JAR" android.view.KeyEvent | sed -n 's/.*int KEYCODE_\([A-Z0-9_]*\) = \([0-9]*\);/#define AKEYCODE_\1 \2/p' > "$work/android/keycodes.h"
    # Its classes are SDL's own, made with the real SDK. What they find when they run is this folder's.
    javac -nowarn -cp "$ANDROID_JAR" -d "$work/classes" "$sdl"/android-project/app/src/main/java/org/libsdl/app/*.java 2> /dev/null
    (cd "$here/android/java" && javac -nowarn -cp "$work/classes" -d "$out.classes" $(find . -name '*.java'))
    cp "$work"/classes/org/libsdl/app/SDL*ontrollerManager*.class "$work"/classes/org/libsdl/app/SDLJoy*.class "$work"/classes/org/libsdl/app/SDLHaptic*.class \
        "$work"/classes/org/libsdl/app/SDLSensor*.class "$out.classes/org/libsdl/app/"
    # (And this library's own, to do with them what it does.)
    kotlinc "$here/../../android/anypad/Gamepads.kt" -cp "$ANDROID_JAR" -include-runtime -d "$out.jar"
    java=$(java -XshowSettings:properties -version 2>&1 | sed -n 's/ *java.home = //p')
    program="-I $java/include -I $java/include/darwin $program" libraries="$libraries -undefined dynamic_lookup"
    printf '#!/bin/sh\nexec java --enable-native-access=ALL-UNNAMED -cp "%s.classes:%s.jar" org.libsdl.app.Oracle "%s.dylib"\n' "$out" "$out" "$out" > "$out"
    chmod +x "$out"
    out=$out.dylib
fi
set -- -O1 -w -DUSING_GENERATED_CONFIG_H -I "$here" $folders -I "$config" -I "$sdl/include" -I "$sdl/src" -I "$sdl/src/joystick"
"$cc" "$@" -c "$work/SDL_gamepad.c" -o "$work/SDL_gamepad.o"
for part in $parts; do
    "$cc" "$@" -c "$work/$part.c" -o "$work/part-$part.o"
done
"$cc" "$@" $program "$work/SDL_gamepad.o" $(find "$work" -name "part-*.o") "$work/libSDL3.a" $libraries -o "$out"
