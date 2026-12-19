package android.util;

import java.util.ArrayList;

public class Log {
    /** What was done to the gamepad. */
    public static final ArrayList<String> done = new ArrayList<>();

    public static void did(String what) { done.add(what); }
    /** All of that since the last. */
    public static String did() {
        String did = String.join(", ", done);
        done.clear();
        return did;
    }
    public static int v(String tag, String text) { return 0; }
    public static int e(String tag, String text) { return 0; }
}
