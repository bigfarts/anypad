package android.hardware.lights;

public class LightState {
    int color;

    public static class Builder {
        private final LightState state = new LightState();

        public Builder setColor(int color) {
            state.color = color;
            return this;
        }
        public LightState build() { return state; }
    }
}
