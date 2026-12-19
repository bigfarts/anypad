package android.os;

import android.util.Log;

public class Vibrator {
    private final int number;

    Vibrator(int number) { this.number = number; }

    public void vibrate(VibrationEffect effect) { Log.did("motor " + number + " " + effect.strength + " " + effect.length); }
    public void cancel() { Log.did("motor " + number + " off"); }
}
