package android.view;

public class MotionEvent extends InputEvent {
    public final float[] axes = new float[64];

    public int getActionIndex() { return 0; }
    public int getActionMasked() { return 2; }
    public float getAxisValue(int axis, int pointer) { return axes[axis]; }
}
