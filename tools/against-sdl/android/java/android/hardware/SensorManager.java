package android.hardware;

import android.os.Handler;
import android.util.Log;

public class SensorManager {
    public boolean accelerometer, gyroscope;
    public SensorEventListener listener;

    public Sensor getDefaultSensor(int type) { return (type == 1 && accelerometer) || (type == 4 && gyroscope) ? new Sensor(type) : null; }
    public boolean registerListener(SensorEventListener listener, Sensor sensor, int period, Handler handler) {
        this.listener = listener;
        Log.did("sensor " + sensor.type + " on");
        return true;
    }
    public void unregisterListener(SensorEventListener listener, Sensor sensor) { Log.did("sensor " + sensor.type + " off"); }
}
