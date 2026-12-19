package android.hardware.lights;

public class LightsRequest {
    int color;

    public static class Builder {
        private final LightsRequest request = new LightsRequest();

        public Builder addLight(Light light, LightState state) {
            request.color = state.color;
            return this;
        }
        public LightsRequest build() { return request; }
    }
}
