package org.libsdl.app;

import android.hardware.lights.Light;
import android.os.Build;
import android.util.Log;
import android.view.InputDevice;
import android.view.MotionEvent;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;

/**
 * What SDL makes of Android's gamepads: it says so after every line it is told. SDL's own classes for controllers are
 * here, with as much of Android's as they use, whose devices are what the lines say (src/platform/android/against_sdl.rs).
 * anypad's own is here too, and does as it is told with the same devices.
 */
public class Oracle {
    static native boolean start();
    static native void sdk(int is);
    static native void answer();
    static native void about();
    static native void print();
    static native void ask(String what);

    /**
     * `pad`, the version of Android, its name, descriptor, vendor, product and sources, the keys it has, its axes (each
     * its number, its source, and its least and its most), how many motors it has, and what else: l a light, a an
     * accelerometer, g a gyroscope.
     */
    static void attach(String[] fields) {
        Build.VERSION.SDK_INT = Integer.parseInt(fields[1]);
        sdk(Build.VERSION.SDK_INT);
        InputDevice device = new InputDevice();
        device.name = fields[2];
        device.descriptor = fields[3];
        device.vendor = Integer.parseInt(fields[4]);
        device.product = Integer.parseInt(fields[5]);
        device.sources = Integer.parseInt(fields[6]);
        for (String key : fields[7].split(" ")) {
            if (!key.isEmpty()) device.keys.add(Integer.parseInt(key));
        }
        for (String range : fields[8].split(" ")) {
            if (range.isEmpty()) continue;
            String[] numbers = range.split(":");
            device.ranges.add(new InputDevice.MotionRange(Integer.parseInt(numbers[0]), Integer.parseInt(numbers[1]), Float.parseFloat(numbers[2]), Float.parseFloat(numbers[3])));
        }
        device.motors(Integer.parseInt(fields[9]));
        if (fields[10].contains("l")) device.lights.lights.add(new Light(true));
        device.sensors.accelerometer = fields[10].contains("a");
        device.sensors.gyroscope = fields[10].contains("g");
        InputDevice.attached = device;
    }

    /** Have anypad's do something, by its name, with numbers, or its one argument that is an array of them. */
    static Object ours(String name, int[] numbers) throws Exception {
        for (Method method : Class.forName("anypad.Gamepads").getDeclaredMethods()) {
            if (!method.getName().equals(name)) continue;
            method.setAccessible(true);
            Class<?>[] kinds = method.getParameterTypes();
            if (kinds.length == 1) return method.invoke(null, InputDevice.ID);
            return method.invoke(null, InputDevice.ID, kinds[1] == int[].class ? numbers : kinds[1] == boolean.class ? (Object) (numbers[0] != 0) : (Object) numbers[0]);
        }
        throw new IllegalArgumentException(name);
    }

    static void say(String what) {
        System.out.println(what);
        System.out.flush();
    }

    public static void main(String[] arguments) throws Exception {
        System.load(arguments[0]);
        // (It picks what shakes motors by the version there is now, which looks at the version again.)
        Build.VERSION.SDK_INT = 35;
        SDLControllerManager.initialize();
        if (!start()) System.exit(1);
        BufferedReader lines = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        for (String line; (line = lines.readLine()) != null; ) {
            String[] fields = line.split("\t", -1);
            switch (fields[0]) {
                case "pad":
                    attach(fields);
                    SDLControllerManager.pollInputDevices();
                    break;
                case "gone":
                    InputDevice.attached = null;
                    SDLControllerManager.pollInputDevices();
                    break;
                // (As SDLActivity.handleKeyEvent has it, which is for all that an activity does.)
                case "key":
                    int key = Integer.parseInt(fields[1]), scan = Integer.parseInt(fields[2]);
                    if (SDLControllerManager.isDeviceSDLJoystick(InputDevice.ID)) {
                        if (fields[3].equals("1")) SDLControllerManager.onNativePadDown(InputDevice.ID, key, scan);
                        else SDLControllerManager.onNativePadUp(InputDevice.ID, key, scan);
                    }
                    break;
                case "set":
                    MotionEvent event = new MotionEvent();
                    for (int at = 1; at < fields.length; ++at) {
                        String[] two = fields[at].split(":");
                        event.axes[Integer.parseInt(two[0])] = Float.parseFloat(two[1]);
                    }
                    SDLControllerManager.handleJoystickMotionEvent(event);
                    break;
                case "about":
                    about();
                    continue;
                case "i":
                    print();
                    continue;
                // What has been done to it since the last time this was asked.
                case "did":
                    say(Log.did());
                    continue;
                // What one of its sensors feels, whoever listens to it.
                case "feel":
                    InputDevice.attached.sensors.feel(Integer.parseInt(fields[1]), Long.parseLong(fields[2]),
                        new float[] {Float.parseFloat(fields[3]), Float.parseFloat(fields[4]), Float.parseFloat(fields[5])});
                    break;
                // Something of SDL's gamepad, as state.h has it.
                case "ask":
                    ask(fields[1]);
                    break;
                case "ours":
                    int[] numbers = new int[fields.length - 2];
                    for (int at = 0; at < numbers.length; ++at) numbers[at] = Integer.parseInt(fields[2 + at]);
                    Log.did();
                    Object says = ours(fields[1], numbers);
                    say(says == null ? Log.did() : java.util.Arrays.toString((int[]) says));
                    continue;
                default:
                    throw new IllegalArgumentException(line);
            }
            answer();
        }
    }
}
