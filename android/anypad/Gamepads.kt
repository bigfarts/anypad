package anypad

import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.lights.LightState
import android.hardware.lights.LightsManager
import android.hardware.lights.LightsRequest
import android.os.Build
import android.os.VibrationEffect
import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyEvent
import android.view.MotionEvent

/**
 * Gamepads' input, handed to anypad (src/platform/android.rs) before the rest of the app hears it: the
 * activity gives every key and generic motion event to [take] first.
 *
 * What anypad asks of them is here too, which it calls by name. (An app whose names R8 shortens keeps these
 * with `-keep class anypad.Gamepads { *; }`.) Android has no motors, lights or sensors of theirs before its 12.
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

    /** What one of a device's sensors felt, by its type, and when in nanoseconds. */
    @JvmStatic
    private external fun sensed(device: Int, sensor: Int, at: Long, x: Float, y: Float, z: Float)

    /** How many motors a device has, and whether it has a light of any color, an accelerometer and a gyroscope. */
    @JvmStatic
    private fun has(id: Int): IntArray {
        val device = InputDevice.getDevice(id)
        if (device == null || Build.VERSION.SDK_INT < 31) return IntArray(4)
        val one = { has: Boolean -> if (has) 1 else 0 }
        val feels = { sensor: Int -> one(device.sensorManager.getDefaultSensor(sensor) != null) }
        return intArrayOf(
            device.vibratorManager.vibratorIds.size,
            one(device.lightsManager.lights.any { it.hasRgbControl() }),
            feels(Sensor.TYPE_ACCELEROMETER),
            feels(Sensor.TYPE_GYROSCOPE),
        )
    }

    /** Shake a device's motors, each as strongly as this says, from 0 to 255, till it is asked again or for some seconds. */
    @JvmStatic
    private fun shake(id: Int, strengths: IntArray) {
        val motors = InputDevice.getDevice(id)?.vibratorManager ?: return
        for ((motor, strength) in motors.vibratorIds.zip(strengths)) {
            if (strength > 0) {
                motors.getVibrator(motor).vibrate(VibrationEffect.createOneShot(LONGEST, strength))
            } else {
                motors.getVibrator(motor).cancel()
            }
        }
    }

    /** How long a motor shakes by itself, in milliseconds. (anypad asks again long before that.) */
    private const val LONGEST = 5000L

    /** Set a device's lights to a color. */
    @JvmStatic
    private fun light(id: Int, color: Int) {
        open(id)?.light(color)
    }

    /** Have a device's sensors say what they feel, or not any more. */
    @JvmStatic
    private fun feel(id: Int, on: Boolean) {
        open(id)?.feel(on)
    }

    /** A device has gone, or is read no more: its lights are the system's again, and its sensors are off. */
    @JvmStatic
    private fun close(id: Int) {
        opened.remove(id)?.close()
    }

    private val opened = HashMap<Int, Opened>()

    private fun open(id: Int): Opened? = opened[id] ?: InputDevice.getDevice(id)?.let { device -> Opened(id, device).also { opened[id] = it } }

    /** A device whose lights or sensors have been asked for. */
    private class Opened(private val id: Int, private val device: InputDevice) : SensorEventListener {
        /** What its lights are set with, while they are. */
        private var session: LightsManager.LightsSession? = null

        fun light(color: Int) {
            val state = LightState.Builder().setColor(color).build()
            val request = LightsRequest.Builder()
            device.lightsManager.lights.filter { it.hasRgbControl() }.forEach { request.addLight(it, state) }
            val session = session ?: device.lightsManager.openSession().also { session = it }
            session.requestLights(request.build())
        }

        fun feel(on: Boolean) {
            val sensors = device.sensorManager
            for (sensor in listOf(Sensor.TYPE_ACCELEROMETER, Sensor.TYPE_GYROSCOPE).mapNotNull { sensors.getDefaultSensor(it) }) {
                if (on) sensors.registerListener(this, sensor, SensorManager.SENSOR_DELAY_GAME, null) else sensors.unregisterListener(this, sensor)
            }
        }

        fun close() {
            feel(false)
            session?.close()
        }

        override fun onSensorChanged(event: SensorEvent) {
            val (x, y, z) = event.values
            sensed(id, event.sensor.type, event.timestamp, x, y, z)
        }

        override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) {}
    }
}
