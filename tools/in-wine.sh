#!/bin/sh
# Run the tests for Windows in Wine, with the made-up libraries that tools/against-sdl/build-systems.sh makes:
#   tools/in-wine.sh <wine and its options> <the SDL program it made, or ""> <the test binary> [<its arguments>...]
# The binary is from
#   cargo test --lib --no-run --target x86_64-pc-windows-gnu
# (CrossOver's wine has to be told of the libraries by an option too: --dll dinput8,xinput1_4=n.)
set -e
wine=$1 oracle=$2 binary=$3; shift 3
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
# (Of a file that has only just been linked, macOS's cp may leave parts out.)
cat "$binary" > "$work/tests.exe"
if [ -n "$oracle" ]; then
    for file in "$(dirname "$oracle")"/*.dll; do cat "$file" > "$work/$(basename "$file")"; done
    cat "$oracle" > "$work/oracle.exe"
    export ANYPAD_ORACLE=oracle.exe WINEDLLOVERRIDES="dinput8,xinput1_4=n"
fi
cd "$work"
WINEDEBUG=${WINEDEBUG:--all} $wine "$work/tests.exe" "$@"
