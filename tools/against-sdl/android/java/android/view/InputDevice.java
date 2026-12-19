package android.view;

import android.hardware.SensorManager;
import android.hardware.lights.LightsManager;
import android.os.VibratorManager;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;

public class InputDevice {
    public static final int ID = 7;
    public static InputDevice attached;

    public String name, descriptor;
    public int vendor, product, sources;
    public final HashSet<Integer> keys = new HashSet<>();
    public final ArrayList<MotionRange> ranges = new ArrayList<>();
    public final VibratorManager motors = new VibratorManager();
    public final LightsManager lights = new LightsManager();
    public final SensorManager sensors = new SensorManager();

    public void motors(int count) { motors.count(count); }

    public static int[] getDeviceIds() { return attached == null ? new int[] {} : new int[] {ID}; }
    public static InputDevice getDevice(int id) { return id == ID ? attached : null; }
    public int getSources() { return sources; }
    public String getName() { return name; }
    public String getDescriptor() { return descriptor; }
    public int getVendorId() { return vendor; }
    public int getProductId() { return product; }
    public List<MotionRange> getMotionRanges() { return new ArrayList<>(ranges); }
    public boolean[] hasKeys(int... asked) {
        boolean[] has = new boolean[asked.length];
        for (int at = 0; at < asked.length; ++at) has[at] = keys.contains(asked[at]);
        return has;
    }
    public VibratorManager getVibratorManager() { return motors; }
    public LightsManager getLightsManager() { return lights; }
    public SensorManager getSensorManager() { return sensors; }

    public static final class MotionRange {
        private final int axis, source;
        private final float least, most;

        public MotionRange(int axis, int source, float least, float most) {
            this.axis = axis;
            this.source = source;
            this.least = least;
            this.most = most;
        }

        public int getAxis() { return axis; }
        public int getSource() { return source; }
        public float getMin() { return least; }
        public float getRange() { return most - least; }
    }
}
