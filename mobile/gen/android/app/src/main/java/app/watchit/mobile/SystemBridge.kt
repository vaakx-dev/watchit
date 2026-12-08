package app.watchit.mobile

import android.Manifest
import android.app.UiModeManager
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.StatFs
import android.view.HapticFeedbackConstants
import androidx.core.content.ContextCompat
import org.json.JSONObject

object SystemBridge {
  private val mainHandler = Handler(Looper.getMainLooper())

  @JvmStatic
  private external fun onDeepLink(url: String)

  @JvmStatic
  private external fun onPermissionsChanged(stateJson: String)

  @JvmStatic
  private external fun onRetryStartup()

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

  @JvmStatic
  fun isTv(context: Context): Boolean {
    val appContext = context.applicationContext
    if (appContext.packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)) {
      return true
    }
    val uiMode = appContext.getSystemService(Context.UI_MODE_SERVICE) as? UiModeManager
    return uiMode?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION
  }

  @JvmStatic
  fun showStartupLoading() {
    mainHandler.post {
      MainActivity.current?.showStartupLoading()
    }
  }

  @JvmStatic
  fun showStartupError(message: String) {
    mainHandler.post {
      MainActivity.current?.showStartupError(message)
    }
  }

  @JvmStatic
  fun clearStartupOverlay() {
    mainHandler.post {
      MainActivity.current?.clearStartupOverlay()
    }
  }

  @JvmStatic
  fun reapplyWindowInsets() {
    mainHandler.post {
      MainActivity.current?.reapplyWindowInsets()
    }
  }

  @JvmStatic
  fun permissionsJson(context: Context): String {
    val appContext = context.applicationContext
    val notificationsGranted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      ContextCompat.checkSelfPermission(appContext, Manifest.permission.POST_NOTIFICATIONS) ==
        PackageManager.PERMISSION_GRANTED
    } else {
      true
    }
    val installGranted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      appContext.packageManager.canRequestPackageInstalls()
    } else {
      true
    }
    val power = appContext.getSystemService(Context.POWER_SERVICE) as? PowerManager
    val batteryGranted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && power != null) {
      power.isIgnoringBatteryOptimizations(appContext.packageName)
    } else {
      true
    }

    val root = JSONObject()
    root.put("notifications", permissionObject(notificationsGranted, Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !notificationsGranted))
    root.put("install_updates", permissionObject(installGranted, Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !installGranted))
    root.put("battery_optimization", permissionObject(batteryGranted, Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !batteryGranted))
    return root.toString()
  }

  @JvmStatic
  fun requestPermission(name: String) {
    mainHandler.post {
      MainActivity.current?.requestPermission(name)
    }
  }

  @JvmStatic
  fun openAppSettings() {
    mainHandler.post {
      MainActivity.current?.openAppSettings()
    }
  }

  fun emitDeepLink(url: String) {
    if (url.isBlank()) return
    try {
      onDeepLink(url)
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  fun emitPermissionsChanged(context: Context) {
    val payload = permissionsJson(context)
    try {
      onPermissionsChanged(payload)
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  fun emitRetryStartup() {
    try {
      onRetryStartup()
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

  private fun permissionObject(granted: Boolean, canRequest: Boolean): JSONObject {
    val obj = JSONObject()
    obj.put("granted", granted)
    obj.put("can_request", canRequest)
    return obj
  }
}
