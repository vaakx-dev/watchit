package app.watchit.mobile

import android.content.Context
import android.os.Build
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

object DiagnosticsLog {
  private const val LOGS_DIR = "logs"
  private const val PRIMARY_LOG = "watchit.log"
  private const val BACKUP_LOG = "watchit.log.1"
  private const val MAX_LOG_BYTES = 2L * 1024L * 1024L
  private const val RECENT_TAIL_BYTES = 32 * 1024

  private val lock = Any()

  private val bearerPattern = Regex("(?i)(bearer\\s+)[A-Za-z0-9._\\-+/=]+")
  private val keyValuePattern = Regex("(?i)((?:token|password|passwd|secret|api[_-]?key|authorization)\\s*[:=]\\s*)[^\\s,&\"']+")
  private val userPathPattern = Regex("(?:/data/user/\\d+|/storage/emulated/\\d+|/Users/[^/\\s]+|[A-Za-z]:\\\\Users\\\\[^\\\\\\s]+)")

  fun redact(input: String): String {
    var result = bearerPattern.replace(input, "$1[REDACTED]")
    result = keyValuePattern.replace(result, "$1[REDACTED]")
    result = userPathPattern.replace(result, "[PATH]")
    return result
  }

  fun append(context: Context, tag: String, message: String) {
    synchronized(lock) {
      val dir = File(context.applicationContext.filesDir, LOGS_DIR)
      dir.mkdirs()
      val primary = File(dir, PRIMARY_LOG)
      if (primary.exists() && primary.length() >= MAX_LOG_BYTES) {
        val backup = File(dir, BACKUP_LOG)
        if (backup.exists()) backup.delete()
        primary.renameTo(backup)
      }
      val timestamp = utcTimestamp()
      val line = "$timestamp [$tag] ${redact(message)}\n"
      try {
        primary.appendText(line)
      } catch (_: Exception) {
      }
    }
  }

  fun recentRedacted(context: Context, maxBytes: Int = RECENT_TAIL_BYTES): String {
    synchronized(lock) {
      val primary = File(File(context.applicationContext.filesDir, LOGS_DIR), PRIMARY_LOG)
      if (!primary.exists() || primary.length() == 0L) {
        return "No recent log entries."
      }
      val raw = try {
        val bytes = primary.readBytes()
        if (bytes.size <= maxBytes) {
          String(bytes, Charsets.UTF_8)
        } else {
          String(bytes, bytes.size - maxBytes, maxBytes, Charsets.UTF_8)
        }
      } catch (_: Exception) {
        return "Unable to read log file."
      }
      return redact(raw).trim()
    }
  }

  fun collectSummary(
    context: Context,
    includeVersion: Boolean = true,
    includeOs: Boolean = true,
    includeDevice: Boolean = true,
    includeScreen: Boolean = true,
    includeLogs: Boolean = true,
  ): String {
    val metrics = context.resources.displayMetrics
    val lines = ArrayList<String>()
    if (includeVersion) {
      lines.add("App: Watchit ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})")
    }
    if (includeOs) {
      lines.add("OS: Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})")
    }
    if (includeDevice) {
      lines.add("Device: ${Build.MANUFACTURER} ${Build.MODEL}")
    }
    if (includeScreen) {
      lines.add("Screen: ${metrics.widthPixels}x${metrics.heightPixels} @ ${metrics.density}x")
    }
    if (includeLogs) {
      lines.add("")
      lines.add("Recent logs:")
      lines.add(recentRedacted(context))
    }
    return lines.joinToString("\n")
  }

  private fun utcTimestamp(): String {
    val format = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
    format.timeZone = TimeZone.getTimeZone("UTC")
    return format.format(Date())
  }
}
