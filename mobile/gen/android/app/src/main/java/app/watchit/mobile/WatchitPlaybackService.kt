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
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

class WatchitPlaybackService : Service() {
  companion object {
    private const val CHANNEL_ID = "watchit_playback"
    private const val CHANNEL_NAME = "Watchit Playback"
    private const val NOTIFICATION_ID = 1002
    private const val ACTION_START = "app.watchit.mobile.action.START_PLAYBACK"
    private const val ACTION_STOP = "app.watchit.mobile.action.STOP_PLAYBACK"
    private const val EXTRA_TITLE = "title"
    private const val EXTRA_SUBTITLE = "subtitle"
    private const val DEFAULT_TITLE = "Watchit"
    private const val DEFAULT_SUBTITLE = "Playing video"

    fun start(context: Context, title: String, subtitle: String) {
      val appContext = context.applicationContext
      val intent = Intent(appContext, WatchitPlaybackService::class.java).apply {
        action = ACTION_START
        putExtra(EXTRA_TITLE, title.ifBlank { DEFAULT_TITLE })
        putExtra(EXTRA_SUBTITLE, subtitle.ifBlank { DEFAULT_SUBTITLE })
      }
      try {
        ContextCompat.startForegroundService(appContext, intent)
      } catch (_: IllegalStateException) {
      }
    }

    fun stop(context: Context) {
      val appContext = context.applicationContext
      try {
        appContext.stopService(Intent(appContext, WatchitPlaybackService::class.java))
      } catch (_: Exception) {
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
      stopSelf()
      return START_NOT_STICKY
    }
    ensureChannel()
    val title = intent.getStringExtra(EXTRA_TITLE).orEmpty().ifBlank { DEFAULT_TITLE }
    val subtitle = intent.getStringExtra(EXTRA_SUBTITLE).orEmpty().ifBlank { DEFAULT_SUBTITLE }
    val notification = buildNotification(title, subtitle)
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
      } else {
        startForeground(NOTIFICATION_ID, notification)
      }
    } catch (_: IllegalStateException) {
      stopSelf()
    }
    return START_NOT_STICKY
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
      10,
      openIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
    val stopIntent = Intent(this, WatchitPlaybackService::class.java).apply {
      action = ACTION_STOP
    }
    val stopPending = PendingIntent.getService(
      this,
      11,
      stopIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
    return NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(R.drawable.ic_stat_watchit)
      .setContentTitle(title)
      .setContentText(subtitle)
      .setOngoing(true)
      .setOnlyAlertOnce(true)
      .setContentIntent(openPending)
      .addAction(0, "Stop", stopPending)
      .build()
  }
}
