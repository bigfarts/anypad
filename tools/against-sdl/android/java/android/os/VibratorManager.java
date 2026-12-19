package android.os;

public class VibratorManager {
    private Vibrator[] motors = {};

    public void count(int count) {
        motors = new Vibrator[count];
        for (int at = 0; at < count; ++at) motors[at] = new Vibrator(at);
    }

    public int[] getVibratorIds() {
        int[] ids = new int[motors.length];
        for (int at = 0; at < ids.length; ++at) ids[at] = at;
        return ids;
    }
    public Vibrator getVibrator(int id) { return motors[id]; }
}
