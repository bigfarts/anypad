package android.hardware.lights;

public class Light {
    private final boolean rgb;

    public Light(boolean rgb) { this.rgb = rgb; }

    public boolean hasRgbControl() { return rgb; }
}
