#!/bin/sh
# Run a test binary in a virtual machine, as root of a Linux of its own:
#   tools/in-linux.sh <kernel> <its modules> <libraries> <busybox> <the binary> [<its arguments>...]
#
# The modules are the folder with modules.dep, and the libraries one with the C library and what the binary needs else.
# (Alpine's linux-lts has the first two, and Debian's libc6, libgcc-s1 and busybox-static the others.) The binary is from
#   cargo test --lib --no-run --target aarch64-unknown-linux-gnu
# ANYPAD_ORACLE is there too, if it is set: the program the comparisons with SDL ask.
set -e
kernel=$1 modules=$2 libraries=$3 busybox=$4 binary=$5; shift 5
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/root/lib" "$work/root/modules" "$work/root/proc" "$work/root/sys" "$work/root/dev" "$work/root/tmp"
cp "$busybox" "$work/root/busybox"; cp -L "$libraries"/*.so* "$work/root/lib/"
# (Of a file that has only just been linked, macOS's cp may leave parts out.)
cat "$binary" > "$work/root/binary"
[ -z "$ANYPAD_ORACLE" ] || { cat "$ANYPAD_ORACLE" > "$work/root/oracle"; chmod +x "$work/root/oracle"; }
# Each module after the ones it needs.
load() {
    line=$(grep -E "/$1\.ko[^:]*:" "$modules/modules.dep") || return 0
    for needed in ${line#*:}; do needed=${needed##*/}; (load "${needed%%.ko*}"); done
    file=${line%%:*}
    [ -e "$work/root/modules/$1.ko" ] && return 0
    gzip -dc "$modules/$file" > "$work/root/modules/$1.ko"; echo "$1" >> "$work/order"
}
for module in usbcore vhci-hcd usbhid hid-generic hid-microsoft hid-steam hid-playstation uhid uinput evdev joydev; do load $module; done
{
    echo '#!/busybox sh'
    echo '/busybox mount -t proc none /proc; /busybox mount -t sysfs none /sys; /busybox mount -t devtmpfs none /dev'
    while read -r module; do echo "/busybox insmod /modules/$module.ko"; done < "$work/order"
    echo '/busybox stty -onlcr < /dev/console'
    printf 'ANYPAD_ORACLE=/oracle RUST_BACKTRACE=1 /binary'; printf " '%s'" "$@"; echo
    # (Setting the console waits till all has been sent, which turning off doesn't.)
    echo 'echo "exit: $?"; /busybox stty sane < /dev/console; /busybox poweroff -f'
} > "$work/root/init"
chmod +x "$work/root/init" "$work/root/busybox" "$work/root/binary"
(cd "$work/root" && find . | cpio -o -H newc 2>/dev/null | gzip -1) > "$work/initramfs"
qemu-system-aarch64 -machine virt -accel hvf -cpu host -smp 4 -m 1024 -nographic -no-reboot -nic none \
    -kernel "$kernel" -initrd "$work/initramfs" -append "console=ttyAMA0 quiet panic=-1" < /dev/null | tee "$work/said"
grep -q '^exit: 0' "$work/said"
