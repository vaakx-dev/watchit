package app.watchit.mobile

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import kotlin.math.sqrt

class ShakeDetector(private val onShake: () -> Unit) : SensorEventListener {
  private var sensorManager: SensorManager? = null
  private var registered = false
  private var firstPeakMs = 0L
  private var lastPeakMs = 0L
  private var lastTriggerMs = 0L

  companion object {
    const val THRESHOLD_G = 2.2f
    const val WINDOW_MS = 700L
    const val MIN_GAP_MS = 120L
    const val COOLDOWN_MS = 2000L
    private const val GRAVITY = SensorManager.GRAVITY_EARTH
  }

  fun start(context: Context) {
    if (registered) return
    val manager = context.applicationContext.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
      ?: return
    val accelerometer = manager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER) ?: return
    if (manager.registerListener(this, accelerometer, SensorManager.SENSOR_DELAY_UI)) {
      sensorManager = manager
      registered = true
    }
  }

  fun stop() {
    if (!registered) return
    sensorManager?.unregisterListener(this)
    sensorManager = null
    registered = false
    firstPeakMs = 0L
    lastPeakMs = 0L
  }

  fun processSample(nowMs: Long, gForce: Float): Boolean {
    if (gForce < THRESHOLD_G) return false
    if (lastTriggerMs > 0L && nowMs - lastTriggerMs < COOLDOWN_MS) return false
    if (lastPeakMs > 0L && nowMs - lastPeakMs < MIN_GAP_MS) return false
    if (firstPeakMs == 0L || nowMs - firstPeakMs > WINDOW_MS) {
      firstPeakMs = nowMs
      lastPeakMs = nowMs
      return false
    }
    firstPeakMs = 0L
    lastPeakMs = 0L
    lastTriggerMs = nowMs
    return true
  }

  override fun onSensorChanged(event: SensorEvent) {
    if (event.sensor.type != Sensor.TYPE_ACCELEROMETER || event.values.size < 3) return
    val gx = event.values[0] / GRAVITY
    val gy = event.values[1] / GRAVITY
    val gz = event.values[2] / GRAVITY
    val gForce = sqrt(gx * gx + gy * gy + gz * gz)
    if (processSample(System.currentTimeMillis(), gForce)) {
      onShake()
    }
  }

  override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {
  }
}
