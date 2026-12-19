package android.os;

public class VibrationEffect {
    long length;
    int strength;

    public static VibrationEffect createOneShot(long length, int strength) {
        VibrationEffect effect = new VibrationEffect();
        effect.length = length;
        effect.strength = strength;
        return effect;
    }
}
