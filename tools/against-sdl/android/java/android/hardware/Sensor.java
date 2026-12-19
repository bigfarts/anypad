package android.hardware;

public class Sensor {
    final int type;

    Sensor(int type) { this.type = type; }

    public int getType() { return type; }
}
