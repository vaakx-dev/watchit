package app.watchit.mobile

import android.content.Context
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.StatFs
import android.view.HapticFeedbackConstants
import org.json.JSONObject

object SystemBridge {
  private val mainHandler = Handler(Looper.getMainLooper())

  @JvmStatic
  private external fun onBackPressed()

  @JvmStatic
  private external fun onDeepLink(url: String)

  @JvmStatic
  fun setOrientationLock(locked: Boolean) {
    mainHandler.post {
      MainActivity.current?.setOrientationLock(locked)
    }
  }

  @JvmStatic
  fun setBrightness(level: Float) {
    mainHandler.post {
      MainActivity.current?.setBrightness(level)
    }
  }

  @JvmStatic
  fun getBrightness(context: Context): Float {
    val activity = MainActivity.current
    if (activity != null) {
      return activity.getBrightness()
    }
    return readSystemBrightness(context)
  }

  @JvmStatic
  fun setVolume(context: Context, level: Float) {
    val audio = context.applicationContext.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
      ?: return
    val max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
    if (max <= 0) return
    val clamped = level.coerceIn(0f, 1f)
    val target = (clamped * max).toInt().coerceIn(0, max)
    audio.setStreamVolume(AudioManager.STREAM_MUSIC, target, 0)
  }

  @JvmStatic
  fun getVolume(context: Context): Float {
    val audio = context.applicationContext.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
      ?: return 0f
    val max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
    if (max <= 0) return 0f
    val current = audio.getStreamVolume(AudioManager.STREAM_MUSIC)
    return (current.toFloat() / max.toFloat()).coerceIn(0f, 1f)
  }

  @JvmStatic
  fun storageInfo(context: Context): String {
    val stat = StatFs(context.applicationContext.filesDir.absolutePath)
    val json = JSONObject()
    json.put("free_bytes", stat.availableBytes)
    json.put("total_bytes", stat.totalBytes)
    return json.toString()
  }

  @JvmStatic
  fun haptic(kind: String) {
    mainHandler.post {
      val view = MainActivity.current?.window?.decorView ?: return@post
      val feedback = when (kind) {
        "light" -> HapticFeedbackConstants.CLOCK_TICK
        "medium" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
          HapticFeedbackConstants.CONTEXT_CLICK
        } else {
          HapticFeedbackConstants.VIRTUAL_KEY
        }
        "heavy", "long_press" -> HapticFeedbackConstants.LONG_PRESS
        else -> HapticFeedbackConstants.CLOCK_TICK
      }
      view.performHapticFeedback(feedback)
    }
  }

  fun emitBack() {
    try {
      onBackPressed()
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  fun emitDeepLink(url: String) {
    if (url.isBlank()) return
    try {
      onDeepLink(url)
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  fun readSystemBrightness(context: Context): Float {
    val raw = android.provider.Settings.System.getInt(
      context.contentResolver,
      android.provider.Settings.System.SCREEN_BRIGHTNESS,
      128
    )
    return (raw / 255f).coerceIn(0f, 1f)
  }
}
