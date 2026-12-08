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
    private const val CHANNEL_NAME = "Watchit Downloads & Streaming"
    private const val NOTIFICATION_ID = 1001
    private const val ACTION_START = "app.watchit.mobile.action.START_BACKGROUND"
    private const val ACTION_STOP = "app.watchit.mobile.action.STOP_BACKGROUND"
    private const val EXTRA_TITLE = "title"
    private const val EXTRA_SUBTITLE = "subtitle"
    private const val DEFAULT_TITLE = "Watchit active"
    private const val DEFAULT_SUBTITLE = "Streaming & downloads running"

    @JvmStatic
    private external fun onStopRequested()

    @JvmStatic
    fun setActivity(context: Context, active: Boolean, title: String, subtitle: String) {
      val appContext = context.applicationContext
      if (!active) {
        appContext.stopService(Intent(appContext, WatchitTorrentService::class.java))
        return
      }
      val intent = Intent(appContext, WatchitTorrentService::class.java).apply {
        action = ACTION_START
        putExtra(EXTRA_TITLE, title.ifBlank { DEFAULT_TITLE })
        putExtra(EXTRA_SUBTITLE, subtitle.ifBlank { DEFAULT_SUBTITLE })
      }
      MainActivity.current?.runOnUiThread {
        MainActivity.current?.requestNotificationsIfNeeded()
      }
      ContextCompat.startForegroundService(appContext, intent)
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent?.action == ACTION_STOP) {
      try {
        onStopRequested()
      } catch (_: UnsatisfiedLinkError) {
      }
      stopSelf()
      return START_NOT_STICKY
    }
    ensureChannel()
    acquireWakeLock()
    val title = intent?.getStringExtra(EXTRA_TITLE).orEmpty().ifBlank { DEFAULT_TITLE }
    val subtitle = intent?.getStringExtra(EXTRA_SUBTITLE).orEmpty().ifBlank { DEFAULT_SUBTITLE }
    val notification = buildNotification(title, subtitle)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    } else {
      startForeground(NOTIFICATION_ID, notification)
    }
    return START_STICKY
  }

  override fun onDestroy() {
    releaseWakeLock()
    super.onDestroy()
  }

  private fun ensureChannel() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val manager = getSystemService(NotificationManager::class.java) ?: return
    val channel = NotificationChannel(CHANNEL_ID, CHANNEL_NAME, NotificationManager.IMPORTANCE_LOW)
    manager.createNotificationChannel(channel)
  }

  private fun buildNotification(title: String, subtitle: String): Notification {
    val openIntent = Intent(this, MainActivity::class.java).apply {
      flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
    }
    val openPending = PendingIntent.getActivity(
      this,
      0,
      openIntent,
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
    return NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(R.mipmap.ic_launcher)
      .setContentTitle(title)
      .setContentText(subtitle)
      .setOngoing(true)
      .setOnlyAlertOnce(true)
      .setContentIntent(openPending)
      .addAction(0, "Stop", stopPending)
      .build()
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
