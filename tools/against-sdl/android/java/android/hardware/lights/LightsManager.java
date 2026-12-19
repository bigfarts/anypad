package android.hardware.lights;

import android.util.Log;
import java.util.ArrayList;
import java.util.List;

public class LightsManager {
    public final ArrayList<Light> lights = new ArrayList<>();

    public List<Light> getLights() { return lights; }
    public LightsSession openSession() { return new LightsSession(); }

    public static class LightsSession implements AutoCloseable {
        public void requestLights(LightsRequest request) { Log.did(String.format("light %06x", request.color & 0xffffff)); }
        public void close() {}
    }
}
