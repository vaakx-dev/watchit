package app.watchit.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

class WatchitTorrentService : Service() {
  private var wakeLock: PowerManager.WakeLock? = null

  companion object {
    private const val CHANNEL_ID = "watchit_background"
    private const val CHANNEL_NAME = "Watchit Downloads"
    private const val NOTIFICATION_ID = 1001
    private const val ACTION_START = "app.watchit.mobile.action.START_BACKGROUND"
    private const val ACTION_STOP = "app.watchit.mobile.action.STOP_BACKGROUND"
    private const val ACTION_PAUSE_TOGGLE = "app.watchit.mobile.action.PAUSE_TOGGLE_BACKGROUND"
    private const val EXTRA_TITLE = "title"
    private const val EXTRA_SUBTITLE = "subtitle"
    private const val EXTRA_PROGRESS = "progress"
    private const val EXTRA_PAUSED = "paused"
    private const val DEFAULT_TITLE = "Watchit Downloads"
    private const val DEFAULT_SUBTITLE = "Downloading in background"
    private const val PREFS_BACKGROUND = "watchit_background"
    private const val KEY_ACTIVE = "active"
    private const val KEY_TITLE = "title"
    private const val KEY_SUBTITLE = "subtitle"

    @JvmStatic
    private external fun onStopRequested()

    @JvmStatic
    private external fun onPauseToggleRequested()

    fun recoverIfPersisted(context: Context) {
      val appContext = context.applicationContext
      val prefs = appContext.getSharedPreferences(PREFS_BACKGROUND, Context.MODE_PRIVATE)
      if (!prefs.getBoolean(KEY_ACTIVE, false)) return
      val title = prefs.getString(KEY_TITLE, DEFAULT_TITLE).orEmpty().ifBlank { DEFAULT_TITLE }
      val subtitle = prefs.getString(KEY_SUBTITLE, DEFAULT_SUBTITLE).orEmpty().ifBlank { DEFAULT_SUBTITLE }
      val intent = Intent(appContext, WatchitTorrentService::class.java).apply {
        action = ACTION_START
        putExtra(EXTRA_TITLE, title)
        putExtra(EXTRA_SUBTITLE, subtitle)
        putExtra(EXTRA_PROGRESS, -1)
        putExtra(EXTRA_PAUSED, false)
      }
      try {
        ContextCompat.startForegroundService(appContext, intent)
      } catch (_: IllegalStateException) {
      }
    }

    @JvmStatic
    fun setActivity(
      context: Context,
      active: Boolean,
      title: String,
      subtitle: String,
      progress: Int,
      paused: Boolean,
    ) {
      val appContext = context.applicationContext
      val prefs = appContext.getSharedPreferences(PREFS_BACKGROUND, Context.MODE_PRIVATE)
      if (!active) {
        prefs.edit().putBoolean(KEY_ACTIVE, false).apply()
        appContext.stopService(Intent(appContext, WatchitTorrentService::class.java))
        return
      }
      val resolvedTitle = title.ifBlank { DEFAULT_TITLE }
      val resolvedSubtitle = subtitle.ifBlank { DEFAULT_SUBTITLE }
      prefs.edit()
        .putBoolean(KEY_ACTIVE, !paused)
        .putString(KEY_TITLE, resolvedTitle)
        .putString(KEY_SUBTITLE, resolvedSubtitle)
        .apply()
      val intent = Intent(appContext, WatchitTorrentService::class.java).apply {
        action = ACTION_START
        putExtra(EXTRA_TITLE, resolvedTitle)
        putExtra(EXTRA_SUBTITLE, resolvedSubtitle)
        putExtra(EXTRA_PROGRESS, progress)
        putExtra(EXTRA_PAUSED, paused)
      }
      MainActivity.current?.runOnUiThread {
        MainActivity.current?.requestNotificationsIfNeeded()
      }
      try {
        ContextCompat.startForegroundService(appContext, intent)
      } catch (_: IllegalStateException) {
      }
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent == null) {
      stopSelf()
      return START_NOT_STICKY
    }
    if (intent.action == ACTION_STOP) {
      NativePlayerController.stop()
      notifyStopRequested()
      stopSelf()
      return START_NOT_STICKY
    }
    if (intent.action == ACTION_PAUSE_TOGGLE) {
      notifyPauseToggleRequested()
      return START_NOT_STICKY
    }
    ensureChannel()
    acquireWakeLock()
    val title = intent.getStringExtra(EXTRA_TITLE).orEmpty().ifBlank { DEFAULT_TITLE }
    val subtitle = intent.getStringExtra(EXTRA_SUBTITLE).orEmpty().ifBlank { DEFAULT_SUBTITLE }
    val progress = intent.getIntExtra(EXTRA_PROGRESS, -1)
    val paused = intent.getBooleanExtra(EXTRA_PAUSED, false)
    val notification = buildNotification(title, subtitle, progress, paused)
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
      } else {
        startForeground(NOTIFICATION_ID, notification)
      }
    } catch (_: IllegalStateException) {
      stopSelf()
    }
    return START_NOT_STICKY
  }

  override fun onTimeout(startId: Int, fgsType: Int) {
    notifyStopRequested()
    stopSelf()
  }

  override fun onDestroy() {
    releaseWakeLock()
    super.onDestroy()
  }

  private fun notifyStopRequested() {
    try {
      onStopRequested()
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  private fun notifyPauseToggleRequested() {
    try {
      onPauseToggleRequested()
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  private fun ensureChannel() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val manager = getSystemService(NotificationManager::class.java) ?: return
    val channel = NotificationChannel(CHANNEL_ID, CHANNEL_NAME, NotificationManager.IMPORTANCE_LOW)
    manager.createNotificationChannel(channel)
  }

  private fun buildNotification(
    title: String,
    subtitle: String,
    progress: Int,
    paused: Boolean,
  ): Notification {
    val openIntent = Intent(this, MainActivity::class.java).apply {
      flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
    }
    val openPending = PendingIntent.getActivity(
      this,
      0,
      openIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
    val pauseIntent = Intent(this, WatchitTorrentService::class.java).apply {
      action = ACTION_PAUSE_TOGGLE
    }
    val pausePending = PendingIntent.getService(
      this,
      2,
      pauseIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
    val stopIntent = Intent(this, WatchitTorrentService::class.java).apply {
      action = ACTION_STOP
    }
    val stopPending = PendingIntent.getService(
      this,
      1,
      stopIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
    val builder = NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(R.drawable.ic_stat_watchit)
      .setContentTitle(title)
      .setContentText(subtitle)
      .setOngoing(true)
      .setOnlyAlertOnce(true)
      .setContentIntent(openPending)
      .addAction(0, if (paused) "Resume" else "Pause", pausePending)
      .addAction(0, "Stop", stopPending)
    if (progress in 0..100) {
      builder.setProgress(100, progress, false)
    } else if (!paused) {
      builder.setProgress(0, 0, true)
    }
    return builder.build()
  }

  private fun acquireWakeLock() {
    if (wakeLock?.isHeld == true) return
    val power = getSystemService(POWER_SERVICE) as? PowerManager ?: return
    val lock = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "watchit:torrent_service")
    lock.setReferenceCounted(false)
    lock.acquire()
    wakeLock = lock
  }

  private fun releaseWakeLock() {
    wakeLock?.let {
      if (it.isHeld) it.release()
    }
    wakeLock = null
  }
}
