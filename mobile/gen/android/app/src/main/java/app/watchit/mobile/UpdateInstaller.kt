package app.watchit.mobile

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import java.io.File

object UpdateInstaller {
  @JvmStatic
  fun install(context: Context, apkPath: String): String {
    val appContext = context.applicationContext
    val file = File(apkPath)
    if (!file.exists() || !file.isFile) {
      return "Update package is missing. Download the update again."
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !appContext.packageManager.canRequestPackageInstalls()) {
      val activity = MainActivity.current
      if (activity != null) {
        activity.requestUnknownSourcesAndInstall(apkPath)
        return ""
      }
      val settingsIntent = Intent(
        Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
        Uri.parse("package:${appContext.packageName}")
      ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      return try {
        appContext.startActivity(settingsIntent)
        ""
      } catch (_: ActivityNotFoundException) {
        "Allow \"Install unknown apps\" for Watchit in Android Settings."
      }
    }
    return launchApkInstaller(appContext, apkPath)
  }

  fun launchApkInstaller(context: Context, apkPath: String): String {
    val file = File(apkPath)
    if (!file.exists() || !file.isFile) {
      return "Update package is missing. Download the update again."
    }
    val authority = "${context.packageName}.fileprovider"
    val uri = FileProvider.getUriForFile(context, authority, file)
    val intent = Intent(Intent.ACTION_VIEW).apply {
      setDataAndType(uri, "application/vnd.android.package-archive")
      addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    return try {
      context.startActivity(intent)
      ""
    } catch (_: ActivityNotFoundException) {
      "No Android package installer is available on this device."
    }
  }
}
