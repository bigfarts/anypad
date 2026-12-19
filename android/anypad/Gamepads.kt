package anypad

import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyEvent
import android.view.MotionEvent

/**
 * Gamepads' input, handed to anypad (src/platform/android.rs) before the rest of the app hears it: the
 * activity gives every key and generic motion event to [take] first.
 */
object Gamepads {
    /** Whether [event] was a gamepad's, which anypad took (the activity then passes it on to nothing else). */
    @JvmStatic
    fun take(event: InputEvent): Boolean = when (event) {
        is KeyEvent -> when (event.action) {
            // (A held key's repeats too: anypad has it held already, and says whether it is a gamepad's.)
            KeyEvent.ACTION_DOWN -> key(event.deviceId, event.keyCode, event.scanCode, true)
            KeyEvent.ACTION_UP -> key(event.deviceId, event.keyCode, event.scanCode, false)
            else -> false
        }
        is MotionEvent -> event.isFromSource(InputDevice.SOURCE_JOYSTICK) && event.actionMasked == MotionEvent.ACTION_MOVE &&
            motion(event.deviceId, FloatArray(AXES) { event.getAxisValue(it) })
        else -> false
    }

    /** How many axes there are, up to the last of the numbered ones. */
    private const val AXES = MotionEvent.AXIS_GENERIC_16 + 1

    /** A key went down or up: whether it is a gamepad's (any other goes on, as a keyboard's). */
    @JvmStatic
    private external fun key(device: Int, code: Int, scan: Int, down: Boolean): Boolean

    /** Where a device's axes are now, each at its number: whether it is a gamepad. */
    @JvmStatic
    private external fun motion(device: Int, axes: FloatArray): Boolean
}
